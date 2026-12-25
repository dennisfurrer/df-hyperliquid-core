//! One call's bytes out and its answer back, against frames written by hand: the request as it
//! goes out, messages split across frames and reads, settings and pings answered, the windows
//! topped up, and every way a call ends.

use super::*;
use crate::grpc::hpack::Decoder;

fn call() -> Call {
    Call::new("example.test", 443, "/pkg.Service/Stream", vec![0x0a, 1, b'A']).with_metadata("X-Api-Key", "k")
}

fn frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut frame = u32::try_from(payload.len()).unwrap().to_be_bytes()[1..].to_vec();
    frame.extend_from_slice(&[kind, flags]);
    frame.extend_from_slice(&stream.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

fn message(body: &[u8]) -> Vec<u8> {
    let mut message = vec![0];
    message.extend_from_slice(&u32::try_from(body.len()).unwrap().to_be_bytes());
    message.extend_from_slice(body);
    message
}

/// The frames in `bytes`, as (kind, flags, stream, payload).
fn frames(mut bytes: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
    let mut frames = Vec::new();
    while bytes.len() >= 9 {
        let len = (usize::from(bytes[0]) << 16) | (usize::from(bytes[1]) << 8) | usize::from(bytes[2]);
        let stream = u32::from_be_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
        frames.push((bytes[3], bytes[4], stream, bytes[9..9 + len].to_vec()));
        bytes = &bytes[9 + len..];
    }
    frames
}

/// The answer's first header block: `:status` 200 from the static table and the content type.
fn answer_headers() -> Vec<u8> {
    let mut block = vec![0x88];
    new_name(&mut block, b"content-type", b"application/grpc");
    block
}

fn trailers(status: &str, message: Option<&str>) -> Vec<u8> {
    let mut block = Vec::new();
    new_name(&mut block, b"grpc-status", status.as_bytes());
    if let Some(message) = message {
        new_name(&mut block, b"grpc-message", message.as_bytes());
    }
    block
}

#[test]
fn the_call_goes_out_as_preface_settings_window_headers_and_message() {
    let mut conn = Conn::new(&call());
    assert!(conn.has_output());
    let out = conn.output();
    assert!(!conn.has_output());
    assert!(out.starts_with(PREFACE));
    let sent = frames(&out[PREFACE.len()..]);
    assert_eq!(sent.len(), 4);
    let (kind, flags, stream, settings) = &sent[0];
    assert_eq!((*kind, *flags, *stream), (SETTINGS, 0, 0));
    assert_eq!(settings, &[0, 2, 0, 0, 0, 0, 0, 4, 0x7f, 0xff, 0xff, 0xff, 0, 5, 0, 0x10, 0, 0]);
    assert_eq!((sent[1].0, sent[1].2), (WINDOW_UPDATE, 0));
    assert_eq!(u32::from_be_bytes(sent[1].3.clone().try_into().unwrap()), WINDOW - INITIAL_WINDOW);
    let (kind, flags, stream, block) = &sent[2];
    assert_eq!((*kind, *flags, *stream), (HEADERS, END_HEADERS, 1));
    let fields = Decoder::new().decode(block).unwrap();
    let names: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    assert_eq!(
        names,
        [
            (":method", "POST"),
            (":scheme", "https"),
            (":path", "/pkg.Service/Stream"),
            (":authority", "example.test:443"),
            ("content-type", "application/grpc"),
            ("te", "trailers"),
            ("x-api-key", "k"),
        ]
    );
    let (kind, flags, stream, data) = &sent[3];
    assert_eq!((*kind, *flags, *stream), (DATA, END_STREAM, 1));
    assert_eq!(data, &message(&[0x0a, 1, b'A']));
}

#[test]
fn messages_come_out_whole_whatever_the_frames_and_reads() {
    let mut conn = Conn::new(&call());
    conn.output();
    let mut wire = frame(SETTINGS, 0, 0, &[0, 3, 0, 0, 0, 100]);
    wire.extend(frame(HEADERS, END_HEADERS, 1, &answer_headers()));
    let big: Vec<u8> = (0..40_000u32).map(|i| u8::try_from(i % 251).unwrap()).collect();
    let first = message(&big);
    wire.extend(frame(DATA, 0, 1, &first[..10_000]));
    wire.extend(frame(PING, 0, 0, &[1, 2, 3, 4, 5, 6, 7, 8]));
    wire.extend(frame(DATA, PADDED, 1, &[[3u8].as_slice(), &first[10_000..], &[0, 0, 0]].concat()));
    let mut two = message(b"two");
    two.extend(message(b""));
    wire.extend(frame(DATA, 0, 1, &two));
    wire.extend(frame(HEADERS, END_HEADERS | END_STREAM, 1, &trailers("0", None)));
    let mut events = Vec::new();
    for chunk in wire.chunks(777) {
        events.extend(conn.feed(chunk));
    }
    assert_eq!(
        events,
        [Event::Message(big), Event::Message(b"two".to_vec()), Event::Message(Vec::new()), Event::End(Ok(()))]
    );
    assert!(conn.is_ended());
    let answered = frames(&conn.output());
    assert_eq!(answered, [(SETTINGS, ACK, 0, Vec::new()), (PING, ACK, 0, vec![1, 2, 3, 4, 5, 6, 7, 8])]);
    assert!(conn.feed(&frame(DATA, 0, 1, &message(b"late"))).is_empty(), "nothing after the end");
}

#[test]
fn headers_split_by_continuation_and_trailers_with_priority_read() {
    let mut conn = Conn::new(&call());
    conn.output();
    let block = answer_headers();
    let mut wire = frame(HEADERS, 0, 1, &block[..3]);
    wire.extend(frame(CONTINUATION, END_HEADERS, 1, &block[3..]));
    wire.extend(frame(DATA, 0, 1, &message(b"m")));
    let with_priority = [[0, 0, 0, 0, 16].as_slice(), &trailers("0", None)].concat();
    wire.extend(frame(HEADERS, END_HEADERS | END_STREAM | PRIORITY, 1, &with_priority));
    assert_eq!(conn.feed(&wire), [Event::Message(b"m".to_vec()), Event::End(Ok(()))]);
}

#[test]
fn the_windows_are_topped_up_as_data_is_read() {
    let mut conn = Conn::new(&call());
    conn.output();
    conn.feed(&frame(HEADERS, END_HEADERS, 1, &answer_headers()));
    let chunk = vec![0u8; usize::try_from(MAX_FRAME).unwrap()];
    let mut payload = message(&vec![7u8; 20 << 20]);
    let mut updates = Vec::new();
    let mut read = 0usize;
    while !payload.is_empty() {
        let take = payload.len().min(chunk.len());
        let rest = payload.split_off(take);
        conn.feed(&frame(DATA, 0, 1, &payload));
        read += payload.len();
        payload = rest;
        updates.extend(frames(&conn.output()));
    }
    assert!(read > TOP_UP as usize);
    assert_eq!(updates.len(), 2, "one update for the connection, one for the stream");
    assert_eq!((updates[0].0, updates[0].2), (WINDOW_UPDATE, 0));
    assert_eq!((updates[1].0, updates[1].2), (WINDOW_UPDATE, 1));
    assert_eq!(u32::from_be_bytes(updates[0].3.clone().try_into().unwrap()), TOP_UP);
}

#[test]
fn a_status_in_the_only_header_block_ends_the_call_with_its_code_and_message() {
    let mut conn = Conn::new(&call());
    let mut block = vec![0x88];
    block.extend(trailers("16", Some("bad%20key%")));
    let events = conn.feed(&frame(HEADERS, END_HEADERS | END_STREAM, 1, &block));
    assert_eq!(
        events,
        [Event::End(Err(GrpcError::Status { code: Code::Unauthenticated, message: "bad key%".to_owned() }))]
    );

    let mut conn = Conn::new(&call());
    conn.feed(&frame(HEADERS, END_HEADERS, 1, &answer_headers()));
    let events = conn.feed(&frame(HEADERS, END_HEADERS | END_STREAM, 1, &trailers("10", Some("lagged"))));
    let Some(Event::End(Err(error))) = events.first() else { panic!("{events:?}") };
    assert_eq!(error.code(), Some(Code::Aborted));
    assert!(error.resubscribe());
    assert_eq!(error.to_string(), "ABORTED: lagged");
}

#[test]
fn every_other_end_says_why() {
    let end = |wire: Vec<u8>| {
        let mut conn = Conn::new(&call());
        conn.feed(&wire)
    };
    assert_eq!(end(frame(RST_STREAM, 0, 1, &8u32.to_be_bytes())), [Event::End(Err(GrpcError::Reset(8)))]);
    assert_eq!(
        end(frame(GOAWAY, 0, 0, &[0, 0, 0, 0, 0, 0, 0, 0, b'b', b'y', b'e'])),
        [Event::End(Err(GrpcError::GoAway { code: 0, debug: "bye".to_owned() }))],
        "a server closing without having taken the call"
    );
    let mut not_found = vec![0x8d]; // :status 404
    assert_eq!(end(frame(HEADERS, END_HEADERS | END_STREAM, 1, &not_found)), [Event::End(Err(GrpcError::Http(404)))]);
    let again = [429, 502, 503, 504, 404, 500].map(|status| GrpcError::Http(status).resubscribe());
    assert_eq!(again, [true, true, true, true, false, false], "a proxy's answer while the service is away");
    not_found.extend(trailers("12", Some("no such method")));
    let unimplemented = GrpcError::Status { code: Code::Unimplemented, message: "no such method".to_owned() };
    assert_eq!(
        end(frame(HEADERS, END_HEADERS | END_STREAM, 1, &not_found)),
        [Event::End(Err(unimplemented))],
        "a gRPC status says more than the HTTP one it came with"
    );
    assert_eq!(end(frame(HEADERS, END_HEADERS | END_STREAM, 1, &[0x88])), [Event::End(Err(GrpcError::NoStatus))]);
    let mut data_end = frame(HEADERS, END_HEADERS, 1, &answer_headers());
    data_end.extend(frame(DATA, END_STREAM, 1, &message(b"last")));
    assert_eq!(end(data_end), [Event::Message(b"last".to_vec()), Event::End(Err(GrpcError::NoStatus))]);
    let mut compressed = frame(HEADERS, END_HEADERS, 1, &answer_headers());
    compressed.extend(frame(DATA, 0, 1, &[1, 0, 0, 0, 1, 0]));
    assert!(matches!(end(compressed).as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]));
    let mut too_large = frame(HEADERS, END_HEADERS, 1, &answer_headers());
    too_large.extend(frame(DATA, 0, 1, &[0, 0x7f, 0xff, 0xff, 0xff]));
    assert!(matches!(end(too_large).as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]));
    let huge_frame = [0x20, 0, 0, DATA, 0, 0, 0, 0, 1];
    assert!(matches!(end(huge_frame.to_vec()).as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]));
    assert!(matches!(
        end(frame(PUSH_PROMISE, 0, 1, &[0, 0, 0, 2])).as_slice(),
        [Event::End(Err(GrpcError::Protocol(_)))]
    ));
    assert!(matches!(end(frame(DATA, PADDED, 1, &[9, 1])).as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]));
    assert!(matches!(
        end(frame(HEADERS, END_HEADERS, 1, &[0x80 | 70])).as_slice(),
        [Event::End(Err(GrpcError::Protocol(_)))]
    ));
}

/// RFC 9113, 6.8: a server going away finishes the streams up to the last one it names.
#[test]
fn a_server_going_away_finishes_the_call_it_has_taken() {
    let mut conn = Conn::new(&call());
    let mut wire = frame(HEADERS, END_HEADERS, 1, &answer_headers());
    wire.extend(frame(DATA, 0, 1, &message(b"before")));
    wire.extend(frame(GOAWAY, 0, 0, &[0x7f, 0xff, 0xff, 0xff, 0, 0, 0, 0]));
    wire.extend(frame(GOAWAY, 0, 0, &[0, 0, 0, 1, 0, 0, 0, 0]));
    wire.extend(frame(DATA, 0, 1, &message(b"after")));
    wire.extend(frame(HEADERS, END_HEADERS | END_STREAM, 1, &trailers("0", None)));
    assert_eq!(
        conn.feed(&wire),
        [Event::Message(b"before".to_vec()), Event::Message(b"after".to_vec()), Event::End(Ok(()))]
    );
}

#[test]
fn an_interim_answer_is_passed_over_and_a_message_cut_short_is_no_clean_end() {
    let mut conn = Conn::new(&call());
    let mut early = Vec::new();
    new_name(&mut early, b":status", b"103");
    assert!(conn.feed(&frame(HEADERS, END_HEADERS, 1, &early)).is_empty());
    conn.feed(&frame(HEADERS, END_HEADERS, 1, &answer_headers()));
    assert!(conn.feed(&frame(DATA, 0, 1, &message(b"half a message")[..9])).is_empty());
    let end = conn.feed(&frame(HEADERS, END_HEADERS | END_STREAM, 1, &trailers("0", None)));
    assert!(matches!(end.as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]), "{end:?}");
}

/// A block gathered from many frames, and one whose few bytes name a large table entry over and over.
#[test]
fn a_header_block_too_long_to_hold_ends_the_call() {
    let mut conn = Conn::new(&call());
    let mut events = conn.feed(&frame(HEADERS, 0, 1, &answer_headers()));
    for _ in 0..5 {
        events.extend(conn.feed(&frame(CONTINUATION, 0, 1, &[0; 16_384])));
    }
    assert!(matches!(events.as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]), "{events:?}");

    let mut block = vec![0x40, 1, b'a', 0x7f, 0x81, 0x1e];
    block.extend(vec![b'x'; 127 + 1 + (0x1e << 7)]);
    block.extend(vec![0x80 | 62; 100]);
    let events = Conn::new(&call()).feed(&frame(HEADERS, END_HEADERS, 1, &block));
    assert!(matches!(events.as_slice(), [Event::End(Err(GrpcError::Protocol(_)))]), "{events:?}");
}

/// A server takes frames of 16384 bytes and 65535 bytes of data until it says otherwise.
#[test]
fn a_long_call_goes_out_in_frames_and_within_the_windows_the_server_gives() {
    let request: Vec<u8> = (0..150_000u32).map(|at| at.to_le_bytes()[0]).collect();
    let call = Call::new("example.test", 443, "/pkg.Service/Stream", request.clone())
        .with_metadata("x-long", "v".repeat(20_000));
    let mut conn = Conn::new(&call);
    let first = frames(&conn.output()[PREFACE.len()..]);
    assert!(first.iter().all(|(_, _, _, payload)| payload.len() <= 16_384));
    let headers: Vec<(u8, u8)> =
        first.iter().filter(|(kind, ..)| [HEADERS, CONTINUATION].contains(kind)).map(|one| (one.0, one.1)).collect();
    assert_eq!(headers, [(HEADERS, 0), (CONTINUATION, END_HEADERS)]);
    let mut sent = Vec::new();
    let mut take = |out: Vec<(u8, u8, u32, Vec<u8>)>| {
        let data: Vec<_> = out.into_iter().filter(|(kind, ..)| *kind == DATA).collect();
        let last = data.last().is_some_and(|(_, flags, ..)| flags & END_STREAM != 0);
        sent.extend(data.into_iter().flat_map(|(.., payload)| payload));
        (sent.len(), last)
    };
    assert_eq!(take(first), (65_535, false), "the window every stream starts with");
    let more = 100_000u32.to_be_bytes();
    conn.feed(&frame(WINDOW_UPDATE, 0, 0, &more));
    assert_eq!(take(frames(&conn.output())), (65_535, false), "the stream's own window is still used up");
    conn.feed(&frame(SETTINGS, 0, 0, &[0, 4, 0, 1, 0, 0]));
    assert_eq!(take(frames(&conn.output())), (65_536, false), "a larger first window counts from what was sent");
    conn.feed(&frame(WINDOW_UPDATE, 0, 1, &more));
    assert_eq!(take(frames(&conn.output())), (150_005, true));
    assert_eq!(sent, message(&request));
}

#[test]
fn frames_for_other_streams_and_acks_are_ignored() {
    let mut conn = Conn::new(&call());
    conn.output();
    let mut wire = frame(SETTINGS, ACK, 0, &[]);
    wire.extend(frame(PING, ACK, 0, &[0; 8]));
    wire.extend(frame(DATA, 0, 3, &message(b"other")));
    wire.extend(frame(RST_STREAM, 0, 3, &[0, 0, 0, 8]));
    wire.extend(frame(WINDOW_UPDATE, 0, 0, &[0, 0, 1, 0]));
    wire.extend(frame(0x20, 0, 0, b"unknown type"));
    assert!(conn.feed(&wire).is_empty());
    assert!(!conn.has_output());
    assert!(!conn.is_ended());
}

#[test]
fn grpc_message_is_percent_decoded() {
    assert_eq!(unescape("a%20b%3A%zz%+1%"), "a b:%zz%+1%");
}
