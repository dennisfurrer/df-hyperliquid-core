//! A subscription the venue does not serve: refused in words, or answered by closing the whole socket.
//! What the venue does was seen on mainnet, 2026-12-24: sent `bbo` of BTC, of `#10` (an outcome settled
//! long ago) and of ETH, it acknowledged the first and closed the socket within 10 ms.

use crate::client::Network;
use crate::live::fixtures::mainnet;
use crate::live::{HELD_AFTER, Retry, Session, Subscription, subscribe, unsubscribe};
use crate::utils::Address;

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

/// Opens a socket at `at` and gives what is asked on it, in the order sent.
fn open(session: &mut Session, at: u64) -> Vec<Subscription> {
    let wanted: Vec<_> = session.wanted().iter().map(|one| (subscribe(one), one.clone())).collect();
    let sent = session.opened(at);
    assert_eq!(sent.len(), wanted.len());
    sent.iter().map(|frame| wanted.iter().find(|(wanted, _)| wanted == frame).unwrap().1.clone()).collect()
}

/// One socket, opened at `at`, as the venue answers it: each subscription in the order sent, 15 ms apart,
/// until the first `bbo` or `trades` on a coin it does not know, on which it closes. Gives what the close
/// left behind and when it was, or `None` when the socket stays open.
fn socket(session: &mut Session, at: u64, unknown: &[&str]) -> Option<(Retry, u64)> {
    let mut now = at;
    for subscription in open(session, at) {
        now += 15;
        let closes = matches!(subscription, Subscription::Bbo { .. } | Subscription::Trades { .. });
        if closes && subscription.coin().is_some_and(|coin| unknown.contains(&coin)) {
            return Some((session.closed(now, 0), now));
        }
        assert!(session.received(now, &ack(&subscription)).is_ok());
    }
    None
}

/// Sockets from `at` on, each opened when the one before it says, until one stays open. Gives when that
/// one opened too.
fn sockets(session: &mut Session, mut at: u64, unknown: &[&str]) -> (Vec<Retry>, u64) {
    let mut closed = Vec::new();
    while let Some((retry, now)) = socket(session, at, unknown) {
        at = now + retry.after_ms;
        closed.push(retry);
    }
    (closed, at)
}

/// A socket opened at `at` that the network drops once the venue has answered `answered` subscriptions.
fn dropped(session: &mut Session, at: u64, answered: usize) -> Retry {
    let mut now = at;
    for subscription in &open(session, at)[..answered] {
        now += 15;
        assert!(session.received(now, &ack(subscription)).is_ok());
    }
    session.closed(now + 10, 0)
}

/// Two coins the venue does not know among others. What a socket closed on goes last, so the others are
/// answered first from then on. Three sockets on a coin, and what would close the socket on it is sent no
/// more; its context would not. No wait is over a second. Asked for again it is sent again.
#[test]
fn a_coin_the_venue_does_not_know_is_sent_no_more_after_three_sockets_closed_on_it() {
    assert_eq!(HELD_AFTER, 3);
    let wanted = [trades("BTC"), bbo("#10"), context("#10"), trades("ETH"), trades("#10"), bbo("#20")];
    let mut session = session(&wanted);
    let (closed, _) = sockets(&mut session, 0, &["#10", "#20"]);
    let suspects: Vec<_> = closed.iter().map(|retry| retry.suspect.clone().unwrap()).collect();
    assert_eq!(suspects, [bbo("#10"), bbo("#20"), bbo("#10"), bbo("#20"), bbo("#10"), bbo("#20")]);
    let held: Vec<_> = closed.iter().map(|retry| retry.held.clone()).collect();
    assert_eq!(held[..4], [vec![], vec![], vec![], vec![]], "once or twice can be the network");
    assert_eq!(held[4..], [vec![bbo("#10"), trades("#10")], vec![bbo("#20")]]);
    let waits: Vec<_> = closed.iter().map(|retry| retry.after_ms).collect();
    assert_eq!(waits, [250, 500, 1_000, 1_000, 1_000, 1_000]);
    assert_eq!(session.wanted(), [trades("BTC"), context("#10"), trades("ETH")]);
    assert_eq!(session.held(), [bbo("#10"), trades("#10"), bbo("#20")]);

    assert_eq!(session.subscribe(bbo("#20")), Ok(Some(subscribe(&bbo("#20")))), "asked for again");
    assert_eq!(session.unsubscribe(&trades("#10")), None, "nothing to send, and it is let go");
    assert_eq!(session.held(), [bbo("#10")]);
}

/// Subscribed on a socket that has been open and quiet for long, the bad one closes that socket, then the
/// next two. The feed says what time it is before it subscribes ([`Session::clock`]).
#[test]
fn one_asked_for_on_an_open_socket_is_found_the_same_way() {
    let mut session = session(&[trades("BTC")]);
    assert_eq!(socket(&mut session, 0, &["NOPE"]), None);
    session.clock(90_000);
    assert!(session.subscribe(bbo("NOPE")).unwrap().is_some());
    let first = session.closed(90_020, 0);
    assert_eq!((first.suspect, first.held, first.after_ms), (Some(bbo("NOPE")), vec![], 250));
    let (closed, _) = sockets(&mut session, 90_270, &["NOPE"]);
    assert_eq!(closed.iter().map(|retry| retry.held.clone()).collect::<Vec<_>>(), [vec![], vec![bbo("NOPE")]]);
}

/// The venue takes some 13 s to answer 900 subscriptions, and closes on the last a moment after the one
/// before it: that is as soon as on a short list.
#[test]
fn one_at_the_end_of_a_long_list_is_found() {
    let listed: Vec<_> = (0..900).map(|coin| trades(&format!("@{coin}"))).chain([bbo("NOPE")]).collect();
    let mut session = session(&listed);
    let (closed, _) = sockets(&mut session, 0, &["NOPE"]);
    assert!(closed.iter().all(|retry| retry.suspect == Some(bbo("NOPE"))));
    assert_eq!((closed.len(), session.wanted().len(), session.held()), (3, 900, &[bbo("NOPE")][..]));
}

/// A socket the network drops holds nothing back, wherever it is dropped: not on a coin the venue answers
/// on a later socket, not twice in a row, and not one that closes long after the last answer. Once the
/// coin is answered everything goes out in the order asked for again. What follows an account closes no
/// socket, so it is not even suspected.
#[test]
fn a_socket_lost_for_another_reason_holds_nothing_back() {
    let wanted = [trades("BTC"), bbo("BTC"), trades("ETH"), bbo("SOL")];
    let mut session = session(&wanted);
    let mut at = 0;
    for answered in (0..=wanted.len()).chain(0..=wanted.len()) {
        for _ in 0..2 {
            let retry = dropped(&mut session, at, answered);
            assert_eq!((retry.suspect.is_some(), retry.held), (answered < wanted.len(), vec![]), "{answered}");
            at += 60_000;
        }
        assert_eq!(socket(&mut session, at, &[]), None);
        assert_eq!(session.closed(at + 50_000, 0).suspect, None, "all answered");
        at += 60_000;
    }
    assert_eq!(open(&mut session, at), wanted);
    let _ = session.received(at + 15, &ack(&wanted[0]));
    assert_eq!(session.closed(at + 5_016, 0).suspect, None, "the venue would have closed it at once");
    assert_eq!((session.wanted().len(), session.held()), (wanted.len(), &[][..]));

    let fills = Subscription::UserFills { user: Address::from_bytes([7; 20]), aggregate_by_time: false };
    session.subscribe(fills.clone()).unwrap();
    for round in 1..6 {
        assert_eq!(dropped(&mut session, at + round * 60_000, wanted.len()).suspect, None);
    }
    assert!(session.wanted().contains(&fills));
}

/// Two coins are suspected and the venue answers one of them: the sockets close for another reason too, so
/// the one that did so counts against neither. The fifth holds `bbo` of SOL back, not the fourth.
#[test]
fn a_socket_that_clears_a_suspected_coin_counts_against_no_other() {
    let mut session = session(&[trades("BTC"), bbo("ETH"), bbo("SOL")]);
    let closed: Vec<_> = [1, 1, 2, 2, 2].map(|answered| dropped(&mut session, 0, answered)).into();
    let suspects: Vec<_> = closed.iter().map(|retry| retry.suspect.clone().unwrap()).collect();
    assert_eq!(suspects, [bbo("ETH"), bbo("SOL"), bbo("SOL"), bbo("SOL"), bbo("SOL")]);
    let held: Vec<_> = closed.into_iter().map(|retry| retry.held).collect();
    assert_eq!(held, [vec![], vec![], vec![], vec![], vec![bbo("SOL")]]);
}

/// With nothing answered it could as well be the venue that is down. After two such sockets the first
/// subscription goes last: when it is the reason, the others are answered before it. While the venue is
/// down nothing is held back, and the waits climb as they do for any failure.
#[test]
fn a_first_subscription_that_closes_the_socket_is_found_by_sending_it_last() {
    let mut one = session(&[bbo("#10"), trades("BTC"), trades("ETH")]);
    let (closed, _) = sockets(&mut one, 0, &["#10"]);
    assert!(closed.iter().all(|retry| retry.suspect == Some(bbo("#10"))));
    assert_eq!((closed.len(), one.held()), (5, &[bbo("#10")][..]));
    let waits: Vec<_> = (1..12).map(|round| dropped(&mut one, round * 60_000, 0).after_ms).collect();
    assert_eq!((waits[0], waits[10]), (2_000, 20_000));
    assert_eq!((one.wanted().len(), one.held()), (2, &[bbo("#10")][..]));

    // Alone it cannot be told from a venue that is down either, but it is named each time.
    let mut alone = session(&[bbo("#10")]);
    for round in 0..5 {
        let (retry, _) = socket(&mut alone, round * 60_000, &["#10"]).unwrap();
        assert_eq!((retry.suspect, retry.held), (Some(bbo("#10")), vec![]));
    }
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
