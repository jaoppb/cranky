//! System tray items with small pictures made here.

use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::systray::{
    CreateSystrayItemCommand, Destination, IconImage, ObjectPath, SystrayAddress, SystrayIcon,
    SystrayItem, SystrayItemParams, SystrayState, SystrayTooltip, SystrayTooltipDescription,
    SystrayTooltipTitle, Title,
};
use cranky_primitives::geometry::Size;

const SIDE: u32 = 22;

/// A title and the colour of the item's picture, or no picture.
type Item<'a> = (&'a str, Option<[u8; 4]>);

/// A disc of `color` on a transparent square.
fn disc(color: [u8; 4]) -> IconImage {
    let centre = f64::from(SIDE) / 2.0;
    let inside =
        |x: u32, y: u32| (f64::from(x) + 0.5 - centre).hypot(f64::from(y) + 0.5 - centre) <= centre;
    let pixels: Vec<u8> = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| if inside(x, y) { color } else { [0; 4] })
        .collect();
    IconImage::new(pixels, Size::new(SIDE, SIDE))
}

fn item((index, (title, color)): (usize, &Item<'_>)) -> SystrayItem {
    let address = SystrayAddress::new(
        Destination::new(format!(":1.{index}")),
        ObjectPath::new("/item"),
    );
    let params = SystrayItemParams::new(address.id(), address, Title::new(*title));
    let icon = color.and_then(|color| SystrayIcon::new(None, Some(disc(color))));
    SystrayItem::new(CreateSystrayItemCommand::new(params)).with_icon(icon)
}

fn built(items: &[Item<'_>]) -> Vec<SystrayItem> {
    items.iter().enumerate().map(item).collect()
}

fn publish(hub: &SignalHub, items: &[Item<'_>]) -> Vec<SignalKind> {
    send(hub, built(items))
}

fn send(hub: &SignalHub, items: Vec<SystrayItem>) -> Vec<SignalKind> {
    let items = items
        .into_iter()
        .map(|item| (item.id().clone(), item))
        .collect();
    hub.systray_tx().send_replace(SystrayState::new(items));
    vec![SignalKind::Systray]
}

const BLUE: [u8; 4] = [122, 162, 247, 255];
const GREEN: [u8; 4] = [158, 206, 106, 255];

/// Three items, the third without a picture.
pub(crate) fn three_items(hub: &SignalHub) -> Vec<SignalKind> {
    let mut items = built(&[
        ("Chat", Some(BLUE)),
        ("Music", Some(GREEN)),
        ("Updates", None),
    ]);
    // The first item describes itself, for the image of its tooltip.
    if let Some(chat) = items.first_mut() {
        *chat = chat.clone().with_tooltip(Some(unread()));
    }
    send(hub, items)
}

fn unread() -> SystrayTooltip {
    SystrayTooltip::new(
        None,
        SystrayTooltipTitle::new("Chat"),
        SystrayTooltipDescription::new("3 unread messages"),
    )
}

pub(crate) fn long_titles(hub: &SignalHub) -> Vec<SignalKind> {
    publish(
        hub,
        &[
            (
                "Chat: three unread messages from the release planning channel",
                Some(BLUE),
            ),
            (
                "Music: now playing a very long track name from a very long album",
                Some(GREEN),
            ),
            (
                "Updates: forty two packages are waiting to be installed tonight",
                None,
            ),
        ],
    )
}

pub(crate) fn eight_items(hub: &SignalHub) -> Vec<SignalKind> {
    let titles = [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
    ];
    let items: Vec<Item<'_>> = titles.iter().map(|title| (*title, Some(BLUE))).collect();
    publish(hub, &items)
}

/// A tray with no item.
pub(crate) fn no_items(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, &[])
}
