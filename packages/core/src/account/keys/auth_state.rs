//! The keys that must sign an address's actions besides its own: `userAuthState` reads them and
//! `setAuthState` sets them. The one kind so far is SLH-DSA, a signature scheme meant to hold against
//! quantum computers. An address that has set one can no longer act through `/exchange`: its actions
//! go to the venue's `/core` ([`crate::utils::sign::core`]), on testnet only as of 2026-12-30.

use crate::account::keys::signers::{ActionKind, Signers};
use crate::client::{ApiError, Transport, info, user_request};
use crate::utils::Address;
use crate::utils::sign::core::SlhAuth;
use crate::utils::sign::{L1Action, Map, Value};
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
    /// Whether the address's own key is enough, as `/exchange` needs. When it is not, actions go to
    /// `/core` with both signatures.
    #[must_use]
    pub const fn signs_alone(&self) -> bool {
        self.slh_pub_key.is_none()
    }
}

/// `setAuthState`: sets, replaces or clears the SLH-DSA key of the address that signs it. `/core` only.
///
/// To set or replace a key, `slh` holds the new key and its signature over
/// [`key_message`](crate::utils::sign::core::key_message) for the signer
/// (`SlhKey::prove_possession` with the `slh` feature). The action itself is signed like any other
/// on `/core`: by the ECDSA key, and by the current SLH-DSA key if one is set. To clear the key,
/// `slh` is `None`, and the current key signs it.
///
/// Back the new key up before sending this. Once it is set, every action the address signs needs
/// it, including the one that clears it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetAuthState {
    slh: Option<SlhAuth>,
}

impl SetAuthState {
    /// The address's own key only: it sets the key of whoever signs it.
    pub const KEY: Signers = ActionKind::SetAuthState.signers();

    /// Sets the key `proof` was made by; `proof` is that key's signature over the key message.
    #[must_use]
    pub const fn set(proof: SlhAuth) -> SetAuthState {
        SetAuthState { slh: Some(proof) }
    }

    /// Clears the key.
    #[must_use]
    pub const fn clear() -> SetAuthState {
        SetAuthState { slh: None }
    }

    /// The key it sets and that key's proof; `None` when it clears the key.
    #[must_use]
    pub const fn slh(&self) -> Option<&SlhAuth> {
        self.slh.as_ref()
    }
}

impl L1Action for SetAuthState {
    fn action(&self) -> Map {
        let slh = self.slh.as_ref().map_or(Value::Nil, |slh| slh.to_map().into());
        Map::new().put("type", "setAuthState").put("slh", slh)
    }
}
