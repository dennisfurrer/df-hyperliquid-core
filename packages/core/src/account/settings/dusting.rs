//! `spotUser`: whether the venue sells an account's spot dust. At 00:00 UTC each day it sells, for
//! USDC, every balance under one lot of its token and worth at most a dollar, unless the account has
//! opted out ([`WebData3`](crate::live::WebData3) says whether it has).

use crate::account::{ActionKind, Signers};
use crate::utils::sign::{L1Action, Map};

/// `spotUser`: `{type, toggleSpotDusting: {optOut}}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpotUser {
    opt_out: bool,
}

impl SpotUser {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::SpotUser.signers();

    /// The venue leaves the account's dust alone.
    #[must_use]
    pub const fn keep_dust() -> SpotUser {
        SpotUser { opt_out: true }
    }

    /// The venue sells the account's dust, as it does for an account that never said.
    #[must_use]
    pub const fn sell_dust() -> SpotUser {
        SpotUser { opt_out: false }
    }
}

impl L1Action for SpotUser {
    fn action(&self) -> Map {
        Map::new().put("type", "spotUser").put("toggleSpotDusting", Map::new().put("optOut", self.opt_out))
    }
}
