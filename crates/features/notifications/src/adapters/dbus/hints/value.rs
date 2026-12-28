//! The value of one hint, read without a generic variant: `image-data` would otherwise become
//! one value per byte on its way in.
use cranky_images::domain::raw::{Alpha, RawPixels};
use serde::de::{Deserialize, Deserializer, Error, IgnoredAny, SeqAccess, Visitor};
use zbus::{Signature, zvariant::Type};

/// The signature of the pixels of an image hint.
const PIXELS: &str = "(iiibiiay)";

/// Width, height, rowstride, alpha, bits per sample, channels and data.
type Sent<'data> = (i32, i32, i32, bool, i32, i32, &'data [u8]);

/// A hint as far as Cranky reads it.
#[derive(PartialEq, Eq)]
pub(in crate::adapters::dbus) enum Hint {
    Integer(i64),
    Switch(bool),
    Text(String),
    Pixels(RawPixels),
    /// Of a type Cranky reads nothing of.
    Other,
}

/// Names the type alone: a text may be a path or a tag.
impl std::fmt::Debug for Hint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Integer(_) => "Integer",
            Self::Switch(_) => "Switch",
            Self::Text(_) => "Text",
            Self::Pixels(_) => "Pixels",
            Self::Other => "Other",
        })
    }
}

impl Type for Hint {
    const SIGNATURE: &'static Signature = &Signature::Variant;
}

impl<'de> Deserialize<'de> for Hint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        const FIELDS: &[&str] = &["signature", "value"];
        deserializer.deserialize_struct("Variant", FIELDS, HintVisitor)
    }
}

struct HintVisitor;

impl<'de> Visitor<'de> for HintVisitor {
    type Value = Hint;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a variant")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Hint, S::Error> {
        let signature: Signature = next(&mut seq)?;
        Ok(match signature.to_string().as_str() {
            "y" => Hint::Integer(next::<u8, _>(&mut seq)?.into()),
            "n" => Hint::Integer(next::<i16, _>(&mut seq)?.into()),
            "q" => Hint::Integer(next::<u16, _>(&mut seq)?.into()),
            "i" => Hint::Integer(next::<i32, _>(&mut seq)?.into()),
            "u" => Hint::Integer(next::<u32, _>(&mut seq)?.into()),
            "x" => Hint::Integer(next(&mut seq)?),
            "t" => Hint::Integer(i64::try_from(next::<u64, _>(&mut seq)?).unwrap_or(i64::MAX)),
            "b" => Hint::Switch(next(&mut seq)?),
            "s" => Hint::Text(next(&mut seq)?),
            PIXELS => Hint::Pixels(pixels(next(&mut seq)?)),
            _ => {
                next::<IgnoredAny, _>(&mut seq)?;
                Hint::Other
            }
        })
    }
}

fn next<'de, T: Deserialize<'de>, S: SeqAccess<'de>>(seq: &mut S) -> Result<T, S::Error> {
    seq.next_element()?
        .ok_or_else(|| S::Error::custom("a variant that ends early"))
}

fn pixels((width, height, rowstride, alpha, bits, channels, data): Sent<'_>) -> RawPixels {
    let alpha = if alpha { Alpha::Present } else { Alpha::Absent };
    RawPixels::new((width, height, rowstride), (alpha, (bits, channels)), data)
}
