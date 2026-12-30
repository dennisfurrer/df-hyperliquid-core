//! A client with a [`CoreSigner`] posting to `/core` through a recording wire: where each request
//! goes, what it acts for, and that both signatures check against the payload.

use slh_dsa::{Sha2_128s, Signature as SlhSignature, VerifyingKey};

use super::*;
use crate::account::LocalKey;
use crate::client::Network;
use crate::test_support::{Wire, block_on};
use crate::trade::Noop;
use crate::transfer::{Amount, SendAsset};
use crate::utils::hex;
use crate::utils::json::Json;
use crate::utils::sign::core::{ActsFor, SLH_CONTEXT, ecdsa_digest, key_message, payload};
use crate::utils::sign::{L1Action, Map, UserAction};

const T0: u64 = 1_767_225_600_000;
const ACCEPTED: &str = r#"{"status":"ok","response":{"type":"default"}}"#;

fn at_t0() -> u64 {
    T0
}

fn key_one() -> LocalKey {
    LocalKey::from_bytes(&[1; 32]).unwrap()
}

/// The reference program's SLH-DSA key: `SK.seed` `0x01` times 16, `SK.prf` `0x54` times 16, then
/// the public key.
fn reference_key() -> SlhKey {
    let mut secret = [0x01; crate::account::SLH_SECRET_KEY_LEN];
    secret[16..32].fill(0x54);
    secret[32..].copy_from_slice(&hex::decode_array::<32>(PUBLIC_KEY).unwrap());
    SlhKey::from_bytes(&secret).unwrap()
}

const PUBLIC_KEY: &str = "0xababababababababababababababababf89bfa2d25c5c02743b2f3e91557bde6";

fn client(slh: Option<SlhKey>) -> Client<Wire, CoreSigner> {
    Client::new(Wire::always(ACCEPTED), Network::Testnet, at_t0, CoreSigner::new(key_one(), slh))
}

/// The one request sent: its URL and its body as JSON.
fn sent(client: &Client<Wire, CoreSigner>) -> (String, Json) {
    let bodies = client.http().bodies();
    assert_eq!(bodies.len(), 1);
    let (url, body) = bodies.into_iter().next().unwrap();
    (url, Json::parse(&body).unwrap())
}

fn text<'a>(json: &'a Json, path: &[&str]) -> &'a str {
    path.iter().fold(json, |json, key| json.get(key).unwrap()).as_str().unwrap()
}

/// Checks the ECDSA signature in `body` against `payload` and, when it carries one, the SLH-DSA
/// signature too. Gives the SLH-DSA public key, if any.
fn check_auth(body: &Json, payload: &[u8]) -> Option<String> {
    let auth = body.get("A").unwrap().get("1").unwrap();
    assert_eq!(text(auth, &["S"]), key_one().address().to_hex());
    let number = |key: &str| {
        let digits = text(auth, &["e", key]).trim_start_matches("0x");
        hex::decode_array::<32>(&format!("{digits:0>64}")).unwrap()
    };
    let v = auth.get("e").unwrap().get("v").unwrap().as_u64().unwrap();
    let signature = crate::account::Signature::from_parts(number("r"), number("s"), u8::try_from(v).unwrap());
    crate::account::verify(&ecdsa_digest(payload), &signature, key_one().address()).unwrap();
    let slh = auth.get("s").unwrap();
    if slh.as_str().is_none() && slh.get("p").is_none() {
        return None;
    }
    let public_key = text(slh, &["p"]).to_owned();
    let bytes = base64_decode(text(slh, &["s"]));
    let key = VerifyingKey::<Sha2_128s>::try_from(hex::decode(&public_key).unwrap().as_slice()).unwrap();
    let signature = SlhSignature::<Sha2_128s>::try_from(bytes.as_slice()).unwrap();
    key.try_verify_with_context(payload, SLH_CONTEXT, &signature).unwrap();
    Some(public_key)
}

fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let digits: Vec<u32> = text
        .bytes()
        .filter(|byte| *byte != b'=')
        .map(|byte| u32::try_from(ALPHABET.iter().position(|digit| *digit == byte).unwrap()).unwrap())
        .collect();
    let mut out = Vec::new();
    for chunk in digits.chunks(4) {
        let joined = chunk.iter().enumerate().fold(0, |acc, (i, digit)| acc | (digit << (18 - 6 * i)));
        for i in 0..chunk.len() - 1 {
            out.push(((joined >> (16 - 8 * i)) & 0xff) as u8);
        }
    }
    out
}

fn own_payload(action: &Map, nonce: u64, expires_after: Option<u64>) -> Vec<u8> {
    payload(Network::Testnet, ActsFor::Master(key_one().address()), action, nonce, expires_after)
}

#[test]
fn an_action_goes_to_core_with_both_signatures() {
    let client = client(Some(reference_key())).expiring_after(60_000);
    block_on(client.send_core(&Noop)).unwrap();
    let (url, body) = sent(&client);
    assert_eq!(url, "https://api.hyperliquid-testnet.xyz/core");
    assert_eq!((text(&body, &["k"]), text(&body, &["u"])), ("m", key_one().address().to_hex().as_str()));
    let nonce = body.get("n").unwrap().as_u64().unwrap();
    assert_eq!(body.get("e").unwrap().as_u64(), Some(T0 + 60_000));
    let public_key = check_auth(&body, &own_payload(&Noop.action(), nonce, Some(T0 + 60_000)));
    assert_eq!(public_key.as_deref(), Some(PUBLIC_KEY));
}

#[test]
fn without_a_key_only_ecdsa_signs() {
    let client = client(None);
    block_on(client.send_core(&Noop)).unwrap();
    let (_, body) = sent(&client);
    assert!(body.get("e").is_none());
    let nonce = body.get("n").unwrap().as_u64().unwrap();
    assert_eq!(check_auth(&body, &own_payload(&Noop.action(), nonce, None)), None);
    assert_eq!(body.get("A").unwrap().get("1").unwrap().get("s"), Some(&Json::Null));
}

/// A vault's action names the vault as the user and is signed by the leader.
#[test]
fn acting_for_a_vault() {
    let vault = "0x0000000000000000000000000000000000000009".parse().unwrap();
    let signer = CoreSigner::new(key_one(), None).acting_for(ActsFor::Vault(vault));
    let client = Client::new(Wire::always(ACCEPTED), Network::Testnet, at_t0, signer);
    block_on(client.send_core(&Noop)).unwrap();
    let (_, body) = sent(&client);
    assert_eq!((text(&body, &["k"]), text(&body, &["u"])), ("v", vault.to_hex().as_str()));
    let nonce = body.get("n").unwrap().as_u64().unwrap();
    let signed = payload(Network::Testnet, ActsFor::Vault(vault), &Noop.action(), nonce, None);
    check_auth(&body, &signed);
}

/// A user-signed action acts for the key's own address at its own nonce, whatever the signer acts
/// for otherwise.
#[test]
fn a_user_signed_action_keeps_its_nonce_and_its_signer() {
    let vault = "0x0000000000000000000000000000000000000009".parse().unwrap();
    let signer = CoreSigner::new(key_one(), Some(SlhKey::generate().unwrap())).acting_for(ActsFor::Vault(vault));
    let client = Client::new(Wire::always(ACCEPTED), Network::Testnet, at_t0, signer);
    let to = "0x0000000000000000000000000000000000000002".parse().unwrap();
    let send =
        SendAsset::new(to, "spot", "", "USDC:0xeb62eee3685fc4c43992febcd9e75443", Amount::parse("20").unwrap(), 42);
    block_on(client.send_core_user(&send)).unwrap();
    let (_, body) = sent(&client);
    assert_eq!((text(&body, &["k"]), body.get("n").unwrap().as_u64()), ("m", Some(42)));
    assert_eq!(text(&body, &["a", "type"]), "sendAsset");
    check_auth(&body, &own_payload(&send.multi_sig_action(Network::Testnet), 42, None));
}

/// Setting a key: the action carries the new key and its proof over the key message, and the
/// request is signed by the key in use, here none.
#[test]
fn setting_a_key_proves_the_new_key() {
    let client = client(None);
    let new_key = SlhKey::generate().unwrap();
    block_on(client.set_slh_key(&new_key)).unwrap();
    let (_, body) = sent(&client);
    let slh = body.get("a").unwrap().get("slh").unwrap();
    assert_eq!(text(slh, &["p"]), hex::encode_prefixed(&new_key.public_key()));
    let proof = base64_decode(text(slh, &["s"]));
    let key = VerifyingKey::<Sha2_128s>::try_from(new_key.public_key().as_slice()).unwrap();
    let message = key_message(Network::Testnet, key_one().address());
    key.try_verify_with_context(&message, SLH_CONTEXT, &SlhSignature::try_from(proof.as_slice()).unwrap()).unwrap();
    let action = crate::account::SetAuthState::set(crate::utils::sign::core::SlhAuth::new(new_key.public_key(), proof));
    let nonce = body.get("n").unwrap().as_u64().unwrap();
    assert_eq!(check_auth(&body, &own_payload(&action.action(), nonce, None)), None);
}

#[test]
fn clearing_the_key_is_signed_by_it() {
    let client = client(Some(reference_key()));
    block_on(client.clear_slh_key()).unwrap();
    let (_, body) = sent(&client);
    assert_eq!(body.get("a").unwrap().get("slh"), Some(&Json::Null));
    let nonce = body.get("n").unwrap().as_u64().unwrap();
    let signed = own_payload(&crate::account::SetAuthState::clear().action(), nonce, None);
    assert_eq!(check_auth(&body, &signed).as_deref(), Some(PUBLIC_KEY));
}

/// The venue's refusal comes back in its own words.
#[test]
fn a_refusal_is_the_venues_words() {
    let answer = r#"{"status":"err","response":"SLH public key does not match the one set for the signer"}"#;
    let client = Client::new(Wire::always(answer), Network::Testnet, at_t0, CoreSigner::new(key_one(), None));
    let error = block_on(client.send_core(&Noop)).unwrap_err();
    assert_eq!(error.to_string(), "SLH public key does not match the one set for the signer");
}
