//! The protobuf wire format, as much as the market streams use: a [`Reader`] that walks a
//! message's fields in order and a [`Writer`] that builds a request. A message is a list of fields,
//! each a key (the field number and a wire type) and a value. Varints (wire type 0) and
//! length-delimited values (wire type 2: strings, bytes, nested messages, packed lists) are read;
//! fixed-width values (wire types 1 and 5) are read as raw bits so a caller can skip them, as
//! protobuf requires for fields it does not know. Groups (wire types 3 and 4) are not supported.

/// One field of a message: its number and its value as the wire carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field<'a> {
    /// Wire type 0: `int32`, `int64`, `uint32`, `uint64`, `bool` and enums, as the raw `u64`. An
    /// `int64` reads back with `as i64`.
    Varint(u32, u64),
    /// Wire type 1: `fixed64`, `sfixed64` and `double`, as their raw bits.
    Fixed64(u32, u64),
    /// Wire type 2: `string`, `bytes` and nested messages, borrowed from the message.
    Bytes(u32, &'a [u8]),
    /// Wire type 5: `fixed32`, `sfixed32` and `float`, as their raw bits.
    Fixed32(u32, u32),
}

impl Field<'_> {
    /// The field number.
    #[must_use]
    pub const fn number(&self) -> u32 {
        match *self {
            Field::Varint(number, _)
            | Field::Fixed64(number, _)
            | Field::Bytes(number, _)
            | Field::Fixed32(number, _) => number,
        }
    }
}

/// Why a message's bytes do not read as protobuf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadWire {
    /// The bytes end inside a key, a varint or a length-delimited value, at this offset.
    #[error("the message ends inside a field at byte {0}")]
    Cut(usize),
    /// A varint runs past ten bytes, at this offset.
    #[error("a varint longer than ten bytes at byte {0}")]
    LongVarint(usize),
    /// A field number of 0 or past `u32`, at this offset.
    #[error("field number 0 or out of range at byte {0}")]
    BadNumber(usize),
    /// A wire type this reader does not read: a group (3 or 4), or 6 or 7.
    #[error("wire type {kind} at byte {at}")]
    WireType {
        /// The wire type.
        kind: u8,
        /// The offset of the field's key.
        at: usize,
    },
}

/// A message's fields in order. Iterating gives each field, or the error that stops the walk;
/// nothing comes after an error.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    failed: bool,
}

impl<'a> Reader<'a> {
    /// The fields of `bytes`, from the first.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, at: 0, failed: false }
    }

    fn varint(&mut self) -> Result<u64, BadWire> {
        let start = self.at;
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let Some(&byte) = self.bytes.get(self.at) else { return Err(BadWire::Cut(start)) };
            self.at += 1;
            if shift == 63 && byte > 1 {
                return Err(BadWire::LongVarint(start));
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(BadWire::LongVarint(start))
    }

    fn take(&mut self, len: usize, start: usize) -> Result<&'a [u8], BadWire> {
        let end = self.at.checked_add(len).ok_or(BadWire::Cut(start))?;
        let taken = self.bytes.get(self.at..end).ok_or(BadWire::Cut(start))?;
        self.at = end;
        Ok(taken)
    }

    fn field(&mut self) -> Result<Field<'a>, BadWire> {
        let start = self.at;
        let key = self.varint()?;
        let number = u32::try_from(key >> 3).ok().filter(|number| *number != 0).ok_or(BadWire::BadNumber(start))?;
        match key & 7 {
            0 => Ok(Field::Varint(number, self.varint()?)),
            1 => {
                let bytes = self.take(8, start)?;
                let raw: [u8; 8] = bytes.try_into().map_err(|_| BadWire::Cut(start))?;
                Ok(Field::Fixed64(number, u64::from_le_bytes(raw)))
            }
            2 => {
                let len = usize::try_from(self.varint()?).map_err(|_| BadWire::Cut(start))?;
                Ok(Field::Bytes(number, self.take(len, start)?))
            }
            5 => {
                let bytes = self.take(4, start)?;
                let raw: [u8; 4] = bytes.try_into().map_err(|_| BadWire::Cut(start))?;
                Ok(Field::Fixed32(number, u32::from_le_bytes(raw)))
            }
            kind => Err(BadWire::WireType { kind: u8::try_from(kind).unwrap_or(u8::MAX), at: start }),
        }
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Result<Field<'a>, BadWire>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.at >= self.bytes.len() {
            return None;
        }
        let field = self.field();
        self.failed = field.is_err();
        Some(field)
    }
}

impl std::iter::FusedIterator for Reader<'_> {}

/// A message written field by field, in the order the calls are made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    /// An empty message.
    #[must_use]
    pub const fn new() -> Self {
        Writer { bytes: Vec::new() }
    }

    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.bytes.push(u8::try_from(value & 0x7f).unwrap_or(0) | 0x80);
            value >>= 7;
        }
        self.bytes.push(u8::try_from(value).unwrap_or(0));
    }

    fn key(&mut self, number: u32, kind: u64) {
        self.varint((u64::from(number) << 3) | kind);
    }

    /// A varint field: `uint32`, `uint64`, or an enum's number. Written even when zero, as an
    /// `optional` field set to zero must be.
    pub fn uint(&mut self, number: u32, value: u64) -> &mut Self {
        self.key(number, 0);
        self.varint(value);
        self
    }

    /// An `int64` or `int32` field: a negative value takes ten bytes, as protobuf writes it.
    pub fn int(&mut self, number: u32, value: i64) -> &mut Self {
        self.uint(number, u64::from_ne_bytes(value.to_ne_bytes()))
    }

    /// A `bool` field.
    pub fn bool(&mut self, number: u32, value: bool) -> &mut Self {
        self.uint(number, u64::from(value))
    }

    /// A `bytes` field or a nested message's bytes.
    pub fn bytes(&mut self, number: u32, value: &[u8]) -> &mut Self {
        self.key(number, 2);
        self.varint(u64::try_from(value.len()).unwrap_or(u64::MAX));
        self.bytes.extend_from_slice(value);
        self
    }

    /// A `string` field.
    pub fn string(&mut self, number: u32, value: &str) -> &mut Self {
        self.bytes(number, value.as_bytes())
    }

    /// The bytes written so far.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The message's bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[cfg(test)]
#[path = "tests/proto.rs"]
mod tests;
