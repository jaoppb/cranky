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
