//! What the open socket was asked for and has not answered yet, and which subscription it closed on.
//! The venue answers subscriptions in the order they were sent. On one that names a coin it does not
//! know it closes the whole socket without a word: a mistyped coin, or an outcome that has settled
//! (mainnet, 2026-12-24: `bbo`, `l2Book`, `trades` and `candle`; an `activeAssetCtx` is refused in
//! words). So the first one without an answer is the one it closed on. Sent again on every socket, it
//! would keep every other subscription down with it.

use std::collections::VecDeque;

use crate::live::Subscription;

/// How many sockets the venue closes on one subscription, while it answers others, before the session
/// stops sending it ([`Session::held`](crate::live::Session::held)).
pub const HELD_AFTER: u32 = 2;

/// How soon after it is asked the venue closes a socket on a subscription. A socket that closes later
/// closed for another reason.
const SOON_MS: u64 = 10_000;

/// What to do with the subscription a socket closed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// Send it again: once can be the network.
    Again,
    /// Send it after the others: two sockets closed with nothing answered, so it could be this
    /// subscription, or the venue. Once others go first, their answers tell.
    Last,
    /// Send it no more.
    Hold,
}

/// The subscriptions one socket was sent, until each is answered.
#[derive(Debug, Clone, Default)]
pub(super) struct Asked {
    /// Not answered, in the order sent, each with when it was.
    unanswered: VecDeque<(Subscription, u64)>,
    /// Whether this socket answered any.
    answers: bool,
    /// How many sockets closed on each, until one answers it.
    strikes: Vec<(Subscription, u32)>,
    /// How many sockets in a row closed soon with nothing answered.
    silent: u32,
}

impl Asked {
    /// A socket opened at `now` and is sent every one of `wanted`.
    pub(super) fn opened(&mut self, wanted: &[Subscription], now: u64) {
        self.unanswered = wanted.iter().map(|subscription| (subscription.clone(), now)).collect();
        self.answers = false;
    }

    /// One more is sent at `now`.
    pub(super) fn ask(&mut self, subscription: Subscription, now: u64) {
        self.unanswered.push_back((subscription, now));
    }

    /// The venue took `subscription` or refused it in words. What was sent before it did not close the
    /// socket either.
    pub(super) fn answered(&mut self, subscription: &Subscription) {
        self.answers = true;
        self.silent = 0;
        if let Some(at) = self.unanswered.iter().position(|(asked, _)| asked == subscription) {
            self.unanswered.drain(..=at);
        }
        self.strikes.retain(|(struck, _)| struck != subscription);
    }

    /// The socket closed at `now`. Gives the first subscription without an answer, when it was asked just
    /// before, and what to do with it.
    pub(super) fn closed(&mut self, now: u64) -> Option<(Subscription, Verdict)> {
        let (suspect, asked) = std::mem::take(&mut self.unanswered).pop_front()?;
        if now.saturating_sub(asked) > SOON_MS {
            return None;
        }
        if !self.answers {
            self.silent = self.silent.saturating_add(1);
            let verdict = if self.silent >= HELD_AFTER { Verdict::Last } else { Verdict::Again };
            return Some((suspect, verdict));
        }
        let strikes = match self.strikes.iter_mut().find(|(struck, _)| *struck == suspect) {
            Some((_, strikes)) => {
                *strikes = strikes.saturating_add(1);
                *strikes
            }
            None => {
                self.strikes.push((suspect.clone(), 1));
                1
            }
        };
        let verdict = if strikes >= HELD_AFTER { Verdict::Hold } else { Verdict::Again };
        if verdict == Verdict::Hold {
            self.strikes.retain(|(struck, _)| *struck != suspect);
        }
        Some((suspect, verdict))
    }
}

/// Whether the venue closes the socket on `subscription` when it does not know its coin.
pub(super) const fn closes_on_its_coin(subscription: &Subscription) -> bool {
    matches!(
        subscription,
        Subscription::Bbo { .. }
            | Subscription::L2Book { .. }
            | Subscription::L2 { .. }
            | Subscription::Trades { .. }
            | Subscription::Candle { .. }
    )
}

#[cfg(test)]
#[path = "tests/asked.rs"]
mod tests;
