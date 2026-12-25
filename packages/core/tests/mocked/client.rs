//! The [`Client`] itself: what its rate-limit gate lets out and holds back, how the venue's
//! refusals, an error status and a lost answer reach the caller, and how actions are signed for
//! an account, a vault and a network. What a node's operator reads and bids is in [`node`]. HyperEVM
//! goes through an [`Rpc`] instead: its JSON-RPC and CoreWriter in [`hyperevm`], its read precompiles
//! in [`precompiles`].
//!
//! [`Rpc`]: df_hyperliquid_core::client::evm::Rpc

mod hyperevm;
mod node;
mod precompiles;

use std::cell::Cell;
use std::future::{Future, ready};

use df_hyperliquid_core::account::{ConvertToMultiSigUser, LocalKey, SignError, Signature, Signer, recover};
use df_hyperliquid_core::client::{ApiError, TransportError};
use df_hyperliquid_core::markets::{Dex, Precision, book, perps};
use df_hyperliquid_core::trade::{self, Asset, Cancel, CancelAnswer};
use df_hyperliquid_core::transfer::{Amount, UsdClassTransfer};
use df_hyperliquid_core::utils::sign::{
    Domain, L1Action, Map, MultiSig, TypedStruct, UserAction, connection_id_expiring,
};
use df_hyperliquid_core::utils::{Address, Json};
use df_hyperliquid_core::{Client, Network, SendError};

use crate::support::venue::Venue;
use crate::support::{NOW, clock, key};

/// The HLP vault, which its leader trades for.
const HLP: &str = "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303";

thread_local! {
    static AT: Cell<u64> = const { Cell::new(NOW) };
}

/// A clock that starts at [`NOW`] and moves when the test says. Each test runs on its own
/// thread, so each has its own.
fn moving() -> u64 {
    AT.with(Cell::get)
}

fn later(ms: u64) {
    AT.with(|at| at.set(at.get() + ms));
}

fn cancel(oid: u64) -> Cancel {
    Cancel::one(Asset::perp(0).unwrap(), oid)
}

const fn limited(ms: u64) -> TransportError {
    TransportError::RateLimited { retry_after_ms: Some(ms) }
}

/// Each kind the last minute spent on: its name, how many, and their weight.
fn kinds<S>(client: &Client<Venue, S>) -> Vec<(String, u32, u32)> {
    client.spent().kinds.into_iter().map(|kind| (kind.name, kind.count, kind.weight)).collect()
}

#[tokio::test]
async fn reads_near_the_limit_are_held_back_without_going_out_and_actions_never_are() {
    let venue =
        Venue::mainnet().info("meta", "perps/meta_mainnet.json").exchange("cancel_taken").signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, moving, key());

    // 48 reads of 20 a second apart fill the 960 reads may spend of the minute's 1200.
    for _ in 0..48 {
        perps::meta(&client, Dex::Main).await.unwrap();
        later(1_000);
    }
    let held = perps::meta(&client, Dex::Main).await;
    assert_eq!(held.map(|_| ()), Err(ApiError::Transport(limited(12_000))), "until the first read rolls off");
    assert_eq!(client.http().reads().len(), 48, "the held read never went out");

    let accepted = client.send(&cancel(77)).await.unwrap();
    assert_eq!(trade::answer::cancels(&accepted, 1), Ok(vec![CancelAnswer::Cancelled]));
    let spent = client.spent();
    assert_eq!((spent.limit, spent.minute, spent.cooldown_ms), (1_200, 961, 0));
    assert_eq!(kinds(&client), [("meta".to_owned(), 48, 960), ("exchange".to_owned(), 1, 1)]);

    later(12_000);
    let still = perps::meta(&client, Dex::Main).await.map(|_| ());
    assert_eq!(still, Err(ApiError::Transport(limited(1_000))), "the action spent from the same minute");
    later(1_000);
    perps::meta(&client, Dex::Main).await.unwrap();
    let reads = client.http().reads();
    assert_eq!(reads.len(), 49);
    assert!(reads.iter().all(|read| read.compact() == r#"{"type":"meta"}"#));
}

#[tokio::test]
async fn a_429_closes_the_gate_for_reads_and_actions_until_it_ends() {
    let venue = Venue::mainnet()
        .info("meta", "perps/meta_mainnet.json")
        .info("l2Book", "trade/l2_book.json")
        .status("/info", 429, "null")
        .retry_after("/info", 10)
        .exchange("cancel_taken")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, moving, key());

    let refused = perps::meta(&client, Dex::Main).await.map(|_| ());
    assert_eq!(refused, Err(ApiError::Transport(limited(2_000))), "two seconds for the first strike");
    later(500);
    let book = book::l2_book(&client, "BTC", Precision::FULL).await.map(|_| ());
    assert_eq!(book, Err(ApiError::Transport(limited(1_500))), "another read");
    let action = client.send(&cancel(77)).await.map(|_| ());
    assert_eq!(action, Err(SendError::Api(ApiError::Transport(limited(1_500)))), "an action too");
    assert_eq!((client.http().reads().len(), client.http().actions().len()), (1, 0), "only the first went out");
    let spent = client.spent();
    assert_eq!((spent.refused, spent.cooldown_ms), (1, 1_500));

    later(1_500);
    client.send(&cancel(77)).await.unwrap();
    let longer = perps::meta(&client, Dex::Main).await.map(|_| ());
    assert_eq!(longer, Err(ApiError::Transport(limited(10_000))), "a longer Retry-After wins");
    assert_eq!(client.spent().cooldown_ms, 10_000);
    assert_eq!(client.http().read_kinds(), ["meta", "meta"]);
}

#[tokio::test]
async fn an_error_status_is_the_venue_s_answer_counted_and_never_retried() {
    let venue = Venue::mainnet()
        .info("meta", "perps/meta_mainnet.json")
        .status("/info", 500, "busy")
        .status("/exchange", 502, "bad gateway")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let read = perps::meta(&client, Dex::Main).await.map(|_| ());
    let busy = TransportError::Status { status: 500, body: "busy".to_owned() };
    assert_eq!(read, Err(ApiError::Transport(busy)));
    let action = client.send(&cancel(77)).await.map(|_| ());
    let gateway = TransportError::Status { status: 502, body: "bad gateway".to_owned() };
    assert_eq!(action, Err(SendError::Api(ApiError::Transport(gateway))));
    assert_eq!((client.http().reads().len(), client.http().actions().len()), (1, 1), "each went out once");
    let spent = client.spent();
    assert_eq!((spent.minute, spent.cooldown_ms), (21, 0), "counted, and only a 429 closes the gate");
    perps::meta(&client, Dex::Main).await.unwrap();
}

#[tokio::test]
async fn an_action_whose_answer_never_came_is_not_sent_again() {
    let venue = Venue::mainnet().unreachable("/exchange").signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let lost = client.send(&cancel(77)).await.unwrap_err();
    assert!(lost.may_have_landed());
    assert!(matches!(lost, SendError::Api(ApiError::Transport(TransportError::Unreachable(_)))), "{lost:?}");
    let actions = client.http().actions();
    let [taken] = actions.as_slice() else { panic!("{actions:?}") };
    assert_eq!(taken.action.compact(), r#"{"type":"cancel","cancels":[{"a":0,"o":77}]}"#, "it may have landed");
    let spent = client.spent();
    assert_eq!((spent.minute, spent.refused, spent.cooldown_ms), (1, 0, 0), "counted as it left, and no strike");
}

#[tokio::test]
async fn the_venue_s_answer_reaches_the_caller_taken_refused_in_part_or_refused_whole() {
    let venue = Venue::mainnet()
        .exchange("cancel_taken")
        .exchange("cancel_refused")
        .exchange("refused_whole")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let taken = client.send(&cancel(1)).await.unwrap();
    assert_eq!((taken.kind.as_str(), taken.errors().count()), ("cancel", 0));
    let in_part = client.send(&cancel(2)).await.unwrap();
    assert_eq!(in_part.errors().collect::<Vec<_>>(), ["Order was never placed, already canceled, or filled."]);
    assert!(matches!(trade::answer::cancels(&in_part, 1).as_deref(), Ok([CancelAnswer::Refused(_)])));
    let whole = client.send(&cancel(3)).await.unwrap_err();
    assert_eq!(whole, SendError::Api(ApiError::Refused("User or API Wallet 0xf6b2 does not exist.".to_owned())));
    assert_eq!(whole.to_string(), "User or API Wallet 0xf6b2 does not exist.", "in the venue's own words");
    assert!(!whole.may_have_landed());
    assert_eq!(client.http().actions().len(), 3, "each sent once");
}

#[tokio::test]
async fn a_vault_s_actions_name_it_are_signed_by_its_trader_and_take_rising_nonces() {
    let vault: Address = HLP.parse().unwrap();
    let venue = Venue::mainnet()
        .exchange("cancel_taken")
        .exchange("cancel_taken")
        .exchange("cancel_taken")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key()).acting_for(vault);

    for oid in [1, 2] {
        client.send(&cancel(oid)).await.unwrap();
    }
    client.send_at(&cancel(3), client.next_nonce()).await.unwrap();

    let actions = client.http().actions();
    let nonces: Vec<u64> = actions.iter().map(|action| action.nonce).collect();
    assert_eq!(nonces, [NOW, NOW + 1, NOW + 2], "the clock stands still; each nonce is one past the last");
    for action in &actions {
        assert_eq!((action.vault, action.signer), (Some(vault), Some(key().address())), "{}", action.nonce);
    }
    assert_eq!(actions[2].action.compact(), r#"{"type":"cancel","cancels":[{"a":0,"o":3}]}"#);

    let own = Client::new(Venue::mainnet().exchange("cancel_taken"), Network::Mainnet, clock, key());
    own.send(&cancel(4)).await.unwrap();
    assert_eq!(own.http().actions()[0].vault, None, "for the account itself, an explicit null");
}

#[tokio::test]
async fn a_user_signed_transfer_is_signed_under_the_client_s_network() {
    for network in Network::ALL {
        let client = Client::new(Venue::on(network).exchange("default"), network, clock, key());
        let transfer = UsdClassTransfer::new(Amount::parse("12.5").unwrap(), true, client.next_nonce());
        let accepted = client.send_user(&transfer).await.unwrap();
        assert_eq!((accepted.kind.as_str(), accepted.statuses.len(), accepted.data), ("default", 0, None));

        let actions = client.http().actions();
        let [sent] = actions.as_slice() else { panic!("{actions:?}") };
        assert_eq!(sent.chain.as_deref(), Some(network.hyperliquid_chain()), "{network}");
        assert_eq!(
            sent.action.get("signatureChainId").and_then(Json::as_str),
            Some(network.signature_chain_id_hex()),
            "{network}"
        );
        assert_eq!(sent.action.get("amount").and_then(Json::as_str), Some("12.5"));
        assert_eq!(sent.nonce, NOW);
    }
}

/// The expiry is signed and posted: the venue recovers the signer from the body with it hashed in.
/// A body signed for a websocket is the one that would have been posted.
#[tokio::test]
async fn an_action_carries_the_expiry_it_was_signed_with() {
    let venue = Venue::mainnet().signed_by(key().address());
    let venue = (0..4).fold(venue, |venue, _| venue.exchange("cancel_taken")).exchange("default");
    let client = Client::new(venue, Network::Mainnet, moving, key()).expiring_after(5_000);

    client.send(&cancel(1)).await.unwrap();
    later(1_000);
    client.send(&cancel(2)).await.unwrap();
    client.send_expiring(&cancel(3), NOW + 60_000).await.unwrap();
    client.send_at(&cancel(4), client.next_nonce()).await.unwrap();
    let transfer = UsdClassTransfer::new(Amount::parse("1").unwrap(), true, client.next_nonce());
    client.send_user(&transfer).await.unwrap();
    let expiries: Vec<Option<u64>> = client.http().actions().iter().map(|action| action.expires_after).collect();
    assert_eq!(
        expiries,
        [Some(NOW + 5_000), Some(NOW + 6_000), Some(NOW + 60_000), Some(NOW + 6_000), None],
        "from the clock when it was signed, or the one given; a user-signed action has none"
    );

    let bodies = [
        client.sign_at(&cancel(5), NOW + 9, None).await.unwrap(),
        client.sign_at(&cancel(5), NOW + 9, Some(NOW + 60_000)).await.unwrap(),
        client.sign_user(&transfer).await.unwrap(),
    ];
    let digests = [
        cancel(5).digest(NOW + 9, None, Network::Mainnet),
        cancel(5).digest_expiring(NOW + 9, None, Some(NOW + 60_000), Network::Mainnet),
        transfer.digest(Network::Mainnet),
    ];
    let [plain, expiring, user_signed] = digests.map(|digest| key().sign_digest(&digest).unwrap());
    let action = r#"{"type":"cancel","cancels":[{"a":0,"o":5}]}"#;
    let (nonce, expiry) = (NOW + 9, NOW + 60_000);
    assert_eq!(
        bodies,
        [
            format!(r#"{{"action":{action},"nonce":{nonce},"signature":{},"vaultAddress":null}}"#, plain.to_json()),
            format!(
                r#"{{"action":{action},"nonce":{nonce},"signature":{},"vaultAddress":null,"expiresAfter":{expiry}}}"#,
                expiring.to_json()
            ),
            transfer.body(&user_signed, Network::Mainnet),
        ]
    );
    assert!(client.sign(&cancel(6)).await.unwrap().ends_with(&format!(r#""expiresAfter":{}}}"#, NOW + 6_000)));
    assert_eq!(client.http().actions().len(), 5, "signing alone sends nothing");
}

/// An action with an expiry of its own, as a program wrote it before the client had one: it says what its
/// hash and its body are.
struct OwnExpiry(Cancel, u64);

impl L1Action for OwnExpiry {
    fn action(&self) -> Map {
        self.0.action()
    }

    fn connection_id(&self, nonce: u64, vault: Option<Address>) -> [u8; 32] {
        connection_id_expiring(&self.msgpack(), nonce, vault, Some(self.1))
    }

    fn body(&self, nonce: u64, signature: &Signature, vault: Option<Address>) -> String {
        self.0.body_expiring(nonce, signature, vault, Some(self.1))
    }
}

/// The client signs and posts what the action says of itself: the venue recovers the signer from the body
/// with that expiry hashed in.
#[tokio::test]
async fn an_action_that_says_its_own_hash_and_body_is_signed_and_posted_as_it_says() {
    let venue = Venue::mainnet().signed_by(key().address()).exchange("cancel_taken");
    let client = Client::new(venue, Network::Mainnet, clock, key());
    client.send(&OwnExpiry(cancel(1), NOW + 7_000)).await.unwrap();
    assert_eq!(client.http().actions()[0].expires_after, Some(NOW + 7_000));
}

/// Two keys hold one account, and the first posts for both. A signature whose `r` or `s` starts
/// with a zero is posted as the number the venue reads, or the venue would hash other bytes and
/// recover another outer signer: order ids are tried until one such comes up.
#[tokio::test]
async fn an_account_two_keys_hold_cancels_an_order_and_is_turned_back_into_a_normal_one() {
    let account: Address = HLP.parse().unwrap();
    let signers = [key(), LocalKey::from_bytes(&[7; 32]).unwrap()];
    let outer = signers[0].address();
    let venue = Venue::mainnet().exchange("cancel_taken").exchange("default").signed_by(outer);
    let client = Client::new(venue, Network::Mainnet, clock, key());
    let sign = |digest: [u8; 32]| signers.iter().map(|key| key.sign_digest(&digest).unwrap()).collect::<Vec<_>>();
    let short = |signature: &Signature| signature.r()[0] < 0x10 || signature.s()[0] < 0x10;

    let nonce = client.next_nonce();
    let (multi, digest) = (1..)
        .map(|oid| {
            let multi = MultiSig::new(account, outer, &cancel(oid));
            let digest = multi.payload_digest(nonce, None, Network::Mainnet);
            (multi.signed(sign(digest)), digest)
        })
        .find(|(multi, _)| multi.signatures.iter().any(short))
        .unwrap();
    client.send_multi_sig(&multi, nonce).await.unwrap();

    let back = ConvertToMultiSigUser::single(client.next_nonce());
    let typed = back.multi_sig_typed(account, outer, Network::Mainnet);
    let both = sign(typed.digest(&Domain::user_signed(Network::Mainnet)));
    let withdrawn = MultiSig::user_signed(account, outer, &back, Network::Mainnet).signed(both);
    client.send_multi_sig(&withdrawn, back.nonce()).await.unwrap();

    let actions = client.http().actions();
    assert_eq!(actions.iter().map(|action| action.signer).collect::<Vec<_>>(), [Some(outer); 2]);
    let inner = |at: usize| actions[at].action.get("payload").and_then(|payload| payload.get("action")).unwrap();
    assert_eq!(inner(0).get("type").and_then(Json::as_str), Some("cancel"));
    assert_eq!(
        inner(1).compact(),
        format!(
            r#"{{"type":"convertToMultiSigUser","signatureChainId":"0xa4b1","hyperliquidChain":"Mainnet","signers":"null","nonce":{}}}"#,
            back.nonce()
        ),
        "a user-signed action goes in as the account would send it alone"
    );
    for (key, signature) in signers.iter().zip(&multi.signatures) {
        assert_eq!(
            recover(&digest, signature),
            Ok(key.address()),
            "each signed the action with the account and poster"
        );
    }
}

/// A client that acts for a vault and gives its own actions an expiry. A multi-sig carries only the
/// expiry its signers signed, and a user-signed action inside one acts for no vault.
#[tokio::test]
async fn a_multi_sig_carries_the_expiry_its_signers_signed_and_a_vault_only_for_an_l1_action() {
    let (vault, outer): (Address, _) = (HLP.parse().unwrap(), key().address());
    let account = Address::from_bytes([7; 20]);
    let venue = Venue::mainnet().signed_by(outer).exchange("cancel_taken").exchange("cancel_taken").exchange("default");
    let client = Client::new(venue, Network::Mainnet, clock, key()).acting_for(vault).expiring_after(5_000);
    let sign = |digest: [u8; 32]| vec![key().sign_digest(&digest).unwrap()];

    let (nonce, multi) = (client.next_nonce(), MultiSig::new(account, outer, &cancel(1)));
    let digest = multi.payload_digest(nonce, Some(vault), Network::Mainnet);
    client.send_multi_sig(&multi.signed(sign(digest)), nonce).await.unwrap();

    let (nonce, multi) = (client.next_nonce(), MultiSig::new(account, outer, &cancel(2)));
    let digest = multi.payload_digest_expiring(nonce, Some(vault), Some(NOW + 60_000), Network::Mainnet);
    client.send_multi_sig_expiring(&multi.signed(sign(digest)), nonce, NOW + 60_000).await.unwrap();

    let back = ConvertToMultiSigUser::single(client.next_nonce());
    let typed = back.multi_sig_typed(account, outer, Network::Mainnet);
    let digest = typed.digest(&Domain::user_signed(Network::Mainnet));
    let multi = MultiSig::user_signed(account, outer, &back, Network::Mainnet).signed(sign(digest));
    client.send_multi_sig(&multi, back.nonce()).await.unwrap();

    let actions = client.http().actions();
    assert_eq!(
        actions.iter().map(|action| (action.vault, action.expires_after)).collect::<Vec<_>>(),
        [(Some(vault), None), (Some(vault), Some(NOW + 60_000)), (None, None)]
    );
}

/// Claims one address and signs with another key, like a wallet that switched accounts.
struct Impostor {
    key: LocalKey,
    claims: Address,
}

impl Signer for Impostor {
    fn address(&self) -> Address {
        self.claims
    }

    fn sign_typed(
        &self,
        domain: &Domain,
        data: &TypedStruct<'_>,
    ) -> impl Future<Output = Result<Signature, SignError>> {
        ready(self.key.sign_digest(&data.digest(domain)))
    }
}

#[tokio::test]
async fn a_signature_from_anyone_but_the_signer_is_never_posted() {
    let impostor = Impostor { key: LocalKey::from_bytes(&[7; 32]).unwrap(), claims: key().address() };
    let client = Client::new(Venue::mainnet(), Network::Mainnet, clock, impostor);

    let action = client.send(&cancel(77)).await.unwrap_err();
    assert!(matches!(action, SendError::Sign(SignError::WrongSigner { .. })), "{action:?}");
    let transfer = UsdClassTransfer::new(Amount::parse("1").unwrap(), true, client.next_nonce());
    let user_signed = client.send_user(&transfer).await.unwrap_err();
    assert!(matches!(user_signed, SendError::Sign(SignError::WrongSigner { .. })), "{user_signed:?}");
    assert!(client.http().sent().is_empty(), "nothing went out");
}
