//! User-signed actions: EIP-712 typed data signed by the account's own wallet
//! (never an agent) under `HyperliquidSignTransaction/1/<chain>/0x0`, the chain
//! being the network's signature chain (42161 on mainnet, 421614 on testnet).
//!
//! One field list drives both the posted action and the typed struct: `type`,
//! `signatureChainId`, `hyperliquidChain`, the action's own keys, then the
//! nonce under its own name, as the `@nktkas/hyperliquid` SDK writes them.

use crate::account::Signature;
use crate::client::http::body;
use crate::client::network::Network;
use crate::utils::address::Address;
use crate::utils::sign::eip712::{Domain, Field, TypedStruct};
use crate::utils::sign::msgpack::{Map, Value};

/// What an action calls its nonce. The older actions (`usdSend`, `spotSend`,
/// `withdraw3`) say `time`; the number is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NonceKey {
    /// `nonce`, used by the newer actions.
    Nonce,
    /// `time`, used by `usdSend`, `spotSend` and `withdraw3`.
    Time,
}

impl NonceKey {
    /// The key as written: `nonce` or `time`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            NonceKey::Nonce => "nonce",
            NonceKey::Time => "time",
        }
    }
}

/// A user-signed action, everything that goes into its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSigned<'a> {
    kind: &'static str,
    primary_type: &'static str,
    fields: Vec<(&'static str, Field<'a>)>,
    nonce_key: NonceKey,
    nonce: u64,
}

impl<'a> UserSigned<'a> {
    /// `kind` is the posted `type` (`withdraw3`), `primary_type` the EIP-712
    /// name (`HyperliquidTransaction:Withdraw`).
    #[must_use]
    pub const fn new(kind: &'static str, primary_type: &'static str, nonce_key: NonceKey, nonce: u64) -> Self {
        UserSigned { kind, primary_type, fields: Vec::new(), nonce_key, nonce }
    }

    /// Appends one of the action's own keys; call order is wire and type order.
    #[must_use]
    pub fn field(mut self, name: &'static str, value: Field<'a>) -> Self {
        self.fields.push((name, value));
        self
    }

    /// The posted `type`, such as `withdraw3`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        self.kind
    }

    /// The nonce, in milliseconds, as given to [`UserSigned::new`].
    #[must_use]
    pub const fn nonce(&self) -> u64 {
        self.nonce
    }

    /// The action as posted on `network`, in wire order.
    #[must_use]
    pub fn action(&self, network: Network) -> Map {
        self.action_with(network, Field::to_wire)
    }

    /// [`UserSigned::action`] as it goes into a multi-sig, whose hash covers the action as the venue
    /// writes it back: its `bytes` as [`Value::Bytes`], posted as the same hex and hashed as bytes.
    #[must_use]
    pub fn multi_sig_action(&self, network: Network) -> Map {
        self.action_with(network, |field| match field {
            Field::Bytes(bytes) => Value::Bytes(bytes.to_vec()),
            field => field.to_wire(),
        })
    }

    fn action_with(&self, network: Network, wire: impl Fn(&Field<'a>) -> Value) -> Map {
        let mut map = Map::new()
            .put("type", self.kind)
            .put("signatureChainId", network.signature_chain_id_hex())
            .put("hyperliquidChain", network.hyperliquid_chain());
        for (name, value) in &self.fields {
            map = map.put(*name, wire(value));
        }
        map.put(self.nonce_key.as_str(), self.nonce)
    }

    /// [`UserSigned::action`] as JSON.
    #[must_use]
    pub fn wire(&self, network: Network) -> String {
        self.action(network).to_json().compact()
    }

    /// `hyperliquidChain`, the action's own keys, then the nonce as `uint64`.
    #[must_use]
    pub fn typed(&self, network: Network) -> TypedStruct<'a> {
        self.finish(self.chain(network))
    }

    /// What each signer of the multi-sig account `user` signs for this action: [`UserSigned::typed`]
    /// with `payloadMultiSigUser` and `outerSigner` after `hyperliquidChain`. The signatures go into
    /// a [`MultiSig`](crate::utils::sign::MultiSig) made with
    /// [`MultiSig::user_signed`](crate::utils::sign::MultiSig::user_signed).
    #[must_use]
    pub fn multi_sig_typed(&self, user: Address, outer_signer: Address, network: Network) -> TypedStruct<'a> {
        self.finish(
            self.chain(network)
                .field("payloadMultiSigUser", Field::Address(user))
                .field("outerSigner", Field::Address(outer_signer)),
        )
    }

    fn chain(&self, network: Network) -> TypedStruct<'a> {
        TypedStruct::new(self.primary_type).field("hyperliquidChain", Field::String(network.hyperliquid_chain()))
    }

    /// `data` with the action's own keys and its nonce after what it already has.
    fn finish(&self, mut data: TypedStruct<'a>) -> TypedStruct<'a> {
        for &(name, value) in &self.fields {
            data = data.field(name, value);
        }
        data.field(self.nonce_key.as_str(), Field::Uint64(self.nonce))
    }

    /// What the key signs: [`UserSigned::typed`] under the network's user-signed domain.
    #[must_use]
    pub fn digest(&self, network: Network) -> [u8; 32] {
        self.typed(network).digest(&Domain::user_signed(network))
    }

    /// For the wallet. It wants to be on the network's signature chain to
    /// sign this: Arbitrum One, or Arbitrum Sepolia on testnet.
    #[must_use]
    pub fn wallet_json(&self, network: Network) -> String {
        self.typed(network).wallet_json(&Domain::user_signed(network))
    }

    /// The `/exchange` body, with no `vaultAddress`.
    #[must_use]
    pub fn body(&self, signature: &Signature, network: Network) -> String {
        body::user_signed(&self.action(network), self.nonce, signature)
    }
}

/// An action defined by its [`UserSigned`] form, from which come the posted
/// JSON, typed data, digest, wallet JSON and body.
pub trait UserAction {
    /// The action's type, EIP-712 name, fields and nonce.
    fn user_signed(&self) -> UserSigned<'_>;

    /// [`UserSigned::nonce`].
    #[must_use]
    fn nonce(&self) -> u64 {
        self.user_signed().nonce()
    }

    /// [`UserSigned::action`]: the action as posted on `network`.
    #[must_use]
    fn action(&self, network: Network) -> Map {
        self.user_signed().action(network)
    }

    /// [`UserSigned::wire`]: the action as posted, as JSON.
    #[must_use]
    fn wire(&self, network: Network) -> String {
        self.user_signed().wire(network)
    }

    /// [`UserSigned::typed`]: the struct the key signs.
    #[must_use]
    fn typed(&self, network: Network) -> TypedStruct<'_> {
        self.user_signed().typed(network)
    }

    /// [`UserSigned::digest`]: what the key signs.
    #[must_use]
    fn digest(&self, network: Network) -> [u8; 32] {
        self.user_signed().digest(network)
    }

    /// [`UserSigned::multi_sig_action`]: the action as it goes into a multi-sig. Written apart by an
    /// action the venue writes back differently than it is posted alone, such as
    /// [`UserSetAbstraction`](crate::account::UserSetAbstraction).
    #[must_use]
    fn multi_sig_action(&self, network: Network) -> Map {
        self.user_signed().multi_sig_action(network)
    }

    /// [`UserSigned::multi_sig_typed`]: what each signer of a multi-sig account signs.
    #[must_use]
    fn multi_sig_typed(&self, user: Address, outer_signer: Address, network: Network) -> TypedStruct<'_> {
        self.user_signed().multi_sig_typed(user, outer_signer, network)
    }

    /// [`UserSigned::wallet_json`]: the typed data for a browser wallet.
    #[must_use]
    fn wallet_json(&self, network: Network) -> String {
        self.user_signed().wallet_json(network)
    }

    /// [`UserSigned::body`]: the `/exchange` body, with no `vaultAddress`.
    #[must_use]
    fn body(&self, signature: &Signature, network: Network) -> String {
        self.user_signed().body(signature, network)
    }
}
