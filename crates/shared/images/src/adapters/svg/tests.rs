use super::*;

const RED: [u8; 4] = [255, 0, 0, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

fn document(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">{body}</svg>"#)
}

fn drawn(body: &str) -> Picture {
    rasterize(document(body).as_bytes()).unwrap()
}

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
    let index = y.saturating_mul(picture.size().width()).saturating_add(x);
    picture.data().as_slice().as_chunks::<4>().0[usize::try_from(index).unwrap()]
}

fn is_blank(picture: &Picture) -> bool {
    picture.data().as_slice().iter().all(|byte| *byte == 0)
}

#[test]
fn a_small_document_is_scaled_up_to_the_longest_side_keeping_its_ratio() {
    let picture = drawn(r#"<rect width="10" height="10" fill="red"/>"#);
    assert_eq!(picture.size(), Size::new(512, 256));
    assert_eq!(pixel(&picture, 100, 100), RED);
    assert_eq!(pixel(&picture, 400, 100), CLEAR);
}

#[test]
fn a_square_fits_and_centres_the_document() {
    let svg = document(r#"<rect width="20" height="10" fill="red"/>"#);
    let picture = rasterize_square(svg.as_bytes(), 16).unwrap();
    assert_eq!(picture.size(), Size::new(16, 16));
    assert_eq!(pixel(&picture, 8, 3), CLEAR);
    assert_eq!(pixel(&picture, 8, 4), RED);
    assert_eq!(pixel(&picture, 8, 11), RED);
    assert_eq!(pixel(&picture, 8, 12), CLEAR);
}

#[test]
fn colours_come_back_straight_not_premultiplied() {
    let picture = drawn(r##"<rect width="20" height="10" fill="#808080" fill-opacity="0.5"/>"##);
    assert_eq!(pixel(&picture, 5, 5), [128, 128, 128, 128]);
}

#[test]
fn a_reference_within_the_document_is_drawn() {
    let picture =
        drawn(r##"<defs><rect id="a" width="20" height="10" fill="red"/></defs><use href="#a"/>"##);
    assert_eq!(pixel(&picture, 5, 5), RED);
}

/// A 1x1 red PNG, base64.
const RED_DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

#[test]
fn a_data_image_is_drawn() {
    let picture = drawn(&format!(
        r#"<image width="20" height="10" preserveAspectRatio="none" href="data:image/png;base64,{RED_DOT}"/>"#
    ));
    assert!(!is_blank(&picture));
}

/// A document must not make cranky read a file it names: the same file draws when it is inside
/// the document, so blank means it was not read.
#[test]
fn a_file_the_document_names_is_not_read() {
    let outside = std::env::temp_dir().join(format!("cranky-svg-{}.svg", std::process::id()));
    let red = document(r#"<rect width="20" height="10" fill="red"/>"#);
    std::fs::write(&outside, red).unwrap();
    let path = outside.display();
    for href in [format!("{path}"), format!("file://{path}")] {
        let picture = drawn(&format!(r#"<image width="20" height="10" href="{href}"/>"#));
        assert!(is_blank(&picture), "{href}");
    }
    let _ = std::fs::remove_file(&outside);
}

/// The pinned test font, so that the test does not depend on what the machine has installed.
fn pinned_fonts() -> Arc<usvg::fontdb::Database> {
    let directory = std::env::var_os("CRANKY_GOLDEN_FONT_DIR")
        .expect("CRANKY_GOLDEN_FONT_DIR is not set: run the tests in `nix develop`");
    let mut database = usvg::fontdb::Database::new();
    database.load_fonts_dir(directory);
    Arc::new(database)
}

#[test]
fn text_is_drawn_with_the_fonts_the_document_is_given() {
    let svg = document(
        r#"<text x="0" y="9" font-family="MartianMono Nerd Font Mono" font-size="10" fill="red">MW</text>"#,
    );
    let drawn_with = |fontdb| {
        let options = usvg::Options {
            fontdb,
            ..usvg::Options::default()
        };
        let tree = parse_with(svg.as_bytes(), &options).unwrap();
        render(&tree, Size::new(20, 10), tiny_skia::Transform::identity()).unwrap()
    };
    assert!(!is_blank(&drawn_with(pinned_fonts())));
    assert!(is_blank(&drawn_with(Arc::default())));
}

#[test]
fn only_a_document_with_text_is_given_the_system_fonts() {
    let given_system_fonts = |body: &str| {
        let tree = parse(document(body).as_bytes()).unwrap();
        Arc::ptr_eq(tree.fontdb(), &system_fonts())
    };
    assert!(given_system_fonts("<text>a</text>"));
    assert!(!given_system_fonts("<rect/>"));
}

#[test]
fn markup_is_told_from_a_bitmap_by_its_first_byte() {
    assert!(is_markup(b"<svg/>"));
    assert!(is_markup(b"\xef\xbb\xbf  \n<?xml version=\"1.0\"?><svg/>"));
    assert!(!is_markup(b"\x89PNG"));
    assert!(!is_markup(b"\x1f\x8b"));
}

#[test]
fn a_broken_or_foreign_document_is_a_decode_error() {
    for bytes in [&b"<svg><invalid></svg>"[..], b"<html></html>", b"<\xff"] {
        assert!(
            matches!(rasterize(bytes), Err(ImageError::Decode(_))),
            "{bytes:?}"
        );
    }
}
