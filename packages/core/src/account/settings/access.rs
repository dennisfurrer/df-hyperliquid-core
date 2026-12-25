//! What the venue's own interface asks about an account before it lets it trade: `legalCheck`, and
//! whether it is a VIP (`isVip`). The docs list neither; the shapes are what mainnet answered on
//! 2026-12-24, and the codes are as `@nktkas/hyperliquid` 0.33.3 names them.

use crate::client::{ApiError, Transport, info, user_request};
use crate::utils::Address;
use serde::{Deserialize, Deserializer};

/// `{"type":"legalCheck","user":..}`.
#[must_use]
pub fn legal_check_request(user: Address) -> String {
    user_request("legalCheck", user)
}

/// `{"type":"isVip","user":..}`.
#[must_use]
pub fn is_vip_request(user: Address) -> String {
    user_request("isVip", user)
}

/// Whether the interface lets `user` trade from where the request comes from.
pub async fn legal_check(transport: &impl Transport, user: Address) -> Result<LegalCheck, ApiError> {
    info(transport, legal_check_request(user)).await
}

/// Whether the venue counts `user` as a VIP; `None` when it does not say.
pub async fn is_vip(transport: &impl Transport, user: Address) -> Result<Option<bool>, ApiError> {
    info(transport, is_vip_request(user)).await
}

/// `legalCheck`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct LegalCheck {
    /// Whether the account has accepted the terms (`acceptedTerms`).
    pub accepted_terms: bool,
    /// Whether the account may use the interface (`userAllowed`).
    pub user_allowed: bool,
    /// What the interface holds back.
    pub restrictions: Restrictions,
}

/// What the venue's interface holds back from where the request comes from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Restrictions {
    /// `n`: nothing.
    None,
    /// `a`: every action.
    Actions,
    /// `o`: outcome markets.
    Outcomes,
    /// `u`: what a user in the United Kingdom may not see.
    UnitedKingdom,
    /// A code this build does not know, kept as spelled.
    Other(String),
}

/// From the one-letter code the venue answers.
impl<'de> Deserialize<'de> for Restrictions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(deserializer)?.as_str() {
            "n" => Restrictions::None,
            "a" => Restrictions::Actions,
            "o" => Restrictions::Outcomes,
            "u" => Restrictions::UnitedKingdom,
            other => Restrictions::Other(other.to_owned()),
        })
    }
}
