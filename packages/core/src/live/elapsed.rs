//! The time a feed hands its [`Session`](crate::live::Session): milliseconds since the feed started,
//! from a monotonic clock, so a system clock set back does not hide a dead socket. Some monotonic clocks
//! stand still while the machine sleeps; what the system clock ran ahead by is added, so a socket that
//! died meanwhile is given up on waking. A system clock set forward looks the same: a quiet socket is
//! dialled again for it.

/// How far the system clock runs ahead of the monotonic one before the machine is taken to have slept.
const SLEPT_MS: u64 = 1_000;

/// Both clocks as last read, and how long the machine slept in all.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Elapsed {
    monotonic: u64,
    system: u64,
    slept: u64,
}

impl Elapsed {
    /// From the monotonic clock at zero and the system clock at `system`, in milliseconds.
    pub(crate) const fn new(system: u64) -> Elapsed {
        Elapsed { monotonic: 0, system, slept: 0 }
    }

    /// The time now, from both clocks.
    pub(crate) fn at(&mut self, monotonic: u64, system: u64) -> u64 {
        let ran = monotonic.saturating_sub(self.monotonic);
        let ahead = system.saturating_sub(self.system).saturating_sub(ran);
        if ahead > SLEPT_MS {
            self.slept = self.slept.saturating_add(ahead);
        }
        (self.monotonic, self.system) = (monotonic, system);
        monotonic.saturating_add(self.slept)
    }

    /// The monotonic clock's reading at `time`.
    #[cfg_attr(not(feature = "native"), allow(dead_code))]
    pub(crate) const fn monotonic(&self, time: u64) -> u64 {
        time.saturating_sub(self.slept)
    }
}

#[cfg(test)]
#[path = "tests/elapsed.rs"]
mod tests;
