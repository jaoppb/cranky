//! The contact sheet: 1920 pixels wide, as tall as needed, images at 1:1.

use super::Entry;
use crate::case::{BAR_SIZE, Check, Host, Orientation};
use crate::render::{Painter, pixmap};
use crate::support::Outcome;
use cranky_canvas::ports::canvas::{Canvas, CanvasFactory};
use cranky_canvas::ports::draw::PaintTarget;
use cranky_canvas::ports::text::{Font, TextFont, TextMeasurer, TextPlacement, TextRun};
use cranky_config::domain::FontSize;
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::{Position, Scale, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{TextAlign, TextAlignment};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

const WIDTH: u32 = 1920;
const GAP: u32 = 16;
/// The palette's `--bg`.
const BACKGROUND: Color = Color::rgb(0x1a, 0x1b, 0x26);
/// The palette's `--surface-active`, which shows where a bar's strip ends.
const STRIP: Color = Color::rgb(0x3b, 0x42, 0x61);
const FOREGROUND: Color = Color::rgb(0xc0, 0xca, 0xf5);
const HEADING: Color = Color::rgb(0x7a, 0xa2, 0xf7);

/// A piece of the sheet; a heading starts a row of its own.
enum Block {
    Heading(Pixmap),
    Cell(Pixmap),
}

fn blank(width: u32, height: u32) -> Outcome<Pixmap> {
    Pixmap::new(width.max(1), height.max(1)).ok_or_else(|| "an image too large".to_owned())
}

fn filled((width, height): (u32, u32), color: Color) -> Outcome<Pixmap> {
    let mut image = blank(width, height)?;
    let fill = tiny_skia::Color::from_rgba8(color.red(), color.green(), color.blue(), 255);
    image.fill(fill);
    Ok(image)
}

/// Draws `over` on `base` with its top left corner at `place`.
fn paste(base: &mut Pixmap, over: &Pixmap, (x, y): (u32, u32)) {
    let offset = (
        i32::try_from(x).unwrap_or_default(),
        i32::try_from(y).unwrap_or_default(),
    );
    base.draw_pixmap(
        offset.0,
        offset.1,
        over.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

/// `text` in the pinned font, `size` pixels tall.
fn words(painter: &Painter, text: &str, (size, color): (f32, Color)) -> Outcome<Pixmap> {
    let mut canvases = painter.canvases();
    let font = TextFont::new(None, Some(FontSize::new(size)));
    let measured = canvases
        .create_text_measurer(Scale::new(1.0), Font::fallback())
        .measure(text, font);
    let area = Size::new(measured.width().max(1), measured.height().max(1));
    let bytes = u64::from(area.width()).saturating_mul(u64::from(area.height()));
    let mut data = vec![0_u8; usize::try_from(bytes.saturating_mul(4)).unwrap_or_default()];
    let run = TextRun::new(text, font, DrawingColor::Solid(color));
    let placement = TextPlacement::new(
        Position::new(0, 0),
        TextAlignment::new(TextAlign::Left, area.width()),
    );
    canvases
        .create_canvas(
            PaintTarget::new(&mut data, area, Scale::new(1.0)),
            Font::fallback(),
        )
        .draw_text(run, placement);
    pixmap(&RenderBuffer::new(data, area))
}

/// A bar image centred in a strip of its bar, both drawn whole so that an overflow shows.
fn in_strip(image: &Pixmap, orientation: Orientation) -> Outcome<Pixmap> {
    let (width, height) = (image.width(), image.height());
    let (strip, canvas) = match orientation {
        Orientation::Horizontal => {
            let length = width.saturating_add(GAP);
            ((length, BAR_SIZE), (length, height.max(BAR_SIZE)))
        }
        Orientation::Vertical => {
            let length = height.saturating_add(GAP);
            ((BAR_SIZE, length), (width.max(BAR_SIZE), length))
        }
    };
    let mut tile = blank(canvas.0, canvas.1)?;
    let centred = |outer: u32, inner: u32| outer.saturating_sub(inner) / 2;
    let strip_at = (centred(canvas.0, strip.0), centred(canvas.1, strip.1));
    paste(&mut tile, &filled(strip, STRIP)?, strip_at);
    let image_at = (centred(canvas.0, width), centred(canvas.1, height));
    paste(&mut tile, image, image_at);
    Ok(tile)
}

fn tiles(painter: &Painter, entry: &Entry) -> Outcome<Vec<Pixmap>> {
    if entry.case.check() == Check::DrawsNothing {
        return Ok(vec![words(painter, "draws nothing", (12.0, FOREGROUND))?]);
    }
    entry
        .images
        .iter()
        .map(|(orientation, image)| match entry.case.host() {
            Host::Bar => in_strip(image, *orientation),
            Host::Popup | Host::Panel => Ok(image.clone()),
        })
        .collect()
}

/// The case's name above its tiles, side by side.
fn cell(painter: &Painter, entry: &Entry) -> Outcome<Block> {
    let label = words(painter, entry.case.name(), (12.0, FOREGROUND))?;
    let tiles = tiles(painter, entry)?;
    let across = tiles.iter().fold(0_u32, |sum, tile| {
        sum.saturating_add(tile.width()).saturating_add(GAP)
    });
    let tallest = tiles.iter().map(Pixmap::height).max().unwrap_or_default();
    let top = label.height().saturating_add(GAP / 2);
    let mut cell = blank(across.max(label.width()), top.saturating_add(tallest))?;
    paste(&mut cell, &label, (0, 0));
    let mut left = 0_u32;
    for tile in &tiles {
        paste(&mut cell, tile, (left, top));
        left = left.saturating_add(tile.width()).saturating_add(GAP);
    }
    Ok(Block::Cell(cell))
}

fn blocks(painter: &Painter, entries: &[Entry]) -> Outcome<Vec<Block>> {
    let mut blocks = Vec::new();
    for module in entries.chunk_by(|left, right| left.case.module() == right.case.module()) {
        let name = module.first().map_or("", |entry| entry.case.module());
        blocks.push(Block::Heading(words(painter, name, (20.0, HEADING))?));
        for entry in module {
            blocks.push(cell(painter, entry)?);
        }
    }
    Ok(blocks)
}

/// Where the next block goes: the cursor of the current row and that row's height.
#[derive(Default)]
struct Flow {
    left: u32,
    top: u32,
    row: u32,
}

impl Flow {
    const fn new_row(&mut self) {
        if self.row > 0 {
            self.top = self.top.saturating_add(self.row).saturating_add(GAP);
        }
        self.left = 0;
        self.row = 0;
    }

    /// The place of `block` in the flow.
    fn place<'a>(&mut self, block: &'a Block) -> (&'a Pixmap, (u32, u32)) {
        let image = match block {
            Block::Heading(image) => {
                self.new_row();
                image
            }
            Block::Cell(image) => image,
        };
        if self.left.saturating_add(image.width()) > WIDTH - 2 * GAP {
            self.new_row();
        }
        let place = (self.left.saturating_add(GAP), self.top.saturating_add(GAP));
        self.left = self
            .left
            .saturating_add(image.width())
            .saturating_add(2 * GAP);
        self.row = self.row.max(image.height());
        if matches!(block, Block::Heading(_)) {
            self.new_row();
        }
        (image, place)
    }
}

pub(super) fn draw(painter: &Painter, entries: &[Entry]) -> Outcome<Pixmap> {
    let blocks = blocks(painter, entries)?;
    let mut flow = Flow::default();
    let placed: Vec<_> = blocks.iter().map(|block| flow.place(block)).collect();
    flow.new_row();
    let mut sheet = filled((WIDTH, flow.top.saturating_add(GAP)), BACKGROUND)?;
    for (image, place) in placed {
        paste(&mut sheet, image, place);
    }
    Ok(sheet)
}
