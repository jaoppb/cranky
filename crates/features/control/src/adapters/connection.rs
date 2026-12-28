//! One client connection: any number of request lines answered in order, and the event lines of
//! a subscription, until the client leaves, goes idle, or cannot keep up.
use super::notifications;
use crate::domain::{ControlCommand, ControlRequest, ErrorCode, ErrorReply, MAX_LINE_BYTES, Reply};
use crate::instances::Answer;
use crate::messages::{ControlEvent, Request, Topic, decode_message, encode_reply_to};
use crate::stats::StatsSource;
use cranky_events::signals::SignalHub;
use cranky_events::state::notification_command::NotificationCommand;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{OwnedSemaphorePermit, broadcast, mpsc, oneshot};
use tracing::debug;

/// How long a connection may go without a request line before it is closed, unless it is
/// subscribed to events.
const IDLE_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(30)
};

/// How long the bar gets to answer a command, and the client to take a line the bar writes, so
/// one that stalls cannot hold a slot.
const STALL_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(5)
};

/// What the reader task found on the stream.
enum Line {
    /// A request line, without its line ending.
    Request(Vec<u8>),
    /// A line over the size limit; nothing after it is read.
    TooLong,
}

/// Where a connection sends the commands it reads and gets the events of its subscription.
#[derive(Clone)]
pub(super) struct Channels {
    requests: mpsc::Sender<ControlRequest>,
    events: broadcast::Sender<ControlEvent>,
    stats: Option<Arc<dyn StatsSource>>,
    hub: Option<Arc<SignalHub>>,
}

impl Channels {
    /// Channels that queue commands on `requests` and subscribe to `events`.
    pub(super) const fn new(
        requests: mpsc::Sender<ControlRequest>,
        events: broadcast::Sender<ControlEvent>,
    ) -> Self {
        Self {
            requests,
            events,
            stats: None,
            hub: None,
        }
    }

    /// The same channels, answering `module.stats` from `stats` on the connection's own task
    /// instead of queueing it for the bar.
    pub(super) fn with_stats(mut self, stats: Arc<dyn StatsSource>) -> Self {
        self.stats = Some(stats);
        self
    }

    /// The same channels, answering `notifications.*` on the connection's own task through the
    /// service that borrows the orders of `hub`.
    pub(super) fn with_notifications(mut self, hub: Arc<SignalHub>) -> Self {
        self.hub = Some(hub);
        self
    }
}

/// Serves `stream` until the conversation ends; the slot is freed after it.
pub(super) async fn converse(stream: UnixStream, channels: Channels, _slot: OwnedSemaphorePermit) {
    let (read_half, write_half) = stream.into_split();
    // A channel of one: the next line is read while a request is answered, no further.
    let (lines_tx, lines_rx) = mpsc::channel(1);
    let reader = tokio::spawn(read_lines(read_half, lines_tx));
    let mut conversation = Conversation {
        writer: write_half,
        lines: lines_rx,
        channels,
        feed: None,
        topics: Vec::new(),
    };
    conversation.run().await;
    reader.abort();
    let _ = conversation.writer.shutdown().await;
}

/// The state of one conversation with a client.
struct Conversation {
    writer: OwnedWriteHalf,
    lines: mpsc::Receiver<Line>,
    channels: Channels,
    /// The events of this connection's subscription; `None` until it subscribes.
    feed: Option<broadcast::Receiver<ControlEvent>>,
    /// The topics subscribed to, each of which gets its own line for an event.
    topics: Vec<Topic>,
}

/// What woke a conversation.
enum Step {
    Line(Option<Line>),
    Event(Result<ControlEvent, broadcast::error::RecvError>),
    Idle,
}

impl Conversation {
    /// Handles lines and events in the order they come, until one ends the conversation.
    async fn run(&mut self) {
        while self.next_step().await.is_continue() {}
    }

    /// Waits for what comes first and acts on it.
    async fn next_step(&mut self) -> ControlFlow<()> {
        let step = tokio::select! {
            line = self.lines.recv() => Step::Line(line),
            event = next_event(&mut self.feed) => Step::Event(event),
            () = tokio::time::sleep(IDLE_TIMEOUT), if self.feed.is_none() => Step::Idle,
        };
        self.apply(step).await
    }

    /// Acts on what woke the conversation; breaks when it is over.
    async fn apply(&mut self, step: Step) -> ControlFlow<()> {
        match step {
            Step::Line(Some(Line::Request(bytes))) => self.handle(&bytes).await,
            Step::Line(Some(Line::TooLong)) => {
                let refusal = ErrorReply::new(
                    ErrorCode::BadRequest,
                    format!("the request is longer than {MAX_LINE_BYTES} bytes"),
                );
                let _ = self.write(&encode_reply_to(&Err(refusal), None)).await;
                ControlFlow::Break(())
            }
            Step::Event(Ok(event)) => {
                let lines: String = self
                    .topics
                    .iter()
                    .map(|topic| event.encode(*topic))
                    .collect();
                self.write(&lines).await
            }
            // A subscriber that lags past the queue is dropped rather than buffered for.
            Step::Line(None) | Step::Event(Err(_)) | Step::Idle => ControlFlow::Break(()),
        }
    }

    /// Answers the request line `bytes`, echoing its id.
    async fn handle(&mut self, bytes: &[u8]) -> ControlFlow<()> {
        let message = decode_message(bytes);
        let reply = match message.request() {
            Ok(Request::Command(command)) => self.ask(command.clone()).await,
            Ok(Request::Subscribe(topics)) => Ok(self.subscribe(topics)),
            Err(error) => Err(error.clone()),
        };
        self.write(&encode_reply_to(&reply, message.id())).await
    }

    /// Adds `topics` to the subscription, before the reply, so no event between the two is
    /// missed.
    fn subscribe(&mut self, topics: &[Topic]) -> Answer {
        self.feed
            .get_or_insert_with(|| self.channels.events.subscribe());
        let new: Vec<Topic> = topics
            .iter()
            .copied()
            .filter(|topic| !self.topics.contains(topic))
            .collect();
        self.topics.extend(new);
        Answer::Done
    }

    /// Hands `command` to the bar and waits for its answer.
    async fn ask(&self, command: ControlCommand) -> Reply {
        if let (ControlCommand::ModuleStats(name), Some(stats)) = (&command, &self.channels.stats) {
            return stats.stats(name.as_deref());
        }
        if let (ControlCommand::Notifications(asked), Some(hub)) = (&command, &self.channels.hub)
            && !matches!(asked, NotificationCommand::Invoke(_))
        {
            return notifications::ask(hub, asked.clone()).await;
        }
        self.forward(command).await
    }

    /// Queues `command` for the bar and waits for its answer, which is `busy` when the queue is
    /// full or the bar does not answer in time.
    async fn forward(&self, command: ControlCommand) -> Reply {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.channels
            .requests
            .try_send(ControlRequest::new(command, reply_tx))
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => {
                    ErrorReply::new(ErrorCode::Busy, "the command queue is full, try again")
                }
                mpsc::error::TrySendError::Closed(_) => {
                    ErrorReply::new(ErrorCode::Busy, "the instance is shutting down")
                }
            })?;
        match tokio::time::timeout(STALL_TIMEOUT, reply_rx).await {
            Ok(Ok(reply)) => reply,
            Ok(Err(_closed)) => Err(ErrorReply::new(
                ErrorCode::Busy,
                "the instance dropped the command",
            )),
            Err(_elapsed) => Err(ErrorReply::new(
                ErrorCode::Busy,
                "the instance did not answer in time",
            )),
        }
    }

    /// Writes `line`; breaks when the client does not take it in time.
    async fn write(&mut self, line: &str) -> ControlFlow<()> {
        let written =
            tokio::time::timeout(STALL_TIMEOUT, self.writer.write_all(line.as_bytes())).await;
        if matches!(written, Ok(Ok(()))) {
            return ControlFlow::Continue(());
        }
        log_client_stalled();
        ControlFlow::Break(())
    }
}

/// The next event of `feed`; never resolves without a subscription.
async fn next_event(
    feed: &mut Option<broadcast::Receiver<ControlEvent>>,
) -> Result<ControlEvent, broadcast::error::RecvError> {
    match feed {
        Some(feed) => feed.recv().await,
        None => std::future::pending().await,
    }
}

/// Reads lines off `read_half` into `lines` until the client closes or sends a line too long.
async fn read_lines(read_half: OwnedReadHalf, lines: mpsc::Sender<Line>) {
    let mut reader = BufReader::new(read_half);
    while let Ok(Some(line)) = next_line(&mut reader).await {
        let last = matches!(line, Line::TooLong);
        if lines.send(line).await.is_err() || last {
            return;
        }
    }
}

/// The next line of `reader`, read up to the size limit; `None` when the client has closed.
///
/// Bytes at the end of the stream with no line ending count as a line, as they always did.
async fn next_line(reader: &mut BufReader<OwnedReadHalf>) -> std::io::Result<Option<Line>> {
    let mut line = Vec::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            return Ok((!line.is_empty()).then_some(Line::Request(line)));
        }
        let ending = chunk.iter().position(|byte| *byte == b'\n');
        let taken = ending.map_or(chunk.len(), |index| index.saturating_add(1));
        line.extend_from_slice(chunk.get(..taken).unwrap_or_default());
        reader.consume(taken);
        if line.len() > MAX_LINE_BYTES {
            return Ok(Some(Line::TooLong));
        }
        if ending.is_some() {
            return Ok(Some(Line::Request(trimmed(line))));
        }
    }
}

/// `line` without its line ending.
fn trimmed(mut line: Vec<u8>) -> Vec<u8> {
    while matches!(line.last(), Some(b'\n' | b'\r')) {
        line.pop();
    }
    line
}

/// Logs that a client was cut off for not taking what the bar wrote.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_client_stalled() {
    debug!("control socket: a client stopped reading");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{ControlEndpoint, ControlPaths};
    use cranky_env::domain::InstanceName;
    use cranky_test_utils::{TestHome, block_on};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::task::JoinHandle;

    /// A bar serving a client that answers every command `ok`, and the sender of its events.
    struct Bar {
        paths: ControlPaths,
        events: broadcast::Sender<ControlEvent>,
        _tasks: Vec<JoinHandle<()>>,
    }

    fn start(home: &TestHome, event_capacity: usize) -> Bar {
        let instance = InstanceName::parse("dev").unwrap();
        let paths = ControlPaths::new(home.xdg_runtime_dir(), &instance);
        let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();
        let (requests_tx, requests_rx) = mpsc::channel::<ControlRequest>(8);
        let (events, _events_rx) = broadcast::channel(event_capacity);
        let server = endpoint.serve(requests_tx, events.clone());
        let answerer = tokio::spawn(accept_all(requests_rx));
        Bar {
            paths,
            events,
            _tasks: vec![server, answerer],
        }
    }

    /// Answers every command `ok`.
    async fn accept_all(mut requests: mpsc::Receiver<ControlRequest>) {
        while let Some(request) = requests.recv().await {
            let (_command, sender) = request.into_parts();
            let _ = sender.send(Ok(Answer::Done));
        }
    }

    /// Sends a command now and then, `rounds` times, and checks each is answered.
    async fn keep_busy(client: &mut Client, rounds: usize) {
        for _ in 0..rounds {
            tokio::time::sleep(IDLE_TIMEOUT.div_f32(2.0)).await;
            client.send("{\"v\":1,\"cmd\":\"style.reload\"}\n").await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");
        }
    }

    /// Sends `count` events of different bars at once.
    fn flood(bar: &Bar, count: usize) {
        for index in 0..count {
            bar.events.send(hidden(&format!("bar{index}"))).unwrap();
        }
    }

    /// How many lines the bar sends before it closes the connection.
    async fn lines_until_closed(client: &mut Client) -> usize {
        let mut heard: usize = 0;
        while client.line().await.is_some() {
            heard = heard.saturating_add(1);
        }
        heard
    }

    /// A client connection that reads the bar's lines.
    struct Client {
        reader: BufReader<OwnedReadHalf>,
        writer: OwnedWriteHalf,
    }

    impl Client {
        async fn connect(bar: &Bar) -> Self {
            let stream = UnixStream::connect(bar.paths.socket()).await.unwrap();
            let (read_half, writer) = stream.into_split();
            Self {
                reader: BufReader::new(read_half),
                writer,
            }
        }

        async fn send(&mut self, text: &str) {
            self.writer.write_all(text.as_bytes()).await.unwrap();
        }

        /// The next line, or `None` when the bar closed the connection.
        async fn line(&mut self) -> Option<String> {
            let mut line = String::new();
            let read = self.reader.read_line(&mut line).await.unwrap_or(0);
            (read > 0).then_some(line)
        }
    }

    const SUBSCRIBE: &str =
        "{\"v\":1,\"cmd\":\"events.subscribe\",\"args\":{\"topics\":[\"bar\"]}}\n";

    fn hidden(bar: &str) -> ControlEvent {
        ControlEvent::BarVisibility {
            bar: bar.to_owned(),
            output: "DP-1".to_owned(),
            visible: false,
        }
    }

    #[test]
    fn test_requests_on_one_connection_are_answered_in_order_echoing_their_ids() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            client
                .send(
                    "{\"v\":1,\"cmd\":\"style.reload\",\"id\":1}\n\
                     {\"v\":1,\"cmd\":\"drawer.hide\",\"id\":\"two\"}\n\
                     {\"v\":1,\"cmd\":\"module.reload\"}\n",
                )
                .await;

            assert_eq!(client.line().await.unwrap(), "{\"id\":1,\"ok\":true}\n");
            let refused = client.line().await.unwrap();
            assert!(refused.contains("\"id\":\"two\"") && refused.contains("unknown_command"));
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");
        });
    }

    #[test]
    fn test_a_malformed_line_is_refused_and_the_connection_stays_open() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            client.send("garbage\n").await;
            assert!(client.line().await.unwrap().contains("bad_request"));
            client.send("{\"v\":1,\"cmd\":\"style.reload\"}\n").await;

            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");
        });
    }

    #[test]
    fn test_a_line_over_the_limit_is_refused_and_the_connection_closes() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            let mut long = vec![b'a'; MAX_LINE_BYTES + 1];
            long.push(b'\n');
            client.send(&String::from_utf8(long).unwrap()).await;

            assert!(client.line().await.unwrap().contains("bytes"));
            assert_eq!(client.line().await, None);
        });
    }

    #[test]
    fn test_a_line_exactly_at_the_limit_is_still_read() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            let mut line = vec![b' '; MAX_LINE_BYTES - 1];
            line.push(b'\n');
            client.send(&String::from_utf8(line).unwrap()).await;

            // Blank, so refused for what it is, not for its length.
            assert!(client.line().await.unwrap().contains("not JSON"));
        });
    }

    #[test]
    fn test_an_idle_connection_is_closed_but_a_busy_one_is_not() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut busy = Client::connect(&bar).await;
            let mut idle = Client::connect(&bar).await;

            keep_busy(&mut busy, 3).await;

            assert_eq!(idle.line().await, None);
        });
    }

    #[test]
    fn test_closing_the_writing_side_ends_the_conversation_after_the_answers() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            client.send("{\"v\":1,\"cmd\":\"style.reload\"}\n").await;
            client.writer.shutdown().await.unwrap();

            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");
            assert_eq!(client.line().await, None);
        });
    }

    #[test]
    fn test_an_event_is_written_once_for_each_topic_in_its_own_spelling() {
        block_on(async {
            let home = TestHome::new("topics");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;
            client
                .send(
                    "{\"v\":1,\"cmd\":\"events.subscribe\",\"args\":{\"topics\":[\"surface\"]}}\n",
                )
                .await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");

            bar.events.send(hidden("main")).unwrap();
            let alone = client.line().await.unwrap();
            client.send(SUBSCRIBE).await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");
            bar.events.send(hidden("side")).unwrap();
            let both = [client.line().await.unwrap(), client.line().await.unwrap()];

            assert_eq!(alone, hidden("main").encode(Topic::Surface));
            let expected = [Topic::Surface, Topic::Bar].map(|topic| hidden("side").encode(topic));
            assert_eq!(both, expected);
        });
    }

    #[test]
    fn test_a_subscriber_hears_events_between_replies_and_is_never_idled_out() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;
            client.send(SUBSCRIBE).await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");

            tokio::time::sleep(IDLE_TIMEOUT.saturating_mul(2)).await;
            bar.events.send(hidden("main")).unwrap();
            client
                .send("{\"v\":1,\"cmd\":\"style.reload\",\"id\":5}\n")
                .await;

            assert_eq!(
                client.line().await.unwrap(),
                hidden("main").encode(Topic::Bar)
            );
            assert_eq!(client.line().await.unwrap(), "{\"id\":5,\"ok\":true}\n");
        });
    }

    #[test]
    fn test_a_connection_that_did_not_subscribe_hears_no_events() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;
            client.send("{\"v\":1,\"cmd\":\"style.reload\"}\n").await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");

            let _ = bar.events.send(hidden("main"));
            client
                .send("{\"v\":1,\"cmd\":\"style.reload\",\"id\":2}\n")
                .await;

            assert_eq!(client.line().await.unwrap(), "{\"id\":2,\"ok\":true}\n");
        });
    }

    #[test]
    fn test_a_subscription_to_an_unknown_topic_is_refused() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 4);
            let mut client = Client::connect(&bar).await;

            client
                .send("{\"v\":1,\"cmd\":\"events.subscribe\",\"args\":{\"topics\":[\"clock\"]}}\n")
                .await;
            assert!(client.line().await.unwrap().contains("bad_request"));
            let _ = bar.events.send(hidden("main"));

            // Still unsubscribed, so it idles out instead of hearing the event.
            assert_eq!(client.line().await, None);
        });
    }

    #[test]
    fn test_a_subscriber_that_falls_behind_the_queue_is_disconnected() {
        block_on(async {
            let home = TestHome::new("connection");
            let bar = start(&home, 2);
            let mut client = Client::connect(&bar).await;
            client.send(SUBSCRIBE).await;
            assert_eq!(client.line().await.unwrap(), "{\"ok\":true}\n");

            // More than the queue holds, sent before the connection task gets to run.
            flood(&bar, 8);

            let heard = lines_until_closed(&mut client).await;
            assert!(heard < 8, "heard {heard} of 8 events");
        });
    }
}
