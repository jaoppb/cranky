//! Pure compositing of embedded child modules into a popup's or a bar's own pixel buffer: the
//! layers, the blend into a buffer and the routing of the pointer over them.
//!
//! The child layers are kept in z-order from bottom to top, blended over the popup's base pixels,
//! and the pointer is routed over them.
use crate::blend::{Area, Plane, PlaneMut, blend_area};
use cranky_events::core::SurfaceKind;
use cranky_primitives::render::{ModuleFrame, RenderBuffer};
use cranky_primitives::{ModuleId, MonitorId, Position, Size};

/// Ordered set of child layers, bottom to top: each embedded module's frame, positioned inside the
/// popup.
#[derive(Debug, Default)]
pub(crate) struct CompositeLayers {
    layers: Vec<ModuleFrame>,
}

impl CompositeLayers {
    /// Replaces the module's layer in place (keeping its z-position) or adds it on top.
    pub(crate) fn upsert(&mut self, layer: ModuleFrame) {
        match self
            .layers
            .iter_mut()
            .find(|existing| existing.module_id() == layer.module_id())
        {
            Some(slot) => *slot = layer,
            None => self.layers.push(layer),
        }
    }

    #[must_use]
    pub(crate) fn get(&self, module_id: ModuleId) -> Option<&ModuleFrame> {
        self.layers
            .iter()
            .find(|layer| layer.module_id() == module_id)
    }

    /// Layers from bottom to top.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &ModuleFrame> {
        self.layers.iter()
    }

    /// The physical rectangle the layer of `module_id` covers at `scale`, empty when it has none.
    pub(crate) fn area_of(&self, module_id: ModuleId, scale: i32) -> Area {
        self.get(module_id)
            .map_or_else(Area::default, |layer| layer_area(layer, scale))
    }

    /// Removes every layer whose module `keep` refuses, and returns the union of the physical
    /// rectangles they covered at `scale`.
    pub(crate) fn retain_area(&mut self, keep: &impl Fn(ModuleId) -> bool, scale: i32) -> Area {
        let removed = self
            .layers
            .iter()
            .filter(|layer| !keep(layer.module_id()))
            .map(|layer| layer_area(layer, scale))
            .fold(Area::default(), Area::union);
        self.layers.retain(|layer| keep(layer.module_id()));
        removed
    }
}

/// The physical rectangle `layer` covers: its logical origin times `scale`, its buffer's size.
pub(crate) fn layer_area(layer: &ModuleFrame, scale: i32) -> Area {
    Area::new(
        (
            i64::from(layer.position().x()).saturating_mul(i64::from(scale)),
            i64::from(layer.position().y()).saturating_mul(i64::from(scale)),
        ),
        (
            i64::from(layer.buffer().width()),
            i64::from(layer.buffer().height()),
        ),
    )
}

/// A premultiplied ARGB8888 pixel buffer borrowed for writing (an shm slot, in practice), with
/// the size its rows are laid out in.
#[derive(Debug)]
pub(crate) struct PixelsMut<'a> {
    data: &'a mut [u8],
    size: Size,
}

impl<'a> PixelsMut<'a> {
    /// Borrows `data` for writing as pixels in rows `size` wide, `size` being the size `data` was
    /// allocated for: blends address pixels through it, and skip any that fall outside `data`.
    pub(crate) const fn new(data: &'a mut [u8], size: Size) -> Self {
        Self { data, size }
    }

    /// Copies `base` over these pixels, as far as both reach.
    pub(crate) fn copy_from(&mut self, base: &[u8]) {
        let count = self.data.len().min(base.len());
        if let (Some(dst_bytes), Some(base_bytes)) = (self.data.get_mut(..count), base.get(..count))
        {
            dst_bytes.copy_from_slice(base_bytes);
        }
    }

    /// Blends every layer over these pixels, bottom to top. Layer origins are logical and are
    /// multiplied by `scale` to physical pixels.
    pub(crate) fn blend_layers(&mut self, layers: &CompositeLayers, scale: i32) {
        for layer in layers.iter() {
            let origin = Position::new(
                layer.position().x().saturating_mul(scale),
                layer.position().y().saturating_mul(scale),
            );
            self.blend_over(layer.buffer(), origin);
        }
    }

    /// Premultiplied source-over of `src` at `origin_px`, clipped to these pixels.
    fn blend_over(&mut self, src: &RenderBuffer, origin_px: Position) {
        let area = Area::new(
            (i64::from(origin_px.x()), i64::from(origin_px.y())),
            (i64::from(src.width()), i64::from(src.height())),
        );
        let width = i64::from(self.size.width());
        let mut plane = PlaneMut::new(self.data, width);
        let source = Plane::new(src.data(), area.width());
        blend_area(&mut plane, (source, area), Area::of_size(self.size));
    }
}

/// A pointer destination: the module, its monitor and the kind of surface.
pub(crate) type PointerTarget = (ModuleId, MonitorId, SurfaceKind);

/// The child layer under the pointer, with the position relative to that layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) module_id: ModuleId,
    pub(crate) monitor_id: MonitorId,
    pub(crate) local: Position,
}

/// Returns the topmost layer containing the logical position `pos`.
#[must_use]
pub(crate) fn hit(layers: &CompositeLayers, scale: i32, pos: Position) -> Option<Hit> {
    let divisor = u32::try_from(scale).unwrap_or(1).max(1);
    layers
        .iter()
        .filter_map(|layer| {
            let local = Position::new(
                pos.x().checked_sub(layer.position().x())?,
                pos.y().checked_sub(layer.position().y())?,
            );
            let width = layer.buffer().width().checked_div(divisor)?;
            let height = layer.buffer().height().checked_div(divisor)?;
            let inside = (0..i64::from(width)).contains(&i64::from(local.x()))
                && (0..i64::from(height)).contains(&i64::from(local.y()));
            inside.then(|| Hit {
                module_id: layer.module_id(),
                monitor_id: layer.monitor_id().clone(),
                local,
            })
        })
        .last()
}

/// The enter/leave pair produced by moving the pointer between targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Crossing {
    pub(crate) leave: Option<PointerTarget>,
    pub(crate) enter: Option<PointerTarget>,
}

#[must_use]
pub(crate) fn crossing(prev: Option<&PointerTarget>, next: Option<&PointerTarget>) -> Crossing {
    if prev == next {
        return Crossing {
            leave: None,
            enter: None,
        };
    }
    Crossing {
        leave: prev.cloned(),
        enter: next.cloned(),
    }
}

#[cfg(test)]
mod composite_tests {
    use super::*;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};
    use cranky_primitives::{ModuleId, MonitorId, Position, Size};

    fn layers_with(origin: Position, buffer: RenderBuffer) -> CompositeLayers {
        let mut layers = CompositeLayers::default();
        layers.upsert(ModuleFrame::new(
            ModuleId::new(1),
            MonitorId::new("m"),
            PlacedBuffer::new(origin, buffer),
        ));
        layers
    }

    fn opaque(width: u32, height: u32, px: [u8; 4]) -> RenderBuffer {
        let count = usize::try_from(width.saturating_mul(height)).unwrap_or(0);
        RenderBuffer::new(px.repeat(count), Size::new(width, height))
    }

    #[test]
    fn empty_layers_copy_base_exactly() {
        let base: Vec<u8> = (0..16).collect();
        let mut dst = vec![0u8; 16];
        let mut pixels = PixelsMut::new(&mut dst, Size::new(2, 2));
        pixels.copy_from(&base);
        pixels.blend_layers(&CompositeLayers::default(), 1);
        assert_eq!(dst, base);
    }

    #[test]
    fn short_base_does_not_panic() {
        let base = vec![9u8; 6];
        let mut dst = vec![0u8; 16];
        let layers = layers_with(Position::new(0, 0), opaque(1, 1, [1, 2, 3, 255]));
        let mut pixels = PixelsMut::new(&mut dst, Size::new(2, 2));
        pixels.copy_from(&base);
        pixels.blend_layers(&layers, 1);
        assert_eq!(&dst[..4], &[1, 2, 3, 255]);
        assert_eq!(&dst[4..6], &[9, 9]);
        assert_eq!(&dst[6..], &[0u8; 10]);
    }

    #[test]
    fn scale_two_multiplies_origin() {
        let base = vec![0u8; 4 * 4 * 4];
        let mut dst = vec![0u8; 4 * 4 * 4];
        let layers = layers_with(Position::new(1, 0), opaque(1, 1, [7, 7, 7, 255]));
        let mut pixels = PixelsMut::new(&mut dst, Size::new(4, 4));
        pixels.copy_from(&base);
        pixels.blend_layers(&layers, 2);
        assert_eq!(dst.get(8..12), Some(&[7u8, 7, 7, 255][..]));
        assert_eq!(dst.get(4..8), Some(&[0u8; 4][..]));
    }

    #[test]
    fn opaque_child_replaces_pixels() {
        let base = vec![5u8; 16];
        let mut dst = vec![0u8; 16];
        let layers = layers_with(Position::new(1, 1), opaque(1, 1, [1, 2, 3, 255]));
        let mut pixels = PixelsMut::new(&mut dst, Size::new(2, 2));
        pixels.copy_from(&base);
        pixels.blend_layers(&layers, 1);
        assert_eq!(dst.get(12..16), Some(&[1u8, 2, 3, 255][..]));
        assert_eq!(dst.get(0..12), Some(&[5u8; 12][..]));
    }
}

#[cfg(test)]
mod layers_tests {
    use super::*;
    use cranky_primitives::render::{PlacedBuffer, RenderBuffer};
    use cranky_primitives::{MonitorId, Position, Size};

    fn buf() -> RenderBuffer {
        RenderBuffer::new(vec![0u8; 4], Size::new(1, 1))
    }

    fn add(layers: &mut CompositeLayers, id: u32, x: i32) {
        layers.upsert(ModuleFrame::new(
            ModuleId::new(id),
            MonitorId::new("m"),
            PlacedBuffer::new(Position::new(x, 0), buf()),
        ));
    }

    fn order(layers: &CompositeLayers) -> Vec<u32> {
        layers
            .iter()
            .map(|layer| layer.module_id().value())
            .collect()
    }

    #[test]
    fn upsert_replacing_keeps_z_order() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, 0);
        add(&mut layers, 2, 0);
        add(&mut layers, 1, 5);
        assert_eq!(order(&layers), vec![1, 2]);
        assert_eq!(
            layers
                .get(ModuleId::new(1))
                .map(|layer| layer.position().x()),
            Some(5)
        );
    }

    #[test]
    fn new_layers_go_on_top() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 2, 0);
        add(&mut layers, 1, 0);
        assert_eq!(order(&layers), vec![2, 1]);
    }

    #[test]
    fn remove_drops_layer() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, 0);
        add(&mut layers, 2, 0);
        layers.remove(ModuleId::new(1));
        assert_eq!(order(&layers), vec![2]);
        assert!(layers.get(ModuleId::new(1)).is_none());
        layers.remove(ModuleId::new(2));
        assert!(layers.is_empty());
    }
}

#[cfg(test)]
mod blend_tests {
    use super::*;
    use crate::blend::{Layer, rebuild};

    fn buf(width: u32, height: u32, px: [u8; 4]) -> RenderBuffer {
        let count = usize::try_from(width.saturating_mul(height)).unwrap_or(0);
        RenderBuffer::new(px.repeat(count), Size::new(width, height))
    }

    /// Width of every destination in these tests.
    const WIDTH: usize = 2;

    /// Pixel (`x`, `y`) of a `WIDTH`-wide `dst`.
    fn px(dst: &[u8], x: usize, y: usize) -> [u8; 4] {
        let index = y.saturating_mul(WIDTH).saturating_add(x).saturating_mul(4);
        dst.get(index..index.saturating_add(4))
            .and_then(|slice| <[u8; 4]>::try_from(slice).ok())
            .unwrap_or([0; 4])
    }

    #[test]
    fn transparent_child_leaves_base() {
        let mut dst = vec![50u8; 16];
        PixelsMut::new(&mut dst, Size::new(2, 2))
            .blend_over(&buf(2, 2, [0; 4]), Position::new(0, 0));
        assert_eq!(dst, vec![50u8; 16]);
    }

    #[test]
    fn half_alpha_premultiplied_blends() {
        let mut dst = vec![255u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1))
            .blend_over(&buf(1, 1, [0, 0, 128, 128]), Position::new(0, 0));
        // out = src + dst * (255 - 128) / 255 = dst*127/255 = 127 (floor) for 255.
        assert_eq!(dst, vec![127, 127, 128 + 127, 128 + 127]);
    }

    #[test]
    fn blend_rounds_to_nearest_not_down() {
        // 200 * (255 - 128) / 255 = 99.6: the floor is 99, the nearest is 100.
        let mut dst = vec![200u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1))
            .blend_over(&buf(1, 1, [0, 0, 0, 128]), Position::new(0, 0));
        assert_eq!(dst, vec![100, 100, 100, 100 + 128]);
    }

    #[test]
    fn blend_rounds_down_below_the_half() {
        // 10 * (255 - 254) / 255 = 0.04.
        let mut dst = vec![10u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1))
            .blend_over(&buf(1, 1, [0, 0, 0, 254]), Position::new(0, 0));
        assert_eq!(dst, vec![0, 0, 0, 254]);
    }

    #[test]
    fn an_opaque_pixel_replaces_and_a_blend_never_passes_255() {
        let mut dst = vec![9u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1))
            .blend_over(&buf(1, 1, [1, 2, 3, 255]), Position::new(0, 0));
        assert_eq!(dst, vec![1, 2, 3, 255]);
        // A source whose colour exceeds what its alpha allows is clamped.
        let mut dst = vec![255u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1))
            .blend_over(&buf(1, 1, [255, 255, 255, 128]), Position::new(0, 0));
        assert_eq!(dst, vec![255; 4]);
    }

    #[test]
    fn a_rebuild_clipped_to_a_rectangle_writes_nothing_outside_it() {
        let mut dst = vec![1u8; 4 * 4 * 4];
        let base = vec![2u8; 4 * 4 * 4];
        let layer = Layer::new(Area::new((0, 0), (4, 4)), [9, 9, 9, 255].repeat(16));
        let clip = Area::new((1, 1), (2, 2));

        rebuild(
            PlaneMut::new(&mut dst, 4),
            Plane::new(&base, 4),
            (&[layer], clip),
        );

        let expected: Vec<u8> = (0..16_usize)
            .flat_map(|index| [[1; 4], [9, 9, 9, 255]][usize::from(inside_clip(index))])
            .collect();
        assert_eq!(dst, expected);
    }

    /// Whether pixel `index` of the 4×4 test plane is inside the clip (1, 1, 2, 2).
    fn inside_clip(index: usize) -> bool {
        let (row, column) = (index / 4, index % 4);
        (1..3).contains(&row) && (1..3).contains(&column)
    }

    #[test]
    fn area_union_and_clip() {
        let left = Area::new((0, 0), (4, 2));
        let right = Area::new((10, 1), (2, 5));
        assert_eq!(left.union(right), Area::new((0, 0), (12, 6)));
        assert_eq!(Area::default().union(right), right);
        assert_eq!(left.union(Area::default()), left);
        assert_eq!(left.clipped(right), Area::default());
        assert_eq!(
            Area::new((-2, -2), (6, 6)).clipped(Area::new((0, 0), (3, 3))),
            Area::new((0, 0), (3, 3))
        );
        assert!(Area::new((1, 1), (0, 5)).is_empty());
    }

    #[test]
    fn child_clipped_at_right_and_bottom_edges() {
        let mut dst = vec![0u8; 16];
        PixelsMut::new(&mut dst, Size::new(2, 2))
            .blend_over(&buf(2, 2, [1, 1, 1, 255]), Position::new(1, 1));
        assert_eq!(px(&dst, 1, 1), [1, 1, 1, 255]);
        assert_eq!(px(&dst, 0, 0), [0; 4]);
        assert_eq!(px(&dst, 1, 0), [0; 4]);
        assert_eq!(px(&dst, 0, 1), [0; 4]);
    }

    #[test]
    fn negative_origin_is_clipped() {
        let mut dst = vec![0u8; 16];
        let mut src = vec![0u8; 16];
        src[12..16].copy_from_slice(&[9, 9, 9, 255]);
        PixelsMut::new(&mut dst, Size::new(2, 2)).blend_over(
            &RenderBuffer::new(src, Size::new(2, 2)),
            Position::new(-1, -1),
        );
        assert_eq!(px(&dst, 0, 0), [9, 9, 9, 255]);
        assert_eq!(px(&dst, 1, 0), [0; 4]);
        assert_eq!(px(&dst, 1, 1), [0; 4]);
    }

    #[test]
    fn child_larger_than_dst_does_not_panic() {
        let mut dst = vec![0u8; 16];
        PixelsMut::new(&mut dst, Size::new(2, 2))
            .blend_over(&buf(10, 10, [3, 3, 3, 255]), Position::new(0, 0));
        assert_eq!(dst, [3, 3, 3, 255].repeat(4));
    }

    #[test]
    fn dst_shorter_than_its_size_blends_only_the_pixels_it_holds() {
        // Two pixels of data laid out as 2x2: the second row lies outside it.
        let mut dst = vec![0u8; 8];
        PixelsMut::new(&mut dst, Size::new(2, 2))
            .blend_over(&buf(2, 2, [4, 4, 4, 255]), Position::new(0, 0));
        assert_eq!(dst, [4, 4, 4, 255].repeat(2));
    }

    #[test]
    fn src_shorter_than_its_size_blends_only_the_pixels_it_holds() {
        let mut dst = vec![0u8; 16];
        PixelsMut::new(&mut dst, Size::new(2, 2)).blend_over(
            &RenderBuffer::new(vec![6, 6, 6, 255], Size::new(2, 2)),
            Position::new(0, 0),
        );
        assert_eq!(px(&dst, 0, 0), [6, 6, 6, 255]);
        assert_eq!(px(&dst, 1, 0), [0; 4]);
        assert_eq!(px(&dst, 0, 1), [0; 4]);
        assert_eq!(px(&dst, 1, 1), [0; 4]);
    }

    #[test]
    fn src_offset_past_i64_skips_the_pixel() {
        // Row 2^31 of a u32::MAX-wide source starts past i64::MAX bytes, and an origin of
        // i32::MIN rows above lands exactly that row on the destination's only pixel.
        let mut dst = vec![7u8; 4];
        PixelsMut::new(&mut dst, Size::new(1, 1)).blend_over(
            &RenderBuffer::new(vec![9, 9, 9, 255], Size::new(u32::MAX, u32::MAX)),
            Position::new(0, i32::MIN),
        );
        assert_eq!(dst, vec![7u8; 4]);
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use cranky_primitives::Size;
    use cranky_primitives::geometry::Rect;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};

    fn buf(width: u32, height: u32) -> RenderBuffer {
        let count = usize::try_from(width.saturating_mul(height).saturating_mul(4)).unwrap_or(0);
        RenderBuffer::new(vec![0u8; count], Size::new(width, height))
    }

    /// Adds module `id`'s layer covering `bounds`.
    fn add(layers: &mut CompositeLayers, id: u32, bounds: Rect) {
        layers.upsert(ModuleFrame::new(
            ModuleId::new(id),
            MonitorId::new("m"),
            PlacedBuffer::new(
                Position::new(bounds.x(), bounds.y()),
                buf(bounds.width(), bounds.height()),
            ),
        ));
    }

    fn rect(origin: (i32, i32), size: (u32, u32)) -> Rect {
        Rect::new(Position::new(origin.0, origin.1), Size::new(size.0, size.1))
    }

    fn hit_id(layers: &CompositeLayers, scale: i32, pos: Position) -> Option<u32> {
        hit(layers, scale, pos).map(|layer_hit| layer_hit.module_id.value())
    }

    #[test]
    fn hit_returns_none_outside_all_layers() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((10, 10), (5, 5)));
        assert_eq!(hit_id(&layers, 1, Position::new(0, 0)), None);
        assert_eq!(hit_id(&layers, 1, Position::new(20, 20)), None);
        assert_eq!(
            hit_id(&CompositeLayers::default(), 1, Position::new(0, 0)),
            None
        );
    }

    #[test]
    fn hit_returns_topmost_of_overlapping() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((0, 0), (10, 10)));
        add(&mut layers, 2, rect((5, 5), (10, 10)));
        assert_eq!(hit_id(&layers, 1, Position::new(6, 6)), Some(2));
        assert_eq!(hit_id(&layers, 1, Position::new(1, 1)), Some(1));
    }

    #[test]
    fn hit_local_is_child_relative() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((10, 20), (10, 10)));
        let layer_hit = hit(&layers, 1, Position::new(13, 25)).expect("hit");
        assert_eq!(layer_hit.local, Position::new(3, 5));
        assert_eq!(layer_hit.monitor_id, MonitorId::new("m"));
    }

    #[test]
    fn hit_respects_scale() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((0, 0), (20, 20)));
        assert_eq!(hit_id(&layers, 2, Position::new(9, 9)), Some(1));
        assert_eq!(hit_id(&layers, 2, Position::new(10, 10)), None);
    }

    #[test]
    fn hit_treats_non_positive_scale_as_one() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((0, 0), (4, 4)));
        assert_eq!(hit_id(&layers, 0, Position::new(3, 3)), Some(1));
        assert_eq!(hit_id(&layers, -2, Position::new(4, 4)), None);
    }

    #[test]
    fn hit_edge_is_exclusive_on_right_and_bottom() {
        let mut layers = CompositeLayers::default();
        add(&mut layers, 1, rect((2, 2), (4, 4)));
        assert_eq!(hit_id(&layers, 1, Position::new(2, 2)), Some(1));
        assert_eq!(hit_id(&layers, 1, Position::new(5, 5)), Some(1));
        assert_eq!(hit_id(&layers, 1, Position::new(6, 5)), None);
        assert_eq!(hit_id(&layers, 1, Position::new(5, 6)), None);
        assert_eq!(hit_id(&layers, 1, Position::new(1, 2)), None);
        assert_eq!(hit_id(&layers, 1, Position::new(2, 1)), None);
    }

    fn target(id: u32) -> PointerTarget {
        (ModuleId::new(id), MonitorId::new("m"), SurfaceKind::Popup)
    }

    fn crossing_of(leave: Option<&PointerTarget>, enter: Option<&PointerTarget>) -> Crossing {
        Crossing {
            leave: leave.cloned(),
            enter: enter.cloned(),
        }
    }

    #[test]
    fn crossing_cases() {
        let (first, second) = (target(1), target(2));
        let cases: Vec<(Option<&PointerTarget>, Option<&PointerTarget>, Crossing)> = vec![
            (None, Some(&first), crossing_of(None, Some(&first))),
            (Some(&first), Some(&first), crossing_of(None, None)),
            (
                Some(&first),
                Some(&second),
                crossing_of(Some(&first), Some(&second)),
            ),
            (Some(&first), None, crossing_of(Some(&first), None)),
            (None, None, crossing_of(None, None)),
        ];
        for (prev, next, expected) in cases {
            assert_eq!(crossing(prev, next), expected);
        }
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl CompositeLayers {
        pub(crate) fn remove(&mut self, module_id: ModuleId) {
            self.layers.retain(|layer| layer.module_id() != module_id);
        }

        #[must_use]
        pub(crate) const fn is_empty(&self) -> bool {
            self.layers.is_empty()
        }
    }
}
