//! Input regions, asserted on the requests that hit the wire.

use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::floating_anchor::{AnchorInfo, FloatingParentRole};
use crate::adapters::wayland::floating_lifecycle::create_new_floating;
use crate::adapters::wayland::floating_surface::{FloatingFrame, FloatingPlacement};
use crate::adapters::wayland::popup_placement::PopupPlacement;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::fixture::wire::{
    CREATE_REGION, REGION_ADD, REGION_DESTROY, Request, SET_INPUT_REGION, id,
};
use crate::adapters::wayland::tests::fixture::{Fake, popup_kind, solid};
use crate::adapters::wayland::types::WaylandBar;
use cranky_config::domain::{InputMode, Paint, Visibility};
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};
use cranky_primitives::{ModuleId, MonitorId, PopupOffset};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};

fn panel_kind() -> FloatingKind {
    FloatingKind::Panel(PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")))
}

/// A 10 by 10 placement at `anchor`, with no offset.
fn ten_by_ten(anchor: AnchorInfo) -> FloatingPlacement {
    FloatingPlacement {
        anchor,
        text_w: 10,
        text_h: 10,
        offset: PopupOffset::default(),
    }
}

/// Opens `kind` over a bar on DP-1 and returns its surface's wire id.
fn open(fake: &Fake, state: &mut WaylandState, kind: &FloatingKind) -> u32 {
    let bar = fake.bar("DP-1", 1);
    let anchor = AnchorInfo {
        bar_scale: 1,
        parent_role: FloatingParentRole::Layer(bar.layer_surface.clone()),
        anchor_x: 0,
        anchor_y: 0,
        anchor_w: 1,
        anchor_h: 1,
        target_monitor_id: MonitorId::new("DP-1"),
        placement: PopupPlacement::top(),
    };
    state.bars.push(bar);
    let frame = FloatingFrame {
        kind: kind.clone(),
        parent: None,
        buffer: solid(10, 10, [1; 4]),
        placement: ten_by_ten(anchor),
    };
    create_new_floating(state, &fake.queue_handle, frame).expect("create floating");
    id(&state.floating_surfaces[kind].surface)
}

fn region_for(requests: &[Request], surface: u32) -> Option<u32> {
    requests
        .iter()
        .find(|request| request.object == surface && request.opcode == SET_INPUT_REGION)
        .map(|request| request.arg)
}

fn assert_empty_region_set_then_destroyed(requests: &[Request], surface: u32) {
    let region = region_for(requests, surface).expect("tooltip surface got an input region");
    assert_ne!(region, 0, "a null region would restore the full input area");
    let position_of = |opcode, object| {
        requests
            .iter()
            .position(|request| request.opcode == opcode && request.object == object)
    };
    assert!(
        requests
            .iter()
            .any(|request| request.opcode == CREATE_REGION && request.arg == region),
        "region {region} was never created"
    );
    assert!(
        !requests
            .iter()
            .any(|request| request.object == region && request.opcode == REGION_ADD),
        "a region with rectangles is not empty"
    );
    let set = position_of(SET_INPUT_REGION, surface).expect("set");
    let destroy = position_of(REGION_DESTROY, region).expect("region destroyed");
    assert!(set < destroy, "region destroyed before it was applied");
}

#[test]
fn tooltip_surface_gets_an_empty_input_region() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let surface = open(&fake, &mut state, &FloatingKind::Tooltip);
    assert_empty_region_set_then_destroyed(&fake.requests(), surface);
}

#[test]
fn popup_and_panel_surfaces_stay_clickable() {
    for kind in [popup_kind(), panel_kind()] {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let surface = open(&fake, &mut state, &kind);
        assert_eq!(region_for(&fake.requests(), surface), None, "{kind:?}");
    }
}

fn embed_under(fake: &Fake, state: &mut WaylandState, parent: &FloatingKind) -> u32 {
    open(fake, state, parent);
    let cmd = SurfaceCommand::new(
        ModuleFrame::new(
            ModuleId::new(2),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(Position::new(0, 0), solid(4, 4, [1; 4])),
        ),
        Some(SurfaceParent::Floating(parent.clone())),
    );
    handle_cmd(state, &fake.queue_handle, &cmd).expect("embed child");
    let children = &state.floating_surfaces[parent].children.surfaces_map();
    id(&children[&ModuleId::new(2)].surface)
}

#[test]
fn subsurface_embedded_in_a_tooltip_is_click_through() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Subsurface);
    let child = embed_under(&fake, &mut state, &FloatingKind::Tooltip);
    assert_empty_region_set_then_destroyed(&fake.requests(), child);
}

#[test]
fn subsurface_embedded_in_a_popup_stays_clickable() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Subsurface);
    let child = embed_under(&fake, &mut state, &popup_kind());
    assert_eq!(region_for(&fake.requests(), child), None);
}

/// What one `set_input_region` sent: `None` for the whole surface, else the rectangles.
type Sent = Option<Vec<[u32; 4]>>;

/// Every input region set on `surface` among `requests`, in send order.
fn sent_to(requests: &[Request], surface: u32) -> Vec<Sent> {
    let rects = |region| -> Vec<[u32; 4]> {
        requests
            .iter()
            .filter(|request| request.object == region && request.opcode == REGION_ADD)
            .map(|request| request.args)
            .collect()
    };
    requests
        .iter()
        .filter(|request| request.object == surface && request.opcode == SET_INPUT_REGION)
        .map(|request| (request.arg != 0).then(|| rects(request.arg)))
        .collect()
}

/// A frame of `width` 1 pixel high pixels, painted where `row` has a `#`, for the bar itself or
/// for a module of it.
fn strip(row: &str, parent: Option<SurfaceParent>) -> SurfaceCommand {
    let pixels: Vec<u8> = row
        .chars()
        .flat_map(|pixel| if pixel == '#' { [1; 4] } else { [0; 4] })
        .collect();
    let width = u32::try_from(row.len()).expect("width");
    let module = if parent.is_some() { 2 } else { 1 };
    SurfaceCommand::new(
        ModuleFrame::new(
            ModuleId::new(module),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(
                Position::new(0, 0),
                RenderBuffer::new(pixels, Size::new(width, 1)),
            ),
        ),
        parent,
    )
}

/// A state with one bar painted as `paint` says, taking the pointer as `mode` says.
fn with_bar(fake: &Fake, paint: Paint, mode: InputMode) -> WaylandState {
    let mut state = fake.state(paint);
    let mut bar: WaylandBar = match paint {
        Paint::Composite => fake.composite_bar("DP-1", 1),
        Paint::Subsurface => fake.bar("DP-1", 1),
    };
    // Set while hidden, so that the first frame is what tells the surface.
    bar.visibility = Visibility::Hidden;
    bar.set_input(mode);
    bar.visibility = Visibility::Shown;
    state.bars.push(bar);
    fake.requests();
    state
}

fn show(fake: &Fake, state: &mut WaylandState, cmd: &SurfaceCommand) -> Vec<Request> {
    handle_cmd(state, &fake.queue_handle, cmd).expect("frame");
    fake.requests()
}

const PAINTS: [Paint; 2] = [Paint::Composite, Paint::Subsurface];

#[test]
fn a_drawn_bar_takes_the_pointer_where_it_painted_and_is_told_only_of_changes() {
    for paint in PAINTS {
        let fake = Fake::new();
        let mut state = with_bar(&fake, paint, InputMode::Drawn);
        let surface = id(&state.bars[0].surface);

        let first = show(&fake, &mut state, &strip("##.#", None));
        let same_region = show(&fake, &mut state, &strip("##.#", None));
        let moved = show(&fake, &mut state, &strip("#...", None));

        let blocks = vec![[0, 0, 2, 1], [3, 0, 1, 1]];
        assert_eq!(sent_to(&first, surface), [Some(blocks)], "{paint:?}");
        assert!(sent_to(&same_region, surface).is_empty(), "{paint:?}");
        assert_eq!(
            sent_to(&moved, surface),
            [Some(vec![[0, 0, 1, 1]])],
            "{paint:?}"
        );
    }
}

#[test]
fn a_whole_surface_bar_is_never_sent_a_region() {
    for paint in PAINTS {
        let fake = Fake::new();
        let mut state = with_bar(&fake, paint, InputMode::Surface);
        let surface = id(&state.bars[0].surface);

        let requests = show(&fake, &mut state, &strip("#..#", None));

        assert!(sent_to(&requests, surface).is_empty(), "{paint:?}");
    }
}

#[test]
fn a_bar_with_no_input_is_emptied_once() {
    for paint in PAINTS {
        let fake = Fake::new();
        let mut state = with_bar(&fake, paint, InputMode::None);
        let surface = id(&state.bars[0].surface);

        let first = show(&fake, &mut state, &strip("####", None));
        let next = show(&fake, &mut state, &strip("#...", None));

        assert_eq!(sent_to(&first, surface), [Some(Vec::new())], "{paint:?}");
        assert!(sent_to(&next, surface).is_empty(), "{paint:?}");
    }
}

/// The wire id of the subsurface of module 2 on the first bar.
fn module_surface(state: &WaylandState) -> u32 {
    id(&state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(2)].surface)
}

#[test]
fn a_module_subsurface_follows_the_bars_input() {
    for (mode, expected) in [
        (InputMode::Drawn, vec![Some(vec![[1, 0, 1, 1]])]),
        (InputMode::None, vec![Some(Vec::new())]),
        (InputMode::Surface, Vec::new()),
    ] {
        let fake = Fake::new();
        let mut state = with_bar(&fake, Paint::Subsurface, mode);

        let requests = show(&fake, &mut state, &strip(".#..", Some(SurfaceParent::Bar)));

        assert_eq!(
            sent_to(&requests, module_surface(&state)),
            expected,
            "{mode:?}"
        );
    }
}

#[test]
fn a_change_of_input_is_sent_without_a_repaint() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Paint::Subsurface, InputMode::Surface);
    show(&fake, &mut state, &strip("##..", None));
    show(&fake, &mut state, &strip(".#..", Some(SurfaceParent::Bar)));
    let (root, module) = (id(&state.bars[0].surface), module_surface(&state));
    let mut change = |mode| {
        state.bars[0].set_input(mode);
        let requests = fake.requests();
        (sent_to(&requests, root), sent_to(&requests, module))
    };

    let drawn = change(InputMode::Drawn);
    let nowhere = change(InputMode::None);
    let whole = change(InputMode::Surface);

    let painted = (
        vec![Some(vec![[0, 0, 2, 1]])],
        vec![Some(vec![[1, 0, 1, 1]])],
    );
    assert_eq!(drawn, painted);
    assert_eq!(nowhere, (vec![Some(Vec::new())], vec![Some(Vec::new())]));
    assert_eq!(whole, (vec![None], vec![None]));
}

#[test]
fn a_show_gives_back_the_region_a_hide_took_and_no_more() {
    for (mode, restored) in [
        (InputMode::Surface, vec![None]),
        (InputMode::Drawn, vec![Some(vec![[0, 0, 2, 1]])]),
        (InputMode::None, Vec::new()),
    ] {
        let fake = Fake::new();
        let mut state = with_bar(&fake, Paint::Composite, mode);
        let surface = id(&state.bars[0].surface);
        show(&fake, &mut state, &strip("##..", None));

        state.release_bar(0);
        let hidden = fake.requests();
        state.restore_bar(0);
        let shown = fake.requests();

        let emptied: &[Sent] = &[Some(Vec::new())];
        assert_eq!(sent_to(&hidden, surface), emptied, "{mode:?}");
        assert_eq!(sent_to(&shown, surface), restored, "{mode:?}");
    }
}

#[test]
fn a_popups_module_keeps_the_popups_input_whatever_the_bar_says() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Subsurface);
    let child = embed_under(&fake, &mut state, &popup_kind());
    fake.requests();
    state.bars[0].set_input(InputMode::None);

    let requests = fake.requests();

    assert_eq!(sent_to(&requests, child), Vec::<Sent>::new());
}
