//! Where a surface takes the pointer.
//!
//! A bar's surfaces follow its `input`: all of them, only the pixels they paint, or nothing. The
//! region is sent when it differs from the one the surface has, before the commit that shows the
//! pixels it was read from, and with `input = "surface"` no pixel is read.
//!
//! A tooltip never grabs the seat, so on Hyprland a click that lands on it
//! (or on a subsurface of it) is a click outside the grab chain and ends the
//! popup it belongs to. Giving those surfaces an empty input region makes the
//! compositor route the pointer to whatever lies beneath instead.

use super::bar_overhang::Overhang;
use super::floating_anchor::to_i32;
use super::state::WaylandState;
use super::types::WaylandBar;
use cranky_config::domain::{InputMode, Visibility};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_render::layout_engine::domain::FloatingKind;
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;

/// Whether surfaces owned by `kind` must let pointer input fall through.
/// Keyed on the kind, not on "has no grab": panels are grab-less too but are
/// meant to be clicked.
pub(super) const fn is_click_through(kind: &FloatingKind) -> bool {
    matches!(kind, FloatingKind::Tooltip)
}

/// Sets an empty input region on `surface`. Double-buffered: it takes effect
/// on the surface's next commit. The region object carries no further state
/// once set, so it is destroyed right away.
pub(super) fn set_empty_input_region(
    compositor: &WlCompositor,
    surface: &WlSurface,
    queue_handle: &QueueHandle<WaylandState>,
) {
    let region = compositor.create_region(queue_handle, ());
    surface.set_input_region(Some(&region));
    region.destroy();
}

/// What a surface was last told of where it takes the pointer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum InputShape {
    /// The whole surface, which is what a surface never told anything has.
    #[default]
    Whole,
    /// Only these rectangles, in logical pixels; none of them, nowhere.
    Rects(Vec<Rect>),
}

/// Premultiplied BGRA pixels a surface shows, `width` physical pixels a row at buffer `scale`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Drawing<'a> {
    pub(super) pixels: &'a [u8],
    pub(super) width: u32,
    pub(super) scale: i32,
    /// The only part that takes the pointer, when not all of it does.
    pub(super) body: Option<Rect>,
}

impl Drawing<'_> {
    /// This drawing with the strip `overhang` past a bar left out of where it takes the pointer.
    pub(super) fn within(self, overhang: Overhang) -> Self {
        if overhang.thickness() == 0 || self.width == 0 {
            return self;
        }
        let scale = u32::try_from(self.scale).unwrap_or(1).max(1);
        let pixels = u32::try_from(self.pixels.len() / 4).unwrap_or(u32::MAX);
        let logical = |length: u32| length.checked_div(scale).unwrap_or(0);
        let height = pixels.checked_div(self.width).unwrap_or(0);
        let surface = Size::new(logical(self.width), logical(height));
        Self {
            body: Some(overhang.body(surface)),
            ..self
        }
    }

    /// Where this drawing takes the pointer under `mode`.
    fn takes(self, mode: InputMode) -> InputShape {
        match (mode, self.body) {
            (InputMode::Surface, None) => InputShape::Whole,
            (InputMode::Surface, Some(body)) => InputShape::Rects(vec![body]),
            (InputMode::Drawn, body) => {
                let drawn = drawn_rects(self).into_iter();
                let kept =
                    drawn.filter_map(|rect| body.map_or(Some(rect), |body| overlap(rect, body)));
                InputShape::Rects(kept.collect())
            }
            (InputMode::None, _) => InputShape::Rects(Vec::new()),
        }
    }
}

/// The part of `rect` inside `body`, when there is one.
fn overlap(rect: Rect, body: Rect) -> Option<Rect> {
    let end = |start: i32, length: u32| start.saturating_add(to_i32(length));
    let left = rect.x().max(body.x());
    let top = rect.y().max(body.y());
    let right = end(rect.x(), rect.width()).min(end(body.x(), body.width()));
    let bottom = end(rect.y(), rect.height()).min(end(body.y(), body.height()));
    let width = u32::try_from(right.saturating_sub(left)).ok()?;
    let height = u32::try_from(bottom.saturating_sub(top)).ok()?;
    (width > 0 && height > 0).then(|| Rect::new(Position::new(left, top), Size::new(width, height)))
}

/// A bar's `input` as its surfaces are told it, with what makes their regions.
#[derive(Debug, Clone)]
pub(super) struct BarInput {
    mode: InputMode,
    compositor: WlCompositor,
    queue_handle: QueueHandle<WaylandState>,
}

impl BarInput {
    pub(super) const fn new(
        mode: InputMode,
        compositor: WlCompositor,
        queue_handle: QueueHandle<WaylandState>,
    ) -> Self {
        Self {
            mode,
            compositor,
            queue_handle,
        }
    }

    /// Tells `surface`, which has `sent`, where `drawing` takes the pointer, unless it has that
    /// already; takes effect on the surface's next commit.
    pub(super) fn follow(
        &self,
        (surface, sent): (&WlSurface, &mut InputShape),
        drawing: Drawing<'_>,
    ) {
        let wanted = drawing.takes(self.mode);
        if *sent != wanted {
            self.send(surface, &wanted);
            *sent = wanted;
        }
    }

    /// Takes the pointer from `surface`, whatever `input` says, as a hide starts.
    pub(super) fn release(&self, (surface, sent): (&WlSurface, &mut InputShape)) {
        set_empty_input_region(&self.compositor, surface, &self.queue_handle);
        *sent = InputShape::Rects(Vec::new());
    }

    /// Sends `shape` to `surface`.
    fn send(&self, surface: &WlSurface, shape: &InputShape) {
        let InputShape::Rects(rects) = shape else {
            surface.set_input_region(None);
            return;
        };
        let region = self.compositor.create_region(&self.queue_handle, ());
        for rect in rects {
            let (position, size) = (rect.position(), rect.size());
            region.add(
                position.x(),
                position.y(),
                to_i32(size.width()),
                to_i32(size.height()),
            );
        }
        surface.set_input_region(Some(&region));
        region.destroy();
    }
}

impl WaylandBar {
    /// Takes `mode` as the bar's `input`, telling its surfaces at once when they are on the
    /// screen; a hidden bar is told when it is shown.
    pub(super) fn set_input(&mut self, mode: InputMode) {
        if self.canvas.input.mode == mode {
            return;
        }
        self.canvas.input.mode = mode;
        if self.visibility == Visibility::Shown && self.configure.is_configured() {
            self.follow_input();
            self.commit_input();
        }
    }

    /// Commits every surface of the bar, which is when a region takes effect.
    fn commit_input(&self) {
        let children = self.canvas.children.surfaces();
        std::iter::once(&self.surface)
            .chain(children)
            .for_each(WlSurface::commit);
    }

    /// Tells every surface of the bar where what it last painted takes the pointer.
    pub(super) fn follow_input(&mut self) {
        self.canvas.follow_root_input(&self.surface, self.scale);
        self.canvas
            .children
            .follow_input(&self.canvas.input, self.scale);
    }

    /// Takes the pointer from every surface of the bar, as a hide starts.
    pub(super) fn release_input(&mut self) {
        let canvas = &mut self.canvas;
        canvas
            .input
            .release((&self.surface, &mut canvas.input_sent));
        canvas.children.release_input(&canvas.input);
    }
}

/// The rectangles of `drawing` that are painted, in logical pixels: a logical pixel counts when
/// any physical pixel of it has some alpha. Each row gives one rectangle a run, so gaps across a
/// row stay open, and rows with the same runs are one rectangle high.
pub(super) fn drawn_rects(drawing: Drawing<'_>) -> Vec<Rect> {
    let scale = usize::try_from(drawing.scale).unwrap_or(1).max(1);
    let width = usize::try_from(drawing.width).unwrap_or(0);
    let row = width.saturating_mul(4);
    if row == 0 {
        return Vec::new();
    }
    let mut mask = vec![0; width.div_ceil(scale)];
    let mut bands: Vec<Band> = Vec::new();
    for (top, rows) in drawing.pixels.chunks(row.saturating_mul(scale)).enumerate() {
        cover(&mut mask, rows, (row, scale));
        let runs = runs_of(&mask);
        match bands.last_mut() {
            Some(band) if band.runs == runs => band.height = band.height.saturating_add(1),
            _ => bands.push(Band {
                top,
                height: 1,
                runs,
            }),
        }
    }
    bands.iter().flat_map(Band::rects).collect()
}

/// Logical rows with the same painted runs.
struct Band {
    top: usize,
    height: usize,
    /// The first column and the length of each painted run.
    runs: Vec<(usize, usize)>,
}

impl Band {
    fn rects(&self) -> impl Iterator<Item = Rect> {
        self.runs.iter().map(|&(first, length)| {
            let position = Position::new(signed(first), signed(self.top));
            let size = Size::new(unsigned(length), unsigned(self.height));
            Rect::new(position, size)
        })
    }
}

/// Fills `mask`, one byte a logical column, from the physical `rows` of one logical row, each
/// `row` bytes long: non-zero where any pixel has alpha.
fn cover(mask: &mut [u8], rows: &[u8], (row, scale): (usize, usize)) {
    mask.fill(0);
    for physical in rows.chunks(row) {
        let columns = physical.chunks(scale.saturating_mul(4));
        for (covered, pixels) in mask.iter_mut().zip(columns) {
            *covered |= alpha_of(pixels);
        }
    }
}

/// Non-zero when any of the BGRA `pixels` has some alpha.
fn alpha_of(pixels: &[u8]) -> u8 {
    let (pixels, _) = pixels.as_chunks::<4>();
    pixels.iter().fold(0, |seen, [.., alpha]| seen | alpha)
}

/// The first column and the length of each run of non-zero bytes of `mask`.
fn runs_of(mask: &[u8]) -> Vec<(usize, usize)> {
    let mut next = 0_usize;
    mask.chunk_by(|left, right| (*left == 0) == (*right == 0))
        .filter_map(|run| {
            let first = next;
            next = next.saturating_add(run.len());
            (run.first() != Some(&0)).then_some((first, run.len()))
        })
        .collect()
}

fn signed(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn unsigned(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::{ModuleId, MonitorId};
    use cranky_render::layout_engine::domain::PopupTarget;

    #[test]
    fn only_tooltips_are_click_through() {
        let target = || PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1"));
        assert!(is_click_through(&FloatingKind::Tooltip));
        assert!(!is_click_through(&FloatingKind::Popup(target())));
        assert!(!is_click_through(&FloatingKind::Panel(target())));
    }

    const PAINTED: [u8; 4] = [0, 0, 0, 1];

    /// `rows` of text, `#` a painted physical pixel and `.` a clear one.
    fn picture(rows: &[&str]) -> (Vec<u8>, u32) {
        let pixels = rows
            .iter()
            .flat_map(|row| row.chars())
            .flat_map(|pixel| if pixel == '#' { PAINTED } else { [0; 4] })
            .collect();
        (pixels, u32::try_from(rows[0].len()).expect("width"))
    }

    fn rects(rows: &[&str], scale: i32) -> Vec<(i32, i32, u32, u32)> {
        let (pixels, width) = picture(rows);
        let drawing = Drawing {
            pixels: &pixels,
            width,
            scale,
            body: None,
        };
        drawn_rects(drawing)
            .iter()
            .map(|rect| {
                let (position, size) = (rect.position(), rect.size());
                (position.x(), position.y(), size.width(), size.height())
            })
            .collect()
    }

    #[test]
    fn one_block_is_one_rectangle() {
        let found = rects(&["....", ".##.", ".##.", "...."], 1);
        assert_eq!(found, [(1, 1, 2, 2)]);
    }

    #[test]
    fn two_blocks_leave_the_gap_between_them_open_both_ways() {
        let stacked = rects(&["##", "..", "##"], 1);
        assert_eq!(stacked, [(0, 0, 2, 1), (0, 2, 2, 1)]);

        let beside = rects(&["##.#", "##.#"], 1);
        assert_eq!(beside, [(0, 0, 2, 2), (3, 0, 1, 2)]);
    }

    #[test]
    fn rows_with_other_runs_are_not_merged() {
        let found = rects(&["###", "#..", "#.."], 1);
        assert_eq!(found, [(0, 0, 3, 1), (0, 1, 1, 2)]);
    }

    #[test]
    fn an_empty_frame_has_no_rectangle() {
        assert_eq!(rects(&["....", "...."], 1), []);
        let nothing = Drawing {
            pixels: &[],
            width: 0,
            scale: 1,
            body: None,
        };
        assert_eq!(drawn_rects(nothing), []);
    }

    #[test]
    fn at_scale_two_a_logical_pixel_counts_when_any_of_its_four_is_painted() {
        let found = rects(&["...#....", "........", "........", "....#..."], 2);
        assert_eq!(found, [(1, 0, 1, 1), (2, 1, 1, 1)]);
    }
}
