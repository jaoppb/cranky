//! Turns pointer events on a module into the actions to run and the hover, press and focus
//! state to keep, per monitor.
use super::cursor::CursorTracker;
use super::scroll::ScrollCall;
use super::scroll_positions::{BoxScroll, ScrollPositions};
use super::slider_input::{SliderCall, SliderState, SliderTouch};
use crate::domain::Change;
use cranky_events::core::{PointerButton, PointerEvent, SurfaceKind};
use cranky_primitives::geometry::Position;
use cranky_primitives::{FunctionName, MonitorFocus, MonitorId};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::vdom::domain::{
    AnchorSegment, BarCommand, BarMonitors, InteractedNodes, InteractionContext, NodePath, NodeRef,
    ScriptCall, SurfaceSpace, UiAction, UiCommand,
};
use std::collections::{HashMap, HashSet};

/// Where a pointer event landed: the monitor it happened on, which keys the pointer state, and
/// the laid-out tree of the surface it hit there, which the handlers hit-test.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PointerTarget<'a> {
    monitor_id: &'a MonitorId,
    tree: &'a RenderNode,
}

impl<'a> PointerTarget<'a> {
    #[must_use]
    pub(crate) const fn new(monitor_id: &'a MonitorId, tree: &'a RenderNode) -> Self {
        Self { monitor_id, tree }
    }

    #[must_use]
    pub(crate) const fn monitor_id(&self) -> &'a MonitorId {
        self.monitor_id
    }

    #[must_use]
    pub(crate) const fn tree(&self) -> &'a RenderNode {
        self.tree
    }
}

#[derive(Debug, Default)]
pub(crate) struct PointerHandler {
    pub(crate) hovered: HashMap<MonitorId, NodeRef>,
    pub(crate) active: HashMap<MonitorId, NodeRef>,
    pub(crate) focused: HashMap<MonitorId, NodeRef>,
    /// Where the pointer last was on each surface, which a scroll event does not carry.
    pub(crate) last_positions: HashMap<(MonitorId, SurfaceKind), Position>,
    /// The slider the pointer drags on each monitor and the wheel distance sliders collected.
    pub(crate) sliders: SliderState,
    /// Where the pointer is and the cursor last asked for there.
    pub(crate) cursor: CursorTracker,
    /// Where the scrolling boxes are scrolled to.
    pub(crate) scrolls: ScrollPositions,
}

impl PointerHandler {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub(crate) fn interaction_context(
        &self,
        monitor_id: &MonitorId,
        monitor_focus: MonitorFocus,
    ) -> InteractionContext {
        InteractionContext::new(
            InteractedNodes::new(
                self.hovered.get(monitor_id).cloned(),
                self.active.get(monitor_id).cloned(),
                self.focused.get(monitor_id).cloned(),
            ),
            monitor_focus,
        )
        .with_dragged_fraction(self.sliders.dragged_fraction(monitor_id))
        .with_held_slider(self.sliders.holds().held_on(monitor_id))
    }

    /// Drops hover/active/focus state for any monitor no longer in `live`,
    /// in one call rather than three parallel `.retain()`s — a removed
    /// monitor's stale interaction state must not resurrect if its id is
    /// reused by a later hotplug.
    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        self.hovered.retain(|id, _| live.contains(id));
        self.active.retain(|id, _| live.contains(id));
        self.focused.retain(|id, _| live.contains(id));
        self.last_positions.retain(|(id, _), _| live.contains(id));
        self.sliders.retain_monitors(live);
        self.cursor.retain_monitors(live);
        self.scrolls.retain_monitors(live);
    }
}

/// Makes `target_ref` the node `slot` holds for `monitor_id`, none when it is `None`, and tells
/// whether that changed it.
pub(super) fn replace_node_ref(
    slot: &mut HashMap<MonitorId, NodeRef>,
    monitor_id: &MonitorId,
    target_ref: Option<NodeRef>,
) -> bool {
    if slot.get(monitor_id) == target_ref.as_ref() {
        return false;
    }
    if let Some(node_ref) = target_ref {
        slot.insert(monitor_id.clone(), node_ref);
    } else {
        slot.remove(monitor_id);
    }
    true
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PointerAction {
    CallFunction(ScriptCall, Option<MonitorId>),
    /// Calls the dismissal function of a popup or panel with a dismiss context for the monitor.
    DismissCall(FunctionName, MonitorId),
    /// Calls the script function of a scroll with the monitor, its axis and its amount.
    ScrollCall(ScrollCall),
    /// Calls the `on_change` function of a slider with the monitor, its value and why it changed.
    SliderCall(SliderCall),
    SendUi(UiCommand),
    /// A bar command the actor sends as its own module, with the monitors already chosen.
    SendBar(BarCommand),
}

impl PointerAction {
    /// What the actor does for `action` triggered at `pos` on `monitor_id`: a script call on that
    /// monitor, or a UI command, a tray action carrying `pos`.
    #[must_use]
    pub(crate) fn for_ui_action(action: &UiAction, monitor_id: &MonitorId, pos: Position) -> Self {
        match action {
            UiAction::ScriptCall(call) => {
                Self::CallFunction(call.clone(), Some(monitor_id.clone()))
            }
            UiAction::SystrayAction { id, action, .. } => Self::SendUi(UiCommand::SystrayAction {
                id: id.clone(),
                action: action.clone(),
                pos: Some(pos),
                monitor: monitor_id.clone(),
            }),
            UiAction::SystrayMenu(request) => Self::SendUi(UiCommand::SystrayMenu(*request)),
            UiAction::Exec(cmd_str) => Self::SendUi(UiCommand::Exec(cmd_str.clone())),
            UiAction::Hyprland(dispatch) => Self::SendUi(UiCommand::Hyprland(dispatch.clone())),
            UiAction::Mpris(control) => Self::SendUi(UiCommand::Mpris(control.clone())),
            UiAction::Notifications(request) => {
                Self::SendUi(UiCommand::Notifications(request.clone()))
            }
            UiAction::Bar(command) => Self::SendBar(
                command
                    .clone()
                    .or_monitors(BarMonitors::Named(vec![monitor_id.as_str().to_string()])),
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PointerOutcome {
    actions: Vec<PointerAction>,
    state_change: Change,
    box_scroll: Option<BoxScroll>,
}

impl PointerOutcome {
    #[must_use]
    pub(crate) const fn new(actions: Vec<PointerAction>, state_change: Change) -> Self {
        Self {
            actions,
            state_change,
            box_scroll: None,
        }
    }

    #[must_use]
    pub(crate) const fn empty() -> Self {
        Self {
            actions: Vec::new(),
            state_change: Change::Unchanged,
            box_scroll: None,
        }
    }

    /// An outcome that only scrolls a box.
    #[must_use]
    pub(crate) const fn scrolling(box_scroll: BoxScroll) -> Self {
        Self {
            actions: Vec::new(),
            state_change: Change::Unchanged,
            box_scroll: Some(box_scroll),
        }
    }

    /// The box the event scrolls.
    #[must_use]
    pub(crate) const fn box_scroll(&self) -> Option<&BoxScroll> {
        self.box_scroll.as_ref()
    }

    #[must_use]
    pub(crate) fn actions(&self) -> &[PointerAction] {
        &self.actions
    }

    #[must_use]
    pub(crate) const fn has_state_changed(&self) -> bool {
        self.state_change.is_changed()
    }
}

impl PointerHandler {
    pub(crate) fn handle_button_press(&mut self, target: PointerTarget<'_>, pos: Position) -> bool {
        let monitor_id = target.monitor_id();
        let hit = target.tree().hit_test(pos);
        replace_node_ref(&mut self.active, monitor_id, capture_node_ref(&hit))
    }

    pub(crate) fn handle_button_release(
        &mut self,
        target: PointerTarget<'_>,
        pos: Position,
    ) -> bool {
        let monitor_id = target.monitor_id();
        let ended_press = self.active.remove(monitor_id).is_some();

        let hit = target.tree().hit_test(pos);
        let focus_changed = replace_node_ref(&mut self.focused, monitor_id, capture_node_ref(&hit));
        ended_press || focus_changed
    }

    pub(crate) fn handle_click(
        target: PointerTarget<'_>,
        button: PointerButton,
        pos: Position,
    ) -> Vec<PointerAction> {
        let monitor_id = target.monitor_id();
        let hit = target.tree().hit_test(pos);
        hit.iter()
            .rev()
            .find_map(|node| node.on_click().and_then(|handlers| handlers.get(button)))
            .map(|cmd| PointerAction::for_ui_action(cmd, monitor_id, pos))
            .into_iter()
            .collect()
    }
}

impl PointerHandler {
    pub(crate) fn handle_pointer_motion(
        &mut self,
        target: PointerTarget<'_>,
        pos: Position,
    ) -> (Vec<PointerAction>, bool) {
        let monitor_id = target.monitor_id();
        let hit = target.tree().hit_test(pos);
        let state_changed = replace_node_ref(&mut self.hovered, monitor_id, capture_node_ref(&hit));
        let actions = hit
            .iter()
            .rev()
            .find_map(|node| node.on_hover())
            .map(|cmd| PointerAction::for_ui_action(cmd, monitor_id, pos))
            .into_iter()
            .collect();
        (actions, state_changed)
    }

    pub(crate) fn handle_pointer_leave(
        &mut self,
        monitor_id: &MonitorId,
    ) -> (Vec<PointerAction>, bool) {
        let had_hover = self.hovered.remove(monitor_id).is_some();
        let had_active = self.active.remove(monitor_id).is_some();
        let state_changed = had_hover || had_active;

        (Vec::new(), state_changed)
    }
}

impl PointerHandler {
    pub(crate) fn handle_event(
        &mut self,
        event: &PointerEvent,
        target: PointerTarget<'_>,
    ) -> PointerOutcome {
        self.track_position(target.monitor_id(), event);
        match event {
            PointerEvent::ButtonPress { button, pos, .. } => {
                self.press_outcome(SliderTouch::new(target, *pos), *button)
            }
            PointerEvent::ButtonRelease { button, pos, .. } => {
                self.release_outcome(SliderTouch::new(target, *pos), *button)
            }
            PointerEvent::Click { button, pos, .. } => {
                let actions = Self::handle_click(target, *button, *pos);
                PointerOutcome::new(actions, Change::Unchanged)
            }
            PointerEvent::PointerMotion { pos, .. } => {
                self.motion_outcome(SliderTouch::new(target, *pos))
            }
            PointerEvent::Scroll { .. } => self.scroll_outcome(event, target),
            PointerEvent::PointerLeave { .. } => self.leave_outcome(target.monitor_id()),
            PointerEvent::PointerEnter { .. } => PointerOutcome::empty(),
        }
    }

    pub(crate) fn handle_dismissal(
        event: cranky_events::core::SurfaceLifecycleEvent,
        monitor_id: &MonitorId,
    ) -> PointerOutcome {
        match event {
            cranky_events::core::SurfaceLifecycleEvent::PopupDismissed => PointerOutcome::new(
                vec![PointerAction::DismissCall(
                    FunctionName::new(crate::ports::POPUP_DISMISS_FUNCTION),
                    monitor_id.clone(),
                )],
                Change::Changed,
            ),
            cranky_events::core::SurfaceLifecycleEvent::PanelDismissed => PointerOutcome::new(
                vec![PointerAction::DismissCall(
                    FunctionName::new("on_panel_dismiss"),
                    monitor_id.clone(),
                )],
                Change::Changed,
            ),
        }
    }
}

/// Captures a `NodeRef` for the deepest node in a hit-test chain (root to
/// leaf, as returned by `RenderNode::hit_test`): one anchor segment per
/// keyed node on the chain, each holding the path from the previous keyed
/// node (or root), then the path from the last keyed node down to the leaf.
///
/// Using only the leaf (e.g. an unkeyed text label inside a keyed list
/// item) would strand the interaction on that item's key entirely, and
/// anchoring at the keyed ancestor alone would drop the leaf's own
/// identity. See `NodeRef` for why unkeyed levels are kept positionally
/// rather than skipped.
#[must_use]
pub(super) fn capture_node_ref(hit: &[&RenderNode]) -> Option<NodeRef> {
    let leaf = hit.last()?;
    // Every node on a hit chain belongs to the same tree, so the leaf's
    // surface is the whole chain's surface.
    let surface = leaf.path().surface();

    let mut anchor = Vec::new();
    let mut anchored_len = 0;
    for node in hit {
        if let Some(key) = node.node_key() {
            let path = node.path().as_slice();
            anchor.push(AnchorSegment::new(
                suffix_from(surface, path, anchored_len),
                key.clone(),
            ));
            anchored_len = path.len();
        }
    }

    let relative_path = suffix_from(surface, leaf.path().as_slice(), anchored_len);
    Some(NodeRef::new(anchor, relative_path))
}

fn suffix_from(surface: SurfaceSpace, path: &[usize], start: usize) -> NodePath {
    NodePath::new(surface, path.get(start..).unwrap_or_default().to_vec())
}

#[cfg(test)]
mod tests_actions {
    //! The branches of pointer handling the lifecycle tests do not reach: hover actions, leaving or
    //! pressing outside every node, tray clicks carrying the pointer position, and events the handler
    //! ignores.
    use crate::domain::pointer_handler::PointerAction;
    use crate::domain::pointer_handler::PointerHandler;
    use crate::domain::pointer_handler::PointerTarget;
    use cranky_events::core::{PointerButton, PointerEvent, ScrollAxis, ScrollDelta, SurfaceKind};
    use cranky_events::state::systray::{SystrayActionName, SystrayId};
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_primitives::{FunctionName, MonitorId};
    use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::{
        BarCommand, BarMonitors, BarVerb, ClickHandlers, NodeRef, UiAction, UiCommand,
    };

    /// A 120x30 node at (5, 2) with the given hover and click actions.
    fn tree(on_hover: Option<UiAction>, on_click: Option<ClickHandlers>) -> RenderNode {
        RenderNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(5, 2), Size::new(120, 30)),
            style: ComputedStyle::default(),
            on_click,
            on_hover,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn root_ref() -> NodeRef {
        NodeRef::new(Vec::new(), NodePath::root_in(SurfaceSpace::Bar))
    }

    fn tray(name: &str) -> UiAction {
        UiAction::SystrayAction {
            id: SystrayId::new("nm-applet"),
            action: SystrayActionName::parse_str(name),
            pos: None,
        }
    }

    fn motion(x: i32, y: i32) -> PointerEvent {
        PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(x, y),
        }
    }

    fn press(x: i32, y: i32) -> PointerEvent {
        PointerEvent::ButtonPress {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(x, y),
        }
    }

    fn release(x: i32, y: i32) -> PointerEvent {
        PointerEvent::ButtonRelease {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(x, y),
        }
    }

    #[test]
    fn hovering_a_node_runs_its_hover_action_for_this_monitor() {
        let mon = MonitorId::new("HDMI-A-1");
        let call = tree(
            Some(UiAction::ScriptCall(FunctionName::new("peek").into())),
            None,
        );
        let outcome =
            PointerHandler::new().handle_event(&motion(40, 11), PointerTarget::new(&mon, &call));
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::CallFunction(
                FunctionName::new("peek").into(),
                Some(mon.clone())
            )]
        );

        let exec = tree(Some(UiAction::Exec("notify-send hi".into())), None);
        let outcome =
            PointerHandler::new().handle_event(&motion(40, 11), PointerTarget::new(&mon, &exec));
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::SendUi(UiCommand::Exec(
                "notify-send hi".into()
            ))]
        );
    }

    #[test]
    fn a_hyprland_action_is_sent_to_the_app_with_its_argument_untouched() {
        use cranky_events::state::workspaces::HyprlandDispatch;
        let dispatch = HyprlandDispatch::ToggleSpecial("it's \"odd\"".into());
        let action = PointerAction::for_ui_action(
            &UiAction::Hyprland(dispatch.clone()),
            &MonitorId::new("DP-1"),
            Position::new(1, 2),
        );
        assert_eq!(action, PointerAction::SendUi(UiCommand::Hyprland(dispatch)));
    }

    #[test]
    fn an_mpris_action_is_sent_to_the_app_with_its_control_untouched() {
        use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
        let control = MprisControl::new(PlayerName::new("a b\""), MprisCommand::Next);
        let action = PointerAction::for_ui_action(
            &UiAction::Mpris(control.clone()),
            &MonitorId::new("DP-1"),
            Position::new(1, 2),
        );
        assert_eq!(action, PointerAction::SendUi(UiCommand::Mpris(control)));

        let seek = MprisCommand::Seek(MprisNumber::new(-10.5));
        let control = MprisControl::new(PlayerName::new("spotify"), seek);
        let action = PointerAction::for_ui_action(
            &UiAction::Mpris(control.clone()),
            &MonitorId::new("DP-1"),
            Position::new(1, 2),
        );
        assert_eq!(action, PointerAction::SendUi(UiCommand::Mpris(control)));
    }

    #[test]
    fn a_notifications_action_is_sent_to_the_app_with_its_request() {
        use cranky_events::state::notifications::{Invocation, NotificationRequest};
        let invoke = NotificationRequest::Invoke(Invocation::new(7, "reply".into()));
        for request in [NotificationRequest::Dismiss(7), invoke] {
            let action = PointerAction::for_ui_action(
                &UiAction::Notifications(request.clone()),
                &MonitorId::new("DP-1"),
                Position::new(1, 2),
            );
            assert_eq!(
                action,
                PointerAction::SendUi(UiCommand::Notifications(request))
            );
        }
    }

    #[test]
    fn a_bar_action_acts_on_the_clicked_monitor_unless_it_names_others() {
        let mon = MonitorId::new("HDMI-A-1");
        let bare = BarCommand::new(BarVerb::Toggle, "quick".into(), None);
        let tree_bare = tree(Some(UiAction::Bar(bare.clone())), None);
        let outcome = PointerHandler::new()
            .handle_event(&motion(40, 11), PointerTarget::new(&mon, &tree_bare));
        let clicked = bare.or_monitors(BarMonitors::Named(vec!["HDMI-A-1".into()]));
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::SendBar(clicked)]
        );

        let all = BarCommand::new(BarVerb::Show, "quick".into(), Some(BarMonitors::All));
        let tree_all = tree(Some(UiAction::Bar(all.clone())), None);
        let outcome = PointerHandler::new()
            .handle_event(&motion(40, 11), PointerTarget::new(&mon, &tree_all));
        assert_eq!(outcome.into_actions(), vec![PointerAction::SendBar(all)]);
    }

    /// The tray action `name` of nm-applet, sent with the pointer at `pos`.
    fn tray_sent(name: &str, pos: Position) -> PointerAction {
        PointerAction::SendUi(UiCommand::SystrayAction {
            monitor: MonitorId::new("DP-1"),
            id: SystrayId::new("nm-applet"),
            action: SystrayActionName::parse_str(name),
            pos: Some(pos),
        })
    }

    #[test]
    fn a_menu_action_asks_the_app_of_the_open_menu() {
        use cranky_events::state::systray::MenuRequest;
        let action = UiAction::SystrayMenu(MenuRequest::Close);
        let monitor = MonitorId::new("DP-1");
        let done = PointerAction::for_ui_action(&action, &monitor, Position::new(1, 2));
        let command = UiCommand::SystrayMenu(MenuRequest::Close);
        assert_eq!(done, PointerAction::SendUi(command));
    }

    /// A tray action is sent with the pointer position of the event, not the one in the script.
    #[test]
    fn tray_hover_and_click_carry_the_pointer_position() {
        let mon = MonitorId::new("DP-1");
        let hover = tree(Some(tray("Activate")), None);
        let outcome =
            PointerHandler::new().handle_event(&motion(40, 11), PointerTarget::new(&mon, &hover));
        assert_eq!(
            outcome.into_actions(),
            vec![tray_sent("Activate", Position::new(40, 11))]
        );

        let click = tree(None, Some(ClickHandlers::from_single(tray("ContextMenu"))));
        let right_click = PointerEvent::Click {
            surface: SurfaceKind::Bar,
            button: PointerButton::Right,
            pos: Position::new(73, 19),
        };
        let outcome =
            PointerHandler::new().handle_event(&right_click, PointerTarget::new(&mon, &click));
        assert_eq!(
            outcome.into_actions(),
            vec![tray_sent("ContextMenu", Position::new(73, 19))]
        );
    }

    #[test]
    fn moving_off_every_node_clears_the_hover_of_that_monitor_only() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let other = MonitorId::new("HDMI-A-1");
        let node = tree(None, None);
        let _ = handler.handle_event(&motion(40, 11), PointerTarget::new(&mon, &node));
        let _ = handler.handle_event(&motion(40, 11), PointerTarget::new(&other, &node));

        let outcome = handler.handle_event(&motion(300, 11), PointerTarget::new(&mon, &node));
        assert!(outcome.has_state_changed());
        assert_eq!(outcome.into_actions(), vec![]);
        assert_eq!(handler.hovered_node(&mon), None);
        assert_eq!(handler.hovered_node(&other), Some(&root_ref()));
    }

    #[test]
    fn pressing_outside_every_node_clears_the_press_once() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let node = tree(None, None);
        let mut changed = |event: PointerEvent| {
            handler
                .handle_event(&event, PointerTarget::new(&mon, &node))
                .has_state_changed()
        };
        assert!(changed(press(40, 11)));
        assert!(!changed(press(41, 12)));
        assert!(changed(press(2, 40)));
        assert!(!changed(press(2, 40)));
        assert_eq!(handler.active_node(&mon), None);
    }

    #[test]
    fn releasing_outside_every_node_drops_the_focus() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let node = tree(None, None);
        let mut changed = |event: PointerEvent| {
            handler
                .handle_event(&event, PointerTarget::new(&mon, &node))
                .has_state_changed()
        };
        assert!(changed(release(40, 11)));
        assert!(!changed(release(41, 12)));
        assert!(changed(release(2, 40)));
        assert_eq!(handler.focused_node(&mon), None);
    }

    #[test]
    fn enter_and_scroll_events_do_nothing() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let node = tree(Some(tray("Activate")), None);
        let enter = PointerEvent::PointerEnter {
            pos: Position::new(0, 0),
            surface: SurfaceKind::Bar,
        };
        let scroll = PointerEvent::Scroll {
            surface: SurfaceKind::Bar,
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(-1.0),
            source: cranky_events::core::ScrollSource::Wheel,
        };
        for event in [enter, scroll] {
            let outcome = handler.handle_event(&event, PointerTarget::new(&mon, &node));
            assert!(!outcome.has_state_changed());
            assert_eq!(outcome.into_actions(), vec![]);
        }
        assert_eq!(handler.hovered_node(&mon), None);
    }
}

#[cfg(test)]
mod tests_click {
    use crate::domain::pointer_handler::PointerAction;
    use crate::domain::pointer_handler::PointerHandler;
    use crate::domain::pointer_handler::PointerTarget;
    use cranky_events::core::{PointerButton, PointerEvent, SurfaceKind};
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_primitives::{FunctionName, MonitorId};
    use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::{ClickHandlers, UiAction, UiCommand};

    fn make_test_tree(on_click: Option<ClickHandlers>) -> RenderNode {
        RenderNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(0, 0), Size::new(100, 100)),
            style: ComputedStyle::default(),
            on_click,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// A click at (10, 10) on the bar with `button`.
    fn click(button: PointerButton) -> PointerEvent {
        PointerEvent::Click {
            surface: SurfaceKind::Bar,
            button,
            pos: Position::new(10, 10),
        }
    }

    fn exec(command: &str) -> PointerAction {
        PointerAction::SendUi(UiCommand::Exec(command.into()))
    }

    #[test]
    fn test_click_hit_returns_send_command_single_shorthand() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let tree = make_test_tree(Some(ClickHandlers::from_single(UiAction::Exec(
            "render".into(),
        ))));

        // Left click
        let outcome =
            handler.handle_event(&click(PointerButton::Left), PointerTarget::new(&mon, &tree));
        assert_eq!(outcome.actions().len(), 1);
        assert_eq!(outcome.actions()[0], exec("render"));

        // Right click also triggers on single action shorthand
        let outcome_right = handler.handle_event(
            &click(PointerButton::Right),
            PointerTarget::new(&mon, &tree),
        );
        assert_eq!(outcome_right.actions().len(), 1);
        assert_eq!(outcome_right.actions()[0], exec("render"));
    }

    #[test]
    fn test_click_hit_returns_distinct_button_actions() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let mut handlers = ClickHandlers::new();
        handlers.insert(PointerButton::Left, UiAction::Exec("left_clicked".into()));
        handlers.insert(PointerButton::Right, UiAction::Exec("right_clicked".into()));
        handlers.insert(PointerButton::Side, UiAction::Exec("side_clicked".into()));

        let tree = make_test_tree(Some(handlers));

        let outcome_left =
            handler.handle_event(&click(PointerButton::Left), PointerTarget::new(&mon, &tree));
        assert_eq!(outcome_left.into_actions(), vec![exec("left_clicked")]);

        let outcome_right = handler.handle_event(
            &click(PointerButton::Right),
            PointerTarget::new(&mon, &tree),
        );
        assert_eq!(outcome_right.into_actions(), vec![exec("right_clicked")]);
    }

    #[test]
    fn test_click_script_call_returns_call_function() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let func_name = FunctionName::new("toggle_menu");
        let tree = make_test_tree(Some(ClickHandlers::from_single(UiAction::ScriptCall(
            func_name.clone().into(),
        ))));

        let outcome =
            handler.handle_event(&click(PointerButton::Left), PointerTarget::new(&mon, &tree));

        assert_eq!(outcome.actions().len(), 1);
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::CallFunction(func_name.into(), Some(mon))]
        );
    }
}

#[cfg(test)]
mod tests_interaction {
    use crate::domain::pointer_handler::PointerHandler;
    use crate::domain::pointer_handler::PointerTarget;
    use crate::domain::pointer_handler::{PointerAction, PointerOutcome};
    use cranky_events::core::{PointerButton, PointerEvent, SurfaceKind};
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_primitives::{FunctionName, MonitorFocus, MonitorId};
    use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::NodeRef;

    fn make_test_tree() -> RenderNode {
        RenderNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(0, 0), Size::new(100, 100)),
            style: ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn root_ref() -> NodeRef {
        NodeRef::new(Vec::new(), NodePath::root_in(SurfaceSpace::Bar))
    }

    fn motion(x: i32) -> PointerEvent {
        PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(x, 10),
        }
    }

    fn press() -> PointerEvent {
        PointerEvent::ButtonPress {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(10, 10),
        }
    }

    /// Handles `event` on DP-1's test tree and tells whether the pointer state changed.
    fn changed(handler: &mut PointerHandler, event: &PointerEvent) -> bool {
        let mon = MonitorId::new("DP-1");
        let tree = make_test_tree();
        handler
            .handle_event(event, PointerTarget::new(&mon, &tree))
            .has_state_changed()
    }

    /// Moving onto the node hovers it, and pressing it makes it active.
    #[test]
    fn test_interaction_state_lifecycle() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");

        assert!(changed(&mut handler, &motion(10)));
        assert_eq!(handler.hovered_node(&mon), Some(&root_ref()));

        assert!(changed(&mut handler, &press()));
        assert_eq!(handler.active_node(&mon), Some(&root_ref()));
    }

    /// Releasing the pressed node moves it from active to focused, and leaving drops the hover
    /// but keeps the focus.
    #[test]
    fn test_interaction_state_lifecycle_release_and_leave() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        changed(&mut handler, &motion(10));
        changed(&mut handler, &press());

        let release = PointerEvent::ButtonRelease {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(10, 10),
        };
        assert!(changed(&mut handler, &release));
        assert_eq!(handler.active_node(&mon), None);
        assert_eq!(handler.focused_node(&mon), Some(&root_ref()));

        let leave = PointerEvent::PointerLeave {
            surface: SurfaceKind::Bar,
        };
        assert!(changed(&mut handler, &leave));
        assert_eq!(handler.hovered_node(&mon), None);
        assert_eq!(handler.focused_node(&mon), Some(&root_ref()));
    }

    /// A release on the node that already has the focus changes the state only when it ends a
    /// press, and pressing and focusing on DP-1 leaves another monitor's state alone.
    #[test]
    fn test_release_on_the_focused_node_changes_state_only_when_it_ends_a_press() {
        let mut handler = PointerHandler::new();
        let release = PointerEvent::ButtonRelease {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(10, 10),
        };
        let events = [&release, &press(), &release, &release, &press()];
        let changes = events.map(|event| changed(&mut handler, event));
        assert_eq!(changes, [true, true, true, false, true]);

        let monitors = [MonitorId::new("DP-1"), MonitorId::new("HDMI-A-1")];
        let states = monitors
            .each_ref()
            .map(|id| (handler.active_node(id), handler.focused_node(id)));
        let root = root_ref();
        assert_eq!(states, [(Some(&root), Some(&root)), (None, None)]);
    }

    /// A click runs actions but never changes hover, active or focus state,
    /// and moving within the node already hovered changes nothing either.
    #[test]
    fn test_click_and_motion_within_the_hovered_node_leave_state_unchanged() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");

        assert!(changed(&mut handler, &motion(10)));
        assert!(!changed(&mut handler, &motion(20)));

        let click = PointerEvent::Click {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(10, 10),
        };
        assert!(!changed(&mut handler, &click));
        assert_eq!(handler.hovered_node(&mon), Some(&root_ref()));
    }

    /// Each of the three node slots of the interaction context reads its own
    /// map: a node pressed (A), another focused (B) and a third hovered (C)
    /// land in `active`, `focused` and `hovered` respectively.
    #[test]
    fn test_interaction_context_maps_hovered_active_and_focused_to_their_own_slots() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let root = NodePath::root_in(SurfaceSpace::Bar);
        let pressed = NodeRef::new(Vec::new(), root.child(0));
        let focused = NodeRef::new(Vec::new(), root.child(1));
        let hovered = NodeRef::new(Vec::new(), root.child(2));
        handler.active.insert(mon.clone(), pressed.clone());
        handler.focused.insert(mon.clone(), focused.clone());
        handler.hovered.insert(mon.clone(), hovered.clone());

        let context = handler.interaction_context(&mon, MonitorFocus::Focused);

        assert_eq!(context.active(), Some(&pressed));
        assert_eq!(context.focused(), Some(&focused));
        assert_eq!(context.hovered(), Some(&hovered));
    }

    /// The interaction context carries this monitor's hovered, pressed and
    /// focused nodes, and whether the monitor itself has focus, as given.
    #[test]
    fn test_interaction_context_carries_the_monitor_focus_as_given() {
        let mut handler = PointerHandler::new();
        let mon = MonitorId::new("DP-1");
        let other = MonitorId::new("HDMI-A-1");
        let _ = handler.handle_event(
            &PointerEvent::PointerMotion {
                surface: SurfaceKind::Bar,
                pos: Position::new(10, 10),
            },
            PointerTarget::new(&mon, &make_test_tree()),
        );

        let focused = handler.interaction_context(&mon, MonitorFocus::Focused);
        assert_eq!(focused.monitor_focus(), MonitorFocus::Focused);
        assert_eq!(focused.hovered(), Some(&root_ref()));
        assert_eq!(focused.active(), None);
        assert_eq!(focused.focused(), None);

        let unfocused = handler.interaction_context(&other, MonitorFocus::Unfocused);
        assert_eq!(unfocused.monitor_focus(), MonitorFocus::Unfocused);
        assert_eq!(unfocused.hovered(), None);
    }

    #[test]
    fn test_popup_dismissed_event() {
        let mon = MonitorId::new("DP-1");

        let outcome = PointerHandler::handle_dismissal(
            cranky_events::core::SurfaceLifecycleEvent::PopupDismissed,
            &mon,
        );
        assert!(outcome.has_state_changed());
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::DismissCall(
                FunctionName::new("on_popup_dismiss"),
                mon
            )]
        );
    }

    #[test]
    fn test_panel_dismissed_event() {
        let mon = MonitorId::new("DP-1");

        let outcome = PointerHandler::handle_dismissal(
            cranky_events::core::SurfaceLifecycleEvent::PanelDismissed,
            &mon,
        );
        assert!(outcome.has_state_changed());
        assert_eq!(
            outcome.into_actions(),
            vec![PointerAction::DismissCall(
                FunctionName::new("on_panel_dismiss"),
                mon
            )]
        );
    }

    #[test]
    fn test_pointer_outcome_methods() {
        let empty = PointerOutcome::empty();
        assert_eq!(empty.actions(), []);
        assert!(!empty.has_state_changed());
        assert_eq!(empty.into_actions(), Vec::<PointerAction>::new());
    }

    /// Merge seam: `retain_monitors` must drop a dead monitor's hover/active/
    /// focus state but leave a live monitor's alone, otherwise a reused
    /// monitor id after a hotplug would resurrect stale interaction state.
    #[test]
    fn test_retain_monitors_drops_state_for_dead_monitor_only() {
        let mut handler = PointerHandler::new();
        let dead = MonitorId::new("HDMI-A-1");
        let live = MonitorId::new("eDP-1");
        let tree = make_test_tree();

        for mon in [&dead, &live] {
            let _ = handler.handle_event(
                &PointerEvent::PointerMotion {
                    surface: SurfaceKind::Bar,
                    pos: Position::new(10, 10),
                },
                PointerTarget::new(mon, &tree),
            );
        }
        assert!(handler.hovered_node(&dead).is_some());
        assert!(handler.hovered_node(&live).is_some());

        let mut still_live = std::collections::HashSet::new();
        still_live.insert(live.clone());
        handler.retain_monitors(&still_live);

        assert!(handler.hovered_node(&dead).is_none());
        assert!(handler.hovered_node(&live).is_some());
    }
}

#[cfg(test)]
mod tests_nested {
    //! Which node's action a click or a hover runs when the pointer is over a node and its parent:
    //! the innermost node with an action, falling back to its ancestors.
    use crate::domain::pointer_handler::PointerAction;
    use crate::domain::pointer_handler::PointerHandler;
    use crate::domain::pointer_handler::PointerTarget;
    use cranky_events::core::{PointerButton, PointerEvent, SurfaceKind};
    use cranky_primitives::MonitorId;
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::{ClickHandlers, UiAction, UiCommand};

    /// What a node runs when hovered, and when clicked with any button.
    type Actions = (Option<&'static str>, Option<&'static str>);

    fn exec(command: &str) -> UiAction {
        UiAction::Exec(command.into())
    }

    fn sent(command: &str) -> PointerAction {
        PointerAction::SendUi(UiCommand::Exec(command.into()))
    }

    /// A 100x30 bar running `parent` that holds, at (10, 0), a 20x20 child running `child`.
    fn bar(parent: Actions, child: Actions) -> RenderNode {
        let (child_hover, child_click) = child;
        let inner = RenderNode::Rect {
            path: NodePath::new(SurfaceSpace::Bar, vec![0]),
            node_key: None,
            rect: Rect::new(Position::new(10, 0), Size::new(20, 20)),
            style: ComputedStyle::default(),
            on_click: child_click.map(|command| ClickHandlers::from_single(exec(command))),
            on_hover: child_hover.map(exec),
            tooltip: None,
            popup: None,
            panel: None,
        };
        let (parent_hover, parent_click) = parent;
        RenderNode::Flex {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(0, 0), Size::new(100, 30)),
            children: vec![inner],
            style: ComputedStyle::default(),
            on_click: parent_click.map(|command| ClickHandlers::from_single(exec(command))),
            on_hover: parent_hover.map(exec),
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// A left click over the child.
    fn click_child(tree: &RenderNode) -> Vec<PointerAction> {
        let event = PointerEvent::Click {
            surface: SurfaceKind::Bar,
            button: PointerButton::Left,
            pos: Position::new(15, 5),
        };
        let mon = MonitorId::new("DP-1");
        PointerHandler::new()
            .handle_event(&event, PointerTarget::new(&mon, tree))
            .into_actions()
    }

    /// Moves over the child with `handler`, and returns the actions and whether the state changed.
    fn hover_child(handler: &mut PointerHandler, tree: &RenderNode) -> (Vec<PointerAction>, bool) {
        let event = PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(15, 5),
        };
        let mon = MonitorId::new("DP-1");
        let outcome = handler.handle_event(&event, PointerTarget::new(&mon, tree));
        let changed = outcome.has_state_changed();
        (outcome.into_actions(), changed)
    }

    #[test]
    fn a_click_runs_the_innermost_handler_and_falls_back_to_the_parent() {
        let both = bar((None, Some("parent")), (None, Some("child")));
        assert_eq!(click_child(&both), vec![sent("child")]);

        let parent_only = bar((None, Some("parent")), (None, None));
        assert_eq!(click_child(&parent_only), vec![sent("parent")]);
    }

    #[test]
    fn a_hover_runs_the_innermost_action_and_falls_back_to_the_parent() {
        let both = bar((Some("parent"), None), (Some("child"), None));
        assert_eq!(
            hover_child(&mut PointerHandler::new(), &both).0,
            vec![sent("child")]
        );

        let parent_only = bar((Some("parent"), None), (None, None));
        assert_eq!(
            hover_child(&mut PointerHandler::new(), &parent_only).0,
            vec![sent("parent")]
        );
    }

    /// Moving again over the node already hovered changes no state but runs its action again.
    #[test]
    fn a_hover_action_runs_on_every_motion_over_the_same_node() {
        let tree = bar((None, None), (Some("child"), None));
        let mut handler = PointerHandler::new();
        assert_eq!(
            hover_child(&mut handler, &tree),
            (vec![sent("child")], true)
        );
        assert_eq!(
            hover_child(&mut handler, &tree),
            (vec![sent("child")], false)
        );
    }
}

#[cfg(test)]
mod tests_hit_ref {
    use crate::domain::pointer_handler::capture_node_ref;
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_render::layout_engine::domain::RenderNode;
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::NodeKey;
    use cranky_render::vdom::domain::{AnchorSegment, NodePath, SurfaceSpace};

    fn node(path: &[usize], key: Option<&str>, children: Vec<RenderNode>) -> RenderNode {
        RenderNode::Flex {
            path: NodePath::new(SurfaceSpace::Bar, path.to_vec()),
            node_key: key.map(|name| NodeKey::new(name).unwrap()),
            rect: Rect::new(Position::new(0, 0), Size::new(100, 10)),
            children,
            style: ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// `node`, moved right to `x`.
    fn at_x(mut node: RenderNode, x: i32) -> RenderNode {
        if let RenderNode::Flex { rect, .. } = &mut node {
            *rect = Rect::new(Position::new(x, 0), *rect.size());
        }
        node
    }

    #[test]
    fn test_capture_keeps_unkeyed_wrapper_position_in_anchor() {
        // root -> [list A (unkeyed) -> item "1", list B (unkeyed) -> item "1"]
        let list_a = node(&[0], None, vec![node(&[0, 0], Some("1"), vec![])]);
        let item_b = at_x(node(&[1, 0], Some("1"), vec![]), 100);
        let list_b = at_x(node(&[1], None, vec![item_b]), 100);
        let mut root = node(&[], None, vec![list_a, list_b]);
        if let RenderNode::Flex { rect, .. } = &mut root {
            *rect = Rect::new(Position::new(0, 0), Size::new(200, 10));
        }

        let hit = root.hit_test(Position::new(150, 5));
        let captured = capture_node_ref(&hit).unwrap();

        assert_eq!(
            captured.anchor(),
            &[AnchorSegment::new(
                NodePath::new(SurfaceSpace::Bar, vec![1, 0]),
                NodeKey::new("1").unwrap()
            )]
        );
        assert!(captured.relative_path().is_root());
    }

    #[test]
    fn test_capture_splits_nested_keyed_levels_and_leaf_path() {
        // root -> outer "row" -> unkeyed wrapper -> item "b" -> unkeyed label
        let label = node(&[0, 0, 0, 0], None, vec![]);
        let item = node(&[0, 0, 0], Some("b"), vec![label]);
        let wrapper = node(&[0, 0], None, vec![item]);
        let row = node(&[0], Some("row"), vec![wrapper]);
        let root = node(&[], None, vec![row]);

        let hit = root.hit_test(Position::new(5, 5));
        let captured = capture_node_ref(&hit).unwrap();

        assert_eq!(
            captured.anchor(),
            &[
                AnchorSegment::new(
                    NodePath::new(SurfaceSpace::Bar, vec![0]),
                    NodeKey::new("row").unwrap()
                ),
                AnchorSegment::new(
                    NodePath::new(SurfaceSpace::Bar, vec![0, 0]),
                    NodeKey::new("b").unwrap()
                ),
            ]
        );
        assert_eq!(captured.relative_path().as_slice(), &[0]);
    }

    #[test]
    fn test_capture_without_keys_uses_absolute_leaf_path() {
        let root = node(&[], None, vec![node(&[0], None, vec![])]);

        let hit = root.hit_test(Position::new(5, 5));
        let captured = capture_node_ref(&hit).unwrap();

        assert_eq!(captured.anchor(), []);
        assert_eq!(captured.relative_path().as_slice(), &[0]);
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl PointerHandler {
        #[must_use]
        pub(crate) fn hovered_node(&self, monitor_id: &MonitorId) -> Option<&NodeRef> {
            self.hovered.get(monitor_id)
        }

        #[must_use]
        pub(crate) fn active_node(&self, monitor_id: &MonitorId) -> Option<&NodeRef> {
            self.active.get(monitor_id)
        }

        #[must_use]
        pub(crate) fn focused_node(&self, monitor_id: &MonitorId) -> Option<&NodeRef> {
            self.focused.get(monitor_id)
        }
    }

    impl PointerOutcome {
        #[must_use]
        pub(crate) fn into_actions(self) -> Vec<PointerAction> {
            self.actions
        }
    }
}
