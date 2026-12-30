//! The SLH-DSA key of the venue's reference program `hyperliquid-dex/slh-auth-example` (2026-12-24):
//! its deterministic signatures, compared by their keccak256 hashes as the program's tests compare
//! them, and the hedged signatures this crate sends.

use slh_dsa::{Sha2_128s, Signature, VerifyingKey};

use super::*;
use crate::account::{LocalKey, SetAuthState};
use crate::trade::Noop;
use crate::transfer::{Amount, SendAsset};
use crate::utils::hex;
use crate::utils::sign::core::{ActsFor, SLH_SIGNATURE_LEN, ecdsa_digest, payload};
use crate::utils::sign::keccak::keccak256;
use crate::utils::sign::{L1Action, UserAction};

const T0: u64 = 1_767_225_600_000;
const PUBLIC_KEY: &str = "0xababababababababababababababababf89bfa2d25c5c02743b2f3e91557bde6";

/// `SK.seed` `0x01` times 16, `SK.prf` `0x54` times 16, then the public key.
fn reference_key() -> SlhKey {
    let mut secret = [0_u8; SLH_SECRET_KEY_LEN];
    secret[..16].fill(0x01);
    secret[16..32].fill(0x54);
    secret[32..].copy_from_slice(&hex::decode_array::<32>(PUBLIC_KEY).unwrap());
    SlhKey::from_bytes(&secret).unwrap()
}

fn key_one() -> LocalKey {
    LocalKey::from_bytes(&[1; 32]).unwrap()
}

fn hash(auth: &SlhAuth) -> String {
    hex::encode_prefixed(&keccak256(auth.signature()))
}

fn verifies(auth: &SlhAuth, message: &[u8]) -> bool {
    let key = VerifyingKey::<Sha2_128s>::try_from(auth.public_key().as_slice()).unwrap();
    let signature = Signature::<Sha2_128s>::try_from(auth.signature()).unwrap();
    key.try_verify_with_context(message, SLH_CONTEXT, &signature).is_ok()
}

fn own_payload(action: &crate::utils::sign::Map, nonce: u64, expires_after: Option<u64>) -> Vec<u8> {
    payload(Network::Testnet, ActsFor::Master(key_one().address()), action, nonce, expires_after)
}

#[test]
fn the_reference_key_signs_the_documented_signatures() {
    let key = reference_key();
    assert_eq!(hex::encode_prefixed(&key.public_key()), PUBLIC_KEY);

    let noop = key.sign_deterministic(&own_payload(&Noop.action(), T0 + 1, Some(T0 + 60_000))).unwrap();
    assert_eq!(noop.signature().len(), SLH_SIGNATURE_LEN);
    assert_eq!(hash(&noop), "0xe19567a4f93442286efeb0fb5c560a118e5977fbb744a80894b94770266baaac");

    let to = "0x0000000000000000000000000000000000000002".parse().unwrap();
    let usdc = "USDC:0xeb62eee3685fc4c43992febcd9e75443";
    let send = SendAsset::new(to, "", "", usdc, Amount::parse("1.5").unwrap(), T0 + 2);
    let send = key.sign_deterministic(&own_payload(&send.multi_sig_action(Network::Testnet), T0 + 2, None)).unwrap();
    assert_eq!(hash(&send), "0x234d172313ce2c8e6bb8fbb88027ff6a3cd6ecf20221ea2ee85071ade1620131");

    let clear = key.sign_deterministic(&own_payload(&SetAuthState::clear().action(), T0 + 4, None)).unwrap();
    assert_eq!(hash(&clear), "0xededad0e3b3c8a08ecda1385774684e1dedbb6605b9478805420e25fc669c057");
}

/// Setting the key: the new key signs the key message, and that signature, as `bin 16`, is part of
/// the payload the ECDSA key signs.
#[test]
fn setting_the_reference_key() {
    let key = reference_key();
    let proof = key.sign_deterministic(&key_message(Network::Testnet, key_one().address())).unwrap();
    assert_eq!(hash(&proof), "0x9fa290f2f91b7f2296819283eb77e81e904e01eab013ee25fd94104468cbdb55");

    let payload = own_payload(&SetAuthState::set(proof.clone()).action(), T0, None);
    let expected = format!(
        "0x81a16185a163a7546573746e6574a16ba16da175d92a307831613634326630653363336166353435653761636264333862303732353162333939303931346631a16182a474797065ac736574417574685374617465a3736c6882a170d942307861626162616261626162616261626162616261626162616261626162616261626638396266613264323563356330323734336232663365393135353762646536a173c51eb0{}a16ecf0000019b76daa800",
        hex::encode(proof.signature())
    );
    assert_eq!(hex::encode_prefixed(&payload), expected);
    let digest = ecdsa_digest(&payload);
    assert_eq!(hex::encode_prefixed(&digest), "0x3dce798368888ee35961b378b2dc58a17c4519ae688f42a0eec0d1ca43902f46");
    let signature = key_one().sign_digest(&digest).unwrap();
    assert_eq!(signature.r_hex(), "0x1ce983640cf82442b7f347d14f32521c15d2855ce6829fb51dc7a3783bb4941a");
    assert_eq!(signature.s_hex(), "0x72a619caf45b938033dab7eab443046e0f3ea840428f373e16e668b3f0309d0c");
    assert_eq!(signature.v(), 28);
}

#[test]
fn the_reference_key_signs_the_documented_evm_transaction() {
    let raw = hex::decode("0x02f8738203e680843b9aca008477359400825208945050a4f4b3f9338c3472dcc01a87c76a144b3c9c87038d7ea4c6800080c080a053a83883ab8164287f73fa0d51b580d099c6449507542ff248d897e9843a5a9ea07a052be24ee1f738bbb4a52e4a2a8c3a15e5cb71cae467eedbdcf370795108df").unwrap();
    let auth = reference_key().sign_deterministic(&evm_message(&raw)).unwrap();
    assert_eq!(hash(&auth), "0x2aee99b37015a66ed3dc18d019dca00d3f6716c726c80e8c20969289c6b8ba05");
}

/// What is sent: hedged signatures, different each time, each verifying against the key.
#[test]
fn hedged_signatures_differ_and_verify() {
    let key = reference_key();
    let message = own_payload(&Noop.action(), T0, None);
    let (one, two) = (key.sign(&message).unwrap(), key.sign(&message).unwrap());
    assert_ne!(one.signature(), two.signature());
    assert!(verifies(&one, &message) && verifies(&two, &message));
    assert!(!verifies(&one, b"another message"));
    let proof = key.prove_possession(Network::Testnet, key_one().address()).unwrap();
    assert!(verifies(&proof, &key_message(Network::Testnet, key_one().address())));
    assert!(verifies(&key.sign_evm(&[2, 1]).unwrap(), &evm_message(&[2, 1])));
}

#[test]
fn a_new_key_survives_its_bytes_and_never_prints_its_secret() {
    let key = SlhKey::generate().unwrap();
    let again = SlhKey::from_bytes(&key.to_bytes()).unwrap();
    assert_eq!(again.public_key(), key.public_key());
    assert_ne!(SlhKey::generate().unwrap().public_key(), key.public_key());
    let shown = format!("{key:?}");
    assert_eq!(shown, format!("SlhKey({:?})", hex::encode_prefixed(&key.public_key())));
    assert!(!shown.contains(&hex::encode(&key.to_bytes()[..16])));
}
