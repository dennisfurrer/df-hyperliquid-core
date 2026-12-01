//! The protobuf wire format written and read back, and the ways a message can fail to read.

use super::*;

#[test]
fn fields_written_read_back_in_order() {
    let mut inner = Writer::new();
    inner.string(1, "BTC").uint(6, 615_649_749_410);
    let mut outer = Writer::new();
    outer.uint(2, 1_795_561_677_288).bytes(4, inner.as_bytes()).string(1, "x").bool(9, true).int(3, -2);
    let fields: Vec<Field<'_>> = Reader::new(outer.as_bytes()).collect::<Result<_, _>>().unwrap();
    assert_eq!(fields[0], Field::Varint(2, 1_795_561_677_288));
    let Field::Bytes(4, nested) = fields[1] else { panic!("a nested message: {:?}", fields[1]) };
    let nested: Vec<Field<'_>> = Reader::new(nested).collect::<Result<_, _>>().unwrap();
    assert_eq!(nested, [Field::Bytes(1, b"BTC"), Field::Varint(6, 615_649_749_410)]);
    assert_eq!(fields[2], Field::Bytes(1, b"x"));
    assert_eq!(fields[3], Field::Varint(9, 1));
    let Field::Varint(3, raw) = fields[4] else { panic!("a varint") };
    assert_eq!(i64::from_ne_bytes(raw.to_ne_bytes()), -2);
    assert_eq!(fields.iter().map(Field::number).collect::<Vec<_>>(), [2, 4, 1, 9, 3]);
}

/// The encodings the protobuf docs give: 150 in field 1 is `08 96 01`, "testing" in field 2 is
/// `12 07 74 65 73 74 69 6e 67`, and -2 as an `int64` takes ten bytes.
#[test]
fn bytes_match_the_protobuf_encoding() {
    let mut message = Writer::new();
    message.uint(1, 150).string(2, "testing");
    assert_eq!(message.as_bytes(), [0x08, 0x96, 0x01, 0x12, 0x07, b't', b'e', b's', b't', b'i', b'n', b'g']);
    let mut negative = Writer::new();
    negative.int(1, -2);
    assert_eq!(negative.into_bytes(), [0x08, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    let mut max = Writer::new();
    max.uint(1, u64::MAX);
    assert_eq!(Reader::new(max.as_bytes()).next(), Some(Ok(Field::Varint(1, u64::MAX))));
}

#[test]
fn fixed_width_fields_read_as_raw_bits_so_they_can_be_skipped() {
    let mixed = [0x09, 1, 2, 3, 4, 5, 6, 7, 8, 0x15, 9, 0, 0, 0, 0x18, 0x05];
    let fields: Vec<Field<'_>> = Reader::new(&mixed).collect::<Result<_, _>>().unwrap();
    assert_eq!(fields, [Field::Fixed64(1, 0x0807_0605_0403_0201), Field::Fixed32(2, 9), Field::Varint(3, 5)]);
}

#[test]
fn a_message_that_does_not_read_says_where_and_stops() {
    let mut message = Writer::new();
    message.uint(1, 7).string(2, "abc");
    let cut = &message.as_bytes()[..message.as_bytes().len() - 1];
    let mut reader = Reader::new(cut);
    assert_eq!(reader.next(), Some(Ok(Field::Varint(1, 7))));
    assert_eq!(reader.next(), Some(Err(BadWire::Cut(2))));
    assert_eq!(reader.next(), None);

    assert_eq!(Reader::new(&[0x08]).next(), Some(Err(BadWire::Cut(1))));
    assert_eq!(Reader::new(&[0x0b]).next(), Some(Err(BadWire::WireType { kind: 3, at: 0 })));
    assert_eq!(Reader::new(&[0x00, 0x01]).next(), Some(Err(BadWire::BadNumber(0))));
    let long = [0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
    assert_eq!(Reader::new(&long).next(), Some(Err(BadWire::LongVarint(1))));
    let huge_length = [0x12, 0xff, 0xff, 0xff, 0xff, 0x0f, b'a'];
    assert_eq!(Reader::new(&huge_length).next(), Some(Err(BadWire::Cut(0))));
    assert_eq!(Reader::new(&[]).next(), None);
}
