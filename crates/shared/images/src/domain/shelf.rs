//! Pictures held in memory for whoever keeps them, named by a source `ui.image` takes.
use super::picture::{Lookup, Picture};
use super::source::ImageSrc;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, Weak};

/// How the sources of held pictures start.
const PREFIX: &str = "notification:";

/// A picture and its source: the store answers for the source while a clone of this lives.
#[derive(Clone, PartialEq, Eq)]
pub struct HeldPicture {
    src: ImageSrc,
    picture: Arc<Picture>,
}

impl HeldPicture {
    /// What a script gives `ui.image` to paint it; it says nothing of where it came from.
    #[must_use]
    pub const fn src(&self) -> &ImageSrc {
        &self.src
    }

    /// The pixels.
    #[must_use]
    pub fn picture(&self) -> &Picture {
        &self.picture
    }
}

impl std::fmt::Debug for HeldPicture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HeldPicture")
            .field("size", &self.picture.size())
            .finish_non_exhaustive()
    }
}

/// The pictures that are held somewhere, equal ones kept once. Clones share them.
#[derive(Clone, Default)]
pub struct PictureShelf {
    pictures: Arc<Mutex<HashMap<u64, Weak<Picture>>>>,
}

impl PictureShelf {
    /// Takes `picture` in, or gives the equal one already held.
    #[must_use]
    pub fn hold(&self, picture: Picture) -> HeldPicture {
        // A poisoned lock still holds the map: nothing is left half done in it.
        let mut pictures = self
            .pictures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        pictures.retain(|_, held| held.strong_count() > 0);
        let (key, held) = place(&pictures, picture);
        pictures.insert(key, Arc::downgrade(&held));
        drop(pictures);
        held_as(key, held)
    }

    /// What the shelf answers for `src`, failed once nothing holds the picture; `None` when
    /// `src` is not one of its sources.
    pub(crate) fn find(&self, src: &ImageSrc) -> Option<Lookup> {
        let name = src.as_str().strip_prefix(PREFIX)?;
        let held = u64::from_str_radix(name, 16)
            .ok()
            .and_then(|key| self.pictures.lock().ok()?.get(&key)?.upgrade());
        Some(held.map_or(Lookup::Failed, Lookup::Ready))
    }

    /// How many pictures are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pictures.lock().map_or(0, |pictures| {
            pictures
                .values()
                .filter(|held| held.strong_count() > 0)
                .count()
        })
    }

    /// Whether nothing is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for PictureShelf {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PictureShelf")
            .field("held", &self.len())
            .finish_non_exhaustive()
    }
}

/// The key `picture` is kept under, and the picture kept there: the equal one already held, or
/// itself under the first free key from its hash.
fn place(pictures: &HashMap<u64, Weak<Picture>>, picture: Picture) -> (u64, Arc<Picture>) {
    let mut key = content_hash(&picture);
    while let Some(held) = pictures.get(&key).and_then(Weak::upgrade) {
        if *held == picture {
            return (key, held);
        }
        key = key.wrapping_add(1);
    }
    (key, Arc::new(picture))
}

fn held_as(key: u64, picture: Arc<Picture>) -> HeldPicture {
    HeldPicture {
        src: ImageSrc::new(format!("{PREFIX}{key:x}")),
        picture,
    }
}

fn content_hash(picture: &Picture) -> u64 {
    let mut hasher = DefaultHasher::new();
    (picture.size().width(), picture.size().height()).hash(&mut hasher);
    picture.data().as_slice().hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::{BinaryData, Size};

    fn picture(shade: u8) -> Picture {
        Picture::new(BinaryData::new(vec![shade; 4]), Size::new(1, 1))
    }

    #[test]
    fn equal_pictures_are_one_and_different_ones_are_not() {
        let shelf = PictureShelf::default();
        let first = shelf.hold(picture(1));
        let same = shelf.hold(picture(1));
        let other = shelf.hold(picture(2));
        assert_eq!(first.src(), same.src());
        assert!(Arc::ptr_eq(&first.picture, &same.picture));
        assert_ne!(first.src(), other.src());
        assert_eq!(shelf.len(), 2);
    }

    #[test]
    fn a_picture_is_found_until_its_last_holder_lets_go() {
        let shelf = PictureShelf::default();
        let first = shelf.hold(picture(1));
        let second = first.clone();
        let src = first.src().clone();
        drop(first);
        assert!(matches!(shelf.find(&src), Some(Lookup::Ready(_))));
        drop(second);
        assert_eq!(shelf.find(&src), Some(Lookup::Failed));
        assert!(shelf.is_empty());
    }

    #[test]
    fn another_kind_of_source_is_not_the_shelfs() {
        let shelf = PictureShelf::default();
        assert_eq!(shelf.find(&ImageSrc::new("/a.png")), None);
        let unknown = ImageSrc::new("notification:zz");
        assert_eq!(shelf.find(&unknown), Some(Lookup::Failed));
    }
}
