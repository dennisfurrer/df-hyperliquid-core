//! What the meter is handed for each post: a read's kind and, for a read charged per item, the
//! items its answer lists; an action's batch. The gate itself is held through whole journeys in
//! `tests/mocked/client.rs`.

use std::cell::Cell;
use std::future::{Future, pending};
use std::task::{Context, Poll, Waker};

use crate::client::http::limit::LIMIT;
use crate::client::http::transport::{CORE, EXCHANGE, INFO, Transport};
use crate::client::{Client, Http, Network, Request, Response, TransportError};
use crate::test_support::{Wire, block_on, ok};

fn clock() -> u64 {
    0
}

#[test]
fn every_post_goes_to_the_client_s_network_and_is_weighed_by_what_it_carries() {
    let fills = format!("[{}]", vec!["{}"; 45].join(","));
    let orders = format!(r#"{{"action":{{"type":"order","orders":[{}]}},"nonce":1}}"#, vec!["{}"; 45].join(","));
    for (network, api) in
        [(Network::Mainnet, "https://api.hyperliquid.xyz"), (Network::Testnet, "https://api.hyperliquid-testnet.xyz")]
    {
        let client = Client::reader(Wire::always(&fills), network, clock);
        block_on(client.post(INFO, r#"{"type":"l2Book"}"#.to_owned())).unwrap();
        block_on(client.post(INFO, r#"{"type":"userFills"}"#.to_owned())).unwrap();
        block_on(client.post(EXCHANGE, orders.clone())).unwrap();
        let sent = client.http().bodies();
        let urls: Vec<&str> = sent.iter().map(|(url, _)| url.as_str()).collect();
        assert_eq!(urls, [format!("{api}/info"), format!("{api}/info"), format!("{api}/exchange")]);
        assert_eq!(sent[2].1, orders, "{network}");
        let spent = client.spent();
        assert_eq!((spent.limit, spent.minute), (LIMIT, 2 + 22 + 2), "{network}");
        let kinds: Vec<(&str, u32)> = spent.kinds.iter().map(|kind| (kind.name.as_str(), kind.weight)).collect();
        assert_eq!(kinds, [("userFills", 22), ("exchange", 2), ("l2Book", 2)], "only what is charged per item");
    }
}

/// A post to `/core` is an action: never held back as a read, and weighed by the batch under `a`.
#[test]
fn a_post_to_core_is_weighed_as_an_action() {
    let orders = format!(r#"{{"a":{{"type":"order","orders":[{}]}},"n":1}}"#, vec!["{}"; 45].join(","));
    let client = Client::reader(Wire::always("{}"), Network::Testnet, clock);
    block_on(client.post(CORE, orders)).unwrap();
    assert_eq!(client.http().bodies()[0].0, "https://api.hyperliquid-testnet.xyz/core");
    let kinds: Vec<(String, u32)> = client.spent().kinds.iter().map(|kind| (kind.name.clone(), kind.weight)).collect();
    assert_eq!(kinds, [("exchange".to_owned(), 2)]);
}

/// A warm is one `exchangeStatus` read to the network's `/info`, the host actions go to, weighed 2 like
/// any other, and nothing else, wherever reads go.
#[test]
fn a_warm_is_one_light_read_to_the_host_actions_go_to() {
    let plain = Client::reader(Wire::always("{}"), Network::Mainnet, clock);
    let elsewhere = Client::reader(Wire::always("{}"), Network::Mainnet, clock).with_info_url("https://p.example/info");
    for client in [plain, elsewhere] {
        block_on(client.warm());
        let sent = client.http().bodies();
        assert_eq!(sent, [("https://api.hyperliquid.xyz/info".to_owned(), r#"{"type":"exchangeStatus"}"#.to_owned())]);
        assert_eq!(client.spent().minute, 2);
    }
}

/// With another info URL, such as a node provider's, reads go there and actions still go to the
/// network's `/exchange`, each counted on its own.
#[test]
fn reads_go_to_the_info_url_given_and_actions_to_the_network() {
    let provider = "https://provider.example/k3y/info";
    let client = Client::reader(Wire::always("[]"), Network::Mainnet, clock).with_info_url(provider);
    assert_eq!(client.info_url(), provider);
    block_on(client.post(INFO, r#"{"type":"l2Book"}"#.to_owned())).unwrap();
    block_on(client.post(EXCHANGE, r#"{"action":{"type":"noop"},"nonce":1}"#.to_owned())).unwrap();
    let sent = client.http().bodies();
    let urls: Vec<&str> = sent.iter().map(|(url, _)| url.as_str()).collect();
    assert_eq!(urls, [provider, "https://api.hyperliquid.xyz/exchange"]);
    assert_eq!((client.info_spent().map(|spent| spent.minute), client.spent().minute), (Some(2), 1));
    let plain = Client::reader(Wire::always("[]"), Network::Testnet, clock);
    assert_eq!(plain.info_url(), "https://api.hyperliquid-testnet.xyz/info");
    assert_eq!(plain.info_spent(), None);
}

/// A provider that refuses a read, for an hour here, keeps reads back and no action: the gates are two.
#[test]
fn a_provider_s_429_holds_back_reads_and_no_action() {
    let hour = Response { status: 429, headers: vec![("retry-after".to_owned(), "3600".to_owned())], body: Vec::new() };
    let wire = Wire::answering([Ok(hour)]).then(ok("{}"));
    let client = Client::reader(wire, Network::Mainnet, clock).with_info_url("https://p.example/info");
    let read = || block_on(client.post(INFO, r#"{"type":"meta"}"#.to_owned()));
    let limited = Err(TransportError::RateLimited { retry_after_ms: Some(3_600_000) });
    assert_eq!((read(), read()), (limited.clone(), limited));
    assert_eq!(client.http().bodies().len(), 1, "the second read never went out");
    block_on(client.post(EXCHANGE, r#"{"action":{"type":"noop"},"nonce":1}"#.to_owned())).unwrap();
    let (venue, provider) = (client.spent(), client.info_spent().unwrap());
    assert_eq!((venue.minute, venue.refused, venue.cooldown_ms), (1, 0, 0));
    assert_eq!((provider.minute, provider.refused, provider.cooldown_ms), (20, 1, 3_600_000));
}

/// An answer's `rate-limit-remaining` is kept until another says otherwise: an answer without one, or
/// one that does not read, changes nothing.
#[test]
fn what_is_left_of_the_congestion_share_is_kept_from_the_last_answer_that_said() {
    let said = |left: Option<&str>| {
        let headers = left.map(|left| ("Rate-Limit-Remaining".to_owned(), left.to_owned())).into_iter().collect();
        Ok(Response { status: 200, headers, body: b"{}".to_vec() })
    };
    let answers = [said(None), said(Some("0.985")), said(None), said(Some("much")), said(Some("0"))];
    let client = Client::reader(Wire::answering(answers), Network::Mainnet, clock);
    let kept = [(); 5].map(|()| {
        block_on(client.post(EXCHANGE, r#"{"action":{"type":"noop"},"nonce":1}"#.to_owned())).unwrap();
        client.spent().rate_limit_remaining.map(|left| left.to_wire())
    });
    let [first, second, third, fourth, last] = kept.each_ref().map(Option::as_deref);
    assert_eq!((first, second, third, fourth, last), (None, Some("0.985"), Some("0.985"), Some("0.985"), Some("0")));
}

/// A wire that takes every request and answers none.
struct Silent(Cell<usize>);

impl Http for Silent {
    fn send(&self, _: Request) -> impl Future<Output = Result<Response, TransportError>> {
        self.0.set(self.0.get() + 1);
        pending()
    }
}

/// Reads started together count as they leave, so no more go out than the minute allows.
#[test]
fn reads_in_flight_count_before_they_are_answered() {
    let client = Client::reader(Silent(Cell::new(0)), Network::Mainnet, clock);
    let mut reads: Vec<_> = (0..200).map(|_| Box::pin(client.post(INFO, r#"{"type":"meta"}"#.to_owned()))).collect();
    let mut cx = Context::from_waker(Waker::noop());
    let held = reads.iter_mut().filter_map(|read| match read.as_mut().poll(&mut cx) {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    });
    assert_eq!((held.count(), client.http().0.get()), (152, 48), "48 reads of 20 fill 960");
    drop(reads);
    assert_eq!(client.spent().minute, 960, "and one dropped by its caller still counts");
}
