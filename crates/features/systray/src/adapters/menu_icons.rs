//! Turns read entries into menu entries, loading each one's picture from its bytes or, failing
//! that, its theme name.
use super::icon_resolver::{ICON_PIXELS, resolve_icon};
use super::menu_layout::{IconSource, ParsedEntry};
use cranky_events::state::systray::{IconImage, MenuEntry};
use cranky_images::adapters::picture_of_bytes;
use std::future::Future;
use std::pin::Pin;

/// The picture `bytes` hold, decoded off the async threads; `None` when they are no picture.
async fn decoded(bytes: Vec<u8>) -> Option<IconImage> {
    let task = tokio::task::spawn_blocking(move || picture_of_bytes(&bytes, ICON_PIXELS));
    let picture = task.await.ok()?.ok()?;
    Some(IconImage::new(picture.data().clone(), picture.size()))
}

async fn icon_of(source: IconSource, theme_path: Option<String>) -> Option<IconImage> {
    let from_data = match source.data {
        Some(bytes) => decoded(bytes).await,
        None => None,
    };
    if from_data.is_some() {
        return from_data;
    }
    resolve_icon(source.name, theme_path, None).await
}

type Level = Pin<Box<dyn Future<Output = Vec<MenuEntry>> + Send>>;

/// The entries of `parsed`, their names looked up in `theme_path` first.
pub(super) fn with_icons(parsed: Vec<ParsedEntry>, theme_path: Option<String>) -> Level {
    Box::pin(async move {
        let mut entries = Vec::with_capacity(parsed.len());
        for read in parsed {
            entries.push(entry_of(read, theme_path.clone()).await);
        }
        entries
    })
}

async fn entry_of(read: ParsedEntry, theme_path: Option<String>) -> MenuEntry {
    let icon = icon_of(read.icon, theme_path.clone()).await;
    let children = match read.children {
        Some(children) => Some(with_icons(children, theme_path).await),
        None => None,
    };
    read.entry.with_icon(icon).with_children(children)
}

#[cfg(test)]
mod tests {
    use super::icon_of;
    use crate::adapters::menu_layout::IconSource;
    use crate::adapters::tests::fixtures::{TempIconDir, first_pixel};
    use cranky_events::state::systray::IconImage;
    use std::io::Cursor;

    /// A red PNG of 4 by 4 pixels.
    fn png() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    /// The icon of an entry sending `data` and `name`, with a blue `name` in the item's theme.
    fn icon(data: Option<Vec<u8>>, name: Option<&str>) -> Option<IconImage> {
        let theme = TempIconDir::new("menu-icons");
        theme.svg("cranky-menu-named", "#0000ff");
        let source = IconSource {
            data,
            name: name.map(str::to_owned),
        };
        cranky_test_utils::block_on(icon_of(source, Some(theme.theme_path())))
    }

    #[test]
    fn test_icon_data_wins_and_what_is_no_picture_falls_back_to_the_name() {
        let named = Some("cranky-menu-named");
        let from_data = icon(Some(png()), named).unwrap();
        assert_eq!(first_pixel(&from_data), [255, 0, 0, 255]);
        let from_name = icon(Some(b"no picture".to_vec()), named).unwrap();
        assert_eq!(first_pixel(&from_name), [0, 0, 255, 255]);
        assert_eq!(icon(None, None), None);
        assert_eq!(icon(Some(b"no picture".to_vec()), None), None);
    }
}
