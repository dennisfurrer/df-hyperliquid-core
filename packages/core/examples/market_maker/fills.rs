//! Which fills the inventory has taken. `userFills` opens every connection with a snapshot of the
//! account's latest fills, and the feed subscribes again after each reconnect, so the same fill can
//! arrive more than once and a fill made while the socket was down arrives only in a snapshot.
//! A fill is taken once: when it is later than the starting position's read and not taken before.

use std::collections::HashMap;

/// How many fills are remembered before the oldest half is forgotten.
const KEEP: usize = 10_000;

/// The fills taken so far, by trade id and order id.
#[derive(Debug, Clone, Default)]
pub struct SeenFills {
    /// Fills at or before this time, in milliseconds, are never taken: the starting position
    /// holds them, or they were taken and forgotten.
    since: u64,
    /// Each fill taken after `since`, by its trade id and order id, with its time. The order id
    /// is in the key because both sides of a trade share the trade id, and both can be this
    /// account's.
    taken: HashMap<(u64, u64), u64>,
}

impl SeenFills {
    /// Takes no fill at or before `since`, in milliseconds.
    pub fn new(since: u64) -> SeenFills {
        SeenFills { since, taken: HashMap::new() }
    }

    /// Whether the fill is new, and records it when it is.
    pub fn take(&mut self, tid: u64, oid: u64, time: u64) -> bool {
        if time <= self.since || self.taken.insert((tid, oid), time).is_some() {
            return false;
        }
        if self.taken.len() > KEEP {
            self.forget_oldest_half();
        }
        true
    }

    /// Forgets the older half of the fills taken and raises `since` to the newest forgotten, so
    /// none of them is taken again.
    fn forget_oldest_half(&mut self) {
        let mut times: Vec<u64> = self.taken.values().copied().collect();
        times.sort_unstable();
        let cutoff = times[times.len() / 2];
        self.since = self.since.max(cutoff);
        self.taken.retain(|_, time| *time > cutoff);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fill_is_taken_once_and_only_after_the_start() {
        let mut seen = SeenFills::new(1_000);
        assert!(!seen.take(1, 10, 900), "the starting position holds it");
        assert!(!seen.take(2, 10, 1_000), "the starting position holds it");
        assert!(seen.take(3, 10, 1_001));
        assert!(!seen.take(3, 10, 1_001), "the same fill again, from a snapshot");
        assert!(seen.take(3, 11, 1_001), "the other side of the same trade");
    }

    #[test]
    fn a_forgotten_fill_is_still_not_taken_again() {
        let mut seen = SeenFills::new(0);
        for tid in 1..=u64::try_from(KEEP).expect("fits") + 1 {
            assert!(seen.take(tid, 0, tid));
        }
        assert!(seen.taken.len() <= KEEP);
        for tid in 1..=u64::try_from(KEEP).expect("fits") + 1 {
            assert!(!seen.take(tid, 0, tid), "fill {tid} again");
        }
    }
}
