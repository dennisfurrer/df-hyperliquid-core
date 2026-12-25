//! A store's interests into a session: the session's own frames, what it refuses asked for again,
//! and never a session on the other network.

use crate::client::Network;
use crate::live::store::{Changes, Interest, OtherNetwork, Store};
use crate::live::{Limits, Refused, Session, Subscription, subscribe, unsubscribe};

fn store() -> Store {
    Store::new(Network::Mainnet)
}

fn book(coin: &str) -> Interest {
    Interest::Book { coin: coin.to_owned() }
}

fn l2(coin: &str) -> Subscription {
    Subscription::L2Book { coin: coin.to_owned(), n_sig_figs: None, mantissa: None, fast: false }
}

fn subscribing(subscriptions: &[Subscription]) -> Changes {
    Changes { unsubscribe: Vec::new(), subscribe: subscriptions.to_vec() }
}

/// The frames the session would send itself, unsubscribes first; a socket that opens later
/// subscribes to everything wanted. What the session refuses is reported, and asked for again on
/// the next sync.
#[test]
fn sync_gives_the_session_s_own_frames_and_asks_again_for_what_it_refused() {
    let mut store = store();
    let mut session = Session::new(Network::Mainnet);
    let btc = store.register(book("BTC")).unwrap();
    let synced = store.sync(&mut session).unwrap();
    assert!(synced.frames.is_empty(), "nothing is sent on a closed socket");
    assert_eq!(session.wanted(), [l2("BTC")]);
    assert_eq!(session.opened(1_000), [subscribe(&l2("BTC"))]);

    let _eth = store.register(book("ETH")).unwrap();
    store.release(btc);
    let synced = store.sync(&mut session).unwrap();
    assert_eq!(synced.frames, [unsubscribe(&l2("BTC")), subscribe(&l2("ETH"))]);
    assert!(synced.refused.is_empty());
    assert_eq!(session.wanted(), store.wanted());

    let mut store = self::store();
    let mut session = Session::new(Network::Mainnet).with_limits(Limits { subscriptions: 1, users: 10, posts: 100 });
    let _ = session.opened(0);
    let _btc = store.register(book("BTC")).unwrap();
    let _eth = store.register(book("ETH")).unwrap();
    let synced = store.sync(&mut session).unwrap();
    assert_eq!(synced.frames, [subscribe(&l2("BTC"))]);
    assert_eq!(synced.refused, [(l2("ETH"), Refused::Subscriptions { limit: 1 })]);
    assert_eq!(store.sync(&mut session).unwrap().refused, [(l2("ETH"), Refused::Subscriptions { limit: 1 })]);
}

/// A second session, after the first was given up, is asked for everything wanted. What a session holds
/// back because the venue will not serve it is not asked for again. A program that hands changes to a
/// feed itself says what the feed refused, and is given it again.
#[test]
fn a_new_session_is_asked_for_everything_and_no_session_for_what_the_venue_will_not_serve() {
    let mut store = store();
    let _held = [book("#10"), book("ETH")].map(|interest| store.register(interest).unwrap());
    let mut first = Session::new(Network::Mainnet);
    let _ = store.sync(&mut first).unwrap();
    let mut second = Session::new(Network::Mainnet);
    assert!(second.opened(0).is_empty());
    assert_eq!(store.sync(&mut second).unwrap().frames, [subscribe(&l2("#10")), subscribe(&l2("ETH"))]);
    assert!(store.sync(&mut second).unwrap().frames.is_empty());

    let refusal = r##"{"channel":"error","data":"Invalid subscription {\"type\":\"l2Book\",\"coin\":\"#10\"}"}"##;
    assert!(second.received(10, refusal).is_ok());
    assert_eq!((second.wanted(), second.held()), (&[l2("ETH")][..], &[l2("#10")][..]));
    assert!(store.sync(&mut second).unwrap().frames.is_empty());

    let mut store = self::store();
    let _btc = store.register(book("BTC")).unwrap();
    assert_eq!(store.changes(), subscribing(&[l2("BTC")]));
    assert_eq!(store.changes(), subscribing(&[]));
    store.refused(&l2("BTC"));
    assert_eq!(store.changes(), subscribing(&[l2("BTC")]));
}

#[test]
fn a_store_never_feeds_a_session_on_the_other_network() {
    let mut store = store();
    let _btc = store.register(book("BTC")).unwrap();
    let mut testnet = Session::new(Network::Testnet);
    assert_eq!(
        store.sync(&mut testnet).err(),
        Some(OtherNetwork { store: Network::Mainnet, session: Network::Testnet })
    );
    assert!(testnet.wanted().is_empty());
    assert_eq!(store.changes(), subscribing(&[l2("BTC")]), "nothing was taken as told");
    assert_eq!(store.network(), Network::Mainnet);
}
