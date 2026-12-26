//! Picking the weight to shape in, so that asking for one a family lacks never changes family.
use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag};
use cosmic_text::{Family, Weight, fontdb};

/// The weight to shape `family` in when `requested` is asked for: that of the face CSS font
/// matching picks among the family's own, or `requested` itself for a variable face whose
/// weight axis holds it.
///
/// cosmic-text passes over a named family with no face of the exact weight and draws the text
/// in another, so it is only ever handed a weight the family has. A family that is not
/// installed keeps the normal weight, and with it the fallback it has there; generic monospace
/// keeps `requested`, as cosmic-text then picks any monospace face by weight.
pub(super) fn face_weight(
    database: &fontdb::Database,
    family: Family<'_>,
    requested: Weight,
) -> Weight {
    let query = fontdb::Query {
        families: &[family],
        weight: requested,
        ..fontdb::Query::default()
    };
    let Some(face) = database.query(&query).and_then(|id| database.face(id)) else {
        return unmatched(family, requested);
    };
    if face.weight == requested || varies_to(database, face.id, requested) {
        requested
    } else {
        face.weight
    }
}

const fn unmatched(family: Family<'_>, requested: Weight) -> Weight {
    match family {
        Family::Monospace => requested,
        _ => Weight::NORMAL,
    }
}

/// Whether the face `id` is a variable font whose `wght` axis reaches `weight`.
fn varies_to(database: &fontdb::Database, id: fontdb::ID, weight: Weight) -> bool {
    database
        .with_face_data(id, |data, index| {
            let font = FontRef::from_index(data, index).ok()?;
            let axis = font.axes().get_by_tag(Tag::new(b"wght"))?;
            let asked = f32::from(weight.0);
            Some(asked >= axis.min_value() && asked <= axis.max_value())
        })
        .flatten()
        == Some(true)
}
