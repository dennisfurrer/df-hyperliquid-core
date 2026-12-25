//! One connection's subscriptions and posts: what is wanted is sent on every socket, once each,
//! and a post waits for its answer by id and is never sent again.

use crate::client::Network;

use super::*;
use crate::live::fixtures::mainnet;
use crate::live::{Frame, Post, Subscription, post, subscribe, unsubscribe};

fn trades(coin: &str) -> Subscription {
    Subscription::Trades { coin: coin.to_owned() }
}

fn fast_book(coin: &str) -> Subscription {
    Subscription::L2Book { coin: coin.to_owned(), n_sig_figs: None, mantissa: None, fast: true }
}

/// A session names its own network's socket. Subscriptions wait while it is closed and all go out
/// in order on open, on every socket: the venue keeps nothing for a new one. While open a new one
/// goes out at once, and one already wanted does not (sent twice, the venue answers `Already
/// subscribed`). An unsubscribe sends the same object the subscribe did: one whose options
/// differ is refused (`error.unsubscribe.fast`).
#[test]
fn what_is_wanted_goes_out_on_every_socket_once_each() {
    for network in Network::ALL {
        let session = Session::new(network);
        assert_eq!((session.network(), session.url()), (network, network.ws_url()));
        assert!(!session.is_open());
    }
    let mut session = Session::new(Network::Mainnet);
    assert_eq!(session.subscribe(trades("BTC")), Ok(None));
    assert_eq!(session.subscribe(fast_book("SOL")), Ok(None));
    assert_eq!(session.subscribe(trades("BTC")), Ok(None), "wanted once");
    let all = vec![subscribe(&trades("BTC")), subscribe(&fast_book("SOL"))];
    assert_eq!(session.opened(1_000), all);
    assert!(session.is_open());
    let _ = session.closed(2_000, 0);
    assert!(!session.is_open());
    assert_eq!(session.opened(3_000), all);

    assert_eq!(session.subscribe(trades("ETH")), Ok(Some(subscribe(&trades("ETH")))));
    assert_eq!(session.subscribe(trades("ETH")), Ok(None));
    let stop = session.unsubscribe(&fast_book("SOL")).unwrap();
    assert_eq!(stop, unsubscribe(&fast_book("SOL")));
    assert!(stop.contains(r#""fast":true"#));
    assert_eq!(session.unsubscribe(&fast_book("SOL")), None, "no longer wanted");
    assert_eq!(session.wanted(), [trades("BTC"), trades("ETH")]);
    let _ = session.closed(10_000, 0);
    assert_eq!(session.unsubscribe(&trades("BTC")), None, "nothing to send while closed");
    assert_eq!(session.opened(20_000), [subscribe(&trades("ETH"))], "and it is not asked for again on open");
}

#[test]
fn posts_wait_for_their_answer_by_id_and_a_dropped_socket_reports_them_unanswered() {
    let read = Post::info(r#"{"type":"l2Book","coin":"ETH","nSigFigs":5,"mantissa":null}"#).unwrap();
    let mut session = Session::new(Network::Mainnet);
    assert_eq!(session.post(&read), Err(Refused::Closed), "never held to send later");
    let _ = session.opened(0);
    // Ids count from one, as the recording's did; the venue answered id 1 and refused id 2.
    let (one, text) = session.post(&read).unwrap();
    assert_eq!((one, text.as_str()), (1, post(1, &read).as_str()));
    let (two, _) = session.post(&Post::info(r#"{"type":"noSuchRead"}"#).unwrap()).unwrap();
    let (three, _) = session.post(&read).unwrap();
    assert_eq!((two, three), (2, 3));
    assert_eq!(session.waiting(), [1, 2, 3]);
    assert!(matches!(session.received(10, &mainnet("post.info.l2Book")), Ok(Frame::Post(ref reply)) if reply.id == 1));
    assert!(matches!(session.received(11, &mainnet("error.post")), Ok(Frame::Error(_))));
    assert_eq!(session.waiting(), [3]);
    // Unknown, not failed: an action may have landed, so it is reported and never resent.
    assert_eq!(session.closed(20, 0).unanswered, [3]);
    assert!(session.waiting().is_empty());
    let _ = session.opened(30);
    assert_eq!(session.post(&read).map(|(id, _)| id), Ok(4), "an id is never reused");
}

/// An answer that does not read still ends the wait, when its id does; and one that has not come in a
/// minute no longer keeps another post from going out, though it is still waited for.
#[test]
fn a_post_is_not_waited_for_past_an_unreadable_answer_nor_counted_past_a_minute() {
    let read = Post::info(r#"{"type":"meta"}"#).unwrap();
    let mut session = Session::new(Network::Mainnet).with_limits(Limits { posts: 2, ..Limits::VENUE });
    let _ = session.opened(0);
    let post = |session: &mut Session| session.post(&read).map(|(id, _)| id);
    assert_eq!((post(&mut session), post(&mut session)), (Ok(1), Ok(2)));
    for (said, waiting) in [
        (r#"{"channel":"post","data":{"response":{"type":"info","payload":null}}}"#, vec![1, 2]),
        (r#"{"channel":"post","data":{"id":1,"response":{"type":"newKind","payload":{}}}}"#, vec![2]),
        (r#"{"channel":"post","data":{"id":2,"response":null}}"#, vec![]),
    ] {
        assert!(session.received(10, said).is_err(), "{said}");
        assert_eq!(session.waiting(), waiting, "{said}");
    }

    assert_eq!((post(&mut session), post(&mut session)), (Ok(3), Ok(4)));
    let _ = session.received(60_009, r#"{"channel":"pong"}"#);
    assert_eq!(post(&mut session), Err(Refused::Posts { limit: 2 }));
    let _ = session.received(60_010, r#"{"channel":"pong"}"#);
    assert_eq!(post(&mut session), Ok(5));
    assert_eq!(session.waiting(), [3, 4, 5]);
    assert_eq!(session.closed(70_000, 0).unanswered, [3, 4, 5]);
}

/// `offline` keeps everything signed inside the process, the socket included.
#[test]
fn an_offline_build_posts_reads_and_no_action() {
    let mut session = Session::new(Network::Mainnet);
    let _ = session.opened(0);
    let action = Post::action(r#"{"action":{"type":"noop"},"nonce":1,"signature":{"r":"0x1","s":"0x1","v":27}}"#);
    let posted = session.post(&action.unwrap()).map(|(id, _)| id);
    assert_eq!(posted, if crate::client::OFFLINE { Err(Refused::Offline) } else { Ok(1) });
    assert!(session.post(&Post::info(r#"{"type":"meta"}"#).unwrap()).is_ok());
}
