//! What is signed and posted on `/core`, the venue's next write endpoint, testnet only as of
//! 2026-12-30. An address may set an SLH-DSA key there, a signature scheme meant to hold against
//! quantum computers; from then on every action it signs carries an ECDSA signature and an SLH-DSA
//! signature, and goes to `/core`, never `/exchange`.
//!
//! Both keys sign the payload: the msgpack of a map with the one key `a`, holding a map of the
//! chain (`c`), the kind of user acted for (`k`), the user (`u`), the action (`a`), the nonce (`n`)
//! and the expiry (`e`), if any, in that order. The ECDSA key signs the keccak256 hash of the byte
//! `0x19`, the 11 bytes `Hyperliquid` and the payload, directly, with no EIP-712 around it. The
//! SLH-DSA key signs the payload itself (see [`crate::account::SlhKey`]).
//!
//! Each form here reproduces the examples of the venue's reference program,
//! `hyperliquid-dex/slh-auth-example` (2026-12-24), byte for byte. The venue has changed this spec
//! once already, so it may change again.

use crate::account::Signature;
use crate::client::network::Network;
use crate::utils::address::Address;
use crate::utils::hex;
use crate::utils::json::Json;
use crate::utils::sign::keccak::Keccak256;
use crate::utils::sign::msgpack::{Map, Value};

/// The FIPS 205 context string both SLH-DSA signatures are made with.
pub const SLH_CONTEXT: &[u8] = b"Hyperliquid";

/// An SLH-DSA-SHA2-128s public key, in bytes.
pub const SLH_PUBLIC_KEY_LEN: usize = 32;

/// An SLH-DSA-SHA2-128s signature, in bytes.
pub const SLH_SIGNATURE_LEN: usize = 7_856;

/// What the ECDSA key's hash starts with, before the payload.
const ECDSA_PREFIX: &[u8] = b"\x19Hyperliquid";

/// Whom an action on `/core` acts for: `k` and `u` in the payload and the body. The signer is
/// always the address of the ECDSA key, in the body's `auth`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActsFor {
    /// `m`: an account, signed by its own key or by one of its API wallets.
    Master(Address),
    /// `s`: a subaccount, signed by its master's key or by one of the master's API wallets.
    SubAccount(Address),
    /// `v`: a vault, signed by its leader's key or by one of the leader's API wallets.
    Vault(Address),
}

impl ActsFor {
    /// `k`: `m`, `s` or `v`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            ActsFor::Master(_) => "m",
            ActsFor::SubAccount(_) => "s",
            ActsFor::Vault(_) => "v",
        }
    }

    /// `u`: the address acted for.
    #[must_use]
    pub const fn user(self) -> Address {
        match self {
            ActsFor::Master(user) | ActsFor::SubAccount(user) | ActsFor::Vault(user) => user,
        }
    }
}

/// An SLH-DSA public key and its signature: `slhAuth` in a request, and the `slh` of a
/// `setAuthState` action. `p` is the key in hex; `s` is the signature, standard base64 in JSON and
/// `bin` in msgpack.
#[derive(Clone, PartialEq, Eq)]
pub struct SlhAuth {
    public_key: [u8; SLH_PUBLIC_KEY_LEN],
    signature: Vec<u8>,
}

impl SlhAuth {
    /// From a key and a signature made by it; neither is checked.
    #[must_use]
    pub const fn new(public_key: [u8; SLH_PUBLIC_KEY_LEN], signature: Vec<u8>) -> Self {
        SlhAuth { public_key, signature }
    }

    /// The public key.
    #[must_use]
    pub const fn public_key(&self) -> &[u8; SLH_PUBLIC_KEY_LEN] {
        &self.public_key
    }

    /// The signature, [`SLH_SIGNATURE_LEN`] bytes when made by an SLH-DSA-SHA2-128s key.
    #[must_use]
    pub fn signature(&self) -> &[u8] {
        &self.signature
    }

    /// `{"p": key, "s": signature}`, the key in hex and the signature as [`Value::Base64`].
    #[must_use]
    pub fn to_map(&self) -> Map {
        Map::new().put("p", hex::encode_prefixed(&self.public_key)).put("s", Value::Base64(self.signature.clone()))
    }
}

/// The key and the signature's length: the 7,856 bytes are not printed.
impl std::fmt::Debug for SlhAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlhAuth")
            .field("public_key", &hex::encode_prefixed(&self.public_key))
            .field("signature_len", &self.signature.len())
            .finish()
    }
}

/// The payload both keys sign for `action` (its msgpack map, as [`L1Action::action`] or
/// [`UserSigned::multi_sig_action`] give it) acting for `acts_for` at `nonce`, with `expires_after`
/// (unix milliseconds) or none.
///
/// [`L1Action::action`]: crate::utils::sign::L1Action::action
/// [`UserSigned::multi_sig_action`]: crate::utils::sign::UserSigned::multi_sig_action
#[must_use]
pub fn payload(network: Network, acts_for: ActsFor, action: &Map, nonce: u64, expires_after: Option<u64>) -> Vec<u8> {
    let inner = Map::new()
        .put("c", network.hyperliquid_chain())
        .put("k", acts_for.kind())
        .put("u", acts_for.user().to_hex())
        .put("a", action.clone())
        .put("n", nonce)
        .put_some("e", expires_after);
    Map::new().put("a", inner).to_msgpack()
}

/// What the ECDSA key signs for `payload`: `keccak256(0x19 || "Hyperliquid" || payload)`.
#[must_use]
pub fn ecdsa_digest(payload: &[u8]) -> [u8; 32] {
    Keccak256::new().chain(ECDSA_PREFIX).chain(payload).finalize()
}

/// What a new SLH-DSA key signs to show it is held, in a `setAuthState` action: the msgpack of
/// `{"k": {"c": chain, "u": signer}}`, `signer` being the address whose key it becomes.
#[must_use]
pub fn key_message(network: Network, signer: Address) -> Vec<u8> {
    let inner = Map::new().put("c", network.hyperliquid_chain()).put("u", signer.to_hex());
    Map::new().put("k", inner).to_msgpack()
}

/// What the SLH-DSA key signs for a HyperEVM transaction sent with `eth_sendRawTransaction2`: the
/// msgpack of `{"e": raw}`, the raw transaction already signed with ECDSA, as `bin`.
#[must_use]
pub fn evm_message(raw_transaction: &[u8]) -> Vec<u8> {
    Map::new().put("e", Value::Bytes(raw_transaction.to_vec())).to_msgpack()
}

/// The `/core` body: `a` (the action), `k`, `u`, `n`, `e` when there is an expiry, and `A`, the
/// authentication `{"1": {"S": signer, "e": {r, s, v}, "s": slhAuth or null}}`. `r` and `s` are
/// written as numbers in hex without leading zeros, as the venue's examples write them.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn body(
    action: &Map,
    acts_for: ActsFor,
    nonce: u64,
    expires_after: Option<u64>,
    signer: Address,
    signature: &Signature,
    slh: Option<&SlhAuth>,
) -> String {
    let ecdsa = Json::Object(vec![
        ("r".to_owned(), Json::String(number_hex(signature.r()))),
        ("s".to_owned(), Json::String(number_hex(signature.s()))),
        ("v".to_owned(), Json::Number(signature.v().to_string())),
    ]);
    let auth = Json::Object(vec![
        ("S".to_owned(), Json::String(signer.to_hex())),
        ("e".to_owned(), ecdsa),
        ("s".to_owned(), slh.map_or(Json::Null, |slh| slh.to_map().to_json())),
    ]);
    let mut fields = vec![
        ("a".to_owned(), action.to_json()),
        ("k".to_owned(), Json::String(acts_for.kind().to_owned())),
        ("u".to_owned(), Json::String(acts_for.user().to_hex())),
        ("n".to_owned(), Json::Number(nonce.to_string())),
    ];
    if let Some(expires_after) = expires_after {
        fields.push(("e".to_owned(), Json::Number(expires_after.to_string())));
    }
    fields.push(("A".to_owned(), Json::Object(vec![("1".to_owned(), auth)])));
    Json::Object(fields).compact()
}

/// `0x` and the big-endian number's hex digits, leading zeros left out (`0x0` for zero).
fn number_hex(bytes: &[u8; 32]) -> String {
    let digits = hex::encode_prefixed(bytes);
    let trimmed = digits[2..].trim_start_matches('0');
    format!("0x{}", if trimmed.is_empty() { "0" } else { trimmed })
}

#[cfg(test)]
#[path = "tests/core.rs"]
mod tests;
