//! [`CoreSigner`]: an ECDSA key, and the SLH-DSA key its address has set if any, signing actions for
//! `/core` ([`crate::utils::sign::core`]). Needs the `slh` feature. Testnet only as of 2026-12-30.
//!
//! It is also a [`Signer`], so the same [`crate::Client`] sends to `/exchange` while the address has
//! no SLH-DSA key, and to `/core` with [`crate::Client::send_core`] and the methods beside it.

use std::future::Future;

use crate::account::keys::auth_state::SetAuthState;
use crate::account::keys::slh::SlhKey;
use crate::account::{LocalKey, SignError, Signature, Signer};
use crate::client::network::Network;
use crate::utils::address::Address;
use crate::utils::sign::core::{self, ActsFor, SlhAuth};
use crate::utils::sign::eip712::{Domain, TypedStruct};
use crate::utils::sign::{L1Action, Map, UserAction};

/// An ECDSA key and, once its address has set one, its SLH-DSA key, acting for an account,
/// subaccount or vault.
pub struct CoreSigner {
    key: LocalKey,
    slh: Option<SlhKey>,
    acts_for: ActsFor,
}

impl CoreSigner {
    /// Signs with `key`, and with `slh` when given: give it exactly when the key's address has set
    /// it (`account::auth_state` says which key is set). Acts for the key's own address; an API
    /// wallet acting for its master, a subaccount or a vault says so with [`CoreSigner::acting_for`].
    #[must_use]
    pub fn new(key: LocalKey, slh: Option<SlhKey>) -> CoreSigner {
        let acts_for = ActsFor::Master(key.address());
        CoreSigner { key, slh, acts_for }
    }

    /// Acts for `acts_for` in every L1 action it signs. User-signed actions and `setAuthState`
    /// always act for the key's own address.
    #[must_use]
    pub const fn acting_for(mut self, acts_for: ActsFor) -> CoreSigner {
        self.acts_for = acts_for;
        self
    }

    /// The ECDSA key's address: the signer, `S` in a request's authentication.
    #[must_use]
    pub const fn address(&self) -> Address {
        self.key.address()
    }

    /// Whom its L1 actions act for.
    #[must_use]
    pub const fn acts_for(&self) -> ActsFor {
        self.acts_for
    }

    /// The SLH-DSA key it signs with, if any.
    #[must_use]
    pub const fn slh(&self) -> Option<&SlhKey> {
        self.slh.as_ref()
    }

    /// The `/core` body of an L1 action at `nonce`, with `expires_after` (unix milliseconds) or
    /// none, acting for [`CoreSigner::acts_for`].
    pub fn sign_action(
        &self,
        network: Network,
        action: &(impl L1Action + ?Sized),
        nonce: u64,
        expires_after: Option<u64>,
    ) -> Result<String, SignError> {
        self.sign_map(network, self.acts_for, &action.action(), nonce, expires_after)
    }

    /// The `/core` body of a user-signed action, at the nonce it was built with (the venue refuses
    /// any other: "Nonce mismatch."). It acts for the key's own address: the venue refuses a
    /// user-signed action from an API wallet. The action is written as the venue writes it back
    /// ([`UserAction::multi_sig_action`]): its `signatureChainId` and `hyperliquidChain` are not used
    /// by `/core`, but they are signed.
    pub fn sign_user_action(
        &self,
        network: Network,
        action: &(impl UserAction + ?Sized),
        expires_after: Option<u64>,
    ) -> Result<String, SignError> {
        let own = ActsFor::Master(self.address());
        self.sign_map(network, own, &action.multi_sig_action(network), action.nonce(), expires_after)
    }

    /// The `setAuthState` action that sets `new_key` for this signer's address, with its proof.
    /// Signing it with [`CoreSigner::sign_auth_state`] takes the current key, if one is set.
    pub fn set_key_action(&self, network: Network, new_key: &SlhKey) -> Result<SetAuthState, SignError> {
        Ok(SetAuthState::set(new_key.prove_possession(network, self.address())?))
    }

    /// The `/core` body of a `setAuthState` action ([`CoreSigner::set_key_action`], or
    /// [`SetAuthState::clear`]), acting for the key's own address.
    pub fn sign_auth_state(
        &self,
        network: Network,
        action: &SetAuthState,
        nonce: u64,
        expires_after: Option<u64>,
    ) -> Result<String, SignError> {
        self.sign_map(network, ActsFor::Master(self.address()), &action.action(), nonce, expires_after)
    }

    fn sign_map(
        &self,
        network: Network,
        acts_for: ActsFor,
        action: &Map,
        nonce: u64,
        expires_after: Option<u64>,
    ) -> Result<String, SignError> {
        let payload = core::payload(network, acts_for, action, nonce, expires_after);
        let signature = self.key.sign_digest(&core::ecdsa_digest(&payload))?;
        let slh: Option<SlhAuth> = self.slh.as_ref().map(|slh| slh.sign(&payload)).transpose()?;
        Ok(core::body(action, acts_for, nonce, expires_after, self.address(), &signature, slh.as_ref()))
    }
}

/// The ECDSA key's address and whom it acts for; never a secret.
impl std::fmt::Debug for CoreSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoreSigner")
            .field("address", &self.address())
            .field("slh", &self.slh)
            .field("acts_for", &self.acts_for)
            .finish()
    }
}

/// Signs EIP-712 data with the ECDSA key, for `/exchange`.
impl Signer for CoreSigner {
    fn address(&self) -> Address {
        self.key.address()
    }

    fn sign_typed(
        &self,
        domain: &Domain,
        data: &TypedStruct<'_>,
    ) -> impl Future<Output = Result<Signature, SignError>> {
        std::future::ready(self.key.sign_digest(&data.digest(domain)))
    }

    fn signature_is_known_good(&self) -> bool {
        true
    }
}
