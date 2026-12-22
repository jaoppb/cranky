//! One authenticated connection: requests answered by sequence number, and a read task that
//! walks and decodes every payload and flags the server's events.
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use pulseaudio::protocol::{
    AuthParams, AuthReply, Command, CommandReply, GetSinkInfo, GetSourceInfo, MAX_VERSION, Prop,
    Props, PulseError, ServerInfo, SetClientNameReply, SinkInfo, SourceInfo, SubscriptionMask,
    TagStructReader,
};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinHandle;

use cranky_events::state::audio::{AudioDevice, AudioTarget};

use super::framing::{failed, read_frame, write_command};
use super::{mapping, walker, writes};
use crate::domain::model::Write;
use crate::ports::{AudioError, AudioSession, Defaults, Outcome};

/// How long one request after the handshake may take.
const REQUEST_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(2)
};

/// Why one request got no value.
enum RequestError {
    /// The server answered with an error.
    Refused(PulseError),
    /// The connection can no longer be used.
    Failed(AudioError),
}

impl From<RequestError> for AudioError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Refused(refusal) => failed(format!("the server refused: {refusal:?}")),
            RequestError::Failed(error) => error,
        }
    }
}

/// Run by the read task with the body of the reply, or the server's error.
type Waiter = Box<dyn FnOnce(Result<&[u8], PulseError>) + Send>;

/// The requests awaiting a reply; `None` once the connection ended.
type Pending = Arc<Mutex<Option<HashMap<u32, Waiter>>>>;

fn lock(pending: &Pending) -> MutexGuard<'_, Option<HashMap<u32, Waiter>>> {
    pending.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An authenticated connection; dropping it ends the read task and closes the socket.
pub(super) struct Connection {
    writer: OwnedWriteHalf,
    pending: Pending,
    dirty: Arc<Notify>,
    reader: JoinHandle<()>,
    seq: u32,
    version: u16,
    targets: writes::Targets,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Connection {
    /// Connects to the socket at `path` and starts the read task.
    pub(super) async fn open(path: &Path) -> Result<Self, AudioError> {
        let stream = UnixStream::connect(path).await.map_err(failed)?;
        let (read, writer) = stream.into_split();
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let dirty = Arc::new(Notify::new());
        let ending = Ending {
            pending: Arc::clone(&pending),
            dirty: Arc::clone(&dirty),
        };
        Ok(Self {
            writer,
            pending,
            dirty,
            reader: tokio::spawn(run(read, ending)),
            seq: 0,
            version: MAX_VERSION,
            targets: writes::Targets::default(),
        })
    }

    /// Authenticates with `cookie`, names the client and subscribes to device and server events.
    pub(super) async fn handshake(&mut self, cookie: Vec<u8>) -> Result<(), AudioError> {
        self.authenticate(cookie).await?;
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c"cranky");
        let _: SetClientNameReply = self.request(&Command::SetClientName(props)).await?;
        let mask = SubscriptionMask::SINK | SubscriptionMask::SOURCE | SubscriptionMask::SERVER;
        Ok(self.acknowledged(&Command::Subscribe(mask)).await?)
    }

    /// Sends `command`, whose reply carries no value.
    async fn acknowledged(&mut self, command: &Command) -> Result<(), RequestError> {
        let (sender, receiver) = oneshot::channel();
        let waiter: Waiter = Box::new(move |reply| {
            let _ = sender.send(reply.map(drop).map_err(RequestError::Refused));
        });
        self.send(command, waiter)
            .await
            .map_err(RequestError::Failed)?;
        receiver
            .await
            .map_err(|error| RequestError::Failed(failed(error)))?
    }

    async fn authenticate(&mut self, cookie: Vec<u8>) -> Result<(), AudioError> {
        let auth = Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        });
        match self.request::<AuthReply>(&auth).await {
            Ok(reply) => {
                self.version = reply.version.min(MAX_VERSION);
                Ok(())
            }
            Err(RequestError::Refused(_)) => Err(AudioError::Authentication),
            Err(RequestError::Failed(error)) => Err(error),
        }
    }

    /// Sends `command` and returns its reply, decoded by the read task.
    async fn request<T>(&mut self, command: &Command) -> Result<T, RequestError>
    where
        T: CommandReply + Send + 'static,
    {
        let version = self.version;
        let (sender, receiver) = oneshot::channel();
        let waiter: Waiter = Box::new(move |reply| {
            let decoded = reply
                .map_err(RequestError::Refused)
                .and_then(|body| decode::<T>(body, version).map_err(RequestError::Failed));
            let _ = sender.send(decoded);
        });
        self.send(command, waiter)
            .await
            .map_err(RequestError::Failed)?;
        receiver
            .await
            .map_err(|error| RequestError::Failed(failed(error)))?
    }

    /// Registers `waiter` for the reply to `command` and writes the command.
    async fn send(&mut self, command: &Command, waiter: Waiter) -> Result<(), AudioError> {
        self.seq = self.seq.wrapping_add(1);
        lock(&self.pending)
            .as_mut()
            .ok_or_else(|| failed("closed"))?
            .insert(self.seq, waiter);
        write_command(&mut self.writer, (self.seq, command)).await
    }

    /// A request that must be answered within the request timeout.
    async fn timely<T>(&mut self, command: &Command) -> Result<T, RequestError>
    where
        T: CommandReply + Send + 'static,
    {
        tokio::time::timeout(REQUEST_TIMEOUT, self.request(command))
            .await
            .map_err(|_| RequestError::Failed(AudioError::Timeout))?
    }

    async fn default_sink(&mut self, info: &ServerInfo) -> Result<Option<AudioDevice>, AudioError> {
        self.targets.forget(AudioTarget::Sink);
        let Some(name) = named(info.default_sink_name.as_ref()) else {
            return Ok(None);
        };
        let command = Command::GetSinkInfo(GetSinkInfo {
            index: None,
            name: Some(name),
        });
        let reply = lookup(self.timely::<SinkInfo>(&command).await)?;
        if let Some(info) = &reply {
            self.targets
                .remember(AudioTarget::Sink, (&info.name, &info.cvolume));
        }
        Ok(reply.as_ref().map(mapping::sink))
    }

    async fn default_source(
        &mut self,
        info: &ServerInfo,
    ) -> Result<Option<AudioDevice>, AudioError> {
        self.targets.forget(AudioTarget::Source);
        let Some(name) = named(info.default_source_name.as_ref()) else {
            return Ok(None);
        };
        let command = Command::GetSourceInfo(GetSourceInfo {
            index: None,
            name: Some(name),
        });
        let reply = lookup(self.timely::<SourceInfo>(&command).await)?;
        if let Some(info) = &reply {
            self.targets
                .remember(AudioTarget::Source, (&info.name, &info.cvolume));
        }
        Ok(reply.as_ref().and_then(mapping::source))
    }
}

/// A default name the server gave.
fn named(name: Option<&std::ffi::CString>) -> Option<std::ffi::CString> {
    name.filter(|name| !name.is_empty()).cloned()
}

/// The reply to a device lookup, where the server's error means there is no such device.
fn lookup<T>(reply: Result<T, RequestError>) -> Result<Option<T>, AudioError> {
    match reply {
        Ok(info) => Ok(Some(info)),
        Err(RequestError::Refused(_)) => Ok(None),
        Err(RequestError::Failed(error)) => Err(error),
    }
}

/// Decodes a reply body with the crate's reader.
fn decode<T: CommandReply>(body: &[u8], version: u16) -> Result<T, AudioError> {
    let mut cursor = Cursor::new(body);
    TagStructReader::new(&mut cursor, version)
        .read()
        .map_err(failed)
}

#[async_trait]
impl AudioSession for Connection {
    async fn defaults(&mut self) -> Result<Defaults, AudioError> {
        let info: ServerInfo = self.timely(&Command::GetServerInfo).await?;
        let sink = self.default_sink(&info).await?;
        let source = self.default_source(&info).await?;
        Ok((sink, source))
    }

    async fn set(&mut self, write: Write) -> Result<Outcome, AudioError> {
        let Some(command) = self.targets.command(write) else {
            return Ok(Outcome::Refused);
        };
        let answer = tokio::time::timeout(REQUEST_TIMEOUT, self.acknowledged(&command))
            .await
            .map_err(|_| AudioError::Timeout)?;
        match answer {
            Ok(()) => Ok(Outcome::Applied),
            Err(RequestError::Refused(_)) => Ok(Outcome::Refused),
            Err(RequestError::Failed(error)) => Err(error),
        }
    }

    async fn changed(&mut self) -> Result<(), AudioError> {
        self.dirty.notified().await;
        if lock(&self.pending).is_none() {
            return Err(failed("closed"));
        }
        Ok(())
    }
}

/// Fails every waiter and wakes `changed` when the read task ends, however it ends.
struct Ending {
    pending: Pending,
    dirty: Arc<Notify>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        lock(&self.pending).take();
        self.dirty.notify_one();
    }
}

/// The read task: routes frames until the socket or a frame fails.
async fn run(mut read: OwnedReadHalf, ending: Ending) {
    while let Ok(payload) = read_frame(&mut read).await {
        if route(&payload, &ending).is_none() {
            break;
        }
    }
}

/// Hands one payload to its waiter or flags an event; `None` when the payload is refused.
fn route(payload: &[u8], ending: &Ending) -> Option<()> {
    if !walker::is_well_formed(payload) {
        return None;
    }
    let mut cursor = Cursor::new(payload);
    let (seq, command) = Command::read_tag_prefixed(&mut cursor, MAX_VERSION).ok()?;
    let reply = match command {
        Command::Reply => Ok(payload.get(usize::try_from(cursor.position()).ok()?..)?),
        Command::Error(error) => Err(error),
        Command::SubscribeEvent(_) => {
            ending.dirty.notify_one();
            return Some(());
        }
        _ => return Some(()),
    };
    let waiter = lock(&ending.pending)
        .as_mut()
        .and_then(|waiters| waiters.remove(&seq));
    if let Some(waiter) = waiter {
        waiter(reply);
    }
    Some(())
}
