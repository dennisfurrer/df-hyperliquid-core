//! The websocket in the browser and Workers: a [`Feed`] carries one [`crate::live::Session`]
//! over the global `WebSocket` and hands back [`crate::live::Event`]s, each frame's text beside
//! it when asked. Subscriptions made while down are sent on the next open; a post made while
//! down is refused, and one cut off by a drop is reported, never resent.
//!
//! Everything runs on the one JS thread: the socket's events and the timer call into the
//! feed as tasks of their own, and [`Feed::next`] waits for the events they leave. The session's times
//! come from `performance.now()`, so setting the system clock back changes nothing; set forward, it
//! counts as time the machine slept, and a socket quiet for that long is dialled again.

mod js;

use std::{
    cell::RefCell,
    collections::VecDeque,
    future::poll_fn,
    rc::Rc,
    task::{Poll, Waker},
};

use crate::client::web::clock;
use crate::client::web::socket::js::{Calls, connect, function, monotonic, random, said};
use crate::live::elapsed::Elapsed;
use crate::live::{Arrived, Event, FeedError, MAX_DIAL_MS, PING, Post, Session, Subscription, Tick};
use js_sys::Function;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{MessageEvent, WebSocket};

/// One websocket connection, kept open. Dropping the feed closes it.
pub struct Feed {
    driver: Rc<RefCell<Driver>>,
}

impl Feed {
    /// Connects to the session's network.
    #[must_use]
    pub fn start(session: Session) -> Feed {
        let url = session.url();
        Feed::start_at(url, session)
    }

    /// Connects to `url` instead of the session's network: a proxy, or a test.
    #[must_use]
    pub fn start_at(url: impl Into<String>, session: Session) -> Feed {
        let global: JsValue = js_sys::global().into();
        let timers = function(&global, "setTimeout").zip(function(&global, "clearTimeout"));
        let since = Since::new(&global);
        let driver = Rc::new_cyclic(|driver| {
            RefCell::new(Driver {
                url: url.into(),
                session,
                global,
                timers,
                since,
                socket: None,
                timer: None,
                calls: Calls::new(driver),
                events: VecDeque::new(),
                waker: None,
                stopped: false,
            })
        });
        if let Ok(mut driver) = driver.try_borrow_mut() {
            if driver.timers.is_some() {
                driver.dial();
            } else {
                driver.stop();
            }
        }
        Feed { driver }
    }

    /// Wants `subscription` from now on, across reconnects. Refused past the
    /// session's limits.
    pub async fn subscribe(&self, subscription: Subscription) -> Result<(), FeedError> {
        self.with(|driver| {
            if let Some(frame) = driver.session.subscribe(subscription)? {
                driver.carry(&frame);
            }
            Ok(())
        })
    }

    /// Stops wanting `subscription`, and unsubscribes on the socket when it is open. A
    /// subscription that was not wanted is ignored. [`FeedError::Stopped`] once the feed has stopped.
    pub fn unsubscribe(&self, subscription: Subscription) -> Result<(), FeedError> {
        self.with(|driver| {
            if let Some(frame) = driver.session.unsubscribe(&subscription) {
                driver.carry(&frame);
            }
            Ok(())
        })
    }

    /// Sends an info request or a signed action over the socket, and gives
    /// its id; the answer arrives as [`crate::live::Frame::Post`] with the same id.
    pub async fn post(&self, request: Post) -> Result<u64, FeedError> {
        self.with(|driver| {
            let (id, frame) = driver.session.post(&request)?;
            driver.carry(&frame);
            Ok(id)
        })
    }

    /// The next event; `None` once the feed has stopped.
    pub async fn next(&mut self) -> Option<Event> {
        self.next_arrived().await.map(|arrived| arrived.event)
    }

    /// The next event, and for a frame, read or not, the text it arrived as: for a program that
    /// still reads some channels its own way. `None` once the feed has stopped.
    pub async fn next_with_text(&mut self) -> Option<(Event, Option<String>)> {
        self.next_arrived().await.map(|arrived| (arrived.event, arrived.text))
    }

    /// How many events have arrived and not been taken. They are kept in memory without a limit, so a
    /// number that keeps growing means the program does not keep up.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.driver.try_borrow().map_or(0, |driver| driver.events.len())
    }

    /// The next event with when it arrived, which can be well before it is taken here: for a program
    /// that must know how old what it acts on is. `None` once the feed has stopped.
    pub async fn next_arrived(&mut self) -> Option<Arrived> {
        poll_fn(|cx| {
            let Ok(mut driver) = self.driver.try_borrow_mut() else {
                // Never: the driver is only held inside a call, never across one.
                cx.waker().wake_by_ref();
                return Poll::Pending;
            };
            if let Some(arrived) = driver.events.pop_front() {
                return Poll::Ready(Some(arrived));
            }
            if driver.stopped {
                return Poll::Ready(None);
            }
            driver.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// Closes the socket and stops.
    pub fn close(self) {
        drop(self);
    }

    /// Runs `act` on a feed that has not stopped. An event it leaves needs no
    /// wake: [`Feed::next`] takes the feed mutably, so nothing waits on it.
    fn with<T>(&self, act: impl FnOnce(&mut Driver) -> Result<T, FeedError>) -> Result<T, FeedError> {
        let mut driver = self.driver.try_borrow_mut().map_err(|_| FeedError::Stopped)?;
        if driver.stopped {
            return Err(FeedError::Stopped);
        }
        let now = driver.since.now();
        driver.session.clock(now);
        act(&mut driver)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Ok(mut driver) = self.driver.try_borrow_mut() {
            driver.stop();
        }
    }
}

/// The feed's state. The socket's handlers and the timer hold it weakly, so
/// the feed alone keeps it, and with it every closure JS can call.
struct Driver {
    url: String,
    session: Session,
    global: JsValue,
    /// The global `setTimeout` and `clearTimeout`.
    timers: Option<(Function, Function)>,
    since: Since,
    /// The socket dialling or open; none while waiting to dial again.
    socket: Option<WebSocket>,
    /// The pending timeout: the next tick while open, the dial's end while
    /// dialling, the next dial while closed. A browser gives a number, Node an object.
    timer: Option<JsValue>,
    calls: Calls,
    events: VecDeque<Arrived>,
    waker: Option<Waker>,
    stopped: bool,
}

impl Driver {
    /// A new socket. While it dials, the session still answers: a subscription
    /// is kept for the open, a post is refused. Nothing waits on a handshake.
    fn dial(&mut self) {
        match connect(&self.global, &self.url) {
            Ok(socket) => {
                socket.set_onopen(Some(self.calls.open.as_ref().unchecked_ref()));
                socket.set_onmessage(Some(self.calls.message.as_ref().unchecked_ref()));
                socket.set_onclose(Some(self.calls.close.as_ref().unchecked_ref()));
                socket.set_onerror(Some(self.calls.error.as_ref().unchecked_ref()));
                self.socket = Some(socket);
                self.arm(self.dial_for());
            }
            Err(reason) => self.lost(reason),
        }
    }

    /// How long a dial may take.
    fn dial_for(&self) -> u64 {
        self.session.timing().silent_ms.min(MAX_DIAL_MS)
    }

    /// Leaves an event for [`Feed::next`].
    fn leave(&mut self, event: Event, text: Option<String>) {
        self.events.push_back(Arrived { event, at_ms: clock(), text });
    }

    fn opened(&mut self) {
        let now = self.since.now();
        for frame in self.session.opened(now) {
            if let Err(reason) = self.send(&frame) {
                return self.lost(reason);
            }
        }
        self.leave(Event::Opened, None);
        self.arm_tick();
    }

    fn received(&mut self, message: &MessageEvent) {
        // The venue sends text only; anything else is not its.
        let Some(text) = message.data().as_string() else { return };
        let now = self.since.now();
        let event = match self.session.received(now, &text) {
            Ok(frame) => Event::Frame(Box::new(frame)),
            Err(bad) => Event::Unreadable(bad),
        };
        self.leave(event, Some(text));
    }

    /// The timer fired: a tick while open, the end of a dial nobody answered, the next dial while closed.
    fn woke(&mut self) {
        self.timer = None;
        if self.session.is_open() {
            let now = self.since.now();
            match self.session.tick(now) {
                Tick::Wait => {}
                Tick::Ping => {
                    if let Err(reason) = self.send(PING) {
                        return self.lost(reason);
                    }
                }
                Tick::Reconnect => return self.lost("nothing arrived for too long".to_owned()),
            }
            self.arm_tick();
        } else if self.socket.is_none() {
            self.dial();
        } else {
            self.lost(format!("no answer to the dial in {} ms", self.dial_for()));
        }
    }

    /// Sends `frame`, or drops a socket that will not take it.
    fn carry(&mut self, frame: &str) {
        if let Err(reason) = self.send(frame) {
            self.lost(reason);
        }
    }

    fn send(&self, frame: &str) -> Result<(), String> {
        let Some(socket) = &self.socket else { return Err("no socket to send on".to_owned()) };
        socket.send_with_str(frame).map_err(|error| said(&error).unwrap_or_else(|| "the send failed".to_owned()))
    }

    /// The socket is gone, or never came: report it with the session's delay,
    /// and dial again after it.
    fn lost(&mut self, reason: String) {
        self.hang_up();
        let now = self.since.now();
        let retry = self.session.closed(now, random());
        let after = retry.after_ms;
        self.leave(Event::Closed { reason, retry }, None);
        self.arm(after);
    }

    /// Closes the socket after taking its handlers off, so nothing it still
    /// has queued reaches the feed. A half-open socket's close may never
    /// finish; nothing waits for it.
    fn hang_up(&mut self) {
        if let Some(socket) = self.socket.take() {
            socket.set_onopen(None);
            socket.set_onmessage(None);
            socket.set_onclose(None);
            socket.set_onerror(None);
            let _ = socket.close();
        }
    }

    fn stop(&mut self) {
        self.hang_up();
        self.disarm();
        self.stopped = true;
    }

    /// The timer for the session's next tick, while open.
    fn arm_tick(&mut self) {
        if let Some(at) = self.session.due() {
            let now = self.since.now();
            self.arm(at.saturating_sub(now));
        }
    }

    /// One timeout for `ms`, in place of any pending. Without a timer the feed
    /// can neither tell a dead socket nor dial again, so it stops.
    fn arm(&mut self, ms: u64) {
        self.disarm();
        let Some((set_timeout, _)) = &self.timers else { return self.stop() };
        let delay = JsValue::from(u32::try_from(ms).map_or(LONGEST_DELAY, |ms| ms.min(LONGEST_DELAY)));
        match set_timeout.call2(&self.global, self.calls.wake.as_ref(), &delay) {
            Ok(timer) => self.timer = Some(timer),
            Err(_) => self.stop(),
        }
    }

    fn disarm(&mut self) {
        if let (Some(timer), Some((_, clear_timeout))) = (self.timer.take(), &self.timers) {
            let _ = clear_timeout.call1(&self.global, &timer);
        }
    }

    /// The waker to call once the driver is let go, when `next` has something.
    fn wakeable(&mut self) -> Option<Waker> {
        if self.events.is_empty() && !self.stopped { None } else { self.waker.take() }
    }
}

/// The session's clock, since the feed started.
struct Since {
    /// The global `performance` and its `now`; a runtime without one counts by `Date.now()`.
    monotonic: Option<(JsValue, Function)>,
    start: u64,
    elapsed: Elapsed,
}

impl Since {
    fn new(global: &JsValue) -> Since {
        let monotonic = monotonic(global);
        let start = Since::reading(monotonic.as_ref());
        Since { monotonic, start, elapsed: Elapsed::new(clock()) }
    }

    fn now(&mut self) -> u64 {
        let reading = Since::reading(self.monotonic.as_ref());
        self.elapsed.at(reading.saturating_sub(self.start), clock())
    }

    fn reading(monotonic: Option<&(JsValue, Function)>) -> u64 {
        // Whole milliseconds below 2^53, so the cast is exact.
        monotonic
            .and_then(|(performance, now)| now.call0(performance).ok()?.as_f64())
            .map_or_else(clock, |ms| ms as u64)
    }
}

/// The longest delay `setTimeout` keeps; a longer one fires at once.
const LONGEST_DELAY: u32 = 0x7fff_ffff;

#[cfg(test)]
#[cfg(target_arch = "wasm32")]
#[path = "tests/feed.rs"]
mod tests;
