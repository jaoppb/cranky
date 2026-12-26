//! Which face of a family a weight picks, and that text is measured in the weight it is drawn
//! in.
use super::super::PINNED_FONT_FAMILY;
use super::super::canvas::FontCache;
use super::super::measurer::CosmicTextMeasurer;
use super::super::weight::face_weight;
use super::target;
use crate::ports::canvas::Canvas;
use crate::ports::text::{Font, TextFont, TextMeasurer, TextPlacement, TextRun};
use cosmic_text::{Family, FontSystem, SwashCache, Weight, fontdb};
use cranky_config::domain::{FontFamily, FontSize, FontWeight};
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::{Position, Scale};
use cranky_primitives::{TextAlign, TextAlignment};
use std::path::PathBuf;

const SANS: &str = "DejaVu Sans";
const TEXT: &str = "MMMMMMMMMMMMMMMMMMMM";

fn directory(variable: &str) -> PathBuf {
    PathBuf::from(
        std::env::var_os(variable)
            .unwrap_or_else(|| panic!("{variable} is not set: run the tests in `nix develop`")),
    )
}

/// The faces of the font directory `variable` names, and no other.
fn database(variable: &str) -> fontdb::Database {
    let mut database = fontdb::Database::new();
    database.load_fonts_dir(directory(variable));
    database
}

fn picked(database: &fontdb::Database, family: Family<'_>, weight: u16) -> u16 {
    face_weight(database, family, Weight(weight)).0
}

fn sans() -> Font {
    Font::new(FontFamily::new(SANS.to_string()), FontSize::new(20.0))
}

fn fonts() -> FontCache {
    FontCache {
        font_system: FontSystem::new_with_locale_and_db(
            "en-US".to_string(),
            database("CRANKY_PROPORTIONAL_FONT_DIR"),
        ),
        swash_cache: SwashCache::new(),
    }
}

fn weighted(weight: Option<FontWeight>) -> TextFont<'static> {
    TextFont::new(None, None).with_weight(weight)
}

fn measured(fonts: &mut FontCache, weight: Option<FontWeight>) -> u32 {
    CosmicTextMeasurer::new(&mut fonts.font_system, Scale::new(1.0), sans())
        .measure(TEXT, weighted(weight))
        .width()
}

/// The column after the rightmost one `TEXT` paints in `weight`.
fn drawn(fonts: &mut FontCache, weight: Option<FontWeight>) -> u32 {
    let mut pixmap = tiny_skia::Pixmap::new(600, 40).unwrap();
    let white = DrawingColor::Solid(Color::rgb(255, 255, 255));
    super::super::canvas::TinySkiaCosmicCanvas::new(target(&mut pixmap, 1.0), fonts, sans())
        .draw_text(
            TextRun::new(TEXT, weighted(weight), white),
            TextPlacement::new(
                Position::new(0, 0),
                TextAlignment::new(TextAlign::Left, 600),
            ),
        );
    (0..pixmap.width())
        .rev()
        .find(|&column| {
            (0..pixmap.height()).any(|row| pixmap.pixel(column, row).unwrap().alpha() > 0)
        })
        .map_or(0, |column| column.saturating_add(1))
}

#[test]
fn test_bold_is_measured_and_drawn_wider_alike() {
    let mut fonts = fonts();
    let normal = (measured(&mut fonts, None), drawn(&mut fonts, None));
    let bold = Some(FontWeight::BOLD);
    let bold = (measured(&mut fonts, bold), drawn(&mut fonts, bold));
    assert!(bold.0 > normal.0 + 20, "{bold:?} vs {normal:?}");
    for (measured, drawn) in [normal, bold] {
        assert!(
            drawn.abs_diff(measured) <= 3,
            "{drawn} drawn, {measured} measured"
        );
    }
}

#[test]
fn test_a_weight_picks_the_nearest_face_of_the_family() {
    let pinned = database("CRANKY_GOLDEN_FONT_DIR");
    let family = Family::Name(PINNED_FONT_FAMILY);
    // The Nerd Font package has no ExtraBold: 800 draws as Bold.
    for (asked, face) in [(100, 400), (400, 400), (500, 500), (600, 700), (800, 700)] {
        assert_eq!(picked(&pinned, family, asked), face, "{asked}");
    }
}

/// cosmic-text would draw a bold Regular-only family in another font.
#[test]
fn test_a_family_without_bold_stays_itself() {
    let mut database = fontdb::Database::new();
    database
        .load_font_file(directory("CRANKY_PROPORTIONAL_FONT_DIR").join("DejaVuSans.ttf"))
        .unwrap();
    database
        .load_font_file(directory("CRANKY_PROPORTIONAL_FONT_DIR").join("DejaVuSerif-Bold.ttf"))
        .unwrap();
    assert_eq!(picked(&database, Family::Name(SANS), 700), 400);
}

#[test]
fn test_a_family_that_is_not_installed_keeps_its_normal_fallback() {
    let database = fontdb::Database::new();
    assert_eq!(picked(&database, Family::Name("Nowhere"), 700), 400);
    assert_eq!(picked(&database, Family::Monospace, 700), 700);
}

/// An `fvar` table holding one `wght` axis from 100 to 900 and no instances.
fn weight_axis_table() -> Vec<u8> {
    // Version 1.0, axes at byte 16, 2 reserved, 1 axis of 20 bytes, no instances; then the
    // axis: tag, minimum, default and maximum as 16.16 fixed, flags and name.
    let mut table = Vec::new();
    for half in [1_u16, 0, 16, 2, 1, 20, 0, 8] {
        table.extend(half.to_be_bytes());
    }
    table.extend(*b"wght");
    for fixed in [100_u32, 400, 900] {
        table.extend((fixed << 16).to_be_bytes());
    }
    table.extend([0, 0, 1, 0]);
    table
}

/// The `records` of a table directory, their tables moved down by the 16 bytes of one more.
fn shifted_records(records: &[u8]) -> Vec<u8> {
    records
        .chunks(16)
        .flat_map(|record| {
            let offset = u32::from_be_bytes(record[8..12].try_into().unwrap());
            let shifted = offset.checked_add(16).unwrap().to_be_bytes();
            [&record[..8], &shifted, &record[12..]].concat()
        })
        .collect()
}

/// `DejaVu` Sans Regular made a variable font by appending the table above.
fn variable_font() -> Vec<u8> {
    let regular =
        std::fs::read(directory("CRANKY_PROPORTIONAL_FONT_DIR").join("DejaVuSans.ttf")).unwrap();
    let count = u16::from_be_bytes([regular[4], regular[5]]);
    let body = usize::from(count)
        .checked_mul(16)
        .unwrap()
        .checked_add(12)
        .unwrap();
    let table = weight_axis_table();
    let start = regular.len().checked_add(16).unwrap().next_multiple_of(4);
    let record = [
        *b"fvar",
        [0; 4],
        u32::try_from(start).unwrap().to_be_bytes(),
        u32::try_from(table.len()).unwrap().to_be_bytes(),
    ];
    let mut font = regular[..4].to_vec();
    font.extend(count.saturating_add(1).to_be_bytes());
    font.extend(&regular[6..12]);
    font.extend(shifted_records(&regular[12..body]));
    font.extend(record.concat());
    font.extend(&regular[body..]);
    font.resize(start, 0);
    font.extend(table);
    font
}

#[test]
fn test_a_variable_face_takes_the_exact_weight_within_its_axis() {
    let mut database = fontdb::Database::new();
    database.load_font_data(variable_font());
    assert_eq!(picked(&database, Family::Name(SANS), 550), 550);
    assert_eq!(picked(&database, Family::Name(SANS), 950), 400);
}
