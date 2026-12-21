//! The control socket of a running bar: the endpoint that claims the instance, locks it and binds
//! its socket, and the server that hands each client connection to its own task.
use super::connection::{Channels, converse};
use super::error::EndpointError;
use super::paths::ControlPaths;
use crate::domain::ControlRequest;
use crate::messages::ControlEvent;
use cranky_env::domain::InstanceName;
use cranky_fs::ensure_private;
use std::fs::{self, File, OpenOptions, Permissions, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener as StdListener, UnixStream as StdStream};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UnixListener;
use tokio::net::UnixStream;
use tokio::sync::{Semaphore, broadcast, mpsc};
use tokio::task::JoinHandle;
use tracing::warn;

/// The mode of the socket and the lock file: only the user reads or writes them.
const PRIVATE_FILE_MODE: u32 = 0o600;

/// A bar's claim on its instance name: the socket it listens on, and the lock that proves it
/// owns it.
///
/// The claim is released when this is dropped, which also removes the socket. A bar that dies
/// without dropping it leaves the socket behind; the next start finds the file refusing
/// connections and replaces it.
#[derive(Debug)]
pub struct ControlEndpoint {
    listener: StdListener,
    paths: ControlPaths,
    _lock: File,
}

impl ControlEndpoint {
    /// Takes the name `instance` at `paths`, replacing a socket a crashed bar left behind.
    ///
    /// The lock file is held for as long as the endpoint lives, and the check of the old socket
    /// and the bind happen under it, so two bars starting at the same moment cannot both win:
    /// the second finds the lock taken and gives up. Must run inside the Tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns [`EndpointError::AlreadyRunning`] when a bar already owns the name, and another
    /// [`EndpointError`] when the directory, the lock or the socket cannot be set up.
    pub fn bind(paths: &ControlPaths, instance: &InstanceName) -> Result<Self, EndpointError> {
        ensure_private(paths.directory())?;
        let lock = take_lock(paths, instance)?;
        if StdStream::connect(paths.socket()).is_ok() {
            return Err(already_running(paths, instance));
        }
        remove_stale(paths)?;
        Ok(Self {
            listener: listen(paths)?,
            paths: paths.clone(),
            _lock: lock,
        })
    }

    /// The paths this endpoint listens on.
    #[must_use]
    pub const fn paths(&self) -> &ControlPaths {
        &self.paths
    }
}

impl Drop for ControlEndpoint {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.paths.socket());
    }
}

/// Opens the lock file and locks it, without waiting.
fn take_lock(paths: &ControlPaths, instance: &InstanceName) -> Result<File, EndpointError> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(PRIVATE_FILE_MODE)
        .open(paths.lock())
        .map_err(|source| lock_error(paths, source))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(already_running(paths, instance)),
        Err(TryLockError::Error(source)) => Err(lock_error(paths, source)),
    }
}

/// Removes the socket file a crashed bar left, when there is one.
fn remove_stale(paths: &ControlPaths) -> Result<(), EndpointError> {
    match fs::remove_file(paths.socket()) {
        Err(source) if source.kind() != ErrorKind::NotFound => Err(bind_error(paths, source)),
        _ => Ok(()),
    }
}

/// Binds the socket, readable and writable by the user only.
fn listen(paths: &ControlPaths) -> Result<StdListener, EndpointError> {
    let bound = StdListener::bind(paths.socket())
        .and_then(|listener| {
            fs::set_permissions(paths.socket(), Permissions::from_mode(PRIVATE_FILE_MODE))?;
            listener.set_nonblocking(true)?;
            Ok(listener)
        })
        .map_err(|source| bind_error(paths, source));
    if bound.is_err() {
        let _ = fs::remove_file(paths.socket());
    }
    bound
}

fn already_running(paths: &ControlPaths, instance: &InstanceName) -> EndpointError {
    EndpointError::AlreadyRunning {
        instance: instance.to_string(),
        path: paths.socket().to_path_buf(),
    }
}

fn lock_error(paths: &ControlPaths, source: std::io::Error) -> EndpointError {
    EndpointError::Lock {
        path: paths.lock().to_path_buf(),
        source,
    }
}

fn bind_error(paths: &ControlPaths, source: std::io::Error) -> EndpointError {
    EndpointError::Bind {
        path: paths.socket().to_path_buf(),
        source,
    }
}

/// How many clients are served at once; one more is dropped without an answer.
const MAX_CONNECTIONS: usize = 16;

/// How long to wait before accepting again after the socket failed.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

impl ControlEndpoint {
    /// Serves the socket on a task of its own, handing every valid request to `requests` and
    /// every event sent on `events` to the clients subscribed to it.
    ///
    /// The task owns the endpoint, so the socket and the lock go when the task ends or the
    /// runtime shuts down. Must run inside the Tokio runtime.
    #[must_use]
    pub fn serve(
        self,
        requests: mpsc::Sender<ControlRequest>,
        events: broadcast::Sender<ControlEvent>,
    ) -> JoinHandle<()> {
        tokio::spawn(accept_loop(self, Channels::new(requests, events)))
    }

    /// The listener, for the runtime that accepts on it; this one is a duplicate of the socket.
    pub(super) fn tokio_listener(&self) -> std::io::Result<UnixListener> {
        UnixListener::from_std(self.listener.try_clone()?)
    }
}

/// What a connection task needs: where requests go, where events come from, and the slots.
struct Clients {
    channels: Channels,
    slots: Arc<Semaphore>,
}

impl Clients {
    /// Serves `stream` on a task of its own when a slot is free, and drops it when none is.
    fn admit(&self, stream: UnixStream) {
        let Ok(slot) = Arc::clone(&self.slots).try_acquire_owned() else {
            log_too_many_clients();
            return;
        };
        tokio::spawn(converse(stream, self.channels.clone(), slot));
    }
}

/// Accepts connections for as long as the endpoint lives.
pub(super) async fn accept_loop(endpoint: ControlEndpoint, channels: Channels) {
    let listener = match endpoint.tokio_listener() {
        Ok(listener) => listener,
        Err(error) => {
            log_accept_failed(&error);
            return;
        }
    };
    let clients = Clients {
        channels,
        slots: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
    };
    loop {
        match listener.accept().await {
            Ok((stream, _address)) => clients.admit(stream),
            Err(error) => {
                log_accept_failed(&error);
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
            }
        }
    }
}

/// Logs that accepting a connection failed.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_accept_failed(error: &std::io::Error) {
    warn!("control socket: accept failed: {error}");
}

/// Logs that a client was dropped because every slot was busy.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_too_many_clients() {
    warn!("control socket: too many clients at once, dropping one");
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    use cranky_test_utils::{TestHome, block_on};
    use std::os::unix::fs::MetadataExt;

    fn paths_of(home: &TestHome, name: &str) -> (ControlPaths, InstanceName) {
        let instance = InstanceName::parse(name).unwrap();
        (
            ControlPaths::new(home.xdg_runtime_dir(), &instance),
            instance,
        )
    }

    #[test]
    fn test_binding_creates_a_private_socket_in_a_private_directory() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");

            let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();

            let directory = fs::metadata(paths.directory()).unwrap();
            assert_eq!(directory.mode() & 0o777, 0o700);
            let socket = fs::metadata(paths.socket()).unwrap();
            assert_eq!(socket.mode() & 0o777, 0o600);
            assert_eq!(endpoint.paths(), &paths);
        });
    }

    #[test]
    fn test_a_second_bar_on_a_taken_name_is_refused_with_the_instance_hint() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            let _first = ControlEndpoint::bind(&paths, &instance).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            assert!(error.to_string().contains("--instance"), "{error}");
            assert!(paths.socket().exists(), "the running bar keeps its socket");
        });
    }

    #[test]
    fn test_instances_with_different_names_run_side_by_side() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (first_paths, first) = paths_of(&home, "one");
            let (second_paths, second) = paths_of(&home, "two");

            let _one = ControlEndpoint::bind(&first_paths, &first).unwrap();
            let _two = ControlEndpoint::bind(&second_paths, &second).unwrap();

            assert!(first_paths.socket().exists() && second_paths.socket().exists());
        });
    }

    #[test]
    fn test_a_socket_left_by_a_crashed_bar_is_replaced() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            // A bound socket whose listener is gone refuses connections, as a crash leaves it.
            drop(StdListener::bind(paths.socket()).unwrap());
            assert!(paths.socket().exists());

            let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();

            assert!(StdStream::connect(endpoint.paths().socket()).is_ok());
        });
    }

    #[test]
    fn test_a_live_listener_without_the_lock_still_counts_as_running() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            let _foreign = StdListener::bind(paths.socket()).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            assert!(paths.socket().exists(), "a live socket is never removed");
        });
    }

    #[test]
    fn test_dropping_the_endpoint_frees_the_name() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");

            drop(ControlEndpoint::bind(&paths, &instance).unwrap());

            assert!(!paths.socket().exists());
            assert!(ControlEndpoint::bind(&paths, &instance).is_ok());
        });
    }

    #[test]
    fn test_a_lock_held_by_another_starter_stops_this_one() {
        block_on(async {
            let home = TestHome::new("endpoint");
            let (paths, instance) = paths_of(&home, "dev");
            ensure_private(paths.directory()).unwrap();
            let holder = take_lock(&paths, &instance).unwrap();

            let error = ControlEndpoint::bind(&paths, &instance).unwrap_err();

            assert!(
                matches!(error, EndpointError::AlreadyRunning { .. }),
                "{error:?}"
            );
            drop(holder);
            assert!(ControlEndpoint::bind(&paths, &instance).is_ok());
        });
    }
}

#[cfg(test)]
mod server_tests {
    use super::*;
    use crate::adapters::{ClientError, ControlPaths, send};
    use crate::domain::ControlCommand;
    use crate::domain::{ErrorCode, ErrorReply, MAX_LINE_BYTES, Reply};
    use crate::instances::{Answer, ModuleInstance, ModuleRole};
    use cranky_env::domain::InstanceName;
    use cranky_test_utils::{TestHome, block_on};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const RELOAD_STYLES: &[u8] = b"{\"v\":1,\"cmd\":\"style.reload\"}\n";

    /// A bar listening for the instance `dev` under `home`, with the receiver of its requests.
    fn listening(
        home: &TestHome,
        capacity: usize,
    ) -> (ControlPaths, mpsc::Receiver<ControlRequest>, JoinHandle<()>) {
        let instance = InstanceName::parse("dev").unwrap();
        let paths = ControlPaths::new(home.xdg_runtime_dir(), &instance);
        let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();
        let (requests_tx, requests_rx) = mpsc::channel(capacity);
        let (events_tx, _events_rx) = broadcast::channel(4);
        (paths, requests_rx, endpoint.serve(requests_tx, events_tx))
    }

    /// Writes `bytes` to the socket and reads the whole answer.
    async fn exchange(paths: &ControlPaths, bytes: &[u8]) -> String {
        let mut stream = UnixStream::connect(paths.socket()).await.unwrap();
        // The bar may hang up on an oversized request before it is written out.
        let _ = stream.write_all(bytes).await;
        // Closing the writing side ends the conversation once the bar has answered.
        let _ = stream.shutdown().await;
        let mut answer = String::new();
        // A bar that drops the connection with unread input resets it: that reads as no answer.
        let _ = stream.read_to_string(&mut answer).await;
        answer
    }

    /// Asserts that the answer to `input` mentions `code`.
    async fn assert_answers(paths: &ControlPaths, input: &[u8], code: &str) {
        let answer = exchange(paths, input).await;
        assert!(answer.contains(code), "{input:?} -> {answer}");
    }

    /// Opens `count` connections that send half a request and then stay silent.
    async fn stall(paths: &ControlPaths, count: usize) -> Vec<UnixStream> {
        let mut stalled = Vec::new();
        for _ in 0..count {
            let mut stream = UnixStream::connect(paths.socket()).await.unwrap();
            stream.write_all(b"{\"v\":1").await.unwrap();
            stalled.push(stream);
        }
        stalled
    }

    /// Whether the bar answers a style reload with `ok`.
    async fn is_accepted(paths: &ControlPaths) -> bool {
        exchange(paths, RELOAD_STYLES).await == "{\"ok\":true}\n"
    }

    /// Waits until a request sits in the queue of `requests`.
    async fn wait_until_queued(requests: &mpsc::Receiver<ControlRequest>) {
        while requests.is_empty() {
            tokio::task::yield_now().await;
        }
    }

    /// Whether the bar answers a request within ten seconds, trying again as it is dropped.
    async fn serves_again(paths: &ControlPaths) -> bool {
        let mut served = false;
        for _ in 0..100 {
            served = served || accepted_or_wait(paths).await;
        }
        served
    }

    /// Whether the bar accepts a style reload now; when it does not, waits a moment.
    async fn accepted_or_wait(paths: &ControlPaths) -> bool {
        let accepted = is_accepted(paths).await;
        if !accepted {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        accepted
    }

    /// Starts an exchange on a task of its own.
    fn exchange_in_background(paths: &ControlPaths, bytes: &'static [u8]) -> JoinHandle<String> {
        let paths = paths.clone();
        tokio::spawn(async move { exchange(&paths, bytes).await })
    }

    /// Sends `command` with the blocking client, off the runtime thread the bar runs on.
    async fn send_from_client(
        paths: &ControlPaths,
        command: &ControlCommand,
    ) -> Result<(), ClientError> {
        let paths = paths.clone();
        let command = command.clone();
        tokio::task::spawn_blocking(move || send(&paths, &command))
            .await
            .unwrap()
    }

    /// Sends `command` with the blocking client and returns the bar's answer to it.
    async fn request_from_client(
        paths: &ControlPaths,
        command: &ControlCommand,
    ) -> Result<Answer, ClientError> {
        let paths = paths.clone();
        let command = command.clone();
        tokio::task::spawn_blocking(move || crate::adapters::request(&paths, &command))
            .await
            .unwrap()
    }

    /// Answers every request with `reply` until the channel closes.
    async fn answer_all(mut requests: mpsc::Receiver<ControlRequest>, reply: Reply) {
        while let Some(request) = requests.recv().await {
            let (_command, sender) = request.into_parts();
            let _ = sender.send(reply.clone());
        }
    }

    #[test]
    fn test_a_valid_request_reaches_the_bar_and_its_answer_comes_back() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, mut requests, _server) = listening(&home, 4);
            let request = b"{\"v\":1,\"cmd\":\"module.reload\",\"args\":{\"name\":\"clock\"}}\n";
            let client = exchange_in_background(&paths, request);

            let (command, reply) = requests.recv().await.unwrap().into_parts();
            reply.send(Ok(Answer::Done)).unwrap();

            let target = ControlCommand::ModuleReload(Some("clock".to_string()));
            assert_eq!(command, target);
            assert_eq!(client.await.unwrap(), "{\"ok\":true}\n");
        });
    }

    #[test]
    fn test_an_error_reply_of_the_bar_reaches_the_client() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, _server) = listening(&home, 4);
            let refusal = ErrorReply::new(ErrorCode::UnknownModule, "no module");
            tokio::spawn(answer_all(requests, Err(refusal)));

            let answer = exchange(&paths, b"{\"v\":1,\"cmd\":\"module.reload\"}\n").await;

            assert!(answer.contains("\"unknown_module\""), "{answer}");
            assert!(answer.contains("\"ok\":false"), "{answer}");
        });
    }

    #[test]
    fn test_bad_input_is_answered_without_troubling_the_bar() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, mut requests, _server) = listening(&home, 4);
            assert_answers(&paths, b"garbage\n", "bad_request").await;
            assert_answers(
                &paths,
                b"{\"v\":9,\"cmd\":\"module.reload\"}\n",
                "unsupported_version",
            )
            .await;
            assert_answers(
                &paths,
                b"{\"v\":1,\"cmd\":\"drawer.hide\"}\n",
                "unknown_command",
            )
            .await;
            assert!(requests.try_recv().is_err());
        });
    }

    #[test]
    fn test_a_request_over_the_size_limit_is_refused() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, mut requests, _server) = listening(&home, 4);
            // One byte over the limit, with the line still open: the bar reads exactly that.
            let just_over = vec![b'a'; MAX_LINE_BYTES + 1];

            let answer = exchange(&paths, &just_over).await;

            assert!(answer.contains("bad_request"), "{answer}");
            assert!(answer.contains("bytes"), "{answer}");
            // Far over the limit the bar may reset the connection before the answer lands, but it
            // never forwards the request.
            let _ = exchange(&paths, &vec![b'a'; MAX_LINE_BYTES * 4]).await;
            assert!(requests.try_recv().is_err());
        });
    }

    #[test]
    fn test_a_full_queue_answers_busy() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, _server) = listening(&home, 1);
            // Nothing answers: the first request fills the queue and waits for its answer.
            let waiting = exchange_in_background(&paths, RELOAD_STYLES);
            wait_until_queued(&requests).await;

            let answer = exchange(&paths, RELOAD_STYLES).await;

            assert!(answer.contains("\"busy\""), "{answer}");
            waiting.abort();
        });
    }

    #[test]
    fn test_a_client_that_never_finishes_its_line_frees_its_slot() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, _server) = listening(&home, 4);
            tokio::spawn(answer_all(requests, Ok(Answer::Done)));
            let _stalled = stall(&paths, MAX_CONNECTIONS).await;

            // Every slot is taken by a client that stays silent, so this one is dropped.
            let dropped = exchange(&paths, RELOAD_STYLES).await;
            assert_eq!(dropped, "");

            // Once the stalled clients time out, the bar serves again.
            let served = serves_again(&paths).await;
            assert!(served, "the slots were never freed");
        });
    }

    #[test]
    fn test_the_client_sees_the_bars_answer() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, _server) = listening(&home, 4);
            tokio::spawn(answer_all(requests, Ok(Answer::Done)));

            let sent = send_from_client(&paths, &ControlCommand::StyleReload(None)).await;

            assert!(sent.is_ok(), "{sent:?}");
        });
    }

    #[test]
    fn test_the_client_gets_the_instances_the_bar_answers_with() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, _server) = listening(&home, 4);
            let instance = ModuleInstance::new("main", "clock", ModuleRole::Root);
            let answer = Answer::Instances(vec![instance]);
            tokio::spawn(answer_all(requests, Ok(answer.clone())));

            let received = request_from_client(&paths, &ControlCommand::ModuleInstances).await;

            assert_eq!(received.unwrap(), answer);
        });
    }

    #[test]
    fn test_the_client_reports_a_rejection_and_a_missing_bar() {
        block_on(async {
            let home = TestHome::new("server");
            let (paths, requests, server) = listening(&home, 4);
            let refusal = ErrorReply::new(ErrorCode::UnknownStyle, "no such style");
            tokio::spawn(answer_all(requests, Err(refusal)));
            let command = ControlCommand::StyleReload(Some("nope".to_string()));

            let rejected = send_from_client(&paths, &command).await;
            let is_unknown_style = matches!(&rejected, Err(ClientError::Rejected(reply)) if reply.code() == "unknown_style");
            assert!(is_unknown_style, "{rejected:?}");

            // The task owns the endpoint: aborting it removes the socket.
            server.abort();
            let _ = server.await;
            let missing = send_from_client(&paths, &command).await;
            assert!(
                matches!(missing, Err(ClientError::NotListening { .. })),
                "{missing:?}"
            );
        });
    }
}
