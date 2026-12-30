//! Against testnet, run by hand with `just testnet`: every L1 action in `vectors/`, every user-signed
//! action ([`user_signed`]), and each of them again inside a multi-sig, signed for testnet by a new
//! random key that has no account, and posted to `/exchange`.
//!
//! The node reads the action into its own types, hashes it, and recovers the signer from the
//! signature. With no account behind the key nothing can execute, and the answer shows how far
//! the action got:
//!
//! - `User or API Wallet <address> does not exist.` with the key's own address: the node read
//!   every field name and value, and hashed the action to the same bytes this crate signed.
//! - The same answer with any other address: the node hashed different bytes, so a field is out
//!   of order or has a different type than the node's.
//! - `422 Failed to deserialize the JSON body`: a field name, a tag or a value the node does not
//!   know.
//! - `Must deposit before performing actions. User: <address>`: as the first, for actions the
//!   node checks against a deposit before the account; `Sub-account <other> is not registered to
//!   <address>.` for one that names a subaccount.
//! - `Invalid multi-sig user`: the node read the action inside, wrote it back to the bytes the outer
//!   signer signed over, and recovered that signer. `Invalid multi-sig outer signer`: it wrote the
//!   action back otherwise.
//!
//! Three actions the docs list are refused by the node with a 422 for every shape:
//! `enableAlignedQuoteToken`, `disableAlignedQuoteToken`, and `CValidatorAction` `register` with
//! an IPv6 `node_ip`. The test expects that refusal, and fails once the node accepts them.
//!
//! The conformance suite holds every typed constructor to these recorded actions byte for byte,
//! so a pass here covers the constructors too. Units (wei, basis points) are not checked here:
//! a wrong amount still parses and hashes.

// A test crate: clippy's allowance for tests covers `#[test]` functions only, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(feature = "slh")]
mod core;
mod user_signed;

use std::cell::RefCell;
use std::fmt::Debug;
use std::time::Duration;

use df_hyperliquid_core::account::LocalKey;
use df_hyperliquid_core::client::native::{Native, clock};
use df_hyperliquid_core::client::status::exchange_status;
use df_hyperliquid_core::utils::sign::{Domain, Map, MultiSig};
use df_hyperliquid_core::utils::{Address, Json};
use df_hyperliquid_core::{Client, Network};

/// Every vector file, by name.
const FILES: [(&str, &str); 14] = [
    ("deploy_actions", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/deploy_actions.json"))),
    ("l1", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/l1.json"))),
    ("leverage", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/leverage.json"))),
    ("nktkas-0.33.2-trade", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.2-trade.json"))),
    ("nktkas-0.33.2", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.2.json"))),
    ("nktkas-0.33.3-parity", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.3-parity.json"))),
    (
        "nktkas-0.33.3-additions",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.3-additions.json")),
    ),
    ("outcome_deploy", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/outcome_deploy.json"))),
    ("outcomes", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/outcomes.json"))),
    ("send_asset", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/send_asset.json"))),
    ("session", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/session.json"))),
    ("tpsl", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/tpsl.json"))),
    ("validator_actions", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/validator_actions.json"))),
    ("vault", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/vault.json"))),
];

/// A key nobody has used: 32 bytes from the operating system.
fn new_key() -> LocalKey {
    let mut secret = [0u8; 32];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom").unwrap(), &mut secret).unwrap();
    LocalKey::from_bytes(&secret).unwrap()
}

/// A client that signs with `key`, its connection open: every post then shares it, and some networks drop
/// a few new ones.
async fn connected(key: LocalKey) -> Client<Native, LocalKey> {
    let client = Client::new(Native::new(), Network::Testnet, clock, key);
    for _ in 0..5 {
        if exchange_status(&client).await.is_ok() {
            return client;
        }
    }
    panic!("testnet does not answer");
}

/// Every object under an `action` key that has a `type` and is not user-signed, in file order.
fn l1_actions(json: &Json, out: &mut Vec<Json>) {
    match json {
        Json::Object(entries) => {
            for (key, value) in entries {
                if key == "action" && is_l1(value) {
                    out.push(value.clone());
                }
                // A `reference` entry is the second implementation's output where it differs
                // from this crate's, kept to show the difference; it is not what the crate sends.
                if key != "reference" {
                    l1_actions(value, out);
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| l1_actions(item, out)),
        _ => {}
    }
}

fn is_l1(action: &Json) -> bool {
    let kind = action.get("type").and_then(Json::as_str);
    // `dummy` is the Python SDK's hashing test input, not an action.
    kind.is_some_and(|kind| kind != "dummy")
        && action.get("signatureChainId").is_none()
        && action.get("hyperliquidChain").is_none()
}

/// The L1 actions of every file, each once, with the file it is from.
fn every_l1_action() -> Vec<(&'static str, Json)> {
    let mut seen = Vec::new();
    let mut every = Vec::new();
    for (file, text) in FILES {
        let mut found = Vec::new();
        l1_actions(&Json::parse(text).unwrap(), &mut found);
        for action in found {
            let wire = action.compact();
            if !seen.contains(&wire) {
                seen.push(wire);
                every.push((file, action));
            }
        }
    }
    every
}

/// Actions the docs list that the node refuses with a 422 for every shape, as of 2026-11-24. The
/// test fails if one is ever accepted, so the crate can drop its deprecation.
fn refused_by_the_node(wire: &str) -> bool {
    ["\"enableAlignedQuoteToken\"", "\"disableAlignedQuoteToken\"", "\"Ip\":\"2001:db8::1\""]
        .iter()
        .any(|part| wire.contains(part))
}

/// `action` with a top-level `nonce` (`agentSendAsset`, `createVault`) set to the request's nonce,
/// which the node requires them to match.
fn at_nonce(action: Json, nonce: u64) -> Map {
    let action = match action {
        Json::Object(entries) => Json::Object(
            entries
                .into_iter()
                .map(|(key, value)| match key.as_str() {
                    "nonce" => (key, Json::Number(nonce.to_string())),
                    _ => (key, value),
                })
                .collect(),
        ),
        other => other,
    };
    action.to_action().unwrap()
}

/// The action's `type`, and for `spotDeploy` and `perpDeploy` the variant key after it.
fn label(action: &Json) -> String {
    let kind = action.get("type").and_then(Json::as_str).unwrap_or("?");
    match action {
        Json::Object(entries) if kind == "spotDeploy" || kind == "perpDeploy" => {
            entries.iter().find(|(key, _)| key != "type").map_or(kind.to_owned(), |(key, _)| format!("{kind}.{key}"))
        }
        _ => kind.to_owned(),
    }
}

/// The node recovered `me`, which has no account.
fn recovered(answer: &str, me: Address) -> bool {
    let (answer, me) = (answer.to_lowercase(), me.to_hex());
    answer.contains(&format!("user or api wallet {me} does not exist"))
        || answer.contains(&format!("must deposit before performing actions. user: {me}"))
        || answer.contains(&format!("is not registered to {me}"))
}

/// The node could not read the body.
fn unread(answer: &str) -> bool {
    answer.contains("status: 422") && answer.contains("Failed to deserialize")
}

/// Posts every job, four at a time, and fails with each answer that was not as expected. `post` gives
/// the job's name, the answer, and whether it is the one expected.
async fn each<J, A: Debug, F: Future<Output = (String, A, bool)>>(jobs: Vec<J>, post: impl Fn(J) -> F) {
    let total = jobs.len();
    let (jobs, failed) = (RefCell::new(jobs.into_iter()), RefCell::new(Vec::new()));
    let worker = || async {
        loop {
            let Some(job) = jobs.borrow_mut().next() else { return };
            let (name, answer, pass) = post(job).await;
            println!("{} {name}", if pass { "ok  " } else { "FAIL" });
            if !pass {
                failed.borrow_mut().push(format!("{name}\n  {answer:?}"));
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    };
    tokio::join!(worker(), worker(), worker(), worker());
    let failed = failed.into_inner();
    println!("{total} actions, {} failed", failed.len());
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[tokio::test]
#[ignore = "posts to testnet; run with `just testnet`"]
async fn testnet_reads_and_hashes_every_l1_action_as_signed() {
    let key = new_key();
    let me = key.address();
    let client = &connected(key).await;
    each(every_l1_action(), |(file, action)| async move {
        let (wire, nonce) = (action.compact(), clock());
        let name = format!("{file} {} {wire}", label(&action));
        let answer = format!("{:?}", client.send_at(&at_nonce(action, nonce), nonce).await);
        let pass = if refused_by_the_node(&wire) { unread(&answer) } else { recovered(&answer, me) };
        (name, answer, pass)
    })
    .await;
}

#[tokio::test]
#[ignore = "posts to testnet; run with `just testnet`"]
async fn testnet_recovers_the_signer_of_every_user_signed_action() {
    let key = new_key();
    let me = key.address();
    let client = &connected(key).await;
    each(user_signed::every(me, clock()), |action| async move {
        let answer = format!("{:?}", client.send_user(&*action).await);
        let pass = recovered(&answer, me);
        (action.wire(Network::Testnet), answer, pass)
    })
    .await;
}

/// Neither the multi-sig account nor its one signer exists.
#[tokio::test]
#[ignore = "posts to testnet; run with `just testnet`"]
async fn testnet_writes_every_action_inside_a_multi_sig_back_as_signed() {
    let (network, signer) = (Network::Testnet, new_key());
    let (user, outer) = (new_key().address(), signer.address());
    let client = &connected(signer).await;
    let send = |name: String, multi: MultiSig, nonce: u64| async move {
        let answer = format!("{:?}", client.send_multi_sig(&multi, nonce).await);
        let pass = match refused_by_the_node(&name) {
            true => unread(&answer),
            false => answer.contains("Invalid multi-sig user"),
        };
        (name, answer, pass)
    };
    each(every_l1_action(), |(_, action)| {
        let (name, nonce) = (action.compact(), clock());
        let bare = MultiSig::new(user, outer, &at_nonce(action, nonce));
        let signature = client.signer().sign_digest(&bare.payload_digest(nonce, None, network)).unwrap();
        send(name, bare.signed(vec![signature]), nonce)
    })
    .await;
    each(user_signed::every(user, clock()), |action| {
        let typed = action.multi_sig_typed(user, outer, network);
        let signature = client.signer().sign_digest(&typed.digest(&Domain::user_signed(network))).unwrap();
        let multi = MultiSig::user_signed(user, outer, &*action, network).signed(vec![signature]);
        send(action.wire(network), multi, action.nonce())
    })
    .await;
}
