//! The session's clock: its rules in milliseconds ([`Timing`]), what a tick asks of the socket's
//! owner, and how long a closed socket waits before it connects again.

use crate::live::Subscription;
use crate::live::session::asked::{Verdict, closes_on_its_coin};
use crate::live::session::{Link, MAX_MESSAGES_PER_MINUTE, Session};

/// The longest a feed dials for, name lookup, TLS and handshake together; [`Timing::silent_ms`] when
/// that is shorter. A dial nobody answers would otherwise take minutes to fail.
pub const MAX_DIAL_MS: u64 = 10_000;

/// The clock's rules, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Ping a socket no pong or data has arrived on for this long. The venue closes one it has
    /// sent nothing to for 60 s, and its acks do not count; a ping makes it send a pong.
    pub ping_after_ms: u64,
    /// A socket nothing has arrived on for this long, pong included, is dead. The venue would
    /// have closed it by now; when no close came, the connection is half open.
    pub silent_ms: u64,
    /// A socket open this long that heard something worked: the next failure starts the
    /// reconnect delays over. One dropped sooner keeps backing off.
    pub steady_ms: u64,
    /// The first reconnect delay; each failure after doubles it.
    pub first_retry_ms: u64,
    /// The longest reconnect delay, before jitter adds up to a quarter.
    pub last_retry_ms: u64,
}

impl Timing {
    /// A 30 s ping, dead after 60 s of nothing (the venue's own idle limit), and reconnects
    /// 250 ms doubling to 20 s.
    pub const DEFAULT: Timing = Timing {
        ping_after_ms: 30_000,
        silent_ms: 60_000,
        steady_ms: 30_000,
        first_retry_ms: 250,
        last_retry_ms: 20_000,
    };
}

impl Default for Timing {
    fn default() -> Self {
        Timing::DEFAULT
    }
}

/// What a tick asks of the socket's owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tick {
    /// Nothing to do yet.
    Wait,
    /// Send [`crate::live::request::PING`].
    Ping,
    /// Nothing has arrived for too long: close the socket, call [`Session::closed`], and
    /// connect again after the delay it gives.
    Reconnect,
}

/// What a closed socket leaves behind.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Retry {
    /// Wait this long, then connect again.
    pub after_ms: u64,
    /// Posts sent and never answered. Unknown, not failed: an action among them may have
    /// landed, so none is sent again; read the account to find out.
    pub unanswered: Vec<u64>,
    /// The first subscription the venue had not answered when the socket closed soon after it was sent.
    /// The venue closes a socket on a coin it does not know, so one that comes back here is the likely
    /// reason.
    pub suspect: Option<Subscription>,
    /// What the session stopped sending because of this close: the suspect, and the other
    /// subscriptions on its coin that the venue closes sockets on ([`Session::held`]).
    pub held: Vec<Subscription>,
}

impl Session {
    /// What the socket needs at `now`: a ping after [`Timing::ping_after_ms`] with no pong or
    /// data (once, until one arrives or as long again passes), or a reconnect after
    /// [`Timing::silent_ms`] of nothing at all.
    pub fn tick(&mut self, now: u64) -> Tick {
        self.now = self.now.max(now);
        let Link::Open { heard, kept, pinged, .. } = &mut self.link else { return Tick::Wait };
        if now.saturating_sub(*heard) >= self.timing.silent_ms {
            return Tick::Reconnect;
        }
        if now.saturating_sub((*kept).max(*pinged)) >= self.timing.ping_after_ms {
            *pinged = now;
            return Tick::Ping;
        }
        Tick::Wait
    }

    /// When a tick next has something to do; `None` while closed.
    #[must_use]
    pub fn due(&self) -> Option<u64> {
        let Link::Open { heard, kept, pinged, .. } = self.link else { return None };
        let ping = kept.max(pinged).saturating_add(self.timing.ping_after_ms);
        let silent = heard.saturating_add(self.timing.silent_ms);
        Some(ping.min(silent))
    }

    /// The socket closed at `now`, or a connect failed. Gives how long to wait before the next
    /// connect, and the posts left unanswered. The wait doubles from
    /// [`Timing::first_retry_ms`] to [`Timing::last_retry_ms`] and `random` adds up to a quarter
    /// more, so many clients dropped at once do not return at once. It starts over after a
    /// socket that held ([`Timing::steady_ms`]). There is no last attempt.
    ///
    /// A subscription the venue closed [`HELD_AFTER`](crate::live::session::HELD_AFTER) sockets on,
    /// while it answered others, is sent no more, and the wait goes back to a second or less.
    ///
    /// Every socket is sent every subscription, so with many of them (over 220 or so) sockets that keep
    /// closing would pass the messages the venue allows a minute
    /// ([`MAX_MESSAGES_PER_MINUTE`](crate::live::MAX_MESSAGES_PER_MINUTE)): then the wait is until the
    /// minute has room for them again.
    pub fn closed(&mut self, now: u64, random: u64) -> Retry {
        if let Link::Open { since, talked: true, .. } = self.link
            && now.saturating_sub(since) >= self.timing.steady_ms
        {
            self.failures = 0;
        }
        let (mut suspect, mut held) = (None, Vec::new());
        if self.is_open()
            && let Some((closed_on, verdict)) = self.asked.closed(now)
            && let Some(at) = self.wanted.iter().position(|wanted| *wanted == closed_on)
        {
            match verdict {
                Verdict::Again => {}
                Verdict::Last => self.wanted[at..].rotate_left(1),
                Verdict::Hold => {
                    let on_its_coin = |wanted: &Subscription| {
                        closes_on_its_coin(wanted)
                            && closes_on_its_coin(&closed_on)
                            && wanted.coin() == closed_on.coin()
                    };
                    held = self.hold(|wanted| *wanted == closed_on || on_its_coin(wanted));
                    self.failures = self.failures.min(2);
                }
            }
            suspect = Some(closed_on);
        }
        self.now = self.now.max(now);
        self.link = Link::Closed;
        self.posted.clear();
        let doubled = 1u64.checked_shl(self.failures).unwrap_or(u64::MAX);
        let step = self.timing.first_retry_ms.saturating_mul(doubled).min(self.timing.last_retry_ms);
        let jitter = random % (step / 4).saturating_add(1);
        self.failures = self.failures.saturating_add(1);
        let after_ms = step.saturating_add(jitter).max(self.until_room(now));
        Retry { after_ms, unanswered: std::mem::take(&mut self.waiting), suspect, held }
    }

    /// How long until the last minute's subscriptions leave room to send every wanted one again.
    fn until_room(&mut self, now: u64) -> u64 {
        self.opens.retain(|(at, _)| now.saturating_sub(*at) < MINUTE_MS);
        let mut sent: usize = self.opens.iter().map(|(_, count)| count).sum();
        let mut wait = 0;
        for (at, count) in &self.opens {
            if sent.saturating_add(self.wanted.len()) <= MAX_MESSAGES_PER_MINUTE {
                break;
            }
            sent -= count;
            wait = at.saturating_add(MINUTE_MS).saturating_sub(now);
        }
        wait
    }
}

const MINUTE_MS: u64 = 60_000;

#[cfg(test)]
#[path = "tests/timing.rs"]
mod tests;
