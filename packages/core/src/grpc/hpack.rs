//! HPACK (RFC 7541), the header compression of HTTP/2. Requests are written with literal fields
//! that are never indexed, so the writer keeps no state. Answers are read in full: the static
//! table, the dynamic table and Huffman-coded strings, since a server may use any of them and the
//! call's status is in a header block.

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

/// The dynamic table's size before the server changes it, and the most it may set: this client
/// never announces a larger one.
const TABLE_SIZE: usize = 4096;

/// The most a block's fields may come to, each counted as the table counts it: name, value and 32.
const MAX_FIELDS: usize = 256 << 10;

/// An integer with a `prefix`-bit prefix (RFC 7541, 5.1), the first byte's other bits `mask`.
fn int(out: &mut Vec<u8>, prefix: u8, mask: u8, mut value: usize) {
    let max = (1usize << prefix) - 1;
    if value < max {
        out.push(mask | u8::try_from(value).unwrap_or(0));
        return;
    }
    out.push(mask | u8::try_from(max).unwrap_or(0));
    value -= max;
    while value >= 128 {
        out.push(u8::try_from(value % 128).unwrap_or(0) | 0x80);
        value /= 128;
    }
    out.push(u8::try_from(value).unwrap_or(0));
}

/// A string literal, not Huffman coded.
fn string(out: &mut Vec<u8>, text: &[u8]) {
    int(out, 7, 0, text.len());
    out.extend_from_slice(text);
}

/// A field without indexing, its name from the static table at `index` (RFC 7541, 6.2.2).
pub(super) fn indexed_name(out: &mut Vec<u8>, index: usize, value: &[u8]) {
    int(out, 4, 0, index);
    string(out, value);
}

/// A field without indexing, its name written out.
pub(super) fn new_name(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.push(0);
    string(out, name);
    string(out, value);
}

/// The static table (RFC 7541, appendix A).
const STATIC: [(&str, &str); 61] = [
    (":authority", ""),
    (":method", "GET"),
    (":method", "POST"),
    (":path", "/"),
    (":path", "/index.html"),
    (":scheme", "http"),
    (":scheme", "https"),
    (":status", "200"),
    (":status", "204"),
    (":status", "206"),
    (":status", "304"),
    (":status", "400"),
    (":status", "404"),
    (":status", "500"),
    ("accept-charset", ""),
    ("accept-encoding", "gzip, deflate"),
    ("accept-language", ""),
    ("accept-ranges", ""),
    ("accept", ""),
    ("access-control-allow-origin", ""),
    ("age", ""),
    ("allow", ""),
    ("authorization", ""),
    ("cache-control", ""),
    ("content-disposition", ""),
    ("content-encoding", ""),
    ("content-language", ""),
    ("content-length", ""),
    ("content-location", ""),
    ("content-range", ""),
    ("content-type", ""),
    ("cookie", ""),
    ("date", ""),
    ("etag", ""),
    ("expect", ""),
    ("expires", ""),
    ("from", ""),
    ("host", ""),
    ("if-match", ""),
    ("if-modified-since", ""),
    ("if-none-match", ""),
    ("if-range", ""),
    ("if-unmodified-since", ""),
    ("last-modified", ""),
    ("link", ""),
    ("location", ""),
    ("max-forwards", ""),
    ("proxy-authenticate", ""),
    ("proxy-authorization", ""),
    ("range", ""),
    ("referer", ""),
    ("refresh", ""),
    ("retry-after", ""),
    ("server", ""),
    ("set-cookie", ""),
    ("strict-transport-security", ""),
    ("transfer-encoding", ""),
    ("user-agent", ""),
    ("vary", ""),
    ("via", ""),
    ("www-authenticate", ""),
];

/// The Huffman code (RFC 7541, appendix B): each symbol's length in bits and code; 256 is the end.
const HUFFMAN: [(u8, u32); 257] = [
    (13, 0x1ff8),
    (23, 0x007f_ffd8),
    (28, 0x0fff_ffe2),
    (28, 0x0fff_ffe3),
    (28, 0x0fff_ffe4),
    (28, 0x0fff_ffe5),
    (28, 0x0fff_ffe6),
    (28, 0x0fff_ffe7),
    (28, 0x0fff_ffe8),
    (24, 0x00ff_ffea),
    (30, 0x3fff_fffc),
    (28, 0x0fff_ffe9),
    (28, 0x0fff_ffea),
    (30, 0x3fff_fffd),
    (28, 0x0fff_ffeb),
    (28, 0x0fff_ffec),
    (28, 0x0fff_ffed),
    (28, 0x0fff_ffee),
    (28, 0x0fff_ffef),
    (28, 0x0fff_fff0),
    (28, 0x0fff_fff1),
    (28, 0x0fff_fff2),
    (30, 0x3fff_fffe),
    (28, 0x0fff_fff3),
    (28, 0x0fff_fff4),
    (28, 0x0fff_fff5),
    (28, 0x0fff_fff6),
    (28, 0x0fff_fff7),
    (28, 0x0fff_fff8),
    (28, 0x0fff_fff9),
    (28, 0x0fff_fffa),
    (28, 0x0fff_fffb),
    (6, 0x14),
    (10, 0x3f8),
    (10, 0x3f9),
    (12, 0xffa),
    (13, 0x1ff9),
    (6, 0x15),
    (8, 0xf8),
    (11, 0x7fa),
    (10, 0x3fa),
    (10, 0x3fb),
    (8, 0xf9),
    (11, 0x7fb),
    (8, 0xfa),
    (6, 0x16),
    (6, 0x17),
    (6, 0x18),
    (5, 0x0),
    (5, 0x1),
    (5, 0x2),
    (6, 0x19),
    (6, 0x1a),
    (6, 0x1b),
    (6, 0x1c),
    (6, 0x1d),
    (6, 0x1e),
    (6, 0x1f),
    (7, 0x5c),
    (8, 0xfb),
    (15, 0x7ffc),
    (6, 0x20),
    (12, 0xffb),
    (10, 0x3fc),
    (13, 0x1ffa),
    (6, 0x21),
    (7, 0x5d),
    (7, 0x5e),
    (7, 0x5f),
    (7, 0x60),
    (7, 0x61),
    (7, 0x62),
    (7, 0x63),
    (7, 0x64),
    (7, 0x65),
    (7, 0x66),
    (7, 0x67),
    (7, 0x68),
    (7, 0x69),
    (7, 0x6a),
    (7, 0x6b),
    (7, 0x6c),
    (7, 0x6d),
    (7, 0x6e),
    (7, 0x6f),
    (7, 0x70),
    (7, 0x71),
    (7, 0x72),
    (8, 0xfc),
    (7, 0x73),
    (8, 0xfd),
    (13, 0x1ffb),
    (19, 0x7fff0),
    (13, 0x1ffc),
    (14, 0x3ffc),
    (6, 0x22),
    (15, 0x7ffd),
    (5, 0x3),
    (6, 0x23),
    (5, 0x4),
    (6, 0x24),
    (5, 0x5),
    (6, 0x25),
    (6, 0x26),
    (6, 0x27),
    (5, 0x6),
    (7, 0x74),
    (7, 0x75),
    (6, 0x28),
    (6, 0x29),
    (6, 0x2a),
    (5, 0x7),
    (6, 0x2b),
    (7, 0x76),
    (6, 0x2c),
    (5, 0x8),
    (5, 0x9),
    (6, 0x2d),
    (7, 0x77),
    (7, 0x78),
    (7, 0x79),
    (7, 0x7a),
    (7, 0x7b),
    (15, 0x7ffe),
    (11, 0x7fc),
    (14, 0x3ffd),
    (13, 0x1ffd),
    (28, 0x0fff_fffc),
    (20, 0xfffe6),
    (22, 0x003f_ffd2),
    (20, 0xfffe7),
    (20, 0xfffe8),
    (22, 0x003f_ffd3),
    (22, 0x003f_ffd4),
    (22, 0x003f_ffd5),
    (23, 0x007f_ffd9),
    (22, 0x003f_ffd6),
    (23, 0x007f_ffda),
    (23, 0x007f_ffdb),
    (23, 0x007f_ffdc),
    (23, 0x007f_ffdd),
    (23, 0x007f_ffde),
    (24, 0x00ff_ffeb),
    (23, 0x007f_ffdf),
    (24, 0x00ff_ffec),
    (24, 0x00ff_ffed),
    (22, 0x003f_ffd7),
    (23, 0x007f_ffe0),
    (24, 0x00ff_ffee),
    (23, 0x007f_ffe1),
    (23, 0x007f_ffe2),
    (23, 0x007f_ffe3),
    (23, 0x007f_ffe4),
    (21, 0x001f_ffdc),
    (22, 0x003f_ffd8),
    (23, 0x007f_ffe5),
    (22, 0x003f_ffd9),
    (23, 0x007f_ffe6),
    (23, 0x007f_ffe7),
    (24, 0x00ff_ffef),
    (22, 0x003f_ffda),
    (21, 0x001f_ffdd),
    (20, 0xfffe9),
    (22, 0x003f_ffdb),
    (22, 0x003f_ffdc),
    (23, 0x007f_ffe8),
    (23, 0x007f_ffe9),
    (21, 0x001f_ffde),
    (23, 0x007f_ffea),
    (22, 0x003f_ffdd),
    (22, 0x003f_ffde),
    (24, 0x00ff_fff0),
    (21, 0x001f_ffdf),
    (22, 0x003f_ffdf),
    (23, 0x007f_ffeb),
    (23, 0x007f_ffec),
    (21, 0x001f_ffe0),
    (21, 0x001f_ffe1),
    (22, 0x003f_ffe0),
    (21, 0x001f_ffe2),
    (23, 0x007f_ffed),
    (22, 0x003f_ffe1),
    (23, 0x007f_ffee),
    (23, 0x007f_ffef),
    (20, 0xfffea),
    (22, 0x003f_ffe2),
    (22, 0x003f_ffe3),
    (22, 0x003f_ffe4),
    (23, 0x007f_fff0),
    (22, 0x003f_ffe5),
    (22, 0x003f_ffe6),
    (23, 0x007f_fff1),
    (26, 0x03ff_ffe0),
    (26, 0x03ff_ffe1),
    (20, 0xfffeb),
    (19, 0x7fff1),
    (22, 0x003f_ffe7),
    (23, 0x007f_fff2),
    (22, 0x003f_ffe8),
    (25, 0x01ff_ffec),
    (26, 0x03ff_ffe2),
    (26, 0x03ff_ffe3),
    (26, 0x03ff_ffe4),
    (27, 0x07ff_ffde),
    (27, 0x07ff_ffdf),
    (26, 0x03ff_ffe5),
    (24, 0x00ff_fff1),
    (25, 0x01ff_ffed),
    (19, 0x7fff2),
    (21, 0x001f_ffe3),
    (26, 0x03ff_ffe6),
    (27, 0x07ff_ffe0),
    (27, 0x07ff_ffe1),
    (26, 0x03ff_ffe7),
    (27, 0x07ff_ffe2),
    (24, 0x00ff_fff2),
    (21, 0x001f_ffe4),
    (21, 0x001f_ffe5),
    (26, 0x03ff_ffe8),
    (26, 0x03ff_ffe9),
    (28, 0x0fff_fffd),
    (27, 0x07ff_ffe3),
    (27, 0x07ff_ffe4),
    (27, 0x07ff_ffe5),
    (20, 0xfffec),
    (24, 0x00ff_fff3),
    (20, 0xfffed),
    (21, 0x001f_ffe6),
    (22, 0x003f_ffe9),
    (21, 0x001f_ffe7),
    (21, 0x001f_ffe8),
    (23, 0x007f_fff3),
    (22, 0x003f_ffea),
    (22, 0x003f_ffeb),
    (25, 0x01ff_ffee),
    (25, 0x01ff_ffef),
    (24, 0x00ff_fff4),
    (24, 0x00ff_fff5),
    (26, 0x03ff_ffea),
    (23, 0x007f_fff4),
    (26, 0x03ff_ffeb),
    (27, 0x07ff_ffe6),
    (26, 0x03ff_ffec),
    (26, 0x03ff_ffed),
    (27, 0x07ff_ffe7),
    (27, 0x07ff_ffe8),
    (27, 0x07ff_ffe9),
    (27, 0x07ff_ffea),
    (27, 0x07ff_ffeb),
    (28, 0x0fff_fffe),
    (27, 0x07ff_ffec),
    (27, 0x07ff_ffed),
    (27, 0x07ff_ffee),
    (27, 0x07ff_ffef),
    (27, 0x07ff_fff0),
    (26, 0x03ff_ffee),
    (30, 0x3fff_ffff),
];

/// Each code's symbol, keyed by the code's length in bits and its value.
fn huffman_codes() -> &'static HashMap<(u8, u32), u8> {
    static CODES: OnceLock<HashMap<(u8, u32), u8>> = OnceLock::new();
    CODES.get_or_init(|| {
        HUFFMAN
            .iter()
            .enumerate()
            .filter_map(|(symbol, code)| u8::try_from(symbol).ok().map(|symbol| (*code, symbol)))
            .collect()
    })
}

/// A Huffman-coded string. The end is padded with fewer than eight one bits, as the code requires;
/// anything else, and the end-of-string code itself, is refused.
fn huffman(bytes: &[u8]) -> Option<Vec<u8>> {
    let codes = huffman_codes();
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(8) / 5);
    let (mut code, mut len) = (0u32, 0u8);
    for byte in bytes {
        for bit in (0..8).rev() {
            code = (code << 1) | u32::from((byte >> bit) & 1);
            len += 1;
            if let Some(symbol) = codes.get(&(len, code)) {
                out.push(*symbol);
                (code, len) = (0, 0);
            } else if len >= 30 {
                return None;
            }
        }
    }
    (len < 8 && code == (1u32 << len) - 1).then_some(out)
}

/// A header field's name and value, as the octets sent.
type Raw = (Vec<u8>, Vec<u8>);

/// The reading side of HPACK: the dynamic table, newest first, its size and its limit. The table keeps
/// octets, not text: a value need not be UTF-8, and its size is counted in what was sent.
#[derive(Debug)]
pub(super) struct Decoder {
    table: VecDeque<Raw>,
    size: usize,
    max: usize,
}

impl Decoder {
    pub(super) fn new() -> Self {
        Decoder { table: VecDeque::new(), size: 0, max: TABLE_SIZE }
    }

    fn entry(&self, index: usize) -> Option<Raw> {
        match index {
            0 => None,
            1..=61 => STATIC.get(index - 1).map(|(name, value)| (name.as_bytes().to_vec(), value.as_bytes().to_vec())),
            _ => self.table.get(index - 62).cloned(),
        }
    }

    fn evict(&mut self) {
        while self.size > self.max {
            let Some((name, value)) = self.table.pop_back() else { break };
            self.size = self.size.saturating_sub(name.len() + value.len() + 32);
        }
    }

    fn insert(&mut self, name: Vec<u8>, value: Vec<u8>) {
        self.size += name.len() + value.len() + 32;
        self.table.push_front((name, value));
        self.evict();
    }

    /// A whole header block's fields, in order; `None` when it does not read. What is not UTF-8 in one
    /// is replaced.
    pub(super) fn decode(&mut self, block: &[u8]) -> Option<Vec<(String, String)>> {
        let text = |raw: Vec<u8>| {
            String::from_utf8(raw).unwrap_or_else(|bad| String::from_utf8_lossy(bad.as_bytes()).into_owned())
        };
        Some(self.fields(block)?.into_iter().map(|(name, value)| (text(name), text(value))).collect())
    }

    fn fields(&mut self, mut block: &[u8]) -> Option<Vec<Raw>> {
        let mut fields: Vec<Raw> = Vec::new();
        let mut size = 0usize;
        while let Some(&first) = block.first() {
            if let Some((name, value)) = fields.last() {
                size += name.len() + value.len() + 32;
                if size > MAX_FIELDS {
                    return None;
                }
            }
            if first & 0x80 != 0 {
                let index;
                (index, block) = read_int(block, 7)?;
                fields.push(self.entry(index)?);
            } else if first & 0x40 != 0 {
                let (field, rest) = self.read_literal(block, 6)?;
                block = rest;
                self.insert(field.0.clone(), field.1.clone());
                fields.push(field);
            } else if first & 0x20 != 0 {
                let max;
                (max, block) = read_int(block, 5)?;
                if max > TABLE_SIZE {
                    return None;
                }
                self.max = max;
                self.evict();
            } else {
                let (field, rest) = self.read_literal(block, 4)?;
                block = rest;
                fields.push(field);
            }
        }
        Some(fields)
    }

    fn read_literal<'a>(&self, block: &'a [u8], prefix: u8) -> Option<(Raw, &'a [u8])> {
        let (index, mut block) = read_int(block, prefix)?;
        let name = if index == 0 {
            let name;
            (name, block) = read_string(block)?;
            name
        } else {
            self.entry(index)?.0
        };
        let (value, block) = read_string(block)?;
        Some(((name, value), block))
    }
}

fn read_int(block: &[u8], prefix: u8) -> Option<(usize, &[u8])> {
    let max = (1usize << prefix) - 1;
    let mut value = usize::from(*block.first()?) & max;
    let mut at = 1;
    if value == max {
        let mut shift = 0u32;
        loop {
            let byte = *block.get(at)?;
            at += 1;
            value = value.checked_add(usize::from(byte & 0x7f).checked_mul(1usize.checked_shl(shift)?)?)?;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 28 {
                return None;
            }
        }
    }
    Some((value, block.get(at..)?))
}

fn read_string(block: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let coded = *block.first()? & 0x80 != 0;
    let (len, block) = read_int(block, 7)?;
    let raw = block.get(..len)?;
    let bytes = if coded { huffman(raw)? } else { raw.to_vec() };
    Some((bytes, block.get(len..)?))
}

#[cfg(test)]
#[path = "tests/hpack.rs"]
mod tests;
