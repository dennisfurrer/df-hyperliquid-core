//! What the open socket was asked for and has not answered yet, and which coin it closed on. The venue
//! answers subscriptions in the order they were sent. On one that names a coin it does not know it closes
//! the whole socket without a word: a mistyped coin, or an outcome that has settled (mainnet, 2026-12-24:
//! `bbo`, `l2Book`, `trades` and `candle`; an `activeAssetCtx` is refused in words). So the first one
//! without an answer is the one it closed on. Sent again on every socket, it would keep every other
//! subscription down with it.
//!
//! A socket the network drops closes on some subscription too. So a coin is suspected first and sent after
//! everything else, and it is given up only when sockets go on closing right there: on the first suspected
//! coin, with everything before it answered. An answer on a suspected coin clears it, and shows that the
//! sockets close for another reason too, so that socket counts against no coin.

use std::collections::VecDeque;

use crate::live::{Subscription, subscribe};

/// How many sockets close on a coin before the session stops sending what is on it
/// ([`Session::held`](crate::live::Session::held)): the first with others answered before it, and each
/// after that with everything answered but what is suspected.
pub const HELD_AFTER: u32 = 3;

/// How soon after it is asked, and after the answer before it, the venue closes a socket on a
/// subscription. A socket that closes later closed for another reason.
const SOON_MS: u64 = 5_000;

/// What is known of the coin a socket closed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The socket answered nothing, so it could be this coin, or a venue that is down. From the second
    /// such socket in a row the coin goes last, and the answers to the others tell.
    Unsure,
    /// Others were answered before it: the venue is up. Once or twice can be the network.
    Suspected,
    /// What is on it is sent no more.
    Unknown,
}

/// The subscriptions one socket was sent, until each is answered.
#[derive(Debug, Clone, Default)]
pub(super) struct Asked {
    /// Not answered, in the order sent, each with when it was.
    unanswered: VecDeque<(Subscription, u64)>,
    /// When this socket last answered one; `None` while it has answered none.
    answered: Option<u64>,
    /// Whether this socket answered something on a suspected coin.
    cleared: bool,
    /// How many sockets in a row closed without an answer.
    silent: u32,
    /// The coins sent after all others, in this order, until one is answered. Each with how many sockets
    /// closed on it while others were answered.
    suspects: Vec<(String, u32)>,
}

impl Asked {
    /// A socket opened at `now` and is sent every one of `wanted`: gives the frames, in the order given,
    /// what is on a suspected coin last.
    pub(super) fn opened(&mut self, wanted: &[Subscription], now: u64) -> Vec<String> {
        let place = |subscription: &&Subscription| {
            let coin = closes_on(subscription)?;
            self.suspects.iter().position(|(suspect, _)| suspect == coin)
        };
        let mut ordered: Vec<&Subscription> = wanted.iter().collect();
        ordered.sort_by_key(place);
        let frames = ordered.iter().map(|subscription| subscribe(subscription)).collect();
        self.unanswered = ordered.into_iter().map(|subscription| (subscription.clone(), now)).collect();
        (self.answered, self.cleared) = (None, false);
        frames
    }

    /// One more is sent at `now`.
    pub(super) fn ask(&mut self, subscription: Subscription, now: u64) {
        self.unanswered.push_back((subscription, now));
    }

    /// The venue took `subscription` at `now`, or refused it in words. What was sent before it did not
    /// close the socket either.
    pub(super) fn answered(&mut self, subscription: &Subscription, now: u64) {
        self.answered = Some(now);
        self.silent = 0;
        if let Some(at) = self.unanswered.iter().position(|(asked, _)| asked == subscription) {
            self.unanswered.drain(..=at);
        }
        let suspected = self.suspects.len();
        self.forget(subscription);
        self.cleared |= self.suspects.len() < suspected;
    }

    /// Nothing is held against the coin `subscription` is on any more.
    pub(super) fn forget(&mut self, subscription: &Subscription) {
        if let Some(coin) = closes_on(subscription) {
            self.suspects.retain(|(suspect, _)| suspect != coin);
        }
    }

    /// The socket closed at `now`. Gives the first subscription without an answer, when the venue may have
    /// closed on it, and what is known of its coin.
    pub(super) fn closed(&mut self, now: u64) -> Option<(Subscription, Verdict)> {
        let mut unanswered = std::mem::take(&mut self.unanswered).into_iter();
        let (closed_on, asked) = unanswered.next()?;
        let coin = closes_on(&closed_on)?.to_owned();
        let last = self.answered.map_or(asked, |answered| answered.max(asked));
        if now.saturating_sub(last) > SOON_MS {
            return None;
        }
        let closes = |coin: &str| self.suspects.iter().find(|(suspect, _)| suspect == coin).map_or(0, |(_, n)| *n);
        let before = closes(&coin);
        if self.answered.is_none() {
            self.silent = self.silent.saturating_add(1);
            if self.silent > 1 {
                self.forget(&closed_on);
                self.suspects.push((coin, before));
            }
            return Some((closed_on, Verdict::Unsure));
        }
        let alone =
            unanswered.all(|(other, _)| closes_on(&other).is_some_and(|other| other == coin || closes(other) > 0));
        let now_closes = if before == 0 || (alone && !self.cleared) { before + 1 } else { before };
        self.forget(&closed_on);
        if now_closes >= HELD_AFTER {
            return Some((closed_on, Verdict::Unknown));
        }
        self.suspects.push((coin, now_closes));
        Some((closed_on, Verdict::Suspected))
    }
}

/// The coin of a subscription the venue closes the socket on when it does not know the coin.
pub(super) fn closes_on(subscription: &Subscription) -> Option<&str> {
    match subscription {
        Subscription::Bbo { coin }
        | Subscription::L2Book { coin, .. }
        | Subscription::L2 { coin, .. }
        | Subscription::Trades { coin }
        | Subscription::Candle { coin, .. } => Some(coin),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/asked.rs"]
mod tests;
