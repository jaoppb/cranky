//! Turns an item's icon name, theme path or pixmaps into RGBA image data; name lookups go through
//! the shared theme icon loader and its bounded cache.
use cranky_events::state::systray::IconImage;
use cranky_images::adapters::ThemeIconLoader;
use cranky_images::domain::theme_icon::{IconRequest, IconSize};
use std::path::PathBuf;
use std::sync::LazyLock;

/// Edge of the tray icons in logical pixels, before the scale.
const ICON_SIZE: u16 = 24;

/// The scale icons are resolved at, so they stay sharp on any screen.
const MAX_SCALE: f32 = 3.0;

/// Edge of the tray icons in pixels, at the scale they are resolved at.
pub(super) const ICON_PIXELS: u32 = 72;

/// The pixmap whose width is closest to `target_size`; the first of equally close ones. A pixmap
/// with a negative width or height is never ranked.
fn closest_pixmap(
    pixmaps: &[(i32, i32, Vec<u8>)],
    target_size: i32,
) -> Option<&(i32, i32, Vec<u8>)> {
    pixmaps
        .iter()
        .filter(|pixmap| pixmap.0 >= 0 && pixmap.1 >= 0)
        .min_by_key(|pixmap| pixmap.0.abs_diff(target_size))
}

/// The pixmap's ARGB32 bytes as RGBA, or `None` when its size is negative or does not match its
/// data.
fn argb_to_rgba(pixmap: &(i32, i32, Vec<u8>)) -> Option<IconImage> {
    let width = u32::try_from(pixmap.0).ok()?;
    let height = u32::try_from(pixmap.1).ok()?;
    let data = &pixmap.2;
    let expected_len = usize::try_from(width.checked_mul(height)?.checked_mul(4)?).ok()?;
    if data.len() != expected_len {
        return None;
    }
    let rgba_data: Vec<u8> = data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[alpha, red, green, blue]| [red, green, blue, alpha])
        .collect();
    Some(IconImage::new(
        rgba_data,
        cranky_primitives::geometry::Size::new(width, height),
    ))
}

/// The pixmap closest to the icon size at `max_scale`, as RGBA; `None` for no pixmap or when the
/// closest one is malformed (the others are not tried).
#[must_use]
pub(super) fn resolve_pixmap_data(
    pixmaps: &[(i32, i32, Vec<u8>)],
    max_scale: f32,
) -> Option<IconImage> {
    let target_size =
        cranky_primitives::numeric::f32_to_i32((f32::from(ICON_SIZE) * max_scale).round());
    closest_pixmap(pixmaps, target_size).and_then(argb_to_rgba)
}

static ICONS: LazyLock<ThemeIconLoader> = LazyLock::new(ThemeIconLoader::new);

/// `value` trimmed, or `None` when nothing is left.
fn non_blank(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

/// Icon `name` from `theme_path` or the icon themes, at the tray's largest size.
async fn disk_icon(name: String, theme_path: Option<String>) -> Option<IconImage> {
    let size = IconSize::new(ICON_SIZE, MAX_SCALE);
    let request = IconRequest::new(name, theme_path.map(PathBuf::from), size);
    let picture = ICONS.load(request).await?;
    Some(IconImage::new(picture.data().clone(), picture.size()))
}

/// The image of an item's icon: its name looked up on disk (cached), else its pixmaps (never
/// cached, as they change with the item). Names and theme paths are trimmed; a blank one is
/// absent.
pub(super) async fn resolve_icon(
    icon_name: Option<String>,
    icon_theme_path: Option<String>,
    icon_pixmap: Option<Vec<(i32, i32, Vec<u8>)>>,
) -> Option<IconImage> {
    let disk_icon = match non_blank(icon_name) {
        Some(name) => disk_icon(name, non_blank(icon_theme_path)).await,
        None => None,
    };
    disk_icon.or_else(|| {
        icon_pixmap
            .as_deref()
            .and_then(|pixmaps| resolve_pixmap_data(pixmaps, MAX_SCALE))
    })
}
