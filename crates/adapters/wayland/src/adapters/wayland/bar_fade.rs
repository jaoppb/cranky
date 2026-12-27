//! Fading a bar by the alpha multiplier of its root surface and of each of its module surfaces,
//! which the compositor applies, so no module repaints.
use super::bar_transition::{AlphaSupport, Effect, OPAQUE, multiplier};
use super::state::WaylandState;
use super::types::{ModuleSurface, WaylandBar};
use cranky_module_runtime::ports::SurfaceParent;
use std::time::Instant;
use tracing::warn;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1, wp_alpha_modifier_v1::WpAlphaModifierV1,
};

/// What a surface's alpha object is made from.
pub(super) struct AlphaSource<'a> {
    manager: &'a WpAlphaModifierV1,
    queue: &'a QueueHandle<WaylandState>,
}

impl<'a> AlphaSource<'a> {
    /// The source that makes alpha objects with `manager`, on `queue`.
    pub(super) const fn new(
        manager: &'a WpAlphaModifierV1,
        queue: &'a QueueHandle<WaylandState>,
    ) -> Self {
        Self { manager, queue }
    }

    /// The alpha object of `surface`.
    fn object_of(&self, surface: &WlSurface) -> WpAlphaModifierSurfaceV1 {
        self.manager.get_surface(surface, self.queue, ())
    }
}

/// Whether a bar has been told its fade is dropped, so it is told once.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum FadeNotice {
    /// The bar has not been told.
    #[default]
    Pending,
    /// The bar has been told.
    Given,
}

/// The fade state of a bar's root surface: its alpha object, once it has faded, and whether the
/// missing protocol was reported.
#[derive(Default)]
pub(super) struct BarFade {
    alpha: Option<WpAlphaModifierSurfaceV1>,
    notice: FadeNotice,
    slide_notice: FadeNotice,
}

impl BarFade {
    /// The alpha object of `surface`, the bar's root, made the first time it is asked for.
    fn object(
        &mut self,
        surface: &WlSurface,
        source: &AlphaSource<'_>,
    ) -> &WpAlphaModifierSurfaceV1 {
        self.alpha.get_or_insert_with(|| source.object_of(surface))
    }

    /// Destroys the alpha object, which must go before its surface.
    pub(super) fn release(&mut self) {
        if let Some(alpha) = self.alpha.take() {
            alpha.destroy();
        }
    }
}

impl ModuleSurface {
    /// Sets the multiplier of this surface to `factor`, making its alpha object the first time;
    /// it does not commit.
    pub(super) fn dim(&mut self, factor: u32, source: &AlphaSource<'_>) {
        self.alpha
            .get_or_insert_with(|| source.object_of(&self.surface))
            .set_multiplier(factor);
    }

    /// Destroys the alpha object, which must go before its surface.
    pub(super) fn release(&mut self) {
        if let Some(alpha) = self.alpha.take() {
            alpha.destroy();
        }
    }
}

/// Dims the root and every module surface of `bar` to its multiplier at `now`; the module
/// surfaces are committed (they are desynchronized), the root is left to the caller.
pub(super) fn fade(bar: &mut WaylandBar, now: Instant, source: &AlphaSource<'_>) {
    let Some(slide) = bar.slide.filter(|slide| slide.effect.fades()) else {
        return;
    };
    let factor = multiplier(slide.transition.position_at(now));
    bar.fade.object(&bar.surface, source).set_multiplier(factor);
    bar.canvas.children.dim(factor, source);
}

/// Makes every surface of `bar` that has an alpha object opaque again; the module surfaces are
/// committed, the root is left to the caller.
pub(super) fn restore_opacity(bar: &WaylandBar) {
    if let Some(alpha) = &bar.fade.alpha {
        alpha.set_multiplier(OPAQUE);
    }
    bar.canvas.children.restore_opacity();
}

impl WaylandState {
    /// Whether the compositor can fade a surface.
    pub(super) const fn alpha_support(&self) -> AlphaSupport {
        if self.outputs.alpha_modifier.is_some() {
            AlphaSupport::Present
        } else {
            AlphaSupport::Missing
        }
    }

    /// What a transition of the bar at `index` changes, if it makes one.
    pub(super) fn effect_of(&self, index: usize) -> Option<Effect> {
        let animation = self.animation_of(index);
        if !animation.is_animated() {
            return None;
        }
        let effect = Effect::for_kind(animation.kind(), self.alpha_support())?;
        if effect.slides() && self.slide_side(index).is_none() {
            return (animation.kind().fades() && self.alpha_support() == AlphaSupport::Present)
                .then_some(Effect::Fade);
        }
        Some(effect)
    }

    /// What the bar at `index` gets instead of the fade it asks for, when the compositor cannot
    /// fade: `"none"` for `fade`, `"slide"` for `slide_fade`.
    fn fade_fallback(&self, index: usize) -> Option<&'static str> {
        if self.alpha_support() == AlphaSupport::Present {
            return None;
        }
        let animation = self.animation_of(index);
        if !animation.is_animated() || !animation.kind().fades() {
            return None;
        }
        Some(if animation.kind().slides() {
            "slide"
        } else {
            "none"
        })
    }

    /// Reports once per bar that its fade is dropped, when it is.
    pub(super) fn warn_lost_fade(&mut self, index: usize) {
        let Some(fallback) = self.fade_fallback(index) else {
            return;
        };
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        if bar.fade.notice == FadeNotice::Given {
            return;
        }
        bar.fade.notice = FadeNotice::Given;
        log_fade_dropped(bar, fallback);
    }

    /// Reports once per bar that its slide is dropped: it sits at the centre and its animation
    /// names no `direction`.
    pub(super) fn warn_lost_slide(&mut self, index: usize) {
        let animation = self.animation_of(index);
        let slides = animation.is_animated() && animation.kind().slides();
        if !slides || self.slide_side(index).is_some() {
            return;
        }
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        if bar.fade.slide_notice == FadeNotice::Given {
            return;
        }
        bar.fade.slide_notice = FadeNotice::Given;
        log_slide_dropped(bar);
    }

    /// The multiplier and the manager a module frame of the bar at `index` takes with its
    /// buffer, when `parent` is the bar and a fade is under way.
    pub(super) fn dimming(
        &self,
        index: usize,
        parent: &SurfaceParent,
    ) -> Option<(u32, WpAlphaModifierV1)> {
        if !matches!(parent, SurfaceParent::Bar) {
            return None;
        }
        let manager = self.outputs.alpha_modifier.clone()?;
        let factor = self
            .bars
            .get(index)?
            .slide
            .as_ref()?
            .multiplier_at_last_step()?;
        Some((factor, manager))
    }
}

/// Logs that a bar asks for a fade the compositor cannot do, and what it gets instead. Kept out
/// of line to keep its caller under `cognitive_complexity`.
fn log_fade_dropped(bar: &WaylandBar, fallback: &str) {
    warn!(
        "bar {} on {} asks for a fade, which needs wp_alpha_modifier_v1: using kind = \"{fallback}\"",
        bar.bar_name, bar.output_name
    );
}

/// Logs that a bar at the centre asks for a slide with no `direction`. Kept out of line to keep
/// its caller under `cognitive_complexity`.
fn log_slide_dropped(bar: &WaylandBar) {
    warn!(
        "bar {} on {} is at the centre, so its slide needs `direction`: it does not slide",
        bar.bar_name, bar.output_name
    );
}
