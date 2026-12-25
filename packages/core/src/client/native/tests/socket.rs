//! Against a websocket server on 127.0.0.1. Its frames were recorded from
//! wss://api.hyperliquid.xyz/ws on 2026-10-08 (`fixtures/ws`); the server only
//! puts back the id a post went out with.

use std::time::Duration;

use crate::client::Network;
use crate::live::{Frame, Limits, Post, Refused, Session, Subscription, Timing};
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::{TcpListener, TcpSocket, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

use super::*;

const EMPTY_BOOK: &str = r##"{"channel":"l2Book","data":{"coin":"#14720","time":1791480447083,"levels":[[],[]]}}"##;
const PONG: &str = r#"{"channel":"pong"}"#;
const NULL_ANSWER: &str =
    r#"{"channel":"post","data":{"id":11,"response":{"type":"info","payload":{"type":"l2Book","data":null}}}}"#;

/// Quick enough for a test to see every rule fire.
const FAST: Timing =
    Timing { ping_after_ms: 150, silent_ms: 400, steady_ms: 10_000, first_retry_ms: 20, last_retry_ms: 40 };

const WAIT: Duration = Duration::from_secs(5);

fn book(coin: &str) -> Subscription {
    Subscription::L2Book { coin: coin.to_owned(), n_sig_figs: None, mantissa: None, fast: false }
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    accept_async(stream).await.unwrap()
}

async fn text(socket: &mut WebSocketStream<TcpStream>) -> String {
    loop {
        match timeout(WAIT, socket.next()).await.unwrap().unwrap().unwrap() {
            Message::Text(text) => return text.to_string(),
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("expected text, got {other:?}"),
        }
    }
}

async fn event(feed: &mut Feed) -> Event {
    timeout(WAIT, feed.next()).await.unwrap().unwrap()
}

async fn delivered(feed: &mut Feed) -> (Event, Option<String>) {
    timeout(WAIT, feed.next_with_text()).await.unwrap().unwrap()
}

#[tokio::test]
async fn it_subscribes_on_open_and_hands_back_typed_frames() {
    let (listener, url) = listen().await;
    let feed_session = Session::new(Network::Mainnet);
    let mut feed = Feed::start_at(url, feed_session);
    feed.subscribe(book("#14720")).await.unwrap();
    let mut server = accept(&listener).await;
    assert_eq!(text(&mut server).await, crate::live::subscribe(&book("#14720")));
    server.send(Message::text(EMPTY_BOOK)).await.unwrap();
    assert_eq!(event(&mut feed).await, Event::Opened);
    match event(&mut feed).await {
        Event::Frame(frame) => match *frame {
            Frame::Book(book) => assert_eq!((book.coin.as_str(), book.bids.len()), ("#14720", 0)),
            other => panic!("expected the book, got {other:?}"),
        },
        other => panic!("expected a frame, got {other:?}"),
    }
}

/// What a feed reads, it can also give as sent, for a program that reads some channels itself;
/// an open or a close has no text.
#[tokio::test]
async fn each_frame_comes_with_the_text_it_arrived_as_when_asked() {
    let (listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet));
    let mut server = accept(&listener).await;
    server.send(Message::text(EMPTY_BOOK)).await.unwrap();
    server.send(Message::text("Websocket connection established.")).await.unwrap();
    assert_eq!(delivered(&mut feed).await, (Event::Opened, None));
    let (event, text) = delivered(&mut feed).await;
    assert!(matches!(event, Event::Frame(frame) if matches!(*frame, Frame::Book(_))));
    assert_eq!(text.as_deref(), Some(EMPTY_BOOK));
    let (event, text) = delivered(&mut feed).await;
    assert!(matches!(event, Event::Unreadable(_)));
    assert_eq!(text.as_deref(), Some("Websocket connection established."), "what did not read too");
    drop(server);
    let (event, text) = delivered(&mut feed).await;
    assert!(matches!(event, Event::Closed { .. }));
    assert_eq!(text, None);
}

#[tokio::test]
async fn a_dropped_socket_is_dialled_again_and_everything_resubscribed() {
    let (listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(FAST));
    feed.subscribe(book("BTC")).await.unwrap();
    feed.subscribe(book("ETH")).await.unwrap();
    let mut first = accept(&listener).await;
    assert_eq!(text(&mut first).await, crate::live::subscribe(&book("BTC")));
    assert_eq!(text(&mut first).await, crate::live::subscribe(&book("ETH")));
    first.close(None).await.unwrap();
    drop(first);
    let mut second = accept(&listener).await;
    assert_eq!(text(&mut second).await, crate::live::subscribe(&book("BTC")));
    assert_eq!(text(&mut second).await, crate::live::subscribe(&book("ETH")));
    let mut saw_closed = false;
    while let Ok(Some(event)) = timeout(Duration::from_millis(200), feed.next()).await {
        saw_closed |= matches!(event, Event::Closed { .. });
    }
    assert!(saw_closed, "the drop is reported before the next open");
}

#[tokio::test]
async fn a_quiet_socket_is_pinged() {
    let (listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(FAST));
    feed.subscribe(book("BTC")).await.unwrap();
    let mut server = accept(&listener).await;
    text(&mut server).await;
    assert_eq!(text(&mut server).await, crate::live::PING);
    server.send(Message::text(PONG)).await.unwrap();
    assert_eq!(event(&mut feed).await, Event::Opened);
    assert_eq!(event(&mut feed).await, Event::Frame(Box::new(Frame::Pong)));
}

#[tokio::test]
async fn a_socket_nothing_arrives_on_is_given_up_and_dialled_again() {
    let (listener, url) = listen().await;
    let _feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(FAST));
    let silent = accept(&listener).await;
    let again = timeout(WAIT, listener.accept()).await;
    assert!(again.is_ok(), "a second connection after the silence");
    drop(silent);
}

#[tokio::test]
async fn a_post_goes_out_with_its_id_and_its_answer_comes_back() {
    let (listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet));
    let mut server = accept(&listener).await;
    assert_eq!(event(&mut feed).await, Event::Opened);
    let request = Post::info(r##"{"type":"l2Book","coin":"#0"}"##).unwrap();
    let id = feed.post(request.clone()).await.unwrap();
    assert_eq!(text(&mut server).await, crate::live::post(id, &request));
    server.send(Message::text(NULL_ANSWER.replace(r#""id":11"#, &format!(r#""id":{id}"#)))).await.unwrap();
    match event(&mut feed).await {
        Event::Frame(frame) => match *frame {
            Frame::Post(reply) => assert_eq!(reply.id, id),
            other => panic!("expected the answer, got {other:?}"),
        },
        other => panic!("expected a frame, got {other:?}"),
    }
}

#[tokio::test]
async fn a_post_is_refused_while_the_socket_is_closed() {
    let (listener, url) = listen().await;
    drop(listener);
    let feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(FAST));
    let request = Post::info(r#"{"type":"meta"}"#).unwrap();
    assert_eq!(feed.post(request).await, Err(FeedError::Refused(Refused::Closed)));
}

#[tokio::test]
async fn a_closed_feed_refuses_everything_after() {
    let (_listener, url) = listen().await;
    let feed = Feed::start_at(url, Session::new(Network::Mainnet));
    let commands = feed.commands.clone();
    feed.close();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(commands.is_closed(), "the driver stopped");
}

/// A listener whose sockets take a few kilobytes and then no more until read: a link that went dead.
async fn listen_narrowly() -> (TcpListener, String) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(4_096).unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(16).unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// A read's body with `note` in it, padded to `bytes`.
fn padded(note: &str, bytes: usize) -> Post {
    Post::info(&format!(r#"{{"type":"{note}","pad":"{}"}}"#, "x".repeat(bytes))).unwrap()
}

/// Posts until one is not taken within `patience`: the network takes no more.
async fn fill(feed: &Feed, patience: Duration) {
    let started = Instant::now();
    while timeout(patience, feed.post(padded("fill", 8_192))).await.is_ok() {
        assert!(started.elapsed() < WAIT, "the socket never filled");
    }
}

/// A program that keeps posting into a dead link still hears of it on time: the write that is stuck
/// stops neither the reading nor the silence rule.
#[tokio::test]
async fn a_dead_link_is_given_up_on_time_while_posts_are_stuck_in_it() {
    let (listener, url) = listen_narrowly().await;
    let many = Limits { posts: 100_000, ..Limits::VENUE };
    let slow = Timing { silent_ms: 1_000, ping_after_ms: 300, ..FAST };
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(slow).with_limits(many));
    let held = accept(&listener).await;
    assert_eq!(event(&mut feed).await, Event::Opened);
    let opened = Instant::now();
    fill(&feed, Duration::from_millis(200)).await;
    let closed = event(&mut feed).await;
    assert!(
        matches!(closed, Event::Closed { ref reason, .. } if reason == "nothing arrived for too long"),
        "{closed:?}"
    );
    assert!(opened.elapsed() < Duration::from_secs(3), "{:?}", opened.elapsed());
    drop(held);
}

/// An order whose caller stopped waiting is not sent once the network takes data again.
#[tokio::test]
async fn a_post_whose_caller_gave_up_is_never_sent() {
    let (listener, url) = listen_narrowly().await;
    let many = Limits { posts: 100_000, ..Limits::VENUE };
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet).with_limits(many));
    let mut server = accept(&listener).await;
    assert_eq!(event(&mut feed).await, Event::Opened);
    fill(&feed, Duration::from_millis(200)).await;
    assert!(timeout(Duration::from_millis(50), feed.post(padded("givenUp", 1))).await.is_err());
    let mut last = String::new();
    let waited_for = async {
        let id = feed.post(padded("waitedFor", 1)).await.unwrap();
        crate::live::post(id, &padded("waitedFor", 1))
    };
    let read = async {
        while !last.contains("waitedFor") {
            last = text(&mut server).await;
            assert!(!last.contains("givenUp"), "sent after its caller gave up");
        }
    };
    let (sent, ()) = timeout(WAIT, async { tokio::join!(waited_for, read) }).await.unwrap();
    assert_eq!(last, sent);
}

/// Nor is it when its caller stops waiting just before the feed takes it up, and it does not count as one
/// the venue still has to answer.
#[tokio::test]
async fn a_post_nobody_waits_for_is_let_go_when_it_is_taken_up() {
    let mut session = Session::new(Network::Mainnet);
    let _ = session.opened(0);
    let (reply, answer) = oneshot::channel();
    drop(answer);
    assert_eq!(handle(&mut session, 5, Command::Post(padded("givenUp", 1), reply)), None);
    assert!(session.waiting().is_empty());
    let (reply, answer) = oneshot::channel();
    let sent = handle(&mut session, 6, Command::Post(padded("waitedFor", 1), reply)).unwrap();
    assert_eq!((answer.await.unwrap(), session.waiting()), (Ok(2), &[2][..]));
    assert_eq!(sent, crate::live::post(2, &padded("waitedFor", 1)));
}

/// The venue answers the first subscriptions while the last are still going out. The socket is said to be
/// open before anything that came over it.
#[tokio::test]
async fn opened_comes_before_every_frame_of_the_socket() {
    let (listener, url) = listen_narrowly().await;
    let mut session = Session::new(Network::Mainnet);
    for coin in 0..500 {
        session.subscribe(book(&format!("#{coin}{}", "0".repeat(4_000)))).unwrap();
    }
    let mut feed = Feed::start_at(url, session);
    let mut server = accept(&listener).await;
    text(&mut server).await;
    server.send(Message::text(EMPTY_BOOK)).await.unwrap();
    assert_eq!(event(&mut feed).await, Event::Opened);
    assert!(matches!(event(&mut feed).await, Event::Frame(frame) if matches!(*frame, Frame::Book(_))));
}

/// A host that takes the connection and never answers the handshake.
#[tokio::test]
async fn a_dial_nobody_answers_is_given_up() {
    let (_listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet).with_timing(FAST));
    let closed = event(&mut feed).await;
    assert!(
        matches!(closed, Event::Closed { ref reason, .. } if reason == "no answer to the dial in 400 ms"),
        "{closed:?}"
    );
}

/// Events wait in the order they came, each with the moment it did.
#[tokio::test]
async fn an_event_taken_late_says_when_it_arrived() {
    let (listener, url) = listen().await;
    let mut feed = Feed::start_at(url, Session::new(Network::Mainnet));
    let mut server = accept(&listener).await;
    server.send(Message::text(EMPTY_BOOK)).await.unwrap();
    timeout(WAIT, async {
        while feed.queued() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let by_then = clock();
    tokio::time::sleep(Duration::from_millis(30)).await;
    let opened = feed.next_arrived().await.unwrap();
    let book = feed.next_arrived().await.unwrap();
    assert_eq!((opened.event, opened.text), (Event::Opened, None));
    assert_eq!(book.text.as_deref(), Some(EMPTY_BOOK));
    assert!(opened.at_ms <= book.at_ms && book.at_ms <= by_then, "{} then {}, by {by_then}", opened.at_ms, book.at_ms);
    assert_eq!(feed.queued(), 0);
}
