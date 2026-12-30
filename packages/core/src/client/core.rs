//! How a [`Client`] whose signer is a [`CoreSigner`] signs and sends actions to `/core`: every action
//! of an address that has set an SLH-DSA key, which `/exchange` refuses. Needs the `slh` feature.
//! Testnet only as of 2026-12-30, and the venue's spec may still change.
//!
//! Each action sent with a key set carries an SLH-DSA signature, which takes about 70 ms to make
//! (on an Apple M5 Max, release build) on the thread that calls these methods, against tens of
//! microseconds for the ECDSA signature alone. To keep a runtime's thread free, sign with
//! [`CoreSigner::sign_action`] inside `spawn_blocking` and post the body with
//! [`core`](crate::client::core()).
//!
//! These go over HTTP only: the venue documents no websocket `post` for `/core`.
//!
//! ```no_run
//! use df_hyperliquid_core::account::{CoreSigner, LocalKey, SlhKey, auth_state};
//! use df_hyperliquid_core::client::native::{Native, clock};
//! use df_hyperliquid_core::trade::Noop;
//! use df_hyperliquid_core::{Client, Network};
//!
//! # async fn run(key: LocalKey, slh: SlhKey) -> Result<(), Box<dyn std::error::Error>> {
//! let client = Client::new(Native::new(), Network::Testnet, clock, CoreSigner::new(key, Some(slh)));
//! client.send_core(&Noop).await?;
//! # Ok(())
//! # }
//! ```

use crate::account::{CoreSigner, SetAuthState, SignError, SlhKey};
use crate::client::{Accepted, Client, Http, SendError, core};
use crate::utils::sign::{L1Action, UserAction};

impl<H: Http> Client<H, CoreSigner> {
    /// Signs an L1 action for `/core` at the next nonce, acting for [`CoreSigner::acts_for`], with
    /// the expiry [`Client::expiring_after`] sets, and gives the body without sending it.
    pub fn sign_core(&self, action: &(impl L1Action + ?Sized)) -> Result<String, SignError> {
        self.signer.sign_action(self.network(), action, self.next_nonce(), self.expiry())
    }

    /// Signs an L1 action for `/core` ([`Client::sign_core`]) and sends it once.
    pub async fn send_core(&self, action: &(impl L1Action + ?Sized)) -> Result<Accepted, SendError> {
        let body = self.sign_core(action)?;
        Ok(core(&self.api, body).await?)
    }

    /// Signs a user-signed action for `/core` at the nonce it was built with, acting for the key's
    /// own address, and sends it once. It carries the expiry [`Client::expiring_after`] sets, which
    /// `/core` takes for every action.
    pub async fn send_core_user(&self, action: &(impl UserAction + ?Sized)) -> Result<Accepted, SendError> {
        let body = self.signer.sign_user_action(self.network(), action, self.expiry())?;
        Ok(core(&self.api, body).await?)
    }

    /// Sets `new_key` as the SLH-DSA key of the signer's address, replacing the one it has, if any.
    /// From the next block every action the address signs needs `new_key`: give it to a new
    /// [`CoreSigner`] and back it up first ([`SlhKey::to_bytes`]). A lost key cannot be cleared.
    pub async fn set_slh_key(&self, new_key: &SlhKey) -> Result<Accepted, SendError> {
        let action = self.signer.set_key_action(self.network(), new_key)?;
        self.send_auth_state(&action).await
    }

    /// Clears the SLH-DSA key of the signer's address; signed by that key. From the next block the
    /// address acts through `/exchange` again.
    pub async fn clear_slh_key(&self) -> Result<Accepted, SendError> {
        self.send_auth_state(&SetAuthState::clear()).await
    }

    async fn send_auth_state(&self, action: &SetAuthState) -> Result<Accepted, SendError> {
        let body = self.signer.sign_auth_state(self.network(), action, self.next_nonce(), self.expiry())?;
        Ok(core(&self.api, body).await?)
    }
}

#[cfg(test)]
#[path = "tests/core.rs"]
mod tests;
