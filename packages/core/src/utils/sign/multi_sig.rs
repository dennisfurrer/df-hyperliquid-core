//! Multi-sig: an action sent for an account its signers hold together. For an L1 action each signer
//! signs `[multiSigUser, outerSigner, action]`, an L1 action like any other ([`MultiSig::new`]). For
//! a user-signed action, such as a withdrawal or a change of the account's own signers, each signs
//! the action's typed data with the account and the outer signer added ([`MultiSig::user_signed`]).
//! The outer signer, the one of them that posts it, wraps the action and every signature as
//! `multiSig` and signs that as `SendMultiSig`, a user-signed action over its hash. All as the
//! venue's Python SDK nests and signs them.
//!
//! The venue hashes what it read, written back its own way. `just testnet` holds every action of this
//! crate to that: a signature's numbers have no leading zeros, `sendToEvmWithData`'s data is bytes, and
//! `userSetAbstraction`'s mode is one letter.
//!
//! ```
//! # #[cfg(feature = "sign")]
//! # fn run() -> Result<(), Box<dyn std::error::Error>> {
//! use df_hyperliquid_core::account::{ConvertToMultiSigUser, LocalKey};
//! use df_hyperliquid_core::utils::sign::{Domain, MultiSig, UserAction};
//! use df_hyperliquid_core::{Address, Network};
//!
//! // Two signers turn the account they hold back into a normal one.
//! let account: Address = "0xa8d106881abe9a0b6ffd367788d6af91439d37f6".parse()?;
//! let signers = [LocalKey::from_bytes(&[1; 32])?, LocalKey::from_bytes(&[2; 32])?];
//! let (outer, network, nonce) = (signers[0].address(), Network::Mainnet, 1_790_412_105_001);
//! let action = ConvertToMultiSigUser::single(nonce);
//! let digest = action.multi_sig_typed(account, outer, network).digest(&Domain::user_signed(network));
//! let signatures = signers.iter().map(|key| key.sign_digest(&digest)).collect::<Result<Vec<_>, _>>()?;
//! let multi = MultiSig::user_signed(account, outer, &action, network).signed(signatures);
//! // The outer signer's client posts it: `client.send_multi_sig(&multi, nonce).await?`.
//! # let _ = multi;
//! # Ok(())
//! # }
//! ```

use crate::account::Signature;
use crate::client::http::body;
use crate::client::network::Network;
use crate::utils::address::Address;
use crate::utils::hex;
use crate::utils::sign::eip712::{Domain, Field, TypedStruct};
use crate::utils::sign::l1::{L1Action, connection_id, connection_id_expiring, phantom_agent};
use crate::utils::sign::msgpack::{Map, Value};
use crate::utils::sign::user_signed::{NonceKey, UserAction, UserSigned};

/// An action for the multi-sig account `user`, posted by `outer_signer`, one of its signers, with
/// each signature collected for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiSig {
    /// `multiSigUser`: the multi-sig account the action is for.
    pub user: Address,
    /// `outerSigner`: the signer that posts the action and signs the outer `SendMultiSig`.
    pub outer_signer: Address,
    /// The action, `type` and all, as the account would send it alone but for what
    /// [`UserAction::multi_sig_action`] writes apart.
    pub action: Map,
    /// Each signer's signature, in the order collected: over [`MultiSig::payload_digest`] for an L1
    /// action, over [`UserAction::multi_sig_typed`] for a user-signed one.
    pub signatures: Vec<Signature>,
}

impl MultiSig {
    /// An L1 action, with no signatures yet.
    #[must_use]
    pub fn new(user: Address, outer_signer: Address, action: &(impl L1Action + ?Sized)) -> Self {
        MultiSig { user, outer_signer, action: action.action(), signatures: Vec::new() }
    }

    /// A user-signed action on `network`, with no signatures yet: a transfer, a withdrawal, an
    /// approval, or a change of the account's signers. Each signer signs
    /// [`UserAction::multi_sig_typed`] under [`Domain::user_signed`], not
    /// [`MultiSig::payload_digest`]. The outer signer signs at the action's own nonce, with no vault.
    #[must_use]
    pub fn user_signed(
        user: Address,
        outer_signer: Address,
        action: &(impl UserAction + ?Sized),
        network: Network,
    ) -> Self {
        MultiSig { user, outer_signer, action: action.multi_sig_action(network), signatures: Vec::new() }
    }

    /// Whether the action inside is a user-signed one, which acts for no vault.
    #[cfg_attr(not(feature = "sign"), allow(dead_code))]
    pub(crate) fn is_user_signed(&self) -> bool {
        self.action.get("signatureChainId").is_some()
    }

    /// With the signatures collected, in the order they are posted.
    #[must_use]
    pub fn signed(mut self, signatures: Vec<Signature>) -> Self {
        self.signatures = signatures;
        self
    }

    /// What each signer signs for an L1 action: `[multiSigUser, outerSigner, action]`, the addresses
    /// lower case.
    #[must_use]
    pub fn payload(&self) -> Value {
        Value::Array(vec![
            Value::from(self.user.to_hex()),
            Value::from(self.outer_signer.to_hex()),
            Value::Map(self.action.clone()),
        ])
    }

    /// The payload's connection id, hashed as an L1 action's is.
    #[must_use]
    pub fn payload_connection_id(&self, nonce: u64, vault: Option<Address>) -> [u8; 32] {
        connection_id(&self.payload().to_msgpack(), nonce, vault)
    }

    /// What each signer's key signs on `network` for an L1 action: the payload's phantom agent.
    #[must_use]
    pub fn payload_digest(&self, nonce: u64, vault: Option<Address>, network: Network) -> [u8; 32] {
        self.payload_digest_expiring(nonce, vault, None, network)
    }

    /// [`MultiSig::payload_digest`] for an action the venue refuses once `expires_after` (unix
    /// milliseconds) has passed. Every signer and the outer signer sign the same expiry.
    #[must_use]
    pub fn payload_digest_expiring(
        &self,
        nonce: u64,
        vault: Option<Address>,
        expires_after: Option<u64>,
        network: Network,
    ) -> [u8; 32] {
        let id = connection_id_expiring(&self.payload().to_msgpack(), nonce, vault, expires_after);
        phantom_agent(id, network).digest(&Domain::EXCHANGE)
    }

    /// `{"type":"multiSig","signatureChainId","signatures","payload":{"multiSigUser","outerSigner","action"}}`,
    /// as posted on `network`, each signature `{r,s,v}` with `r` and `s` as numbers in hex, no
    /// leading zeros.
    #[must_use]
    pub fn action(&self, network: Network) -> Map {
        self.untyped(network)
            .into_pairs()
            .fold(Map::new().put("type", "multiSig"), |map, (key, value)| map.put(key, value))
    }

    /// [`MultiSig::action`] without its `type`, which is what is hashed.
    fn untyped(&self, network: Network) -> Map {
        let signatures = self.signatures.iter().map(|signature| {
            Value::Map(
                Map::new()
                    .put("r", number(signature.r()))
                    .put("s", number(signature.s()))
                    .put("v", u64::from(signature.v())),
            )
        });
        Map::new()
            .put("signatureChainId", network.signature_chain_id_hex())
            .put("signatures", Value::Array(signatures.collect()))
            .put(
                "payload",
                Map::new()
                    .put("multiSigUser", self.user.to_hex())
                    .put("outerSigner", self.outer_signer.to_hex())
                    .put("action", self.action.clone()),
            )
    }

    /// `multiSigActionHash`: [`MultiSig::action`] without its `type`, hashed as an L1 action's is.
    #[must_use]
    pub fn action_hash(&self, nonce: u64, vault: Option<Address>, network: Network) -> [u8; 32] {
        self.action_hash_expiring(nonce, vault, None, network)
    }

    fn action_hash_expiring(
        &self,
        nonce: u64,
        vault: Option<Address>,
        expires_after: Option<u64>,
        network: Network,
    ) -> [u8; 32] {
        connection_id_expiring(&self.untyped(network).to_msgpack(), nonce, vault, expires_after)
    }

    /// `SendMultiSig`, the hash and the nonce, user-signed on `network`.
    fn send(
        &self,
        nonce: u64,
        vault: Option<Address>,
        expires_after: Option<u64>,
        network: Network,
    ) -> UserSigned<'static> {
        let hash = self.action_hash_expiring(nonce, vault, expires_after, network);
        UserSigned::new("multiSig", "HyperliquidTransaction:SendMultiSig", NonceKey::Nonce, nonce)
            .field("multiSigActionHash", Field::Bytes32(hash))
    }

    /// What the outer signer signs: `hyperliquidChain`, `multiSigActionHash`, then the nonce.
    #[must_use]
    pub fn typed(&self, nonce: u64, vault: Option<Address>, network: Network) -> TypedStruct<'static> {
        self.typed_expiring(nonce, vault, None, network)
    }

    /// [`MultiSig::typed`] with the expiry every signer signed ([`MultiSig::payload_digest_expiring`]).
    #[must_use]
    pub fn typed_expiring(
        &self,
        nonce: u64,
        vault: Option<Address>,
        expires_after: Option<u64>,
        network: Network,
    ) -> TypedStruct<'static> {
        self.send(nonce, vault, expires_after, network).typed(network)
    }

    /// What the outer signer's key signs: [`MultiSig::typed`] under the network's user-signed domain.
    #[must_use]
    pub fn digest(&self, nonce: u64, vault: Option<Address>, network: Network) -> [u8; 32] {
        self.send(nonce, vault, None, network).digest(network)
    }

    /// For the outer signer's wallet, on the network's signature chain.
    #[must_use]
    pub fn wallet_json(&self, nonce: u64, vault: Option<Address>, network: Network) -> String {
        self.send(nonce, vault, None, network).wallet_json(network)
    }

    /// The `/exchange` body, the outer signer's `signature` beside the action.
    #[must_use]
    pub fn body(&self, nonce: u64, signature: &Signature, vault: Option<Address>, network: Network) -> String {
        self.body_expiring(nonce, signature, vault, None, network)
    }

    /// [`MultiSig::body`] with `expiresAfter`, the expiry every signature was made with.
    #[must_use]
    pub fn body_expiring(
        &self,
        nonce: u64,
        signature: &Signature,
        vault: Option<Address>,
        expires_after: Option<u64>,
        network: Network,
    ) -> String {
        body::l1_expiring(&self.action(network), nonce, signature, vault, expires_after)
    }
}

/// `r` or `s` as the venue writes it back before it hashes the action: a number in hex, with no
/// leading zeros. Written with them, the venue hashes other bytes than the outer signer signed and
/// answers `Invalid multi-sig outer signer` (testnet, 2026-12-24). 18% of signatures have one.
fn number(word: &[u8; 32]) -> String {
    let digits = hex::encode(word);
    match digits.trim_start_matches('0') {
        "" => "0x0".to_owned(),
        digits => format!("0x{digits}"),
    }
}

#[cfg(test)]
#[path = "tests/multi_sig.rs"]
mod tests;
