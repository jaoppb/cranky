//! `xdg_activation_v1`: the token that lets another app raise its window after a click here.
use std::sync::{Mutex, PoisonError};

use cranky_events::state::notifications::ActivationToken;
use tokio::sync::oneshot;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_token_v1::{
    self, XdgActivationTokenV1,
};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

use super::state::WaylandState;

delegate_noop!(WaylandState: XdgActivationV1);

/// Where the `done` event of one token request is answered.
struct TokenAnswer(Mutex<Option<oneshot::Sender<ActivationToken>>>);

/// Asks for a token, naming the last button event and the surface under the pointer when they
/// are known. Without the global nothing is sent and the receiver fails at once.
pub(super) fn request_token(
    state: &WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
) -> oneshot::Receiver<ActivationToken> {
    let (answer, answered) = oneshot::channel();
    send_request(state, queue_handle, answer);
    answered
}

/// Sends the request whose token goes to `answer`, and returns its object; without the global
/// `answer` is dropped.
fn send_request(
    state: &WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    answer: oneshot::Sender<ActivationToken>,
) -> Option<XdgActivationTokenV1> {
    let activation = state.pointer.activation.as_ref()?;
    let answer = TokenAnswer(Mutex::new(Some(answer)));
    let token = activation.get_activation_token(queue_handle, answer);
    describe(state, &token);
    token.commit();
    Some(token)
}

/// Tells the compositor what the person last did here, which it may ask of a token.
fn describe(state: &WaylandState, token: &XdgActivationTokenV1) {
    if let (Some(serial), Some(seat)) = (state.last_button_serial, state.seat.as_ref()) {
        token.set_serial(serial.value(), seat);
    }
    if let Some(surface) = state.pointer_surface.as_ref() {
        token.set_surface(surface);
    }
}

impl Dispatch<XdgActivationTokenV1, TokenAnswer> for WaylandState {
    fn event(
        _: &mut Self,
        token: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        answer: &TokenAnswer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_activation_token_v1::Event::Done { token: issued } = event else {
            return;
        };
        let waiting = answer
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // Nobody may be waiting any more.
        let _ = waiting.map(|waiting| waiting.send(ActivationToken::new(issued)));
        token.destroy();
    }
}

#[cfg(test)]
mod tests {
    use cranky_config::domain::Paint;
    use cranky_events::core::PointerSerial;
    use tokio::sync::oneshot::error::TryRecvError;
    use wayland_client::Proxy;

    use super::*;
    use crate::adapters::wayland::tests::fixture::Fake;
    use crate::adapters::wayland::tests::fixture::wire::{self, Request};

    const GET_ACTIVATION_TOKEN: u16 = 1;
    const SET_SERIAL: u16 = 0;
    const SET_SURFACE: u16 = 2;
    const COMMIT: u16 = 3;
    const DESTROY: u16 = 4;

    /// A state with a seat and the pointer on a surface, with the global when `global` names it.
    fn pointing(fake: &Fake) -> (WaylandState, u32, u32) {
        let mut state = fake.state(Paint::Composite);
        let activation: XdgActivationV1 = fake.global(9, 1);
        let surface = fake.surface();
        let seat = fake.seat();
        let ids = (wire::id(&surface), wire::id(&seat));
        state.pointer.activation = Some(activation);
        state.seat = Some(seat);
        state.pointer_surface = Some(surface);
        fake.requests();
        (state, ids.0, ids.1)
    }

    /// The requests made on the token object the first request created, as `(opcode, args)`.
    fn on_the_token(requests: &[Request], token: u32) -> Vec<(u16, [u32; 2])> {
        requests
            .iter()
            .filter(|request| request.object == token)
            .map(|request| (request.opcode, [request.args[0], request.args[1]]))
            .collect()
    }

    #[test]
    fn test_a_token_is_asked_with_the_last_click_and_the_surface_under_the_pointer() {
        let fake = Fake::new();
        let (mut state, surface, seat) = pointing(&fake);
        state.last_button_serial = Some(PointerSerial::new(41));
        let activation = state.pointer.activation.as_ref().map(wire::id);
        let (answer, _answered) = oneshot::channel();

        let token = send_request(&state, &fake.queue_handle, answer).unwrap();

        let requests = fake.requests();
        let first = requests.first().unwrap();
        assert_eq!(Some(first.object), activation);
        assert_eq!(
            (first.opcode, first.arg),
            (GET_ACTIVATION_TOKEN, wire::id(&token))
        );
        assert_eq!(
            on_the_token(&requests, wire::id(&token)),
            [
                (SET_SERIAL, [41, seat]),
                (SET_SURFACE, [surface, 0]),
                (COMMIT, [0, 0])
            ]
        );
    }

    #[test]
    fn test_no_serial_is_named_before_the_first_click() {
        let fake = Fake::new();
        let (state, surface, _) = pointing(&fake);
        let (answer, _answered) = oneshot::channel();

        let token = send_request(&state, &fake.queue_handle, answer).unwrap();

        assert_eq!(
            on_the_token(&fake.requests(), wire::id(&token)),
            [(SET_SURFACE, [surface, 0]), (COMMIT, [0, 0])]
        );
    }

    #[test]
    fn test_done_answers_with_the_token_and_destroys_the_object() {
        let fake = Fake::new();
        let (mut state, ..) = pointing(&fake);
        let (answer, mut answered) = oneshot::channel();
        let token = send_request(&state, &fake.queue_handle, answer).unwrap();
        fake.requests();
        let done = xdg_activation_token_v1::Event::Done {
            token: "one-time".to_owned(),
        };
        let data = token.data::<TokenAnswer>().unwrap();

        <WaylandState as Dispatch<XdgActivationTokenV1, TokenAnswer>>::event(
            &mut state,
            &token,
            done,
            data,
            fake.connection(),
            &fake.queue_handle,
        );

        assert_eq!(
            answered.try_recv(),
            Ok(ActivationToken::new("one-time".into()))
        );
        assert_eq!(
            on_the_token(&fake.requests(), wire::id(&token)),
            [(DESTROY, [0, 0])]
        );
    }

    #[test]
    fn test_without_the_global_there_is_no_token_and_nothing_is_sent() {
        let fake = Fake::new();
        let state = fake.state(Paint::Composite);
        fake.requests();

        let mut answered = request_token(&state, &fake.queue_handle);

        assert_eq!(answered.try_recv(), Err(TryRecvError::Closed));
        assert_eq!(fake.requests(), []);
    }
}
