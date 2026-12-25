//! What validators are voting on: the `validatorL1Votes` read, and a validator's vote to take a perp
//! off the main dex (`validatorL1Vote`). The docs list neither; the shapes are what mainnet answered
//! on 2026-12-24 and what testnet's node reads and hashes as signed here.

use crate::client::{ApiError, Transport, info, info_request};
use crate::utils::sign::{L1Action, Map};
use crate::utils::{Address, Json};
use serde::{Deserialize, Deserializer};

/// `{"type":"validatorL1Votes"}`.
#[must_use]
pub fn validator_l1_votes_request() -> String {
    info_request("validatorL1Votes", &[])
}

/// Every vote still open.
pub async fn validator_l1_votes(transport: &impl Transport) -> Result<Vec<OpenVote>, ApiError> {
    info(transport, validator_l1_votes_request()).await
}

/// One question the validators are voting on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct OpenVote {
    /// When the vote lapses, milliseconds (`expireTime`).
    pub expire_time: u64,
    /// What is voted on.
    pub action: Proposal,
    /// The validators that have voted for it.
    #[serde(default)]
    pub votes: Vec<Address>,
    /// Whether enough stake has voted for it to pass (`quorumReached`).
    #[serde(default)]
    pub quorum_reached: bool,
}

/// What a vote would do.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Proposal {
    /// `D`: takes the coin off the main perp dex.
    Delist(String),
    /// Any other, as written: an outcome market to register, or one this build does not know.
    Other(Json),
}

impl<'de> Deserialize<'de> for Proposal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let json = Json::deserialize(deserializer)?;
        Ok(match json.get("D").and_then(Json::as_str) {
            Some(coin) => Proposal::Delist(coin.to_owned()),
            None => Proposal::Other(json),
        })
    }
}

/// `validatorL1Vote`: `{type, D}`, a validator's vote to take a coin off the main perp dex, sent by the
/// validator's own key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatorL1Vote {
    delist: String,
}

impl ValidatorL1Vote {
    /// Votes to take `coin` (`ATOM`) off the main perp dex.
    #[must_use]
    pub fn delist(coin: &str) -> ValidatorL1Vote {
        ValidatorL1Vote { delist: coin.to_owned() }
    }
}

impl L1Action for ValidatorL1Vote {
    fn action(&self) -> Map {
        Map::new().put("type", "validatorL1Vote").put("D", self.delist.clone())
    }
}

#[cfg(test)]
#[path = "tests/votes.rs"]
mod tests;
