//! Multi-sig against two other implementations: the venue's Python SDK 0.24.0 (`vectors/multi_sig.json`)
//! for L1 actions, with a vault, an expiry and both, and for user-signed ones; and
//! `@nktkas/hyperliquid` 0.33.3 for `userSetAbstraction`, whose mode the venue writes back as one
//! letter. Each case is built from its inner action, signed by both keys, wrapped and signed by the
//! first. Half of the Python cases have a signature word with a leading zero.

use df_hyperliquid_core::account::{AbstractionMode, ConvertToMultiSigUser, LocalKey, Signature, UserSetAbstraction};
use df_hyperliquid_core::client::Network;
use df_hyperliquid_core::trade::{Asset, Cancel};
use df_hyperliquid_core::transfer::{Amount, SendToEvmWithData, UsdSend, Withdraw3};
use df_hyperliquid_core::utils::sign::{Domain, MultiSig, UserAction, Value};
use df_hyperliquid_core::utils::{Address, Json};

const PYTHON: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/multi_sig.json"));
const NKTKAS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.3-additions.json"));

const DESTINATION: &str = "0x0d1d9635d0640821d15e323ac8adadfa9c111414";

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key}"))
}

fn network(case: &Json) -> Network {
    match case.get("isTestnet").and_then(Json::as_bool) {
        Some(true) => Network::Testnet,
        Some(false) => Network::Mainnet,
        None => panic!("no isTestnet"),
    }
}

/// `{r, s, v}` with `r` and `s` at full width.
fn parts(signature: &Json) -> (String, String, u64) {
    let word = |key: &str| format!("0x{:0>64}", text(signature, key).trim_start_matches("0x"));
    (word("r"), word("s"), signature.get("v").and_then(Json::as_u64).unwrap())
}

fn made(signature: &Signature) -> (String, String, u64) {
    (signature.r_hex(), signature.s_hex(), u64::from(signature.v()))
}

/// The action as posted and the outer signature, against the case's.
fn check(name: &str, case: &Json, multi: &MultiSig, outer: &Signature, network: Network) {
    assert_eq!(
        multi.action(network).to_json().compact(),
        case.get("action").unwrap().compact(),
        "{name} on {network}: the action as posted, its inner signatures in it"
    );
    assert_eq!(made(outer), parts(case.get("signature").unwrap()), "{name} on {network}: the outer signature");
}

/// `action` for `user`, signed by every key and posted by the first.
fn user_signed(
    keys: &[LocalKey],
    user: Address,
    action: &dyn UserAction,
    nonce: u64,
    network: Network,
) -> (MultiSig, Signature) {
    let outer = keys[0].address();
    let domain = Domain::user_signed(network);
    let digest = action.multi_sig_typed(user, outer, network).digest(&domain);
    let signatures = keys.iter().map(|key| key.sign_digest(&digest).unwrap()).collect();
    let multi = MultiSig::user_signed(user, outer, action, network).signed(signatures);
    let outer = keys[0].sign_digest(&multi.typed(nonce, None, network).digest(&domain)).unwrap();
    (multi, outer)
}

#[test]
fn the_python_sdk_s_multi_sig_actions_are_nested_and_signed_the_same() {
    let file = Json::parse(PYTHON).unwrap();
    let keys: Vec<LocalKey> = file
        .get("keys")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|key| LocalKey::from_hex(key.as_str().unwrap()).unwrap())
        .collect();
    let user: Address = text(&file, "user").parse().unwrap();
    let nonce = file.get("nonce").and_then(Json::as_u64).unwrap();
    let cases = file.get("cases").and_then(Json::as_array).unwrap();
    assert_eq!(cases.len(), 28, "fourteen actions, each on both networks");
    let short = cases.iter().filter(|case| {
        let signatures =
            case.get("action").and_then(|action| action.get("signatures")).and_then(Json::as_array).unwrap();
        signatures.iter().any(|one| text(one, "r").len() < 66 || text(one, "s").len() < 66)
    });
    assert!(short.count() >= 10, "words with a leading zero are what these cases are for");
    let amount = || Amount::parse("12.5").unwrap();
    for case in cases {
        let (name, network) = (text(case, "name"), network(case));
        let (multi, outer) = match name {
            "usdSend" => {
                user_signed(&keys, user, &UsdSend::new(DESTINATION.parse().unwrap(), amount(), nonce), nonce, network)
            }
            "withdraw3" => {
                user_signed(&keys, user, &Withdraw3::new(DESTINATION.parse().unwrap(), amount(), nonce), nonce, network)
            }
            "convertToMultiSigUser.single" => {
                user_signed(&keys, user, &ConvertToMultiSigUser::single(nonce), nonce, network)
            }
            cancel => {
                let inner = case.get("action").and_then(|action| action.get("payload")).unwrap().get("action").unwrap();
                let cancels = inner.get("cancels").and_then(Json::as_array).unwrap();
                let oid = cancels[0].get("o").and_then(Json::as_u64).unwrap();
                assert!(cancel.starts_with("cancel."), "{cancel}");
                let vault = case.get("vaultAddress").and_then(Json::as_str).map(|vault| vault.parse().unwrap());
                let expiry = case.get("expiresAfter").and_then(Json::as_u64);
                let bare = MultiSig::new(user, keys[0].address(), &Cancel::one(Asset::from_id(0), oid));
                let digest = bare.payload_digest_expiring(nonce, vault, expiry, network);
                let multi = bare.signed(keys.iter().map(|key| key.sign_digest(&digest).unwrap()).collect());
                let typed = multi.typed_expiring(nonce, vault, expiry, network);
                let outer = keys[0].sign_digest(&typed.digest(&Domain::user_signed(network))).unwrap();
                let body = multi.body_expiring(nonce, &outer, vault, expiry, network);
                let said = Json::parse(&body).unwrap().get("expiresAfter").and_then(Json::as_u64);
                assert_eq!(said, expiry, "{name}: the expiry is posted when there is one");
                (multi, outer)
            }
        };
        check(name, case, &multi, &outer, network);
    }
}

#[test]
fn a_mode_goes_into_a_multi_sig_as_its_letter_and_is_signed_as_its_word() {
    let file = Json::parse(NKTKAS).unwrap();
    let keys = [LocalKey::from_hex(text(&file, "key")).unwrap(), LocalKey::from_bytes(&[7; 32]).unwrap()];
    let user: Address = text(&file, "multiSigUser").parse().unwrap();
    let nonce = file.get("nonce").and_then(Json::as_u64).unwrap();
    let cases = file.get("multiSig").and_then(Json::as_array).unwrap();
    assert_eq!(cases.len(), 6, "three modes, each on both networks");
    for case in cases {
        let (name, network) = (text(case, "name"), network(case));
        let mode = AbstractionMode::from_code(name.rsplit('.').next().unwrap()).unwrap();
        let action = UserSetAbstraction::new(DESTINATION.parse().unwrap(), mode, nonce);
        let (multi, outer) = user_signed(&keys, user, &action, nonce, network);
        check(name, case, &multi, &outer, network);
    }
}

/// The venue hashes the data as bytes and is posted it as hex, which no other SDK does: held by
/// `just testnet` alone.
#[test]
fn the_data_of_a_send_to_hyperevm_goes_into_a_multi_sig_as_bytes() {
    let destination = df_hyperliquid_core::transfer::Destination::evm(DESTINATION.parse().unwrap(), 999);
    let amount = Amount::parse("1").unwrap();
    let send =
        SendToEvmWithData::new("USDC:0x6d1e7cde53ba9467b783cb7c530ce054", amount, "", destination, 0, vec![0xab], 1);
    let (alone, inside) = (send.action(Network::Mainnet), send.multi_sig_action(Network::Mainnet));
    assert_eq!(inside.get("data"), Some(&Value::Bytes(vec![0xab])));
    assert_eq!(inside.to_json(), alone.to_json(), "posted the same");
    assert_ne!(inside.to_msgpack(), alone.to_msgpack(), "hashed apart");
}
