//! The modules a surface embeds, in one of two forms: each on a `wl_subsurface` of its own, or
//! as a layer blended into the surface's own buffer. A surface holds one form at a time, and
//! this type answers what its consumers ask of either: where a module is, which module is under a
//! point, what dims and what gives up pointer input.
use super::bar_fade::AlphaSource;
use super::bar_transition::OPAQUE;
use super::floating_anchor::ChildPlacement;
use super::input_region::BarInput;
use super::types::ModuleSurface;
use crate::blend::Area;
use crate::composite::{CompositeLayers, Hit, hit};
use cranky_config::domain::Paint;
use cranky_primitives::ModuleId;
use cranky_primitives::geometry::Position;
use cranky_primitives::render::ModuleFrame;
use std::collections::HashMap;
use wayland_client::protocol::wl_surface::WlSurface;

/// The modules on their own subsurfaces, and the last frame each submitted, so the other form can
/// be built from them without a module repainting.
#[derive(Default)]
pub(super) struct SubsurfaceSet {
    surfaces: HashMap<ModuleId, ModuleSurface>,
    frames: HashMap<ModuleId, ModuleFrame>,
}

impl SubsurfaceSet {
    /// Destroys the subsurfaces whose module `keep` refuses, forgetting their last frames too, and
    /// returns their surfaces.
    fn retain(&mut self, keep: impl Fn(ModuleId) -> bool) -> Vec<WlSurface> {
        self.frames.retain(|module_id, _| keep(*module_id));
        let gone: Vec<ModuleId> = self
            .surfaces
            .keys()
            .filter(|module_id| !keep(**module_id))
            .copied()
            .collect();
        gone.into_iter()
            .filter_map(|module_id| self.surfaces.remove(&module_id))
            .map(|child| child.surface.clone())
            .collect()
    }
}

/// What a pruning removed from a surface's children.
pub(super) struct Pruned {
    surfaces: Vec<WlSurface>,
    area: Area,
}

impl Pruned {
    /// The surfaces of the subsurfaces destroyed, whose pointer routes go with them.
    pub(super) fn surfaces(&self) -> &[WlSurface] {
        &self.surfaces
    }

    /// The physical rectangle the removed layers covered, to be rebuilt.
    pub(super) const fn area(&self) -> Area {
        self.area
    }
}

/// The children embedded in a surface.
pub(super) enum Children {
    /// Each module on a subsurface of the surface.
    Subsurface(SubsurfaceSet),
    /// Each module a layer of the surface's own buffer, in the order of its first frame.
    Composite(CompositeLayers),
}

impl Children {
    /// An empty set of the form `embed` names.
    pub(super) fn new(embed: Paint) -> Self {
        match embed {
            Paint::Composite => Self::Composite(CompositeLayers::default()),
            Paint::Subsurface => Self::Subsurface(SubsurfaceSet::default()),
        }
    }

    /// The form these children are in.
    pub(super) const fn paint(&self) -> Paint {
        match self {
            Self::Composite(_) => Paint::Composite,
            Self::Subsurface(_) => Paint::Subsurface,
        }
    }

    /// The layers, when the children are composited.
    pub(super) const fn layers(&self) -> Option<&CompositeLayers> {
        match self {
            Self::Composite(layers) => Some(layers),
            Self::Subsurface(_) => None,
        }
    }

    /// The module surfaces, when the children are on subsurfaces.
    pub(super) const fn subsurfaces(&self) -> Option<&HashMap<ModuleId, ModuleSurface>> {
        match self {
            Self::Subsurface(set) => Some(&set.surfaces),
            Self::Composite(_) => None,
        }
    }

    /// The module surfaces for changing, when the children are on subsurfaces.
    pub(super) const fn subsurfaces_mut(
        &mut self,
    ) -> Option<&mut HashMap<ModuleId, ModuleSurface>> {
        match self {
            Self::Subsurface(set) => Some(&mut set.surfaces),
            Self::Composite(_) => None,
        }
    }

    /// Records `frame` as its module's last: it becomes the module's layer, or is kept to build one.
    pub(super) fn remember(&mut self, frame: ModuleFrame) {
        match self {
            Self::Composite(layers) => layers.upsert(frame),
            Self::Subsurface(set) => {
                set.frames.insert(frame.module_id(), frame);
            }
        }
    }

    /// The last frame of each module, bottom to top for layers.
    pub(super) fn frames(&self) -> Vec<ModuleFrame> {
        match self {
            Self::Composite(layers) => layers.iter().cloned().collect(),
            Self::Subsurface(set) => {
                let mut frames: Vec<ModuleFrame> = set.frames.values().cloned().collect();
                frames.sort_by_key(|frame| frame.module_id().value());
                frames
            }
        }
    }

    /// Where `module_id` is embedded, in the surface's logical coordinates.
    pub(super) fn placement(&self, module_id: ModuleId) -> Option<ChildPlacement> {
        match self {
            Self::Composite(layers) => layers.get(module_id).map(|layer| {
                ChildPlacement::new(
                    layer.position().x(),
                    layer.position().y(),
                    *layer.buffer().size(),
                )
            }),
            Self::Subsurface(set) => set.surfaces.get(&module_id).map(ModuleSurface::placement),
        }
    }

    /// The module whose layer is under the logical position `pos`, with the position local to it;
    /// a subsurface is found by its own surface instead.
    pub(super) fn hit(&self, scale: i32, pos: Position) -> Option<Hit> {
        hit(self.layers()?, scale, pos)
    }

    /// Where the subsurface `surface` sits on its parent, `None` when no subsurface has it.
    pub(super) fn origin_of(&self, surface: &WlSurface) -> Option<Position> {
        self.subsurfaces()?
            .values()
            .find(|child| child.surface == *surface)
            .map(|child| Position::new(child.x, child.y))
    }

    /// Every subsurface's `wl_surface`.
    pub(super) fn surfaces(&self) -> impl Iterator<Item = &WlSurface> {
        self.subsurfaces()
            .into_iter()
            .flat_map(|surfaces| surfaces.values().map(|child| &child.surface))
    }

    /// Sets the multiplier of every subsurface to `factor` and commits each; composited children
    /// fade with the surface that holds them, so they have nothing to set.
    pub(super) fn dim(&mut self, factor: u32, source: &AlphaSource<'_>) {
        for child in self
            .subsurfaces_mut()
            .into_iter()
            .flat_map(HashMap::values_mut)
        {
            child.dim(factor, source);
            child.surface.commit();
        }
    }

    /// Makes every subsurface that has an alpha object opaque again, committing each.
    pub(super) fn restore_opacity(&self) {
        let faded = self
            .subsurfaces()
            .into_iter()
            .flat_map(HashMap::values)
            .filter_map(|child| child.alpha.as_ref().map(|alpha| (alpha, &child.surface)));
        for (alpha, surface) in faded {
            alpha.set_multiplier(OPAQUE);
            surface.commit();
        }
    }

    /// Takes the pointer input from every subsurface, as a hide starts.
    pub(super) fn release_input(&mut self, input: &BarInput) {
        for child in self
            .subsurfaces_mut()
            .into_iter()
            .flat_map(HashMap::values_mut)
        {
            input.release((&child.surface, &mut child.input_sent));
        }
    }

    /// Tells every subsurface where its module's last frame takes the pointer at `scale`;
    /// composited children are part of the surface that holds them.
    pub(super) fn follow_input(&mut self, input: &BarInput, scale: i32) {
        let Self::Subsurface(set) = self else {
            return;
        };
        let frames = &set.frames;
        let painted = set
            .surfaces
            .iter_mut()
            .filter_map(|(module_id, child)| Some((child, frames.get(module_id)?)));
        for (child, frame) in painted {
            child.follow_input(input, (frame.buffer(), scale));
        }
    }

    /// Drops every child whose module `keep` refuses: a layer is removed, a subsurface is
    /// destroyed (its alpha object first). `scale` turns a layer's logical origin into pixels.
    pub(super) fn prune(&mut self, keep: impl Fn(ModuleId) -> bool, scale: i32) -> Pruned {
        match self {
            Self::Composite(layers) => Pruned {
                surfaces: Vec::new(),
                area: layers.retain_area(&keep, scale),
            },
            Self::Subsurface(set) => Pruned {
                surfaces: set.retain(keep),
                area: Area::default(),
            },
        }
    }

    /// Takes every module surface out, for the caller to forget their routes; dropping them
    /// destroys them.
    pub(super) fn take_subsurfaces(&mut self) -> Vec<ModuleSurface> {
        match self {
            Self::Subsurface(set) => set.surfaces.drain().map(|(_, child)| child).collect(),
            Self::Composite(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
impl Children {
    /// The subsurfaces of a set that has them.
    pub(super) fn surfaces_map(&self) -> &HashMap<ModuleId, ModuleSurface> {
        self.subsurfaces().expect("subsurface children")
    }

    /// The subsurfaces of a set that has them, for changing.
    pub(super) fn surfaces_map_mut(&mut self) -> &mut HashMap<ModuleId, ModuleSurface> {
        self.subsurfaces_mut().expect("subsurface children")
    }

    /// The layers of a set that is composited.
    pub(super) fn composite_layers(&self) -> &CompositeLayers {
        self.layers().expect("composite children")
    }
}
