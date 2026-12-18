//! Where a picture is drawn inside its box for each `object-fit` value.
use crate::styling::domain::ObjectFit;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::numeric::{f64_to_i64, i64_to_f64};

/// Where a picture of `picture` pixels is drawn so it fits `container` as `fit` says, centred.
///
/// The result may start before the container and be larger than it (`cover`, `none`); a picture
/// or container with a zero side is drawn over the whole container.
pub(super) fn fitted_area(fit: ObjectFit, container: Rect, picture: Size) -> Rect {
    if picture.width() == 0
        || picture.height() == 0
        || container.width() == 0
        || container.height() == 0
    {
        return container;
    }
    let fit = match fit {
        ObjectFit::ScaleDown if fits_inside(container, picture) => ObjectFit::None,
        ObjectFit::ScaleDown => ObjectFit::Contain,
        other => other,
    };
    let size = match fit {
        ObjectFit::Contain => scaled(container, picture, f64::min),
        ObjectFit::Cover => scaled(container, picture, f64::max),
        ObjectFit::None => (f64::from(picture.width()), f64::from(picture.height())),
        ObjectFit::Fill | ObjectFit::ScaleDown => return container,
    };
    centred(container, size)
}

/// Whether `picture` fits inside `container` on both axes at its own size.
const fn fits_inside(container: Rect, picture: Size) -> bool {
    picture.width() <= container.width() && picture.height() <= container.height()
}

/// `picture` scaled by the ratio `pick` chooses between the container's width and height ratios.
fn scaled(container: Rect, picture: Size, pick: fn(f64, f64) -> f64) -> (f64, f64) {
    let width = f64::from(picture.width());
    let height = f64::from(picture.height());
    let ratio = pick(
        f64::from(container.width()) / width,
        f64::from(container.height()) / height,
    );
    (width * ratio, height * ratio)
}

/// The rect of `size` (width, height) centred in `container`.
fn centred(container: Rect, size: (f64, f64)) -> Rect {
    let width = f64_to_i64(size.0.round()).max(1);
    let height = f64_to_i64(size.1.round()).max(1);
    let left = centred_start(container.x(), container.width(), width);
    let top = centred_start(container.y(), container.height(), height);
    Rect::new(
        Position::new(left, top),
        Size::new(
            u32::try_from(width).unwrap_or(u32::MAX),
            u32::try_from(height).unwrap_or(u32::MAX),
        ),
    )
}

/// Where a span of `length` starts to be centred in the span of `room` that starts at `start`.
fn centred_start(start: i32, room: u32, length: i64) -> i32 {
    let slack = i64_to_f64(i64::from(room).saturating_sub(length));
    let offset = f64_to_i64((slack / 2.0).round());
    i32::try_from(i64::from(start).saturating_add(offset)).unwrap_or(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(origin: (i32, i32), size: (u32, u32)) -> Rect {
        Rect::new(Position::new(origin.0, origin.1), Size::new(size.0, size.1))
    }

    #[test]
    fn test_a_wide_picture_in_a_square_box() {
        let container = area((10, 20), (64, 64));
        let picture = Size::new(200, 100);
        let fitted = |fit| fitted_area(fit, container, picture);
        assert_eq!(fitted(ObjectFit::Fill), area((10, 20), (64, 64)));
        assert_eq!(fitted(ObjectFit::Contain), area((10, 36), (64, 32)));
        assert_eq!(fitted(ObjectFit::Cover), area((-22, 20), (128, 64)));
        assert_eq!(fitted(ObjectFit::None), area((-58, 2), (200, 100)));
        assert_eq!(fitted(ObjectFit::ScaleDown), area((10, 36), (64, 32)));
    }

    #[test]
    fn test_a_small_picture_is_not_scaled_up_by_none_or_scale_down() {
        let container = area((10, 20), (64, 64));
        let picture = Size::new(20, 10);
        assert_eq!(
            fitted_area(ObjectFit::ScaleDown, container, picture),
            area((32, 47), (20, 10))
        );
        assert_eq!(
            fitted_area(ObjectFit::None, container, picture),
            area((32, 47), (20, 10))
        );
        assert_eq!(
            fitted_area(ObjectFit::Contain, container, picture),
            area((10, 36), (64, 32))
        );
    }

    #[test]
    fn test_a_picture_or_box_without_area_fills_the_container() {
        let container = area((1, 2), (30, 40));
        for fit in [ObjectFit::Contain, ObjectFit::Cover, ObjectFit::None] {
            assert_eq!(fitted_area(fit, container, Size::new(0, 5)), container);
            assert_eq!(
                fitted_area(fit, area((1, 2), (0, 40)), Size::new(5, 5)),
                area((1, 2), (0, 40))
            );
        }
    }
}
