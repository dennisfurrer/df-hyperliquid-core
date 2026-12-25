//! `evmUserModify`: which HyperEVM blocks take an account's transactions. Small blocks come every
//! second with a gas limit of 3 million, big ones every minute with 30 million, enough to deploy a
//! large contract (the docs' figures of 2026-12-24).
//! [`using_big_blocks`](crate::client::evm::rpc::eth::using_big_blocks) reads which an address uses.

use crate::account::{ActionKind, Signers};
use crate::utils::sign::{L1Action, Map};

/// `evmUserModify`: `{type, usingBigBlocks}`. It applies to every HyperEVM transaction of the account
/// until changed back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvmUserModify {
    big: bool,
}

impl EvmUserModify {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::EvmUserModify.signers();

    /// The account's transactions go into big blocks.
    #[must_use]
    pub const fn big_blocks() -> EvmUserModify {
        EvmUserModify { big: true }
    }

    /// The account's transactions go into small blocks, as every account's do at first.
    #[must_use]
    pub const fn small_blocks() -> EvmUserModify {
        EvmUserModify { big: false }
    }
}

impl L1Action for EvmUserModify {
    fn action(&self) -> Map {
        Map::new().put("type", "evmUserModify").put("usingBigBlocks", self.big)
    }
}
