//! Wire codec for the additive `OP_FOLD` operation.
//!
//! A fold advances an anchored, line-only bar computation over one contiguous
//! chunk of bars. The host keeps the state of the verified closed prefix and
//! hands it back unchanged with the next chunk. The state schema belongs to the
//! exact module that produced it: neither the host nor this codec interprets its
//! bytes.
//!
//! The chunk may instead be the one forming bar that directly follows the sealed
//! prefix. Nothing in the protocol marks it as such: neither the invocation, the
//! bar time nor the chunk length proves that a bar is final. The host therefore:
//!
//! * evaluates every replacement of that bar from the same sealed state and
//!   `through` (null and 0 when the bar is the anchor);
//! * discards every provisional state;
//! * evaluates the verified close again from the sealed checkpoint;
//! * advances the checkpoint only for an accepted, verified closed prefix.
//!
//! This is neither a live operation nor a drawing preview.
//!
//! Limits enforced here:
//!
//! * a request body is at most [`MAX_FOLD_INPUT`](crate::fold::MAX_FOLD_INPUT)
//!   bytes, checked before parsing;
//! * a request carries 1 to [`MAX_FOLD_ROWS`](crate::fold::MAX_FOLD_ROWS) bars,
//!   counted while decoding;
//! * a state is 1 to [`MAX_FOLD_STATE`](crate::fold::MAX_FOLD_STATE) bytes,
//!   sent as lowercase hex without string escapes, and its length is checked
//!   before it is allocated;
//! * an encoded result is at most
//!   [`MAX_FOLD_OUTPUT`](crate::fold::MAX_FOLD_OUTPUT) bytes, and is accepted only
//!   if it is byte-identical to its canonical compact encoding.
//!
//! The byte limits do not bound how many nested elements an output contains.
//! Hosts must apply their own element budget, and must check separately that the
//! output matches the module descriptor. JSON has no non-finite numbers, so
//! callers of [`encode_result`](crate::fold::encode_result) must reject them
//! beforehand.

mod adapter;

pub use adapter::{Fold, FoldGlue};

use crate::author::*;
use crate::*;
use serde::de::{self, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// Maximum encoded request size in bytes.
pub const MAX_FOLD_INPUT: usize = 1_048_576;
/// Maximum encoded result size in bytes.
pub const MAX_FOLD_OUTPUT: usize = 262_144;
/// Maximum number of bars in one request.
pub const MAX_FOLD_ROWS: usize = 1024;
/// Maximum decoded state size in bytes.
pub const MAX_FOLD_STATE: usize = 4096;

/// A fold request with a valid wire form and close grid, as returned by
/// [`decode_request`].
#[derive(Debug)]
pub struct FoldRequest {
    /// Market and timeframe the bars belong to.
    pub scope: Scope,
    /// Host data revision.
    pub revision: u64,
    /// Close time of the first bar of the whole fold.
    pub anchor: i64,
    /// Close time of the last bar of the sealed prefix, or 0 for an initial
    /// request.
    pub through: i64,
    /// Opaque state of the sealed prefix, absent only for an initial request.
    pub state: Option<Vec<u8>>,
    /// Contiguous bars that follow the prefix, or start at the anchor for an
    /// initial request. Their finality is not established.
    pub bars: Vec<InputBar>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestWire {
    scope: Scope,
    revision: u64,
    anchor: i64,
    through: i64,
    // A custom deserializer also makes the nullable key mandatory.
    #[serde(deserialize_with = "deserialize_state")]
    state: Option<Vec<u8>>,
    #[serde(deserialize_with = "deserialize_bars")]
    bars: Vec<InputBar>,
}

// Field order is part of the canonical encoding.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultWire<'a> {
    output: Output,
    #[serde(borrow)]
    state: &'a str,
}

/// Decodes a fold request and validates its wire form and close grid.
///
/// Beyond the size limits this checks that the bars are valid, that `through`
/// is 0 exactly when the state is null, and that the bars continue the anchored
/// close grid without gaps.
///
/// It does not establish that the bars are final or fresh, that the state has a
/// schema the module recognises, or that the state belongs to this module,
/// scope, parameters and prefix.
pub fn decode_request(body: &[u8]) -> Result<FoldRequest, PluginError> {
    if body.len() > MAX_FOLD_INPUT {
        return Err(PluginError::invalid_input("fold request is too large"));
    }
    let wire: RequestWire =
        serde_json::from_slice(body).map_err(|_| PluginError::invalid_input("malformed fold request"))?;
    let request = FoldRequest {
        scope: wire.scope,
        revision: wire.revision,
        anchor: wire.anchor,
        through: wire.through,
        state: wire.state,
        bars: wire.bars,
    };
    validate_request(&request)?;
    Ok(request)
}

/// Encodes a fold result as canonical compact JSON.
///
/// The output must already be free of non-finite numbers.
pub fn encode_result(output: Output, state: Vec<u8>) -> Result<Vec<u8>, PluginError> {
    if state.is_empty() || state.len() > MAX_FOLD_STATE {
        return Err(PluginError::compute("fold state size is out of range"));
    }
    let hex = encode_hex(&state);
    let bytes = serde_json::to_vec(&ResultWire { output, state: &hex })
        .map_err(|_| PluginError::compute("fold result cannot be encoded"))?;
    if bytes.len() > MAX_FOLD_OUTPUT {
        return Err(PluginError::compute("fold result is too large"));
    }
    Ok(bytes)
}

/// Decodes a fold result, accepting only its canonical encoding.
///
/// Re-encoding and comparing bytes rejects whitespace, reordered or duplicate
/// keys, unknown nested fields and alternative number spellings.
pub fn decode_result(bytes: &[u8]) -> Result<(Output, Vec<u8>), PluginError> {
    if bytes.len() > MAX_FOLD_OUTPUT {
        return Err(PluginError::invalid_input("fold result is too large"));
    }
    let wire: ResultWire<'_> =
        serde_json::from_slice(bytes).map_err(|_| PluginError::invalid_input("malformed fold result"))?;
    let state = decode_hex(wire.state).map_err(PluginError::invalid_input)?;
    let canonical = serde_json::to_vec(&wire).map_err(|_| PluginError::invalid_input("malformed fold result"))?;
    if canonical != bytes {
        return Err(PluginError::invalid_input("fold result is not canonical"));
    }
    Ok((wire.output, state))
}

fn validate_request(request: &FoldRequest) -> Result<(), PluginError> {
    let step = tf_seconds(&request.scope.tf)
        .filter(|step| *step > 0)
        .ok_or_else(|| PluginError::invalid_input("unsupported fold timeframe"))?;
    if request.bars.is_empty() || request.bars.len() > MAX_FOLD_ROWS {
        return Err(PluginError::invalid_input("fold bar count is out of range"));
    }
    if request.anchor <= 0 || request.anchor.rem_euclid(step) != step - 1 {
        return Err(PluginError::invalid_input("fold anchor must be positive"));
    }
    check_bars(&request.bars)?;

    let (anchor, through) = (request.anchor, request.through);
    let mut expected = match &request.state {
        None if through == 0 => Some(anchor),
        Some(_) if through >= anchor && (through - anchor) % step == 0 => through.checked_add(step),
        _ => return Err(PluginError::invalid_input("fold state and prefix do not match")),
    };
    for bar in &request.bars {
        if expected != Some(bar.time) {
            return Err(PluginError::invalid_input("fold bars are not contiguous"));
        }
        expected = bar.time.checked_add(step);
    }
    Ok(())
}

fn deserialize_state<'de, D>(deserializer: D) -> Result<Option<Vec<u8>>, D::Error>
where
    D: Deserializer<'de>,
{
    // Borrowing rejects escaped strings, which cannot be borrowed from the body.
    match Option::<&'de str>::deserialize(deserializer)? {
        Some(text) => decode_hex(text).map(Some).map_err(de::Error::custom),
        None => Ok(None),
    }
}

fn deserialize_bars<'de, D>(deserializer: D) -> Result<Vec<InputBar>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_seq(BarsVisitor)
}

struct BarsVisitor;

impl<'de> Visitor<'de> for BarsVisitor {
    type Value = Vec<InputBar>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "an array of at most {MAX_FOLD_ROWS} bars")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut bars = Vec::new();
        while bars.len() < MAX_FOLD_ROWS {
            match seq.next_element::<InputBar>()? {
                Some(bar) => bars.push(bar),
                None => return Ok(bars),
            }
        }
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("too many fold bars"));
        }
        Ok(bars)
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

fn decode_hex(text: &str) -> Result<Vec<u8>, &'static str> {
    let digits = text.as_bytes();
    if digits.is_empty() || digits.len() > MAX_FOLD_STATE * 2 || !digits.len().is_multiple_of(2) {
        return Err("fold state size is out of range");
    }
    let mut bytes = Vec::with_capacity(digits.len() / 2);
    for pair in digits.chunks_exact(2) {
        match (hex_digit(pair[0]), hex_digit(pair[1])) {
            (Some(high), Some(low)) => bytes.push((high << 4) | low),
            _ => return Err("fold state is not lowercase hex"),
        }
    }
    Ok(bytes)
}

fn hex_digit(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}
