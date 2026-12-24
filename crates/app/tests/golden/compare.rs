//! A rendered image against its committed reference.

use crate::support::{Outcome, because};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tiny_skia::{IntSize, Pixmap};

/// The first line of a Git LFS pointer.
const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/";

/// The folder of the references and the folder a mismatch writes to.
pub(crate) struct Folders {
    references: PathBuf,
    failures: PathBuf,
}

impl Folders {
    pub(crate) const fn new(references: PathBuf, failures: PathBuf) -> Self {
        Self {
            references,
            failures,
        }
    }

    /// Compares `actual` with the reference `name`, a path under the references folder.
    ///
    /// Both sides go through the PNG encoding, which stores straight alpha.
    pub(crate) fn compare(&self, name: &str, actual: &Pixmap) -> Outcome {
        let path = self.references.join(name);
        let bytes = std::fs::read(&path).map_err(|_| {
            format!("{name}: no reference image; run `just golden-update` and review it")
        })?;
        if bytes.starts_with(LFS_POINTER) {
            return Err(format!(
                "{name}: the reference is a Git LFS pointer; run `git lfs install --local` and \
                 `git lfs pull`"
            ));
        }
        let expected = Pixmap::decode_png(&bytes).map_err(because(name))?;
        let actual = round_trip(actual).map_err(because(name))?;
        if dimensions(&expected) != dimensions(&actual) {
            return Err(self.other_size((name, &actual), dimensions(&expected)));
        }
        Difference::between(&expected, &actual).map_or(Ok(()), |difference| {
            Err(self.changed((name, &actual), &difference))
        })
    }

    /// The message of an image of another size than its reference's.
    fn other_size(&self, (name, actual): (&str, &Pixmap), expected: (u32, u32)) -> String {
        let written = self.written(&format!("{name}.actual"), actual);
        let (width, height) = dimensions(actual);
        format!(
            "{name}: the size differs: reference {}x{}, actual {width}x{height} (actual: {written})",
            expected.0, expected.1
        )
    }

    /// The message of an image whose pixels differ from its reference's.
    fn changed(&self, (name, actual): (&str, &Pixmap), difference: &Difference) -> String {
        format!(
            "{name}: {} pixels differ, within {} (actual: {}, diff: {})",
            difference.count,
            difference.bounds(),
            self.written(&format!("{name}.actual"), actual),
            self.written(&format!("{name}.diff"), &difference.image)
        )
    }

    /// Writes `image` in the failures folder as `target`, a reference name followed by its kind,
    /// and names the file, or says why it was not written.
    fn written(&self, target: &str, image: &Pixmap) -> String {
        let path = self.failures.join(target.replacen(".png", "", 1) + ".png");
        match save(&path, image) {
            Ok(()) => path.display().to_string(),
            Err(failure) => failure,
        }
    }

    /// Writes `actual` as the reference `name` unless the reference already matches it.
    pub(crate) fn accept(&self, name: &str, actual: &Pixmap) -> Outcome {
        if self.compare(name, actual).is_ok() {
            return Ok(());
        }
        save(&self.references.join(name), actual)
    }

    /// The PNG files under the references folder that `owned` does not name.
    pub(crate) fn orphans(&self, owned: &BTreeSet<String>) -> Outcome<Vec<String>> {
        let mut found = Vec::new();
        collect(&self.references, "", &mut found)?;
        found.retain(|name| !owned.contains(name));
        found.sort();
        Ok(found)
    }

    /// Deletes the reference `name`.
    pub(crate) fn remove(&self, name: &str) -> Outcome {
        std::fs::remove_file(self.references.join(name)).map_err(because(name))
    }
}

/// Adds the PNG files under `folder` to `found`, each named from the references folder, which
/// `prefix` leads to `folder`.
fn collect(folder: &Path, prefix: &str, found: &mut Vec<String>) -> Outcome {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(because(folder.display()))?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let path = entry.path();
        if path.is_dir() {
            collect(&path, &format!("{name}/"), found)?;
        } else if path.extension().is_some_and(|extension| extension == "png") {
            found.push(name);
        }
    }
    Ok(())
}

/// Writes `image` as a PNG at `path`, making its folder.
pub(crate) fn save(path: &Path, image: &Pixmap) -> Outcome {
    let folder = path.parent().ok_or("a path with no folder")?;
    std::fs::create_dir_all(folder).map_err(because(folder.display()))?;
    let bytes = image.encode_png().map_err(because(path.display()))?;
    std::fs::write(path, bytes).map_err(because(path.display()))
}

/// `image` as a PNG of it reads back.
fn round_trip(image: &Pixmap) -> Result<Pixmap, String> {
    let bytes = image.encode_png().map_err(because("encode"))?;
    Pixmap::decode_png(&bytes).map_err(because("decode"))
}

fn dimensions(image: &Pixmap) -> (u32, u32) {
    (image.width(), image.height())
}

/// Where two images of one size differ.
struct Difference {
    count: usize,
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    /// The differing pixels in red over the actual image, faded.
    image: Pixmap,
}

impl Difference {
    fn between(expected: &Pixmap, actual: &Pixmap) -> Option<Self> {
        let width = usize::try_from(actual.width()).ok()?;
        let before = expected.data().as_chunks::<4>().0;
        let after = actual.data().as_chunks::<4>().0;
        let changed: Vec<bool> = before
            .iter()
            .zip(after)
            .map(|(old, new)| old != new)
            .collect();
        let marked: Vec<u8> = changed.iter().zip(after).flat_map(mark).collect();
        let places: Vec<(usize, usize)> = changed
            .iter()
            .enumerate()
            .filter(|(_, changed)| **changed)
            .filter_map(|(index, _)| place(index, width))
            .collect();
        let extent = IntSize::from_wh(actual.width(), actual.height())?;
        Some(Self {
            count: (!places.is_empty()).then_some(places.len())?,
            left: places.iter().map(|place| place.0).min()?,
            right: places.iter().map(|place| place.0).max()?,
            top: places.iter().map(|place| place.1).min()?,
            bottom: places.iter().map(|place| place.1).max()?,
            image: Pixmap::from_vec(marked, extent)?,
        })
    }

    /// The box around the differing pixels.
    fn bounds(&self) -> String {
        format!(
            "x {}..={} y {}..={}",
            self.left, self.right, self.top, self.bottom
        )
    }
}

/// The column and row of the pixel `index` of an image `width` pixels wide.
fn place(index: usize, width: usize) -> Option<(usize, usize)> {
    Some((index.checked_rem(width)?, index.checked_div(width)?))
}

/// A changed pixel in red, another one faded.
fn mark((changed, pixel): (&bool, &[u8; 4])) -> [u8; 4] {
    if *changed {
        [255, 0, 0, 255]
    } else {
        pixel.map(|channel| channel / 4)
    }
}
