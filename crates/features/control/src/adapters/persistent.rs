use super::error::ClientError;
use super::paths::ControlPaths;
use crate::domain::{ControlCommand, MAX_LINE_BYTES, decode_reply};
use crate::instances::Answer;
use crate::messages::{Event, decode_event, encode_request_with_id, encode_subscribe};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// How long the bar gets to answer a request before the client gives up.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// A connection to a running bar that stays open: any number of requests, each answered by the
/// reply that echoes its `id`, and the events of the topics it subscribed to.
///
/// Events that arrive while a request waits for its reply are kept, in order, for
/// [`PersistentClient::next_event`]. A request that times out leaves the connection in an unknown
/// state, so open a new one.
#[derive(Debug)]
pub struct PersistentClient {
    path: std::path::PathBuf,
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    next_id: u64,
    events: VecDeque<Event>,
}

impl PersistentClient {
    /// Connects to the bar listening at `paths`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotListening`] when no bar listens on the socket and
    /// [`ClientError::Conversation`] when the connection fails otherwise.
    pub fn connect(paths: &ControlPaths) -> Result<Self, ClientError> {
        let path = paths.socket().to_path_buf();
        let conversation = |source| ClientError::Conversation {
            path: paths.socket().to_path_buf(),
            source,
        };
        let stream = UnixStream::connect(&path).map_err(|source| match source.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
                ClientError::NotListening { path: path.clone() }
            }
            _ => conversation(source),
        })?;
        let writer = stream.try_clone().map_err(conversation)?;
        writer
            .set_write_timeout(Some(REPLY_TIMEOUT))
            .map_err(conversation)?;
        Ok(Self {
            path,
            reader: BufReader::new(stream),
            writer,
            next_id: 1,
            events: VecDeque::new(),
        })
    }

    /// Sends `command` and waits for the reply that carries its `id`; like [`super::request`],
    /// but on the open connection.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::Rejected`] when the bar refuses the command, and another
    /// [`ClientError`] when the conversation fails or the bar closes the connection.
    pub fn request(&mut self, command: &ControlCommand) -> Result<Answer, ClientError> {
        let id = self.take_id();
        self.exchange(&encode_request_with_id(command, id), id)
    }

    /// Subscribes to the events of `topics`; from the reply on, [`Self::next_event`] hears them.
    ///
    /// # Errors
    ///
    /// The same as [`Self::request`]; an unknown topic is [`ClientError::Rejected`].
    pub fn subscribe(&mut self, topics: &[String]) -> Result<(), ClientError> {
        let id = self.take_id();
        self.exchange(&encode_subscribe(topics, id), id)
            .map(|_answer| ())
    }

    /// The next event, waiting for it as long as it takes.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::Closed`] when the bar closes the connection, which it also does to
    /// a subscriber that falls too far behind, and another [`ClientError`] when the conversation
    /// fails.
    pub fn next_event(&mut self) -> Result<Event, ClientError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        self.set_read_timeout(None)?;
        let line = self.read_line()?;
        decode_event(&line).ok_or_else(|| self.bad_reply())
    }

    const fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Writes `line` and reads until the reply to request `id`, keeping the events on the way.
    fn exchange(&mut self, line: &str, id: u64) -> Result<Answer, ClientError> {
        self.set_read_timeout(Some(REPLY_TIMEOUT))?;
        self.writer
            .write_all(line.as_bytes())
            .map_err(|source| self.conversation(source))?;
        let bytes = self.read_reply_line()?;
        self.answer_to(&bytes, id)
    }

    /// The next line that is not an event, keeping the events read on the way.
    fn read_reply_line(&mut self) -> Result<Vec<u8>, ClientError> {
        loop {
            let bytes = self.read_line()?;
            match decode_event(&bytes) {
                Some(event) => self.events.push_back(event),
                None => return Ok(bytes),
            }
        }
    }

    /// The reply in `bytes`, which must echo `id`.
    fn answer_to(&self, bytes: &[u8], id: u64) -> Result<Answer, ClientError> {
        let echoed = serde_json::from_slice::<Value>(bytes)
            .ok()
            .and_then(|value| value.get("id").and_then(Value::as_u64));
        if echoed != Some(id) {
            return Err(self.bad_reply());
        }
        match decode_reply(bytes) {
            Some(Ok(answer)) => Ok(answer),
            Some(Err(reply)) => Err(ClientError::Rejected(reply)),
            None => Err(self.bad_reply()),
        }
    }

    /// The next line, read up to the size limit; the bar closing the connection is an error.
    fn read_line(&mut self) -> Result<Vec<u8>, ClientError> {
        let limit = u64::try_from(MAX_LINE_BYTES).unwrap_or(u64::MAX);
        let mut line = Vec::new();
        let read = (&mut self.reader)
            .take(limit)
            .read_until(b'\n', &mut line)
            .map_err(|source| self.conversation(source))?;
        if read == 0 {
            return Err(ClientError::Closed {
                path: self.path.clone(),
            });
        }
        if line.last() != Some(&b'\n') {
            return Err(self.bad_reply());
        }
        Ok(line)
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<(), ClientError> {
        self.writer
            .set_read_timeout(timeout)
            .map_err(|source| self.conversation(source))
    }

    fn conversation(&self, source: std::io::Error) -> ClientError {
        ClientError::Conversation {
            path: self.path.clone(),
            source,
        }
    }

    fn bad_reply(&self) -> ClientError {
        ClientError::BadReply {
            path: self.path.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BarSelector, BarVerb, ControlRequest, ErrorCode, ErrorReply, Reply};
    use crate::messages::{ControlEvent, Topic};
    use cranky_env::domain::InstanceName;
    use cranky_test_utils::{TestHome, block_on};
    use tokio::sync::{broadcast, mpsc};

    /// A bar answering every command `ok` (a `module.instances` query with no instances, a
    /// `style.reload` of an unknown name with an error), and the sender of its events.
    struct Bar {
        paths: ControlPaths,
        events: broadcast::Sender<ControlEvent>,
        _tasks: Vec<tokio::task::JoinHandle<()>>,
    }

    /// `ok`, except for a style reload, which names a style no module uses.
    fn verdict(command: &ControlCommand) -> Reply {
        match command {
            ControlCommand::StyleReload(Some(_)) => {
                Err(ErrorReply::new(ErrorCode::UnknownStyle, "no such style"))
            }
            _ => Ok(Answer::Done),
        }
    }

    /// Answers every command as `verdict` says.
    async fn answer_all(mut requests: mpsc::Receiver<ControlRequest>) {
        while let Some(request) = requests.recv().await {
            let (command, sender) = request.into_parts();
            let _ = sender.send(verdict(&command));
        }
    }

    fn start(home: &TestHome) -> Bar {
        start_at(home.xdg_runtime_dir())
    }

    fn start_at(runtime_dir: &cranky_env::domain::XdgRuntimeDir) -> Bar {
        let instance = InstanceName::parse("dev").unwrap();
        let paths = ControlPaths::new(runtime_dir, &instance);
        let endpoint = super::super::ControlEndpoint::bind(&paths, &instance).unwrap();
        let (requests_tx, requests_rx) = mpsc::channel(8);
        let (events, _events_rx) = broadcast::channel(8);
        let server = endpoint.serve(requests_tx, events.clone());
        let answerer = tokio::spawn(answer_all(requests_rx));
        Bar {
            paths,
            events,
            _tasks: vec![server, answerer],
        }
    }

    fn hidden(bar: &str) -> ControlEvent {
        ControlEvent::BarVisibility {
            bar: bar.to_owned(),
            output: "DP-1".to_owned(),
            visible: false,
        }
    }

    /// Runs the blocking `client` on its own thread, so the bar keeps running meanwhile.
    async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        tokio::task::spawn_blocking(work).await.unwrap()
    }

    /// A bar in `home` and its paths; it must be started inside a runtime.
    fn bar_in(home: &TestHome) -> (Bar, ControlPaths) {
        let bar = start(home);
        let paths = bar.paths.clone();
        (bar, paths)
    }

    /// A client of `paths`, already subscribed to the `bar` topic.
    fn subscribed(paths: &ControlPaths) -> PersistentClient {
        let mut client = PersistentClient::connect(paths).unwrap();
        client.subscribe(&["bar".to_owned()]).unwrap();
        client
    }

    type Outcomes = (
        Result<Answer, ClientError>,
        Result<Answer, ClientError>,
        Result<Answer, ClientError>,
    );

    async fn three_requests(home: &TestHome) -> Outcomes {
        let (_bar, paths) = bar_in(home);
        blocking(move || {
            let mut client = PersistentClient::connect(&paths).unwrap();
            let first = client.request(&ControlCommand::ModuleReload(None));
            let second = client.request(&ControlCommand::StyleReload(Some("nope".to_owned())));
            let hide = ControlCommand::Bar(BarVerb::Hide, BarSelector::default());
            (first, second, client.request(&hide))
        })
        .await
    }

    async fn events_around_a_request(home: &TestHome) -> (Event, Event) {
        let (bar, paths) = bar_in(home);
        let events = bar.events.clone();
        blocking(move || {
            let mut client = subscribed(&paths);
            events.send(hidden("one")).unwrap();
            events.send(hidden("two")).unwrap();
            // The events are written before the reply, so the request reads them first.
            std::thread::sleep(Duration::from_millis(100));
            client.request(&ControlCommand::ModuleReload(None)).unwrap();
            (client.next_event().unwrap(), client.next_event().unwrap())
        })
        .await
    }

    async fn one_streamed_event(home: &TestHome) -> Event {
        let (bar, paths) = bar_in(home);
        let mut client = blocking(move || subscribed(&paths)).await;
        bar.events.send(hidden("main")).unwrap();
        blocking(move || client.next_event().unwrap()).await
    }

    async fn subscribe_to_clock(home: &TestHome) -> Result<(), ClientError> {
        let (_bar, paths) = bar_in(home);
        blocking(move || {
            PersistentClient::connect(&paths)
                .unwrap()
                .subscribe(&["clock".to_owned()])
        })
        .await
    }

    /// Serves a bar on the current thread's own runtime until `quit` says stop, then ends the
    /// runtime, the way a bar's process exiting does.
    fn run_bar_until_told_to_quit(
        runtime_dir: &cranky_env::domain::XdgRuntimeDir,
        ready: &std::sync::mpsc::Sender<ControlPaths>,
        quit: std::sync::mpsc::Receiver<()>,
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let bar = start_at(runtime_dir);
            ready.send(bar.paths.clone()).unwrap();
            let waited = tokio::task::spawn_blocking(move || quit.recv()).await;
            waited.unwrap().ok();
        });
    }

    /// Starts a bar on a thread of its own; returns its paths and the way to end it.
    fn bar_on_its_own_thread(home: &TestHome) -> (ControlPaths, std::sync::mpsc::Sender<()>) {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (quit_tx, quit_rx) = std::sync::mpsc::channel::<()>();
        let runtime_dir = home.xdg_runtime_dir().clone();
        std::thread::spawn(move || run_bar_until_told_to_quit(&runtime_dir, &ready_tx, quit_rx));
        (ready_rx.recv().unwrap(), quit_tx)
    }

    fn next_event_after_the_bar_left(home: &TestHome) -> Result<Event, ClientError> {
        let (paths, quit) = bar_on_its_own_thread(home);
        let mut client = subscribed(&paths);
        drop(quit);
        client.next_event()
    }

    #[test]
    fn test_several_requests_share_one_connection_and_each_gets_its_own_reply() {
        let home = TestHome::new("several");
        let (first, second, third) = block_on(three_requests(&home));
        assert!(first.is_ok());
        assert!(
            matches!(second, Err(ClientError::Rejected(ref reply)) if reply.code() == "unknown_style")
        );
        assert!(third.is_ok(), "the connection survives a refused request");
    }

    #[test]
    fn test_events_heard_while_waiting_for_a_reply_are_kept_in_order() {
        let home = TestHome::new("kept");
        let heard = block_on(events_around_a_request(&home));
        assert_eq!(heard.0.known(), Some(&hidden("one")));
        assert_eq!(heard.1.known(), Some(&hidden("two")));
    }

    #[test]
    fn test_a_subscriber_streams_events_as_they_come() {
        let home = TestHome::new("stream");
        let event = block_on(one_streamed_event(&home));
        assert_eq!(event.known(), Some(&hidden("main")));
        assert_eq!(event.raw(), hidden("main").encode(Topic::Bar).trim_end());
    }

    #[test]
    fn test_an_unknown_topic_is_rejected() {
        let home = TestHome::new("topic");
        let outcome = block_on(subscribe_to_clock(&home));
        assert!(matches!(outcome, Err(ClientError::Rejected(_))));
    }

    #[test]
    fn test_the_bar_going_away_ends_the_stream_with_closed() {
        let home = TestHome::new("closed");
        let outcome = next_event_after_the_bar_left(&home);
        assert!(matches!(outcome, Err(ClientError::Closed { .. })));
    }

    #[test]
    fn test_no_bar_listening_is_reported_as_such() {
        let home = TestHome::new("nolisten");
        let instance = InstanceName::parse("dev").unwrap();
        let paths = ControlPaths::new(home.xdg_runtime_dir(), &instance);
        assert!(matches!(
            PersistentClient::connect(&paths),
            Err(ClientError::NotListening { .. })
        ));
    }
}
