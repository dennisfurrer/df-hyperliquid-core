//! `abi.decode`: data read back against declared types, each word checked
//! against its width and each length and offset bounded.

use crate::client::evm::abi::encode::sign_extended;
use crate::client::evm::abi::{AbiError, Kind, LONGEST, Param, Token, WORD};
use crate::client::evm::u256::{B256, U256};

/// How many times over the data may be read. An encoder reads each byte once, so a second pass means
/// offsets that share a tail; without a limit, nested arrays of shared offsets grow with a power of the
/// data's size.
const PASSES: usize = 8;

/// `abi.decode(data, (types...))`, each word checked against its declared width.
pub fn decode(params: &[Param], data: &[u8]) -> Result<Vec<Token>, AbiError> {
    let kinds: Vec<&Kind> = params.iter().map(|param| &param.kind).collect();
    unsequence(&kinds, &mut Source { data, left: data.len().saturating_mul(PASSES) }, 0)
}

/// The data, and how much may still be read of it.
struct Source<'a> {
    data: &'a [u8],
    left: usize,
}

impl<'a> Source<'a> {
    fn spend(&mut self, bytes: usize) -> Result<(), AbiError> {
        self.left = self.left.checked_sub(bytes).ok_or(AbiError::Short(self.data.len()))?;
        Ok(())
    }

    fn take(&mut self, at: usize, len: usize) -> Result<&'a [u8], AbiError> {
        self.spend(len)?;
        self.data.get(at..at.saturating_add(len)).ok_or(AbiError::Short(self.data.len()))
    }
}

fn unsequence(kinds: &[&Kind], data: &mut Source<'_>, start: usize) -> Result<Vec<Token>, AbiError> {
    let mut at = start;
    let mut tokens = Vec::with_capacity(kinds.len().min(LONGEST / WORD));
    for kind in kinds {
        match kind.is_dynamic() {
            true => {
                let offset = length(data, at)?;
                tokens.push(unone(kind, data, start.saturating_add(offset))?);
                at += WORD;
            }
            false => {
                tokens.push(unone(kind, data, at)?);
                at = at.saturating_add(kind.head());
            }
        }
    }
    Ok(tokens)
}

fn word(data: &mut Source<'_>, at: usize) -> Result<[u8; WORD], AbiError> {
    data.take(at, WORD)?.try_into().map_err(|_| AbiError::Short(data.data.len()))
}

/// A length or an offset: at most [`LONGEST`] or the data's own length, or refused.
fn length(data: &mut Source<'_>, at: usize) -> Result<usize, AbiError> {
    let longest = data.data.len();
    let value = U256::from_be_bytes(word(data, at)?);
    value
        .to_u64()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value <= LONGEST.max(longest))
        .ok_or_else(|| AbiError::Misfit { at, kind: "a length".to_owned() })
}

fn unone(kind: &Kind, data: &mut Source<'_>, at: usize) -> Result<Token, AbiError> {
    let misfit = || AbiError::Misfit { at, kind: kind.canonical() };
    Ok(match kind {
        Kind::Uint(bits) => {
            let value = U256::from_be_bytes(word(data, at)?);
            if value.bits() > u32::from(*bits) {
                return Err(misfit());
            }
            Token::Uint(value)
        }
        Kind::Int(bits) => {
            let word = word(data, at)?;
            if !sign_extended(&word, *bits) {
                return Err(misfit());
            }
            Token::Int(U256::from_be_bytes(word))
        }
        Kind::Address => B256(word(data, at)?).to_address().map(Token::Address).ok_or_else(misfit)?,
        Kind::Bool => match U256::from_be_bytes(word(data, at)?).to_u64() {
            Some(0) => Token::Bool(false),
            Some(1) => Token::Bool(true),
            _ => return Err(misfit()),
        },
        Kind::Fixed(size) => {
            let word = word(data, at)?;
            let (Some(value), Some(padding)) = (word.get(..*size), word.get(*size..)) else { return Err(misfit()) };
            if padding.iter().any(|byte| *byte != 0) {
                return Err(misfit());
            }
            Token::Fixed(value.to_vec())
        }
        Kind::String | Kind::Bytes => {
            let length = length(data, at)?;
            let start = at + WORD;
            let bytes = data.take(start, length)?.to_vec();
            match kind {
                Kind::String => Token::String(String::from_utf8(bytes).map_err(|_| misfit())?),
                _ => Token::Bytes(bytes),
            }
        }
        Kind::Array(inner) => {
            let count = length(data, at)?;
            if count.saturating_mul(inner.head().max(1)) > data.data.len() {
                return Err(AbiError::Short(data.data.len()));
            }
            data.spend(count)?;
            Token::Array(unsequence(&vec![inner.as_ref(); count], data, at + WORD)?)
        }
        Kind::Sized(inner, count) => {
            if count.saturating_mul(inner.head().max(1)) > data.data.len() {
                return Err(AbiError::Short(data.data.len()));
            }
            data.spend(*count)?;
            Token::Array(unsequence(&vec![inner.as_ref(); *count], data, at)?)
        }
        Kind::Tuple(params) => {
            let kinds: Vec<&Kind> = params.iter().map(|param| &param.kind).collect();
            Token::Tuple(unsequence(&kinds, data, at)?)
        }
    })
}

#[cfg(test)]
#[path = "tests/decode.rs"]
mod tests;
