//! The pictures of a notification, held for as long as an entry says them.
use cranky_events::state::notifications::NotificationItem;
use cranky_images::domain::shelf::HeldPicture;

/// What a notification shows: its content picture and its app's icon, each when there is one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pictures {
    image: Option<HeldPicture>,
    icon: Option<HeldPicture>,
}

impl Pictures {
    /// The content picture `image` and the app's icon `icon`.
    #[must_use]
    pub const fn new(image: Option<HeldPicture>, icon: Option<HeldPicture>) -> Self {
        Self { image, icon }
    }

    /// The content picture.
    #[must_use]
    pub const fn image(&self) -> Option<&HeldPicture> {
        self.image.as_ref()
    }

    /// The app's icon.
    #[must_use]
    pub const fn icon(&self) -> Option<&HeldPicture> {
        self.icon.as_ref()
    }

    /// `item` naming the sources of these.
    pub(super) fn named_on(&self, item: NotificationItem) -> NotificationItem {
        let source = |held: &HeldPicture| held.src().as_str().to_owned();
        let item = match &self.image {
            Some(image) => item.with_image(source(image)),
            None => item,
        };
        match &self.icon {
            Some(icon) => item.with_icon(source(icon)),
            None => item,
        }
    }
}
