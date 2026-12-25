//! `userAuthState`: the keys that must sign an address's actions besides its own. The one kind so far
//! is SLH-DSA, a signature scheme meant to hold against quantum computers. An address that has set one
//! can no longer act through `/exchange`, which is where this crate sends: its actions go to the
//! venue's `/core`, on testnet only as of 2026-12-24.

use crate::client::{ApiError, Transport, info, user_request};
use crate::utils::Address;
use serde::Deserialize;

/// `{"type":"userAuthState","user":..}`.
#[must_use]
pub fn auth_state_request(user: Address) -> String {
    user_request("userAuthState", user)
}

/// Reads the keys `user` has set.
pub async fn auth_state(transport: &impl Transport, user: Address) -> Result<AuthState, ApiError> {
    info(transport, auth_state_request(user)).await
}

/// `userAuthState`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AuthState {
    /// The SLH-DSA-SHA2-128s public key, 32 bytes in hex (`slhPubKey`); `None` when none is set.
    #[serde(default)]
    pub slh_pub_key: Option<String>,
}

impl AuthState {
    /// Whether the address's own key is enough, as `/exchange` needs.
    #[must_use]
    pub const fn signs_alone(&self) -> bool {
        self.slh_pub_key.is_none()
    }
}
