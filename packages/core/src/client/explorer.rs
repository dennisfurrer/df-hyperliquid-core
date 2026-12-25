//! The L1 explorer: a block with its transactions, one transaction by its hash, or an address's most
//! recent ones. It shows every action the venue took, and why it refused one ([`Transaction::error`]).
//! It is served beside HyperEVM's JSON-RPC ([`Network::explorer_url`]) and counts against the same
//! limit as `/info`, 40 a read, more for old blocks. The docs give its weight and not its shapes, which
//! are what mainnet answered on 2026-12-24.
//!
//! ```no_run
//! use df_hyperliquid_core::client::explorer;
//! use df_hyperliquid_core::client::native::{Native, clock};
//! use df_hyperliquid_core::{Client, Network};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let client = Client::reader(Native::new(), Network::Mainnet, clock);
//! let block = explorer::block(&client, 1_000_000_000).await?;
//! for tx in &block.txs {
//!     println!("{} {} {}", tx.user, tx.kind(), tx.error.as_deref().unwrap_or("ok"));
//! }
//! # Ok(())
//! # }
//! ```
//!
//! [`Network::explorer_url`]: crate::client::Network::explorer_url

use crate::client::http::transport::calls::unreadable;
use crate::client::{ApiError, Transport, info_request, user_request};
use crate::utils::{Address, Json};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// The path the explorer's reads are posted to, on [`Network::explorer_url`]'s host.
///
/// [`Network::explorer_url`]: crate::client::Network::explorer_url
pub const EXPLORER: &str = "/explorer";

/// `{"type":"blockDetails","height":..}`.
#[must_use]
pub fn block_request(height: u64) -> String {
    info_request("blockDetails", &[("height", Json::Number(height.to_string()))])
}

/// `{"type":"txDetails","hash":..}`.
#[must_use]
pub fn transaction_request(hash: &str) -> String {
    info_request("txDetails", &[("hash", Json::String(hash.to_owned()))])
}

/// `{"type":"userDetails","user":..}`.
#[must_use]
pub fn user_transactions_request(user: Address) -> String {
    user_request("userDetails", user)
}

/// The block at `height`, with every transaction in it.
pub async fn block(transport: &impl Transport, height: u64) -> Result<Block, ApiError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        block_details: Block,
    }
    read::<Answer>(transport, block_request(height)).await.map(|answer| answer.block_details)
}

/// The transaction with `hash`, `0x` and 64 hex digits, as an answer or a fill names it.
pub async fn transaction(transport: &impl Transport, hash: &str) -> Result<Transaction, ApiError> {
    #[derive(Deserialize)]
    struct Answer {
        tx: Transaction,
    }
    read::<Answer>(transport, transaction_request(hash)).await.map(|answer| answer.tx)
}

/// `user`'s most recent transactions, newest first; none for an address that never acted.
pub async fn user_transactions(transport: &impl Transport, user: Address) -> Result<Vec<Transaction>, ApiError> {
    #[derive(Deserialize)]
    struct Answer {
        txs: Vec<Transaction>,
    }
    read::<Answer>(transport, user_transactions_request(user)).await.map(|answer| answer.txs)
}

/// One read. What the explorer will not answer comes as `{"type":"error","message":..}` with HTTP 200:
/// [`ApiError::Refused`].
async fn read<R: DeserializeOwned>(transport: &impl Transport, request: String) -> Result<R, ApiError> {
    #[derive(Deserialize)]
    struct Refusal {
        message: String,
    }
    let text = transport.post(EXPLORER, request).await?;
    serde_json::from_str(&text).map_err(|error| match serde_json::from_str::<Refusal>(&text) {
        Ok(refusal) => ApiError::Refused(refusal.message),
        Err(_) => ApiError::Unreadable { path: EXPLORER, detail: unreadable(&error, &text) },
    })
}

/// One L1 block.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Block {
    /// The block's height.
    pub height: u64,
    /// When it was made (`blockTime`), milliseconds.
    pub block_time: u64,
    /// The block's hash.
    pub hash: String,
    /// The validator that proposed it.
    pub proposer: Address,
    /// How many transactions it holds (`numTxs`).
    pub num_txs: u64,
    /// The transactions, in the order executed.
    #[serde(default)]
    pub txs: Vec<Transaction>,
}

/// One transaction: an action the venue took, whether or not it went through.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Transaction {
    /// When its block was made, milliseconds.
    pub time: u64,
    /// The account it acted for.
    pub user: Address,
    /// The action as posted, keys in order.
    pub action: Json,
    /// The height of its block.
    pub block: u64,
    /// The transaction's hash.
    pub hash: String,
    /// Why the venue refused it; `None` for one that went through.
    #[serde(default)]
    pub error: Option<String>,
}

impl Transaction {
    /// The action's `type`, such as `order`; empty when it names none.
    #[must_use]
    pub fn kind(&self) -> &str {
        self.action.get("type").and_then(Json::as_str).unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "tests/explorer.rs"]
mod tests;
