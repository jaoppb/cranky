//! What a bar holds of its modules' pixels: the children it embeds, the root module's last frame
//! and, while the children are composited, the blend of both with what each shm slot still misses,
//! so a commit copies and damages only what changed.
use super::bar_debut::Debut;
use super::bar_overhang::Overhang;
use super::children::Children;
use super::input_region::{BarInput, Drawing, InputShape};
use super::unmap_barrier::LayerContent;
use crate::blend::{Area, Plane, PlaneMut, rebuild_from};
use crate::composite::{CompositeLayers, layer_area};
use cranky_config::domain::Paint;
use cranky_primitives::render::{ModuleFrame, RenderBuffer};
use wayland_client::protocol::wl_surface::WlSurface;

/// How many commits after a new buffer copy the whole bar: both shm slots are new.
const SLOTS: u8 = 2;

/// The blend of a composite bar, kept between frames.
#[derive(Debug, Default)]
struct BarBlend {
    composed: Vec<u8>,
    /// What the commit before changed: the shm slot written next is one commit behind.
    previous: Area,
    /// How many of the next commits copy the whole bar.
    stale: u8,
}

impl BarBlend {
    /// Makes room for a blend of `whole` and returns what of `damage` must be rebuilt: all of it
    /// when the size changed, both shm slots being new then.
    fn fit(&mut self, whole: Area, damage: Area) -> Area {
        let wanted = usize::try_from(whole.width().saturating_mul(whole.height()))
            .unwrap_or(0)
            .saturating_mul(4);
        if self.composed.len() == wanted {
            return damage.clipped(whole);
        }
        self.composed = vec![0; wanted];
        self.stale = SLOTS;
        whole
    }

    /// Rebuilds `damage` of the blend of `base` and `layers` at `scale`, and returns the rectangle
    /// the shm slot written next must receive and damage: this damage and the previous commit's,
    /// or the whole bar while a slot is new.
    fn rebuild(
        &mut self,
        (base, layers): (&RenderBuffer, &CompositeLayers),
        (scale, damage): (i32, Area),
    ) -> Area {
        let whole = Area::of_size(*base.size());
        let damage = self.fit(whole, damage);
        let pairs = layers
            .iter()
            .map(|layer| (layer_area(layer, scale), layer.buffer().data()));
        let dst = PlaneMut::new(&mut self.composed, whole.width());
        rebuild_from(dst, Plane::new(base.data(), whole.width()), (pairs, damage));
        let copy = if self.stale > 0 {
            self.stale = self.stale.saturating_sub(1);
            whole
        } else {
            damage.union(self.previous)
        };
        self.previous = damage;
        copy
    }
}

/// A bar's modules and what is painted of them.
pub(super) struct BarCanvas {
    pub(super) children: Children,
    /// The root module's last frame: the bar's own buffer shows it alone, or it is the base of the
    /// blend. Kept in both forms so the bar can change from one to the other without the root
    /// repainting.
    root: Option<ModuleFrame>,
    blend: BarBlend,
    /// Whether the bar's layer surface has a buffer, and the configures its last unmap discarded.
    pub(super) content: LayerContent,
    /// The popups and panels waiting for the surface's first map.
    pub(super) debut: Debut,
    /// The bar's `input`, and what the bar's own surface was last told of it.
    pub(super) input: BarInput,
    pub(super) input_sent: InputShape,
    /// What the root draws past the bar, which takes no pointer.
    overhang: Overhang,
}

impl BarCanvas {
    /// A canvas with no frame yet, holding its modules in the form `paint` names.
    pub(super) fn new(paint: Paint, input: BarInput) -> Self {
        Self {
            children: Children::new(paint),
            root: None,
            blend: BarBlend::default(),
            content: LayerContent::default(),
            debut: Debut::default(),
            input,
            input_sent: InputShape::default(),
            overhang: Overhang::default(),
        }
    }

    /// Takes `overhang` as the strip of the bar's surface past the bar.
    pub(super) const fn set_overhang(&mut self, overhang: Overhang) {
        self.overhang = overhang;
    }

    /// Records `frame` as the root module's last.
    pub(super) fn set_root(&mut self, frame: ModuleFrame) {
        self.root = Some(frame);
    }

    /// Whether the blend is built from a root frame whose pixels are `buffer`, so a frame equal to
    /// it changes nothing.
    pub(super) fn shows_root(&self, buffer: &RenderBuffer) -> bool {
        !self.blend.composed.is_empty()
            && self
                .root
                .as_ref()
                .is_some_and(|root| root.buffer() == buffer)
    }

    /// Forgets the blend: the next rebuild is whole and copies the whole bar twice.
    pub(super) fn forget_blend(&mut self) {
        self.blend = BarBlend::default();
    }

    /// Rebuilds `damage` of the blend of the root and the layers at `scale` and returns what the
    /// shm slot written next must receive; empty while there is no root, or no layer form.
    pub(super) fn rebuild(&mut self, damage: Area, scale: i32) -> Area {
        let (Some(root), Some(layers)) = (self.root.as_ref(), self.children.layers()) else {
            return Area::default();
        };
        self.blend.rebuild((root.buffer(), layers), (scale, damage))
    }

    /// The blended pixels.
    pub(super) fn pixels(&self) -> &[u8] {
        &self.blend.composed
    }

    /// Tells `surface`, the bar's own, where what it shows at `scale` takes the pointer: the
    /// blend, or the root's frame alone when the modules are on subsurfaces; nowhere drawn before
    /// the root has painted.
    pub(super) fn follow_root_input(&mut self, surface: &WlSurface, scale: i32) {
        let (pixels, width) = self.root.as_ref().map_or((&[][..], 0), |root| {
            let root = root.buffer();
            let blend = self
                .children
                .layers()
                .map(|_| self.blend.composed.as_slice());
            (blend.unwrap_or_else(|| root.data()), root.width())
        });
        let drawing = Drawing {
            pixels,
            width,
            scale,
            body: None,
        };
        let drawing = drawing.within(self.overhang);
        self.input.follow((surface, &mut self.input_sent), drawing);
    }

    /// The physical rectangle the layer of `module_id` covers at `scale`.
    pub(super) fn layer_area(&self, module_id: cranky_primitives::ModuleId, scale: i32) -> Area {
        self.children
            .layers()
            .map_or_else(Area::default, |layers| layers.area_of(module_id, scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{ModuleId, MonitorId, Position, Size};

    fn solid(width: u32, height: u32, pixel: [u8; 4]) -> RenderBuffer {
        let count = usize::try_from(width.checked_mul(height).unwrap()).unwrap();
        RenderBuffer::new(pixel.repeat(count), Size::new(width, height))
    }

    fn layer(id: u32, x: i32, buffer: RenderBuffer) -> ModuleFrame {
        ModuleFrame::new(
            ModuleId::new(id),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(Position::new(x, 0), buffer),
        )
    }

    #[test]
    fn the_first_rebuild_copies_the_whole_bar_twice() {
        let (mut blend, base) = (BarBlend::default(), solid(8, 2, [5, 5, 5, 255]));
        let layers = CompositeLayers::default();
        let whole = Area::new((0, 0), (8, 2));

        assert_eq!(blend.rebuild((&base, &layers), (1, whole)), whole);
        assert_eq!(
            blend.rebuild((&base, &layers), (1, Area::new((0, 0), (1, 1)))),
            whole
        );
        assert_eq!(
            blend.rebuild((&base, &layers), (1, Area::new((0, 0), (1, 1)))),
            Area::new((0, 0), (1, 1))
        );
    }

    #[test]
    fn a_commit_copies_its_damage_and_the_one_before() {
        let (mut blend, base) = (BarBlend::default(), solid(8, 2, [5, 5, 5, 255]));
        let layers = CompositeLayers::default();
        let whole = Area::new((0, 0), (8, 2));
        blend.rebuild((&base, &layers), (1, whole));
        blend.rebuild((&base, &layers), (1, whole));

        let first = blend.rebuild((&base, &layers), (1, Area::new((0, 0), (2, 2))));
        let second = blend.rebuild((&base, &layers), (1, Area::new((6, 0), (2, 2))));

        assert_eq!(first, Area::new((0, 0), (2, 2)).union(whole));
        assert_eq!(
            second,
            Area::new((0, 0), (2, 2)).union(Area::new((6, 0), (2, 2)))
        );
    }

    #[test]
    fn a_new_size_rebuilds_and_copies_the_whole_bar_for_two_commits() {
        let mut blend = BarBlend::default();
        let layers = CompositeLayers::default();
        let small = solid(4, 2, [1, 1, 1, 255]);
        blend.rebuild((&small, &layers), (1, Area::of_size(*small.size())));
        blend.rebuild((&small, &layers), (1, Area::of_size(*small.size())));
        blend.rebuild((&small, &layers), (1, Area::new((0, 0), (1, 1))));

        let big = solid(8, 2, [2, 2, 2, 255]);
        let whole = Area::of_size(*big.size());
        let one = blend.rebuild((&big, &layers), (1, Area::new((0, 0), (1, 1))));
        let two = blend.rebuild((&big, &layers), (1, Area::new((0, 0), (1, 1))));
        let three = blend.rebuild((&big, &layers), (1, Area::new((0, 0), (1, 1))));

        assert_eq!((one, two), (whole, whole));
        assert_eq!(three, Area::new((0, 0), (1, 1)));
        assert_eq!(blend.composed, [2, 2, 2, 255].repeat(16));
    }

    #[test]
    fn only_the_damage_is_rebuilt() {
        let (mut blend, base) = (BarBlend::default(), solid(4, 1, [5, 5, 5, 255]));
        let mut layers = CompositeLayers::default();
        layers.upsert(layer(1, 1, solid(2, 1, [9, 9, 9, 255])));
        let whole = Area::of_size(*base.size());
        blend.rebuild((&base, &layers), (1, whole));
        let mut moved = CompositeLayers::default();
        moved.upsert(layer(1, 2, solid(2, 1, [7, 7, 7, 255])));

        blend.rebuild((&base, &moved), (1, Area::new((2, 0), (2, 1))));

        // Pixel 1 keeps the old layer: it was not in the damage.
        let mut expected = [5, 5, 5, 255].to_vec();
        expected.extend([9, 9, 9, 255]);
        expected.extend([7, 7, 7, 255].repeat(2));
        assert_eq!(blend.composed, expected);
    }
}
