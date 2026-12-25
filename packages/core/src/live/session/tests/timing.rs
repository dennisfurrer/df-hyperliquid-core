//! The session's clock: a ping after thirty seconds of quiet, a dead socket after sixty of
//! nothing, and reconnect delays that double, jitter, and start over after a socket that held.

use crate::client::Network;

use super::*;
use crate::live::fixtures::mainnet;
use crate::live::{Frame, PING};

fn open(at: u64) -> Session {
    let mut session = Session::new(Network::Mainnet);
    let _ = session.opened(at);
    session
}

/// The venue closes a connection it has sent nothing to for 60 s (timeouts and heartbeats); the
/// ping goes out at 30 s, once, and its pong keeps the socket. A busy socket is never pinged.
/// `due` says when a tick next has work.
#[test]
fn a_quiet_socket_is_pinged_after_thirty_seconds_and_a_busy_one_never() {
    let mut session = Session::new(Network::Mainnet);
    assert_eq!((session.due(), session.tick(0)), (None, Tick::Wait), "closed");
    let _ = session.opened(1_000);
    assert_eq!(session.due(), Some(31_000));
    assert_eq!(session.tick(30_999), Tick::Wait);
    assert_eq!(session.tick(31_000), Tick::Ping);
    assert_eq!(session.due(), Some(61_000), "the silence limit and the next ping coincide");
    assert_eq!(session.tick(31_500), Tick::Wait, "one ping, not one a tick");
    assert_eq!(session.received(31_200, &mainnet("pong")), Ok(Frame::Pong));
    assert_eq!(session.due(), Some(61_200));
    assert_eq!(session.tick(61_199), Tick::Wait);
    assert_eq!(session.tick(61_200), Tick::Ping, "thirty seconds after the pong");
    assert_eq!(PING, r#"{"method":"ping"}"#);

    let mut session = open(0);
    for at in (10_000..600_000).step_by(10_000) {
        assert!(session.received(at, &mainnet("bbo")).is_ok());
        assert_eq!(session.tick(at + 9_999), Tick::Wait, "{at}");
    }
}

/// The venue's acks, refusals and post answers keep the socket alive to us but not to the venue:
/// on 2026-10-18 a socket that subscribed and unsubscribed every 20 s, getting only acks, was
/// closed at 60 s ("1000 Inactive"). So they never put off a ping; data and pongs do.
#[test]
fn acks_refusals_and_post_answers_do_not_put_off_the_ping() {
    for quiet in ["ack.l2Book", "error.alreadySubscribed", "post.info.l2Book"] {
        let mut session = open(0);
        assert!(session.received(20_000, &mainnet(quiet)).is_ok(), "{quiet}");
        assert_eq!((session.due(), session.tick(30_000)), (Some(30_000), Tick::Ping), "{quiet}");
        assert_eq!(session.tick(59_999), Tick::Wait, "{quiet}");
        assert_eq!(session.tick(60_000), Tick::Ping, "{quiet}: no pong yet, so again");
        assert_eq!(session.tick(79_999), Tick::Wait, "{quiet}: alive to us until 60 s after it arrived");
        assert_eq!(session.tick(80_000), Tick::Reconnect, "{quiet}");
    }
    let mut session = open(0);
    assert!(session.received(20_000, &mainnet("l2Book")).is_ok());
    assert_eq!((session.due(), session.tick(30_000)), (Some(50_000), Tick::Wait), "data does");
}

#[test]
fn sixty_seconds_of_nothing_pong_included_is_a_dead_socket() {
    let mut session = open(0);
    assert_eq!(session.tick(30_000), Tick::Ping);
    assert_eq!(session.tick(59_999), Tick::Wait);
    assert_eq!(session.tick(60_000), Tick::Reconnect);
    assert_eq!(session.tick(90_000), Tick::Reconnect, "until the socket is closed");
    let _ = session.closed(90_001, 0);
    assert_eq!(session.tick(200_000), Tick::Wait, "a closed socket waits for its reconnect");

    // Anything that arrives counts, even what does not read.
    let mut session = open(0);
    assert!(session.received(50_000, "Websocket connection established.").is_err());
    assert_eq!(session.tick(109_999), Tick::Ping);
    assert_eq!(session.tick(109_999), Tick::Wait);
    assert_eq!(session.tick(110_000), Tick::Reconnect);
}

/// 250 ms doubling to 20 s, plus up to a quarter more, and never a last attempt. On 2026-10-08
/// a `bbo` for an unknown coin got the socket dropped within a second, after the other
/// subscriptions were acknowledged: acks alone must not reset the backoff, or such a subscription
/// would reconnect four times a second. Thirty seconds open and talking is a socket that worked.
#[test]
fn reconnect_delays_double_and_start_over_only_after_a_socket_that_held() {
    let mut session = Session::new(Network::Testnet);
    let plain: Vec<u64> = (0..10).map(|at| session.closed(at, 0).after_ms).collect();
    assert_eq!(plain, [250, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 20_000, 20_000, 20_000]);

    for random in [1, 62, 63, 64, 0xdead_beef, u64::MAX] {
        let first = Session::new(Network::Testnet).closed(0, random).after_ms;
        assert_eq!(first, 250 + random % 63, "{random}");
    }

    // Ten thousand failures in a row: always another try, never past 25 s.
    let mut session = Session::new(Network::Mainnet);
    let mut random = 0x9e37_79b9_7f4a_7c15_u64;
    for attempt in 0..10_000u64 {
        random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let after = session.closed(attempt, random).after_ms;
        assert!((250..=25_000).contains(&after), "{attempt}: {after}");
        if attempt >= 7 {
            assert!(after >= 20_000, "{attempt}: {after}");
        }
    }

    let mut session = Session::new(Network::Mainnet);
    let mut at = 0;
    for expected in [250, 500, 1_000, 2_000] {
        let _ = session.opened(at);
        assert!(session.received(at + 200, &mainnet("ack.allMids")).is_ok());
        assert_eq!(session.closed(at + 600, 0).after_ms, expected);
        at += 10_000;
    }
    let _ = session.opened(at);
    let _ = session.received(at + 29_000, &mainnet("bbo"));
    assert_eq!(session.closed(at + 30_000, 0).after_ms, 250);
    assert_eq!(session.closed(at + 30_500, 0).after_ms, 500, "a failed connect climbs again");
    // Open long but silent proves nothing.
    let _ = session.opened(at + 40_000);
    assert_eq!(session.closed(at + 95_000, 0).after_ms, 1_000);
}

/// 700 subscriptions on a socket that keeps closing: two sockets a minute fit in the 2000 messages the
/// venue allows, and the third waits until the first is a minute old. A few subscriptions wait no longer
/// than the delays above.
#[test]
fn many_subscriptions_are_not_sent_again_past_what_the_venue_takes_a_minute() {
    for (count, waits) in [(700, [250, 58_350, 1_000, 57_600]), (30, [250, 500, 1_000, 2_000])] {
        let mut session = Session::new(Network::Mainnet);
        for coin in 0..count {
            session.subscribe(Subscription::Trades { coin: format!("@{coin}") }).unwrap();
        }
        let mut at = 0;
        for (socket, wait) in waits.into_iter().enumerate() {
            assert_eq!(session.opened(at).len(), count);
            assert_eq!(session.closed(at + 700, 0).after_ms, wait, "{count} subscriptions, socket {socket}");
            at += 700 + wait;
        }
    }
}

/// With timing that starts over after every socket, the venue's 30 new connections a minute set the pace:
/// each socket after the thirtieth waits until the one thirty before it is a minute old.
#[test]
fn no_more_sockets_open_a_minute_than_the_venue_takes() {
    let mut session = Session::new(Network::Mainnet).with_timing(Timing { steady_ms: 0, ..Timing::DEFAULT });
    let (mut at, mut opened) = (0, Vec::new());
    for _ in 0..70 {
        let _ = session.opened(at);
        opened.push(at);
        assert!(session.received(at + 50, &mainnet("pong")).is_ok());
        at += 100 + session.closed(at + 100, 0).after_ms;
    }
    assert_eq!((opened[1], opened[29], opened[30], opened[31]), (350, 29 * 350, 60_000, 60_350));
    assert!(opened.iter().zip(&opened[30..]).all(|(first, later)| later - first >= 60_000), "{opened:?}");
}
