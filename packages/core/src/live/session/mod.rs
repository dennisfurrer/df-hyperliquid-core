//! One connection's state with no socket and no clock: the socket's owner hands in what happened
//! and when, and sends what comes back. Of the venue's per-IP limits, subscriptions, users and
//! posts in flight are refused here, and its own reconnects stay inside the connections and messages a
//! minute; the rest is the owner's to keep. A subscription the venue refuses, or closes sockets on, is
//! sent no more ([`Session::held`]).

mod asked;
pub mod limits;
pub mod timing;

pub use asked::HELD_AFTER;
pub use limits::{
    Limits, MAX_CONNECTIONS, MAX_INFLIGHT_POSTS, MAX_MESSAGES_PER_MINUTE, MAX_NEW_CONNECTIONS_PER_MINUTE,
    MAX_SUBSCRIPTIONS, MAX_USERS, Refused,
};
pub use timing::{MAX_DIAL_MS, Retry, Tick, Timing};

use crate::client::{Network, OFFLINE};
use crate::live::session::asked::Asked;
use crate::live::{BadFrame, Frame, Method, Post, Subscription, decode, post, subscribe, unsubscribe};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Closed,
    Open {
        /// When it opened.
        since: u64,
        /// When anything last arrived; `since` until something does.
        heard: u64,
        /// When the venue last sent what keeps the socket open on its side, a pong or a
        /// subscription's data; `since` until it does. Its acks, refusals and post answers do
        /// not count: a socket that gets only acks is closed at 60 s all the same.
        kept: u64,
        /// Whether anything has arrived at all.
        talked: bool,
        /// When the last ping went out; `since` until one does.
        pinged: u64,
    },
}

/// One connection to one network's websocket.
#[derive(Debug, Clone)]
pub struct Session {
    network: Network,
    limits: Limits,
    timing: Timing,
    wanted: Vec<Subscription>,
    /// Asked for and no longer sent.
    held: Vec<Subscription>,
    asked: Asked,
    link: Link,
    /// Reconnects since a socket last worked.
    failures: u32,
    next_id: u64,
    waiting: Vec<u64>,
    /// When each of `waiting` was posted.
    posted: Vec<u64>,
    /// The latest time handed in.
    now: u64,
    /// When each socket of the last minute opened, and how many subscriptions it was sent.
    opens: Vec<(u64, usize)>,
}

impl Session {
    /// A closed session on `network`, with the venue's limits and the default timing.
    #[must_use]
    pub fn new(network: Network) -> Self {
        Session {
            network,
            limits: Limits::VENUE,
            timing: Timing::DEFAULT,
            wanted: Vec::new(),
            held: Vec::new(),
            asked: Asked::default(),
            link: Link::Closed,
            failures: 0,
            next_id: 1,
            waiting: Vec::new(),
            posted: Vec::new(),
            now: 0,
            opens: Vec::new(),
        }
    }

    /// The limits are per IP: sessions sharing one split them.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The same session with other timing.
    #[must_use]
    pub const fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    /// The network it connects to.
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    /// The clock's rules it keeps.
    #[must_use]
    pub const fn timing(&self) -> Timing {
        self.timing
    }

    /// Where to connect: the network's public websocket.
    #[must_use]
    pub const fn url(&self) -> &'static str {
        self.network.ws_url()
    }

    /// Whether a socket is open, from [`Session::opened`] until [`Session::closed`].
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self.link, Link::Open { .. })
    }

    /// What this session subscribes to on every socket, in the order it was asked for.
    #[must_use]
    pub fn wanted(&self) -> &[Subscription] {
        &self.wanted
    }

    /// What was asked for and is no longer sent: the venue refused it in words, or it is on a coin that
    /// [`HELD_AFTER`] sockets closed on while everything else was answered, as they do on one the venue
    /// does not know, a settled outcome's among them. [`Session::subscribe`] asks for one again.
    #[must_use]
    pub fn held(&self) -> &[Subscription] {
        &self.held
    }

    /// The distinct users the wanted subscriptions follow.
    #[must_use]
    pub fn users(&self) -> usize {
        let mut users: Vec<_> = self.wanted.iter().filter_map(Subscription::user).collect();
        users.sort_unstable();
        users.dedup();
        users.len()
    }

    /// The ids of posts sent on this socket and not yet answered.
    #[must_use]
    pub fn waiting(&self) -> &[u64] {
        &self.waiting
    }

    /// Wants `subscription` from now on, on this socket and every later one, one no longer sent
    /// ([`Session::held`]) included. Gives the frame to send when the socket is open and it is new;
    /// nothing when it was already wanted. Past the limits, or when the venue would not take it, it is
    /// refused and not kept.
    pub fn subscribe(&mut self, subscription: Subscription) -> Result<Option<String>, Refused> {
        if self.wanted.contains(&subscription) {
            return Ok(None);
        }
        subscription.check()?;
        if self.wanted.len() >= self.limits.subscriptions {
            return Err(Refused::Subscriptions { limit: self.limits.subscriptions });
        }
        if let Some(user) = subscription.user()
            && !self.wanted.iter().any(|wanted| wanted.user() == Some(user))
            && self.users() >= self.limits.users
        {
            return Err(Refused::Users { limit: self.limits.users });
        }
        self.held.retain(|held| *held != subscription);
        let frame = self.is_open().then(|| subscribe(&subscription));
        if frame.is_some() {
            self.asked.ask(subscription.clone(), self.now);
        }
        self.wanted.push(subscription);
        Ok(frame)
    }

    /// Stops wanting `subscription`. Gives the frame to send when the socket is open and it was
    /// wanted.
    pub fn unsubscribe(&mut self, subscription: &Subscription) -> Option<String> {
        self.held.retain(|held| held != subscription);
        self.asked.forget(subscription);
        let at = self.wanted.iter().position(|wanted| wanted == subscription)?;
        let gone = self.wanted.remove(at);
        self.is_open().then(|| unsubscribe(&gone))
    }

    /// Gives the next post's id and its frame. Only on an open socket, and only while fewer
    /// than the limit are waiting for an answer. One that has waited a minute is still waited for
    /// but no longer counts: its answer may never come. A build with the `offline` feature refuses
    /// every action.
    pub fn post(&mut self, request: &Post) -> Result<(u64, String), Refused> {
        if OFFLINE && matches!(request, Post::Action(_)) {
            return Err(Refused::Offline);
        }
        if !self.is_open() {
            return Err(Refused::Closed);
        }
        let lately = self.posted.iter().filter(|at| self.now.saturating_sub(**at) < ANSWER_MS).count();
        if lately >= self.limits.posts {
            return Err(Refused::Posts { limit: self.limits.posts });
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.waiting.push(id);
        self.posted.push(self.now);
        Ok((id, post(id, request)))
    }

    /// The time is `now`: what is asked for or posted next is dated by it. A feed says so before each
    /// command, since a quiet socket may have told the session nothing for a while.
    #[cfg_attr(not(any(feature = "native", feature = "web")), allow(dead_code))]
    pub(crate) const fn clock(&mut self, now: u64) {
        if now > self.now {
            self.now = now;
        }
    }

    /// Lets go of the post `id`, which was not sent after all.
    #[cfg_attr(not(feature = "native"), allow(dead_code))]
    pub(crate) fn unsent(&mut self, id: u64) {
        if let Some(at) = self.waiting.iter().position(|waiting| *waiting == id) {
            self.waiting.remove(at);
            self.posted.remove(at);
        }
    }

    /// The socket opened at `now`. Gives the frames that subscribe to everything wanted, in order. What is
    /// on a coin the sockets before it closed on ([`Retry::suspect`]) goes last, until the venue answers it.
    pub fn opened(&mut self, now: u64) -> Vec<String> {
        self.now = self.now.max(now);
        self.link = Link::Open { since: now, heard: now, kept: now, talked: false, pinged: now };
        self.opens.push((now, self.wanted.len()));
        self.asked.opened(&self.wanted, now)
    }

    /// A text frame arrived at `now`. Anything that arrives shows the socket is alive, whether it
    /// reads or not; only a pong or a subscription's data puts off the next ping. A post's answer
    /// or refusal stops it waiting, even one that does not read. A subscription the venue refuses is
    /// sent no more ([`Session::held`]).
    pub fn received(&mut self, now: u64, text: &str) -> Result<Frame, BadFrame> {
        let frame = decode(text);
        self.now = self.now.max(now);
        if let Link::Open { heard, kept, talked, .. } = &mut self.link {
            *heard = (*heard).max(now);
            *talked = true;
            if frame.as_ref().is_ok_and(|frame| !matches!(frame, Frame::Ack(_) | Frame::Error(_) | Frame::Post(_))) {
                *kept = (*kept).max(now);
            }
        }
        let answered = match &frame {
            Ok(Frame::Post(reply)) => Some(reply.id),
            Ok(Frame::Error(refusal)) => {
                if let Some(subscription) = refusal.unserved() {
                    self.asked.answered(&subscription, now);
                    self.hold(|wanted| *wanted == subscription);
                } else if let Some(subscription) = refusal.already_served() {
                    self.asked.answered(&subscription, now);
                }
                refusal.post_id()
            }
            Ok(Frame::Ack(ack)) if ack.method == Method::Subscribe => {
                if let Ok(subscription) = ack.subscription() {
                    self.asked.answered(&subscription, now);
                }
                None
            }
            Ok(_) => None,
            Err(bad) => bad.post_id,
        };
        if let Some(id) = answered {
            self.unsent(id);
        }
        frame
    }

    /// Sends the wanted subscriptions `which` picks no more, and gives them.
    fn hold(&mut self, which: impl Fn(&Subscription) -> bool) -> Vec<Subscription> {
        let (held, wanted) = std::mem::take(&mut self.wanted).into_iter().partition(which);
        self.wanted = wanted;
        self.held.extend(Vec::clone(&held));
        held
    }
}

/// How long a post without an answer counts towards [`Limits::posts`].
const ANSWER_MS: u64 = 60_000;

#[cfg(test)]
#[path = "tests/session.rs"]
mod tests;
