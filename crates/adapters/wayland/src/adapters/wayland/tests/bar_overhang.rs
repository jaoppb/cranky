//! A root that draws past its bar: the surface takes the strip, and the reserved space, the
//! root's bounds, the pointer, popups and a slide go by the bar.

use super::bar_resize::{pass, with_bar};
use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::fixture::wire::{REGION_ADD, Request, SET_INPUT_REGION, id};
use crate::adapters::wayland::tests::fixture::{Fake, solid};
use cranky_config::domain::{BarConfig, BarName, BarSize, Config, Edge};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{ModuleId, MonitorId};

/// `zwlr_layer_surface_v1.{set_size,set_exclusive_zone}`.
const SET_SIZE: u16 = 0;
const SET_ZONE: u16 = 2;

/// The root's frame `size` large, `overhang` of it past the bar.
fn root_frame(size: Size, overhang: u32) -> SurfaceCommand {
    let buffer = solid(size.width(), size.height(), [1; 4]);
    let placed = PlacedBuffer::new(Position::new(0, 0), buffer);
    let frame = ModuleFrame::new(ModuleId::new(1), MonitorId::new("DP-1"), placed);
    SurfaceCommand::new(frame.with_overhang(overhang), None)
}

/// A 30px exclusive bar on `edge`, configured at its own size on an output 1000 by 800.
fn configured(fake: &Fake, edge: Edge) -> (WaylandState, Config) {
    let bar = BarConfig::named(BarName::main())
        .with_edge(edge)
        .with_size(BarSize::Pixels(30));
    let (mut state, config) = with_bar(fake, &bar);
    pass((&mut state, &config), None);
    fake.configure_bar(&mut state, Size::new(1000, 30));
    fake.requests();
    (state, config)
}

fn show(fake: &Fake, state: &mut WaylandState, command: &SurfaceCommand) -> Vec<Request> {
    handle_cmd(state, &fake.queue_handle, command).expect("frame");
    fake.requests()
}

/// The first argument of each request `opcode` sent to `object`.
fn arguments(requests: &[Request], (object, opcode): (u32, u16)) -> Vec<[u32; 4]> {
    requests
        .iter()
        .filter(|request| request.object == object && request.opcode == opcode)
        .map(|request| request.args)
        .collect()
}

/// The bounds the next render pass gives the root.
fn root_rect((state, config): (&mut WaylandState, &Config)) -> Rect {
    let sent = pass((state, config), None);
    sent[0][&MonitorId::new("DP-1")].rect()
}

#[test]
fn the_surface_grows_by_the_overhang_and_the_reserved_space_does_not() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = configured(&fake, Edge::Top);
        let layer_surface = id(&state.bars[0].layer_surface);

        let requests = show(&fake, &mut state, &root_frame(Size::new(1000, 32), 2));

        assert_eq!(
            arguments(&requests, (layer_surface, SET_SIZE)),
            [[0, 32, 0, 0]]
        );
        assert_eq!(arguments(&requests, (layer_surface, SET_ZONE))[0][0], 30);
        let bar = Rect::new(Position::new(0, 0), Size::new(1000, 30));
        assert_eq!(
            root_rect((&mut state, &config)),
            bar,
            "before the configure"
        );
        fake.configure_bar(&mut state, Size::new(1000, 32));
        assert_eq!(root_rect((&mut state, &config)), bar, "after it");
        assert_eq!(state.bars[0].geometry.requested_size(), Size::new(0, 32));
    });
}

#[test]
fn a_frame_that_reaches_no_further_than_the_last_resizes_nothing() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, _config) = configured(&fake, Edge::Top);
        let layer_surface = id(&state.bars[0].layer_surface);
        show(&fake, &mut state, &root_frame(Size::new(1000, 32), 2));

        let requests = show(&fake, &mut state, &root_frame(Size::new(1000, 32), 2));

        assert_eq!(arguments(&requests, (layer_surface, SET_SIZE)).len(), 0);
    });
}

#[test]
fn the_strip_past_a_bar_takes_no_pointer() {
    cranky_test_utils::block_on(async {
        for (edge, body) in [
            (Edge::Top, [0, 0, 1000, 30]),
            (Edge::Bottom, [0, 2, 1000, 30]),
        ] {
            let fake = Fake::new();
            let (mut state, _config) = configured(&fake, edge);
            let surface = id(&state.bars[0].surface);

            let requests = show(&fake, &mut state, &root_frame(Size::new(1000, 32), 2));

            let region = requests
                .iter()
                .find(|request| request.object == surface && request.opcode == SET_INPUT_REGION)
                .map(|request| request.arg)
                .expect("an input region");
            assert_eq!(
                arguments(&requests, (region, REGION_ADD)),
                [body],
                "{edge:?}"
            );
        }
    });
}

#[test]
fn a_bar_on_the_bottom_edge_places_its_bar_below_the_strip() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, _config) = configured(&fake, Edge::Bottom);
        show(&fake, &mut state, &root_frame(Size::new(1000, 32), 2));
        fake.configure_bar(&mut state, Size::new(1000, 32));

        let body = state.bars[0].body();

        assert_eq!(body, Rect::new(Position::new(0, 2), Size::new(1000, 30)));
    });
}
