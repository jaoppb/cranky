use super::*;
use crate::domain::limits::{ImageLimits, SharedLimits};
use crate::domain::theme_icon::IconSize;
use cranky_primitives::Size;
use cranky_test_utils::{TestHome, block_on};
use image::{Rgba, RgbaImage};

const RED: [u8; 4] = [255, 0, 0, 255];

fn png(path: &Path, (width, height): (u32, u32)) {
    RgbaImage::from_pixel(width, height, Rgba(RED))
        .save(path)
        .unwrap();
}

fn svg(width: u32, height: u32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="{width}" height="{height}" fill="red"/></svg>"#
    )
}

fn request(name: &str, directory: &Path) -> IconRequest {
    IconRequest::new(name, Some(directory.to_path_buf()), IconSize::new(16, 1.0))
}

fn load(request: IconRequest) -> Option<Arc<Picture>> {
    block_on(async { ThemeIconLoader::new().load(request).await })
}

#[test]
fn a_bitmap_is_shrunk_or_enlarged_to_the_size_keeping_its_ratio() {
    let home = TestHome::new("icon-ratio");
    png(&home.path().join("wide.png"), (64, 32));
    png(&home.path().join("small.png"), (4, 8));

    let wide = load(request("wide", home.path())).unwrap();
    let small = load(request("small", home.path())).unwrap();

    assert_eq!(wide.size(), Size::new(16, 8));
    assert_eq!(small.size(), Size::new(8, 16));
    assert_eq!(small.data().as_slice().get(..4), Some(&RED[..]));
}

#[test]
fn an_svg_has_its_longer_side_at_the_size() {
    let home = TestHome::new("icon-svg");
    std::fs::write(home.path().join("wide.svg"), svg(20, 10)).unwrap();

    let icon = load(request("wide", home.path())).unwrap();

    assert_eq!(icon.size(), Size::new(16, 8));
}

#[test]
fn the_content_tells_the_format_not_the_extension() {
    let home = TestHome::new("icon-mislabeled");
    std::fs::write(home.path().join("really-svg.png"), svg(4, 4)).unwrap();

    assert!(load(request("really-svg", home.path())).is_some());
}

#[test]
fn an_absolute_path_to_a_file_loads() {
    let home = TestHome::new("icon-absolute");
    let file = home.path().join("a.png");
    png(&file, (4, 4));

    let icon = load(request(file.to_str().unwrap(), Path::new("/nonexistent")));

    assert!(icon.is_some());
}

/// Each name has a file that the join would reach, so only the refusal can fail it.
#[test]
fn a_name_with_a_slash_or_two_dots_is_refused() {
    let home = TestHome::new("icon-refused");
    let theme = home.path().join("theme");
    std::fs::create_dir_all(theme.join("sub")).unwrap();
    png(&theme.join("sub/inner.png"), (4, 4));
    png(&home.path().join("outside.png"), (4, 4));
    png(&theme.join("two..dots.png"), (4, 4));

    for name in ["sub/inner", "../outside", "two..dots", ""] {
        assert_eq!(load(request(name, &theme)), None, "{name:?}");
    }
}

/// A valid PNG padded past the limit: it would decode if it were read.
#[test]
fn an_oversized_file_is_not_loaded() {
    let home = TestHome::new("icon-oversized");
    let file = home.path().join("big.png");
    png(&file, (4, 4));
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(ImageLimits::default().max_source_bytes() + 1)
        .unwrap();

    assert_eq!(load(request("big", home.path())), None);
}

/// The writer would hand a valid picture to a loader that opened the FIFO.
#[test]
fn a_fifo_is_never_opened() {
    let home = TestHome::new("icon-fifo");
    let fifo = home.path().join("pipe.png");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    assert!(made.unwrap().success());
    std::thread::spawn(move || std::fs::write(fifo, svg(4, 4)));

    assert_eq!(load(request("pipe", home.path())), None);
}

#[test]
fn an_answer_is_cached_whether_or_not_it_found_something() {
    let home = TestHome::new("icon-cached");
    let file = home.path().join("kept.png");
    png(&file, (4, 4));
    block_on(async {
        let loader = ThemeIconLoader::new();
        let found = loader.load(request("kept", home.path())).await;
        let missed = loader.load(request("late", home.path())).await;
        std::fs::remove_file(&file).unwrap();
        png(&home.path().join("late.png"), (4, 4));

        assert!(found.is_some());
        assert_eq!(loader.load(request("kept", home.path())).await, found);
        assert_eq!(missed, None);
        assert_eq!(loader.load(request("late", home.path())).await, None);
        assert!(format!("{loader:?}").contains("cached: Some(2)"));
    });
}

/// Only the decoders `Cargo.toml` keeps load (#81): a valid image in a dropped format, here a
/// 1x1 QOI, is refused.
#[test]
fn a_dropped_format_is_not_loaded() {
    let home = TestHome::new("icon-qoi");
    let mut qoi = b"qoif".to_vec();
    qoi.extend_from_slice(&1_u32.to_be_bytes());
    qoi.extend_from_slice(&1_u32.to_be_bytes());
    qoi.extend_from_slice(&[4, 0, 0xFF, 10, 20, 30, 255]);
    qoi.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    std::fs::write(home.path().join("dropped.png"), qoi).unwrap();

    assert_eq!(load(request("dropped", home.path())), None);
}

#[test]
fn the_limits_bound_the_side_and_the_bytes_and_a_change_drops_the_cache() {
    let home = TestHome::new("icon-limits");
    png(&home.path().join("wide.png"), (64, 32));
    let limits = SharedLimits::default();
    let loader = ThemeIconLoader::following(limits.clone());
    let size = |loader: &ThemeIconLoader| {
        loader
            .load_blocking(request("wide", home.path()))
            .map(|icon| icon.size())
    };
    assert_eq!(size(&loader), Some(Size::new(16, 8)));

    limits.set(ImageLimits::new(8, 1024 * 1024, 8));
    assert_eq!(size(&loader), Some(Size::new(8, 4)));

    limits.set(ImageLimits::new(8, 8, 8));
    assert_eq!(size(&loader), None);
}
