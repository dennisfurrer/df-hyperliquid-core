//! The websocket for native programs: a [`Feed`] carries one [`crate::live::Session`]
//! over tokio-tungstenite and hands back [`crate::live::Event`]s, each frame's text beside it
//! when asked. Subscriptions made while down are sent on the next open; a post made while down
//! is refused, and one cut off by a drop is reported, never resent.
//!
//! The session's times come from a monotonic clock, so setting the system's back changes nothing; set
//! forward, it counts as time the machine slept, and a socket quiet for that long is dialled again. A
//! write the network does not take stops neither the reading nor the silence rule.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::live::elapsed::Elapsed;
use crate::live::{Arrived, Event, FeedError, MAX_DIAL_MS, PING, Post, Refused, Session, Subscription, Tick};
use futures_util::{SinkExt, StreamExt, stream::SplitSink};
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::{Instant, sleep_until, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{self, Message, Utf8Bytes},
};

use crate::client::native::clock;

enum Command {
    Subscribe(Subscription, oneshot::Sender<Result<(), Refused>>),
    Unsubscribe(Subscription),
    Post(Post, oneshot::Sender<Result<u64, Refused>>),
}

/// An event, when it arrived by the system clock, and for a frame the text it arrived as.
struct Delivered {
    event: Event,
    at_ms: u64,
    text: Option<Utf8Bytes>,
}

impl Delivered {
    fn new(event: Event, text: Option<Utf8Bytes>) -> Delivered {
        Delivered { event, at_ms: clock(), text }
    }
}

/// One websocket connection, kept open. Dropping the feed closes it.
pub struct Feed {
    commands: mpsc::UnboundedSender<Command>,
    events: mpsc::UnboundedReceiver<Delivered>,
    task: JoinHandle<()>,
}

impl Feed {
    /// Connects to the session's network on the current tokio runtime.
    #[must_use]
    pub fn start(session: Session) -> Feed {
        let url = session.url();
        Feed::start_at(url, session)
    }

    /// Connects to `url` instead of the session's network: a proxy, or a test.
    #[must_use]
    pub fn start_at(url: impl Into<String>, session: Session) -> Feed {
        let (commands, inbox) = mpsc::unbounded_channel();
        let (outbox, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(url.into(), session, inbox, outbox));
        Feed { commands, events, task }
    }

    /// Wants `subscription` from now on, across reconnects. Refused past the
    /// session's limits.
    pub async fn subscribe(&self, subscription: Subscription) -> Result<(), FeedError> {
        let (reply, answer) = oneshot::channel();
        self.commands.send(Command::Subscribe(subscription, reply)).map_err(|_| FeedError::Stopped)?;
        Ok(answer.await.map_err(|_| FeedError::Stopped)??)
    }

    /// Stops wanting `subscription`, and unsubscribes on the socket when it is open. A
    /// subscription that was not wanted is ignored. [`FeedError::Stopped`] once the feed has stopped.
    pub fn unsubscribe(&self, subscription: Subscription) -> Result<(), FeedError> {
        self.commands.send(Command::Unsubscribe(subscription)).map_err(|_| FeedError::Stopped)
    }

    /// Sends an info request or a signed action over the socket, and gives
    /// its id; the answer arrives as [`crate::live::Frame::Post`] with the same id.
    ///
    /// While the network takes nothing, a post waits for what was sent before it. Wait for the id: when
    /// this call is dropped before it comes back (a `select!` or a `timeout` around it), a post the feed
    /// has not taken up yet is not sent, but one it just has is. So read the account, or cancel the order
    /// by its client id, before sending anything like it again.
    pub async fn post(&self, request: Post) -> Result<u64, FeedError> {
        let (reply, answer) = oneshot::channel();
        self.commands.send(Command::Post(request, reply)).map_err(|_| FeedError::Stopped)?;
        Ok(answer.await.map_err(|_| FeedError::Stopped)??)
    }

    /// The next event; `None` once the feed has stopped.
    pub async fn next(&mut self) -> Option<Event> {
        self.events.recv().await.map(|delivered| delivered.event)
    }

    /// The next event, and for a frame, read or not, the text it arrived as: for a program that
    /// still reads some channels its own way. `None` once the feed has stopped.
    pub async fn next_with_text(&mut self) -> Option<(Event, Option<String>)> {
        self.next_arrived().await.map(|arrived| (arrived.event, arrived.text))
    }

    /// The next event with when it arrived, which can be well before it is taken here: for a program
    /// that must know how old what it acts on is. `None` once the feed has stopped.
    pub async fn next_arrived(&mut self) -> Option<Arrived> {
        let Delivered { event, at_ms, text } = self.events.recv().await?;
        Some(Arrived { event, at_ms, text: text.map(|text| text.as_str().to_owned()) })
    }

    /// How many events have arrived and not been taken. They are kept in memory without a limit, so a
    /// number that keeps growing means the program does not keep up.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.events.len()
    }

    /// Closes the socket and stops.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Whether the connection was lost, and why, or the feed is done.
enum Outcome {
    Lost(String),
    Stop,
}

/// The session's clock, since the feed started.
struct Since {
    start: Instant,
    elapsed: Elapsed,
}

impl Since {
    fn new() -> Since {
        Since { start: Instant::now(), elapsed: Elapsed::new(clock()) }
    }

    fn now(&mut self) -> u64 {
        self.elapsed.at(u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX), clock())
    }

    /// The moment the session calls `at`; `None` past what the clock counts.
    fn moment(&self, at: u64) -> Option<Instant> {
        self.start.checked_add(Duration::from_millis(self.elapsed.monotonic(at)))
    }
}

async fn run(
    url: String,
    mut session: Session,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<Delivered>,
) {
    let mut since = Since::new();
    let dial_for = Duration::from_millis(session.timing().silent_ms.min(MAX_DIAL_MS));
    loop {
        // While it dials, the session still answers: a subscription is kept for
        // the open, a post is refused. Nothing waits on a handshake.
        // Without Nagle's algorithm: an order does not wait for the last frame's acknowledgement.
        let dial = timeout(dial_for, connect_async_with_config(url.as_str(), None, true));
        tokio::pin!(dial);
        let dialled = loop {
            tokio::select! {
                dialled = &mut dial => break dialled,
                command = commands.recv() => match command {
                    Some(command) => {
                        handle(&mut session, since.now(), command);
                    }
                    None => return,
                },
            }
        };
        let reason = match dialled {
            Ok(Ok((socket, _))) => match open(socket, &mut session, &mut since, &mut commands, &events).await {
                Outcome::Lost(reason) => reason,
                Outcome::Stop => return,
            },
            Ok(Err(error)) => error.to_string(),
            Err(_) => format!("no answer to the dial in {} ms", dial_for.as_millis()),
        };
        let retry = session.closed(since.now(), random());
        let until = Instant::now() + Duration::from_millis(retry.after_ms);
        if events.send(Delivered::new(Event::Closed { reason, retry }, None)).is_err() {
            return;
        }
        // Until the next dial, subscriptions are kept for it and posts refused.
        loop {
            tokio::select! {
                () = sleep_until(until) => break,
                command = commands.recv() => match command {
                    Some(command) => {
                        handle(&mut session, since.now(), command);
                    }
                    None => return,
                },
            }
        }
    }
}

async fn open(
    socket: Socket,
    session: &mut Session,
    since: &mut Since,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    events: &mpsc::UnboundedSender<Delivered>,
) -> Outcome {
    // Two halves, so a write the network does not take stops neither the reading nor the clock.
    let (sink, mut stream) = socket.split();
    let mut out = Outgoing { sink, frames: VecDeque::new(), writing: false };
    out.frames.extend(session.opened(since.now()).into_iter().map(Message::text));
    // Told before anything is read, so no frame of this socket comes ahead of it: the venue answers the
    // first subscriptions while the last are still going out.
    if events.send(Delivered::new(Event::Opened, None)).is_err() {
        return Outcome::Stop;
    }
    loop {
        let idle = out.is_empty();
        let wake = session.due().and_then(|at| since.moment(at));
        tokio::select! {
            written = out.write(), if !idle => {
                if let Err(error) = written {
                    return Outcome::Lost(error.to_string());
                }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let event = match session.received(since.now(), &text) {
                        Ok(frame) => Event::Frame(Box::new(frame)),
                        Err(bad) => Event::Unreadable(bad),
                    };
                    if events.send(Delivered::new(event, Some(text))).is_err() {
                        return Outcome::Stop;
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    return Outcome::Lost(match frame {
                        Some(frame) if frame.reason.is_empty() => format!("the venue closed the socket ({})", frame.code),
                        Some(frame) => frame.reason.to_string(),
                        None => "the venue closed the socket".to_owned(),
                    });
                }
                // Pings are answered by tungstenite; the venue's own heartbeat is text.
                Some(Ok(_)) => {}
                Some(Err(error)) => return Outcome::Lost(error.to_string()),
                None => return Outcome::Lost("the socket ended".to_owned()),
            },
            // One command at a time: the next is taken once the last one's frame has left, so a post
            // whose caller gave up meanwhile is not sent.
            command = commands.recv(), if idle => match command {
                Some(command) => out.frames.extend(handle(session, since.now(), command).map(Message::text)),
                None => return Outcome::Stop,
            },
            () = until(wake) => match session.tick(since.now()) {
                Tick::Wait => {}
                Tick::Ping => out.frames.push_back(Message::text(PING)),
                Tick::Reconnect => return Outcome::Lost("nothing arrived for too long".to_owned()),
            },
        }
    }
}

/// What waits to go out, and the half of the socket that takes it.
struct Outgoing {
    sink: SplitSink<Socket, Message>,
    frames: VecDeque<Message>,
    /// Whether the sink holds something it has not pushed out.
    writing: bool,
}

impl Outgoing {
    fn is_empty(&self) -> bool {
        self.frames.is_empty() && !self.writing
    }

    /// Pushes everything out. Dropped part way, it goes on from there when called again: a frame leaves
    /// `frames` once the sink has it, and `writing` stays set until the sink is empty.
    async fn write(&mut self) -> Result<(), tungstenite::Error> {
        while !self.frames.is_empty() {
            poll_fn(|cx| self.sink.poll_ready_unpin(cx)).await?;
            if let Some(message) = self.frames.pop_front() {
                self.writing = true;
                self.sink.start_send_unpin(message)?;
            }
        }
        self.sink.flush().await?;
        self.writing = false;
        Ok(())
    }
}

/// Puts a command to the session at `now` and answers its caller; gives the frame to
/// send, if the socket is open and there is one.
fn handle(session: &mut Session, now: u64, command: Command) -> Option<String> {
    session.clock(now);
    match command {
        Command::Subscribe(subscription, reply) => match session.subscribe(subscription) {
            Ok(frame) => {
                let _ = reply.send(Ok(()));
                frame
            }
            Err(refused) => {
                let _ = reply.send(Err(refused));
                None
            }
        },
        Command::Unsubscribe(subscription) => session.unsubscribe(&subscription),
        Command::Post(request, reply) => match session.post(&request) {
            Ok((id, frame)) => {
                if reply.send(Ok(id)).is_err() {
                    // Its caller gave up waiting: an action sent now would land after the moment it was for.
                    session.unsent(id);
                    return None;
                }
                Some(frame)
            }
            Err(refused) => {
                let _ = reply.send(Err(refused));
                None
            }
        },
    }
}

async fn until(wake: Option<Instant>) {
    match wake {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Enough to spread reconnects: many clients dropped at once must not return
/// at once. Not for anything secret.
fn random() -> u64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| u64::from(since.subsec_nanos()));
    nanos.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ clock().rotate_left(29)
}

#[cfg(test)]
#[path = "tests/socket.rs"]
mod tests;
