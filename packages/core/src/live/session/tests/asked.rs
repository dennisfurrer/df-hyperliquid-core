//! A subscription the venue does not serve: refused in words, or answered by closing the whole socket.
//! What the venue does was seen on mainnet, 2026-12-24: sent `bbo` of BTC, of `#10` (an outcome settled
//! long ago) and of ETH, it acknowledged the first and closed the socket within 10 ms.

use crate::client::Network;
use crate::live::fixtures::mainnet;
use crate::live::{HELD_AFTER, Session, Subscription, subscribe, unsubscribe};

fn trades(coin: &str) -> Subscription {
    Subscription::Trades { coin: coin.to_owned() }
}

fn bbo(coin: &str) -> Subscription {
    Subscription::Bbo { coin: coin.to_owned() }
}

fn context(coin: &str) -> Subscription {
    Subscription::ActiveAssetCtx { coin: coin.to_owned() }
}

fn session(wanted: &[Subscription]) -> Session {
    let mut session = Session::new(Network::Mainnet);
    for subscription in wanted {
        assert_eq!(session.subscribe(subscription.clone()), Ok(None));
    }
    session
}

/// The venue's acknowledgement of `subscription`.
fn ack(subscription: &Subscription) -> String {
    format!(r#"{{"channel":"subscriptionResponse","data":{}}}"#, subscribe(subscription))
}

/// The venue refusing `subscription` in words.
fn refusal(words: &str, subscription: &Subscription) -> String {
    let frame = subscribe(subscription).replace(r#"{"method":"subscribe","subscription":"#, "");
    let quoted = frame.strip_suffix('}').unwrap().replace('"', "\\\"");
    format!(r#"{{"channel":"error","data":"{words} {quoted}"}}"#)
}

/// One socket from `at`: it acknowledges `answered`, then closes 10 ms later. Gives what was sent on it,
/// and what the close left behind.
fn socket(session: &mut Session, at: u64, answered: &[Subscription]) -> (Vec<String>, crate::live::Retry) {
    let sent = session.opened(at);
    for subscription in answered {
        assert!(session.received(at + 200, &ack(subscription)).is_ok());
    }
    (sent, session.closed(at + 210, 0))
}

/// The first without an answer is the one it closed on. Two sockets, and it is sent no more, nor is
/// what else would close the socket on its coin; a context would not. The rest goes on, and the wait
/// does not climb any further. Asked for again it is sent again.
#[test]
fn a_coin_the_venue_does_not_know_is_sent_no_more_after_two_sockets_closed_on_it() {
    assert_eq!(HELD_AFTER, 2);
    let wanted = [trades("BTC"), bbo("#10"), context("#10"), trades("ETH"), trades("#10"), bbo("#20")];
    let mut session = session(&wanted);
    let (sent, first) = socket(&mut session, 0, &wanted[..1]);
    assert_eq!(sent, wanted.iter().map(subscribe).collect::<Vec<_>>());
    assert_eq!((first.suspect, first.held), (Some(bbo("#10")), vec![]), "once can be the network");
    let (sent, second) = socket(&mut session, 1_000, &wanted[..1]);
    assert_eq!(sent.len(), wanted.len());
    assert_eq!((second.suspect, second.held), (Some(bbo("#10")), vec![bbo("#10"), trades("#10")]));
    assert_eq!(session.wanted(), [trades("BTC"), context("#10"), trades("ETH"), bbo("#20")]);

    let served = [trades("BTC"), context("#10"), trades("ETH")];
    let waits: Vec<u64> = (2..4).map(|at| socket(&mut session, at * 1_000, &served).1.after_ms).collect();
    assert_eq!(waits, [1_000, 1_000], "a second, not up to twenty, for the next one like it");
    assert_eq!(session.held(), [bbo("#10"), trades("#10"), bbo("#20")]);
    assert_eq!(session.opened(5_000), served.iter().map(subscribe).collect::<Vec<_>>());

    assert_eq!(session.subscribe(bbo("#20")), Ok(Some(subscribe(&bbo("#20")))), "asked for again");
    assert_eq!(session.unsubscribe(&trades("#10")), None, "nothing to send, and it is let go");
    assert_eq!(session.held(), [bbo("#10")]);
}

/// Subscribed on a socket that has long been open, the bad one closes that socket, then the next.
#[test]
fn one_asked_for_on_an_open_socket_is_found_the_same_way() {
    let mut session = session(&[trades("BTC")]);
    let _ = session.opened(0);
    let _ = session.received(200, &ack(&trades("BTC")));
    let _ = session.received(90_000, r#"{"channel":"pong"}"#);
    assert!(session.subscribe(bbo("NOPE")).unwrap().is_some());
    let first = session.closed(90_300, 0);
    assert_eq!((first.suspect, first.held, first.after_ms), (Some(bbo("NOPE")), vec![], 250));
    let (_, second) = socket(&mut session, 91_000, &[trades("BTC")]);
    assert_eq!(second.held, [bbo("NOPE")]);
}

/// A socket the network or the venue drops holds nothing back: every subscription answered, one asked
/// long before, or one answered in between.
#[test]
fn a_socket_lost_for_another_reason_holds_nothing_back() {
    let wanted = [trades("BTC"), trades("ETH")];
    let mut session = session(&wanted);
    let (_, retry) = socket(&mut session, 0, &wanted);
    assert_eq!((retry.suspect, retry.held), (None, vec![]), "all answered");
    for at in [100_000, 200_000, 300_000] {
        let _ = session.opened(at);
        let _ = session.received(at + 200, &ack(&trades("BTC")));
        assert_eq!(session.closed(at + 10_001, 0).suspect, None, "it would have closed at once");
    }
    for round in 0..5 {
        let at = 400_000 + round * 10_000;
        let (_, retry) = socket(&mut session, at, &wanted[..1]);
        assert_eq!((retry.suspect, retry.held), (Some(trades("ETH")), vec![]));
        let (_, retry) = socket(&mut session, at + 5_000, &wanted);
        assert_eq!(retry.suspect, None);
    }
    assert_eq!((session.wanted(), session.held()), (&wanted[..], &[][..]));
}

/// With nothing answered it could as well be the venue that is down, so nothing is held back. After two
/// such sockets the first goes last: when it is the reason, the others are answered before it.
#[test]
fn a_first_subscription_that_closes_the_socket_is_found_by_sending_it_last() {
    let mut session = session(&[bbo("#10"), trades("BTC"), trades("ETH")]);
    for at in [0, 1_000] {
        let (sent, retry) = socket(&mut session, at, &[]);
        assert_eq!(sent[0], subscribe(&bbo("#10")));
        assert_eq!((retry.suspect, retry.held), (Some(bbo("#10")), vec![]));
    }
    assert_eq!(session.wanted(), [trades("BTC"), trades("ETH"), bbo("#10")]);
    for (at, held) in [(3_000, vec![]), (5_000, vec![bbo("#10")])] {
        let (_, retry) = socket(&mut session, at, &[trades("BTC"), trades("ETH")]);
        assert_eq!(retry.held, held);
    }

    // The venue down for twenty sockets: everything is still wanted.
    for round in 0..20 {
        assert_eq!(socket(&mut session, 10_000 + round * 1_000, &[]).1.held, []);
    }
    assert_eq!(session.wanted().len(), 2);
}

/// Refused in words (`activeAssetCtx` of an unknown coin, 2026-12-24; a type the venue dropped, recorded
/// 2026-10-08), it is sent no more. One already subscribed or already unsubscribed is no such refusal.
#[test]
fn a_subscription_refused_in_words_is_sent_no_more() {
    let wanted = [trades("BTC"), context("NOPE123"), trades("SOL")];
    let mut session = session(&wanted);
    let _ = session.opened(0);
    for frame in [
        mainnet("error.alreadySubscribed"),
        mainnet("error.alreadyUnsubscribed"),
        mainnet("error.notJson"),
        unsubscribe(&trades("SOL")),
        refusal("Invalid subscription", &context("OTHER")),
    ] {
        let _ = session.received(100, &frame);
        assert_eq!(session.wanted(), wanted, "{frame}");
    }
    let _ = session.received(200, &refusal("Invalid subscription", &context("NOPE123")));
    assert_eq!(session.wanted(), [trades("BTC"), trades("SOL")]);
    assert_eq!(session.held(), [context("NOPE123")]);
    assert_eq!(session.closed(300, 0).suspect, Some(trades("SOL")), "what came before it was answered");
}
