//! `/exchange`: every action checked as the venue checks it before an answer comes off the
//! queue. The nonce must be fresh and inside the venue's window; an L1 action's signer is
//! recovered from the JSON as posted, its expiry included; a user-signed action must name this
//! network's chain; a multi-sig action's outer signer is recovered from the signatures as the
//! venue reads them, which is as numbers.

use df_hyperliquid_core::account::{Signature, recover};
use df_hyperliquid_core::client::Network;
use df_hyperliquid_core::utils::sign::l1::{agent_digest, connection_id_expiring};
use df_hyperliquid_core::utils::sign::user_signed::NonceKey;
use df_hyperliquid_core::utils::sign::{Field, UserSigned};
use df_hyperliquid_core::utils::{Address, Json, hex};

use super::{Answer, Sent, Venue, ok};
use crate::support::{NOW, fixture};

/// The venue takes nonces from two days before its clock to one day after.
const NONCE_BEHIND_MS: u64 = 2 * 24 * 60 * 60 * 1_000;
const NONCE_AHEAD_MS: u64 = 24 * 60 * 60 * 1_000;

/// A signed action as the venue read it.
#[derive(Debug, Clone)]
pub struct Signed {
    pub action: Json,
    pub nonce: u64,
    pub vault: Option<Address>,
    /// `expiresAfter`, for an action posted with one.
    pub expires_after: Option<u64>,
    /// Recovered from the signature of an L1 action or a `multiSig`; `None` for a user-signed
    /// action, whose typed struct the venue would need per action type.
    pub signer: Option<Address>,
    /// `hyperliquidChain`, for a user-signed action.
    pub chain: Option<String>,
}

impl Signed {
    /// The action's `type`.
    pub fn kind(&self) -> &str {
        self.action.get("type").and_then(Json::as_str).unwrap_or_default()
    }
}

impl Venue {
    /// Queues an answer from `fixtures/trade/exchange.json` by its name, for the next action.
    #[must_use]
    pub fn exchange(self, name: &str) -> Venue {
        let file = Json::parse(&fixture("trade/exchange.json")).unwrap();
        let answer = file
            .get("answers")
            .and_then(Json::as_array)
            .and_then(|answers| answers.iter().find(|answer| answer.get("name").and_then(Json::as_str) == Some(name)))
            .and_then(|answer| answer.get("answer"))
            .and_then(Json::as_str)
            .unwrap_or_else(|| panic!("trade/exchange.json has no answer {name}"))
            .to_owned();
        self.exchange_text(&answer)
    }

    /// Queues `answer` for the next action.
    #[must_use]
    pub fn exchange_text(self, answer: &str) -> Venue {
        self.answers.borrow_mut().push_back(answer.to_owned());
        self
    }

    pub(super) fn act(&self, body: &str, failure: Option<Answer>) -> Answer {
        let posted =
            Json::parse(body).unwrap_or_else(|error| panic!("an /exchange body that is not JSON ({error}): {body}"));
        let action = posted.get("action").unwrap_or_else(|| panic!("no action in {body}")).clone();
        let nonce = posted.get("nonce").and_then(Json::as_u64).unwrap_or_else(|| panic!("no nonce in {body}"));
        let signature = signature(posted.get("signature").unwrap_or_else(|| panic!("no signature in {body}")));
        assert!(
            nonce > NOW - NONCE_BEHIND_MS && nonce < NOW + NONCE_AHEAD_MS,
            "nonce {nonce} is outside the venue's window around {NOW}"
        );
        assert!(self.actions().iter().all(|earlier| earlier.nonce != nonce), "nonce {nonce} was used before");
        let chain = action.get("hyperliquidChain").and_then(Json::as_str).map(ToOwned::to_owned);
        let expires_after = posted.get("expiresAfter").and_then(Json::as_u64);
        let multi_sig = action.get("type").and_then(Json::as_str) == Some("multiSig");
        let (vault, signer) = if action.get("signatureChainId").is_some() && !multi_sig {
            let expected = if self.network == Network::Mainnet { "Mainnet" } else { "Testnet" };
            assert_eq!(chain.as_deref(), Some(expected), "a user-signed action for another chain: {body}");
            assert!(expires_after.is_none(), "a user-signed action takes no expiry: {body}");
            (None, None)
        } else {
            let vault = match posted.get("vaultAddress") {
                Some(Json::String(vault)) => Some(vault.parse::<Address>().unwrap()),
                Some(Json::Null) => None,
                other => panic!("vaultAddress is {other:?}; the venue wants an address or null: {body}"),
            };
            let hash = |json: &Json| {
                let packed = json.to_action().unwrap_or_else(|error| panic!("{error}: {body}")).to_msgpack();
                connection_id_expiring(&packed, nonce, vault, expires_after)
            };
            let digest = if multi_sig {
                UserSigned::new("multiSig", "HyperliquidTransaction:SendMultiSig", NonceKey::Nonce, nonce)
                    .field("multiSigActionHash", Field::Bytes32(hash(&as_read(&action))))
                    .digest(self.network)
            } else {
                agent_digest(hash(&action), self.network)
            };
            let signer = recover(&digest, &signature).unwrap_or_else(|error| panic!("{error}: {body}"));
            if let Some(expected) = self.signer {
                assert_eq!(signer, expected, "the action as posted recovers to another signer: {body}");
            }
            (vault, Some(signer))
        };
        self.sent.borrow_mut().push(Sent::Exchange(Signed { action, nonce, vault, expires_after, signer, chain }));
        failure.unwrap_or_else(|| {
            let answer = self.answers.borrow_mut().pop_front();
            ok(answer.unwrap_or_else(|| panic!("the venue has no answer queued for {body}")))
        })
    }
}

/// A `multiSig` action as the venue hashes it: without its `type`, and each `r` and `s` read as a
/// number and written back, so without leading zeros.
fn as_read(action: &Json) -> Json {
    let Json::Object(entries) = action else { panic!("{action:?}") };
    let trimmed = |signature: &Json| match signature {
        Json::Object(words) => Json::Object(
            words
                .iter()
                .map(|(key, word)| match word {
                    Json::String(word) => (
                        key.clone(),
                        Json::String(format!("0x{}", word.trim_start_matches("0x").trim_start_matches('0'))),
                    ),
                    other => (key.clone(), other.clone()),
                })
                .collect(),
        ),
        other => panic!("a signature is {other:?}"),
    };
    let read = |(key, value): &(String, Json)| match (key.as_str(), value) {
        ("type", _) => None,
        ("signatures", Json::Array(signatures)) => {
            Some((key.clone(), Json::Array(signatures.iter().map(trimmed).collect())))
        }
        _ => Some((key.clone(), value.clone())),
    };
    Json::Object(entries.iter().filter_map(read).collect())
}

/// `{"r":"0x..","s":"0x..","v":27}`, as `/exchange` reads it.
fn signature(json: &Json) -> Signature {
    let word = |key: &str| -> [u8; 32] {
        hex::decode_array(json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key} in the signature")))
            .unwrap()
    };
    let v = json.get("v").and_then(Json::as_u64).unwrap();
    Signature::from_parts(word("r"), word("s"), u8::try_from(v).unwrap())
}
