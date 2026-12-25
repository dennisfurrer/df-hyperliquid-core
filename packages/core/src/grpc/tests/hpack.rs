//! HPACK as a server writes it: Huffman strings and the dynamic table, from RFC 7541's examples
//! (appendix C.4 and C.6), and the literal fields this client writes read back.

use super::*;

fn field(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

#[test]
fn reads_huffman_requests_with_the_dynamic_table() {
    let mut decoder = Decoder::new();
    let first = [0x82, 0x86, 0x84, 0x41, 0x8c, 0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff];
    assert_eq!(
        decoder.decode(&first).unwrap(),
        [
            field(":method", "GET"),
            field(":scheme", "http"),
            field(":path", "/"),
            field(":authority", "www.example.com")
        ]
    );
    let second = [0x82, 0x86, 0x84, 0xbe, 0x58, 0x86, 0xa8, 0xeb, 0x10, 0x64, 0x9c, 0xbf];
    let fields = decoder.decode(&second).unwrap();
    assert_eq!(fields[3], field(":authority", "www.example.com"));
    assert_eq!(fields[4], field("cache-control", "no-cache"));
}

#[test]
fn reads_a_huffman_response() {
    let mut decoder = Decoder::new();
    let response = [
        0x48, 0x82, 0x64, 0x02, 0x58, 0x85, 0xae, 0xc3, 0x77, 0x1a, 0x4b, 0x61, 0x96, 0xd0, 0x7a, 0xbe, 0x94, 0x10,
        0x54, 0xd4, 0x44, 0xa8, 0x20, 0x05, 0x95, 0x04, 0x0b, 0x81, 0x66, 0xe0, 0x82, 0xa6, 0x2d, 0x1b, 0xff, 0x6e,
        0x91, 0x9d, 0x29, 0xad, 0x17, 0x18, 0x63, 0xc7, 0x8f, 0x0b, 0x97, 0xc8, 0xe9, 0xae, 0x82, 0xae, 0x43, 0xd3,
    ];
    let fields = decoder.decode(&response).unwrap();
    assert_eq!(fields[0], field(":status", "302"));
    assert_eq!(fields[1], field("cache-control", "private"));
    assert_eq!(fields[2], field("date", "Mon, 21 Oct 2013 20:13:21 GMT"));
    assert_eq!(fields[3], field("location", "https://www.example.com"));
}

#[test]
fn refuses_bad_padding_and_unknown_entries() {
    assert_eq!(huffman(&[0xff]), None, "eight one bits of padding");
    assert_eq!(huffman(&[0x00]), None, "padding that is not all ones");
    assert_eq!(Decoder::new().decode(&[0x80 | 62]), None, "an empty dynamic table");
    assert_eq!(Decoder::new().decode(&[0x3f, 0xe2, 0x1f]), None, "a table larger than announced");
}

#[test]
fn literals_written_read_back() {
    let mut block = Vec::new();
    indexed_name(&mut block, 4, b"/pkg.Service/Method");
    new_name(&mut block, b"x-api-key", &[b'k'; 200]);
    let fields = Decoder::new().decode(&block).unwrap();
    assert_eq!(fields[0], field(":path", "/pkg.Service/Method"));
    assert_eq!(fields[1], field("x-api-key", &"k".repeat(200)));
}

/// HTTP/2 lets a value hold any octet, and the table counts the octets sent.
#[test]
fn a_value_that_is_not_utf8_reads_and_keeps_its_place_in_the_table() {
    let mut decoder = Decoder::new();
    let latin = [&[0x40, 6][..], b"server", &[4], b"caf\xe9"].concat();
    let fields = decoder.decode(&latin).unwrap();
    assert_eq!(fields, [field("server", "caf\u{fffd}")]);
    assert_eq!(decoder.size, 6 + 4 + 32);
    assert_eq!(decoder.decode(&[0x80 | 62]).unwrap(), fields, "by its index");
}
