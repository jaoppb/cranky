//! A Pulse server on a Unix socket that answers the handshake and the reads of the adapter.
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pulseaudio::protocol::{
    self, AuthReply, ChannelVolume, Command, MAX_VERSION, PulseError, ServerInfo,
    SetClientNameReply, SinkInfo, SourceInfo, Volume,
};
use tokio::io::AsyncWriteExt;
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast;
use tokio::task::{JoinHandle, JoinSet};

use super::{fake_writes, frames};
use crate::adapters::pulse::framing::{MAX_FRAME_LENGTH, read_frame};
use crate::domain::volume;

/// What the server does wrong, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Behaviour {
    /// Answers everything.
    #[default]
    Normal,
    /// Never answers the handshake.
    SilentHandshake,
    /// Refuses the authentication.
    RefusesAuthentication,
    /// Answers the handshake and nothing after it.
    SilentAfterHandshake,
    /// Sends a frame over the length bound instead of the server's description.
    OversizedFrame,
    /// Sends a frame the tag walker refuses instead of the server's description.
    MalformedFrame,
    /// Closes the connection instead of describing itself.
    Closes,
    /// Answers the sink lookup with an error.
    NoSinkEntity,
    /// Answers every change with an error, without making it.
    RefusesWrites,
    /// Never answers a change.
    IgnoresWrites,
}

#[derive(Debug)]
struct State {
    behaviour: Behaviour,
    info: ServerInfo,
    sink: SinkInfo,
    source: SourceInfo,
    cookie: Vec<u8>,
    clients: usize,
    lookups: usize,
    writes: Vec<Command>,
}

type Shared = Arc<Mutex<State>>;
type Writer = Arc<tokio::sync::Mutex<OwnedWriteHalf>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running fake server; dropping it closes every connection.
#[derive(Debug)]
pub struct FakePulse {
    state: Shared,
    events: broadcast::Sender<()>,
    accepting: JoinHandle<()>,
}

impl Drop for FakePulse {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

impl FakePulse {
    /// Listens on the socket `path`.
    ///
    /// # Errors
    ///
    /// When the socket cannot be bound.
    pub fn start(path: &Path) -> std::io::Result<Self> {
        let listener = UnixListener::bind(path)?;
        let state = Arc::new(Mutex::new(State {
            behaviour: Behaviour::Normal,
            info: frames::server_info(),
            sink: frames::sink(),
            source: frames::source(),
            cookie: Vec::new(),
            clients: 0,
            lookups: 0,
            writes: Vec::new(),
        }));
        let (events, _) = broadcast::channel(64);
        let accepting = tokio::spawn(accept(listener, Arc::clone(&state), events.clone()));
        Ok(Self {
            state,
            events,
            accepting,
        })
    }

    /// Changes how the server behaves from now on.
    pub fn behave(&self, behaviour: Behaviour) {
        lock(&self.state).behaviour = behaviour;
    }

    /// Sets the sink's volume to `percent` of its norm.
    pub fn set_sink_volume(&self, percent: u32) {
        let mut channels = ChannelVolume::empty();
        let raw = Volume::from_u32_clamped(volume::raw(percent));
        channels.push(raw);
        channels.push(raw);
        lock(&self.state).sink.cvolume = channels;
    }

    /// Makes the source the monitor of the sink.
    pub fn make_source_a_monitor(&self) {
        lock(&self.state).source.monitor_of_sink_index = Some(7);
    }

    /// Leaves both default names empty.
    pub fn forget_defaults(&self) {
        let mut state = lock(&self.state);
        state.info.default_sink_name = None;
        state.info.default_source_name = None;
    }

    /// Announces a change to every subscribed client.
    pub fn announce(&self) {
        let _ = self.events.send(());
    }

    /// The cookie the last client sent.
    #[must_use]
    pub fn cookie(&self) -> Vec<u8> {
        lock(&self.state).cookie.clone()
    }

    /// How many clients were accepted.
    #[must_use]
    pub fn clients(&self) -> usize {
        lock(&self.state).clients
    }

    /// The changes clients asked for, whether or not they were made.
    #[must_use]
    pub fn writes(&self) -> Vec<Command> {
        lock(&self.state).writes.clone()
    }

    /// How many sink and source lookups were made.
    #[must_use]
    pub fn lookups(&self) -> usize {
        lock(&self.state).lookups
    }
}

async fn accept(listener: UnixListener, state: Shared, events: broadcast::Sender<()>) {
    let mut clients = JoinSet::new();
    while let Ok((stream, _)) = listener.accept().await {
        let count = lock(&state).clients.saturating_add(1);
        lock(&state).clients = count;
        clients.spawn(serve(stream, Arc::clone(&state), events.subscribe()));
    }
}

/// Sends an event frame for every change announced.
async fn forward(mut events: broadcast::Receiver<()>, writer: Writer) {
    while events.recv().await.is_ok() {
        if writer
            .lock()
            .await
            .write_all(&frames::event())
            .await
            .is_err()
        {
            return;
        }
    }
}

/// What the server does with one request.
enum Response {
    /// Writes these bytes.
    Send(Vec<u8>),
    /// Writes these bytes and then forwards every change.
    Subscribe(Vec<u8>),
    Ignore,
    Close,
}

async fn serve(stream: UnixStream, state: Shared, events: broadcast::Receiver<()>) {
    let (mut read, writer) = stream.into_split();
    let writer: Writer = Arc::new(tokio::sync::Mutex::new(writer));
    let mut events = Some(events);
    let mut forwarding = JoinSet::new();
    while let Ok(payload) = read_frame(&mut read).await {
        let (bytes, subscribed) = match respond(&payload, &state) {
            Response::Send(bytes) => (bytes, None),
            Response::Subscribe(bytes) => (bytes, events.take()),
            Response::Ignore => continue,
            Response::Close => return,
        };
        if writer.lock().await.write_all(&bytes).await.is_err() {
            return;
        }
        if let Some(events) = subscribed {
            forwarding.spawn(forward(events, Arc::clone(&writer)));
        }
    }
}

fn respond(payload: &[u8], state: &Shared) -> Response {
    let mut cursor = Cursor::new(payload);
    let Ok((seq, command)) = Command::read_tag_prefixed(&mut cursor, MAX_VERSION) else {
        return Response::Close;
    };
    respond_to(&command, seq, &mut lock(state))
}

fn respond_to(command: &Command, seq: u32, state: &mut State) -> Response {
    if state.behaviour == Behaviour::SilentHandshake {
        return Response::Ignore;
    }
    handshake(command, seq, state).unwrap_or_else(|| answer(command, seq, state))
}

/// The response to a handshake command, `None` for any other.
fn handshake(command: &Command, seq: u32, state: &mut State) -> Option<Response> {
    Some(match command {
        Command::Auth(params) => {
            state.cookie.clone_from(&params.cookie);
            authentication(seq, state.behaviour)
        }
        Command::SetClientName(_) => {
            Response::Send(frames::reply(seq, &SetClientNameReply { client_id: 1 }))
        }
        Command::Subscribe(_) => Response::Subscribe(acknowledgement(seq)),
        _ => return None,
    })
}

fn authentication(seq: u32, behaviour: Behaviour) -> Response {
    if behaviour == Behaviour::RefusesAuthentication {
        return Response::Send(error(seq, PulseError::AccessDenied));
    }
    let reply = AuthReply {
        version: MAX_VERSION,
        use_memfd: false,
        use_shm: false,
    };
    Response::Send(frames::reply(seq, &reply))
}

fn answer(command: &Command, seq: u32, state: &mut State) -> Response {
    if state.behaviour == Behaviour::SilentAfterHandshake {
        return Response::Ignore;
    }
    match command {
        Command::GetServerInfo => describe(seq, state),
        Command::GetSinkInfo(_) => {
            state.lookups = state.lookups.saturating_add(1);
            sink_reply(seq, state)
        }
        Command::GetSourceInfo(_) => {
            state.lookups = state.lookups.saturating_add(1);
            Response::Send(frames::reply(seq, &state.source))
        }
        Command::SetSinkVolume(_)
        | Command::SetSinkMute(_)
        | Command::SetSourceVolume(_)
        | Command::SetSourceMute(_) => write(command, seq, state),
        _ => Response::Close,
    }
}

/// Makes the change and announces it, unless the server refuses or ignores changes.
fn write(command: &Command, seq: u32, state: &mut State) -> Response {
    state.writes.push(command.clone());
    match state.behaviour {
        Behaviour::IgnoresWrites => Response::Ignore,
        Behaviour::RefusesWrites => Response::Send(error(seq, fake_writes::REFUSAL)),
        _ => {
            fake_writes::apply(command, &mut state.sink, &mut state.source);
            let mut frames = acknowledgement(seq);
            frames.extend(frames::event());
            Response::Send(frames)
        }
    }
}

fn describe(seq: u32, state: &State) -> Response {
    match state.behaviour {
        Behaviour::OversizedFrame => Response::Send(header(MAX_FRAME_LENGTH.saturating_add(1))),
        Behaviour::MalformedFrame => {
            let mut frame = header(1);
            frame.push(b'Z');
            Response::Send(frame)
        }
        Behaviour::Closes => Response::Close,
        _ => Response::Send(frames::reply(seq, &state.info)),
    }
}

fn sink_reply(seq: u32, state: &State) -> Response {
    if state.behaviour == Behaviour::NoSinkEntity {
        return Response::Send(error(seq, PulseError::NoEntity));
    }
    Response::Send(frames::reply(seq, &state.sink))
}

/// A frame header announcing `length` bytes on the control channel.
fn header(length: u32) -> Vec<u8> {
    let mut frame = length.to_be_bytes().to_vec();
    frame.extend_from_slice(&u32::MAX.to_be_bytes());
    frame.extend_from_slice(&[0; 12]);
    frame
}

fn error(seq: u32, error: PulseError) -> Vec<u8> {
    let mut frame = Vec::new();
    if protocol::write_error(&mut frame, seq, &error).is_err() {
        frame.clear();
    }
    frame
}

fn acknowledgement(seq: u32) -> Vec<u8> {
    let mut frame = Vec::new();
    if protocol::write_ack_message(&mut frame, seq).is_err() {
        frame.clear();
    }
    frame
}
