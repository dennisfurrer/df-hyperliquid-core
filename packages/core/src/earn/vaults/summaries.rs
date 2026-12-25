//! `vaultSummaries`: vaults opened in the last two hours, as `@nktkas/hyperliquid` 0.33.3 describes
//! the read. The docs do not list it. The venue's page of every vault is a file outside the API.

use crate::client::{ApiError, Transport, info, info_request};
use crate::earn::vaults::reads::Relationship;
use crate::utils::{Address, Dec};
use serde::Deserialize;

/// `{"type":"vaultSummaries"}`.
#[must_use]
pub fn vault_summaries_request() -> String {
    info_request("vaultSummaries", &[])
}

/// The newest vaults; often none.
pub async fn vault_summaries(transport: &impl Transport) -> Result<Vec<VaultSummary>, ApiError> {
    info(transport, vault_summaries_request()).await
}

/// One vault, in brief.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct VaultSummary {
    /// The vault's name.
    pub name: String,
    /// The vault's address (`vaultAddress`).
    pub vault_address: Address,
    /// The leader's address.
    pub leader: Address,
    /// Everything in it, in USDC.
    pub tvl: Dec,
    /// Whether it is closed (`isClosed`).
    #[serde(default)]
    pub is_closed: bool,
    /// Whether it leads strategy vaults, is one, or neither.
    #[serde(default)]
    pub relationship: Relationship,
    /// When it was opened (`createTimeMillis`), milliseconds.
    #[serde(default)]
    pub create_time_millis: u64,
}
