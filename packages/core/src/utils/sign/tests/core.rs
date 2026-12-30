//! The examples of the venue's reference program `hyperliquid-dex/slh-auth-example` (commit of
//! 2026-12-24, `src/signing/tests.rs`), reproduced byte for byte: each payload, its ECDSA digest and
//! the ECDSA signature. The SLH-DSA signatures are checked in `account::keys::tests::slh`.

use super::*;
use crate::account::LocalKey;
use crate::markets::Side;
use crate::trade::{Asset, Noop, Order, PlaceOrder, Tif};
use crate::transfer::{Amount, SendAsset};
use crate::utils::sign::{L1Action, UserAction};

/// 2026-01-01 00:00:00 UTC in milliseconds, the examples' first nonce.
const T0: u64 = 1_767_225_600_000;
const USDC: &str = "USDC:0xeb62eee3685fc4c43992febcd9e75443";
const PUBLIC_KEY: &str = "0xababababababababababababababababf89bfa2d25c5c02743b2f3e91557bde6";

/// The key `0x01` times 32, at 0x1a642f0e3c3af545e7acbd38b07251b3990914f1.
pub(crate) fn key_one() -> LocalKey {
    LocalKey::from_bytes(&[1; 32]).unwrap()
}

fn address(text: &str) -> Address {
    text.parse().unwrap()
}

fn master(key: &LocalKey) -> ActsFor {
    ActsFor::Master(key.address())
}

/// The payload and digest of `action` for `key`'s own address, in hex, and the ECDSA signature's
/// `r`, `s` and `v` as the body writes them.
fn signed(key: &LocalKey, action: &Map, nonce: u64, expires_after: Option<u64>) -> (String, String, [String; 3]) {
    let payload = payload(Network::Testnet, master(key), action, nonce, expires_after);
    let digest = ecdsa_digest(&payload);
    let signature = key.sign_digest(&digest).unwrap();
    let rsv = [number_hex(signature.r()), number_hex(signature.s()), signature.v().to_string()];
    (hex::encode_prefixed(&payload), hex::encode_prefixed(&digest), rsv)
}

fn rsv(r: &str, s: &str, v: u8) -> [String; 3] {
    [r.to_owned(), s.to_owned(), v.to_string()]
}

#[test]
fn the_key_message_is_the_chain_and_the_signer() {
    assert_eq!(
        hex::encode_prefixed(&key_message(Network::Testnet, key_one().address())),
        "0x81a16b82a163a7546573746e6574a175d92a307831613634326630653363336166353435653761636264333862303732353162333939303931346631"
    );
}

#[test]
fn a_noop_with_an_expiry() {
    let (payload, digest, rsv_) = signed(&key_one(), &Noop.action(), T0 + 1, Some(T0 + 60_000));
    assert_eq!(
        payload,
        "0x81a16186a163a7546573746e6574a16ba16da175d92a307831613634326630653363336166353435653761636264333862303732353162333939303931346631a16181a474797065a46e6f6f70a16ecf0000019b76daa801a165cf0000019b76db9260"
    );
    assert_eq!(digest, "0x78c419ab22533cfcfb2e30dd9b914d6ff2b354bb2a26246e59ceb7e3308c8916");
    assert_eq!(
        rsv_,
        rsv(
            "0xed4ff51f078ea95e2ef717811707931293cd811bcd7daa60f39d47a1d733d682",
            "0xbf3950104e679a756e1c7407fe56b3104404b1f361d36ae1f47043824fb269d",
            27
        )
    );
}

/// A user-signed action, written as the venue writes it back, with its own nonce equal to the
/// signed one.
#[test]
fn a_send_asset() {
    let send = SendAsset::new(
        address("0x0000000000000000000000000000000000000002"),
        "",
        "",
        USDC,
        Amount::parse("1.5").unwrap(),
        T0 + 2,
    );
    let (payload, digest, rsv_) = signed(&key_one(), &send.multi_sig_action(Network::Testnet), send.nonce(), None);
    assert_eq!(
        payload,
        "0x81a16185a163a7546573746e6574a16ba16da175d92a307831613634326630653363336166353435653761636264333862303732353162333939303931346631a1618aa474797065a973656e644173736574b07369676e6174757265436861696e4964a730783636656565b068797065726c6971756964436861696ea7546573746e6574ab64657374696e6174696f6ed92a307830303030303030303030303030303030303030303030303030303030303030303030303030303032a9736f75726365446578a0ae64657374696e6174696f6e446578a0a5746f6b656ed927555344433a30786562363265656533363835666334633433393932666562636439653735343433a6616d6f756e74a3312e35ae66726f6d5375624163636f756e74a0a56e6f6e6365cf0000019b76daa802a16ecf0000019b76daa802"
    );
    assert_eq!(digest, "0xdcf0ddf1c791cfc84a4a545a63f0b2ad6cef10f90f9bba530a2c4c11e923250c");
    assert_eq!(
        rsv_,
        rsv(
            "0xf956b39b803d961c8aeaaa1fda54ca0be3989e83537e8e74e5a5e9e3fafb5a8e",
            "0xf69eec08f23e14e9aa20a02188160e2e45eb07ede4299a8aac379b257b6558e",
            27
        )
    );
}

/// An order from an address with no SLH-DSA key: the whole body, `slhAuth` null.
#[test]
fn an_order_without_a_key() {
    let key = LocalKey::from_bytes(&[2; 32]).unwrap();
    assert_eq!(key.address(), address("0x5050a4f4b3f9338c3472dcc01a87c76a144b3c9c"));
    let order = Order::limit(Asset::from_id(0), Side::Buy, "1000".parse().unwrap(), "0.1".parse().unwrap(), Tif::Gtc);
    let action = PlaceOrder::new(vec![order]).action();
    let (payload, digest, rsv_) = signed(&key, &action, T0 + 3, None);
    assert_eq!(
        payload,
        "0x81a16185a163a7546573746e6574a16ba16da175d92a307835303530613466346233663933333863333437326463633031613837633736613134346233633963a16183a474797065a56f72646572a66f72646572739186a16100a162c3a170a431303030a173a3302e31a172c2a17481a56c696d697481a3746966a3477463a867726f7570696e67a26e61a16ecf0000019b76daa803"
    );
    assert_eq!(digest, "0xc4806ed3478295e1d48eeb65f6410951b3bc1a93554dba34c877e8a53b8250cc");
    let expected = rsv(
        "0xf4f6eec8a44d3013d8140f5d4b057d1e028ea5b7715fad539d63446a4059ec26",
        "0x15092560365d4e0e6610984e04652efff338930f27c239414f3046ae7e984d8b",
        27,
    );
    assert_eq!(rsv_, expected);

    let signature =
        key.sign_digest(&ecdsa_digest(&self::payload(Network::Testnet, master(&key), &action, T0 + 3, None)));
    assert_eq!(
        body(&action, master(&key), T0 + 3, None, key.address(), &signature.unwrap(), None),
        r#"{"a":{"type":"order","orders":[{"a":0,"b":true,"p":"1000","s":"0.1","r":false,"t":{"limit":{"tif":"Gtc"}}}],"grouping":"na"},"k":"m","u":"0x5050a4f4b3f9338c3472dcc01a87c76a144b3c9c","n":1767225600003,"A":{"1":{"S":"0x5050a4f4b3f9338c3472dcc01a87c76a144b3c9c","e":{"r":"0xf4f6eec8a44d3013d8140f5d4b057d1e028ea5b7715fad539d63446a4059ec26","s":"0x15092560365d4e0e6610984e04652efff338930f27c239414f3046ae7e984d8b","v":27},"s":null}}}"#
    );
}

/// `setAuthState` with no key clears it; signed by the key being cleared.
#[test]
fn clearing_the_key() {
    let action = crate::account::SetAuthState::clear().action();
    let (payload, digest, rsv_) = signed(&key_one(), &action, T0 + 4, None);
    assert_eq!(
        payload,
        "0x81a16185a163a7546573746e6574a16ba16da175d92a307831613634326630653363336166353435653761636264333862303732353162333939303931346631a16182a474797065ac736574417574685374617465a3736c68c0a16ecf0000019b76daa804"
    );
    assert_eq!(digest, "0x0d3cb2d0e568638d2d1a824f2d965cf09957e3cd2b77647b8a407ac94e78e837");
    assert_eq!(
        rsv_,
        rsv(
            "0xf01f5481671c309389915996baa441dbca56990495deb35599df8fd70eaefc88",
            "0x78b254128609cdf15b1e2f7119360512998bb85795d1728719ad91607e2be9e4",
            28
        )
    );
}

/// The body with a key set and an expiry: `e` after `n`, `slhAuth` as `p` in hex and `s` in base64;
/// a subaccount or vault as its own `k`.
#[test]
fn the_body_with_a_key_and_an_expiry() {
    let key = key_one();
    let mut public_key = [0xab; 32];
    public_key[16..].copy_from_slice(&hex::decode_array::<16>("0xf89bfa2d25c5c02743b2f3e91557bde6").unwrap());
    let slh = SlhAuth::new(public_key, vec![0xfb, 0xff]);
    let vault = address("0x0000000000000000000000000000000000000009");
    let signature = Signature::from_parts([0; 32], [1; 32], 28);
    let text = body(&Noop.action(), ActsFor::Vault(vault), T0, Some(T0 + 1), key.address(), &signature, Some(&slh));
    assert_eq!(
        text,
        format!(
            r#"{{"a":{{"type":"noop"}},"k":"v","u":"0x0000000000000000000000000000000000000009","n":1767225600000,"e":1767225600001,"A":{{"1":{{"S":"0x1a642f0e3c3af545e7acbd38b07251b3990914f1","e":{{"r":"0x0","s":"0x{}","v":28}},"s":{{"p":"{PUBLIC_KEY}","s":"+/8="}}}}}}}}"#,
            "01".repeat(32).trim_start_matches('0')
        )
    );
    assert_eq!(ActsFor::SubAccount(vault).kind(), "s");
    assert_eq!(format!("{slh:?}"), format!("SlhAuth {{ public_key: \"{PUBLIC_KEY}\", signature_len: 2 }}"));
}

/// The key's signature over a HyperEVM transaction covers the raw transaction as `bin 8`.
#[test]
fn the_evm_message_wraps_the_raw_transaction() {
    let raw = "02f8738203e680843b9aca008477359400825208945050a4f4b3f9338c3472dcc01a87c76a144b3c9c87038d7ea4c6800080c080a053a83883ab8164287f73fa0d51b580d099c6449507542ff248d897e9843a5a9ea07a052be24ee1f738bbb4a52e4a2a8c3a15e5cb71cae467eedbdcf370795108df";
    let bytes = hex::decode(raw).unwrap();
    assert_eq!(hex::encode(&evm_message(&bytes)), format!("81a165c476{raw}"));
}
