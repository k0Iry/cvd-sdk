//! Typed JSON documents exchanged between the browser host and plugin.
//!
//! Field names of [`InputBar`] intentionally reuse the established CVD bar
//! wire names (`po/ph/pl/price_close`, `apo/aph/apl/apc`, `cvd_usdt/ac`,
//! `delta_usdt/ad`, `bvb/abvb/svb/asvb`, `buy_volume_usdt/agb`,
//! `sell_volume_usdt/ags`, `trades`). Indicator outputs are never part of the
//! input.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

// ---------------------------------------------------------------- errors

/// Public, bounded error document. Never contains host diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginError {
    pub code: String,
    pub message: String,
}

pub const MAX_ERROR_MESSAGE: usize = 512;
/// Maximum declared warm-up (context) bars for any timeframe.
pub const MAX_CONTEXT_BARS: u32 = 8192;

impl PluginError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        let mut message: String = message.into();
        if message.len() > MAX_ERROR_MESSAGE {
            let mut cut = MAX_ERROR_MESSAGE;
            while !message.is_char_boundary(cut) {
                cut -= 1;
            }
            message.truncate(cut);
        }
        Self { code: code.into(), message }
    }
    pub fn invalid_input(m: impl Into<String>) -> Self {
        Self::new(codes::INVALID_INPUT, m)
    }
    pub fn invalid_params(m: impl Into<String>) -> Self {
        Self::new(codes::INVALID_PARAMS, m)
    }
    pub fn compute(m: impl Into<String>) -> Self {
        Self::new(codes::COMPUTE_FAILED, m)
    }
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for PluginError {}

/// Stable public error codes.
pub mod codes {
    pub const INVALID_INPUT: &str = "invalid_input";
    pub const INVALID_PARAMS: &str = "invalid_params";
    pub const COMPUTE_FAILED: &str = "compute_failed";
    pub const PANIC: &str = "plugin_panic";
    pub const SEQUENCE_GAP: &str = "sequence_gap";
    pub const STALE_GENERATION: &str = "stale_generation";
    pub const UNKNOWN_SESSION: &str = "unknown_session";
    pub const LIMIT_EXCEEDED: &str = "limit_exceeded";
    pub const INVALID_OUTPUT: &str = "invalid_output";
    pub const PROTOCOL: &str = "protocol_error";
    pub const UNAVAILABLE: &str = "unavailable";
    pub const TIMEOUT: &str = "timeout";
    pub const CRASHED: &str = "crashed";
    pub const INCOMPATIBLE: &str = "incompatible";

    /// Maximum length of any public error code.
    pub const MAX_CODE_LEN: usize = 32;

    const ALL: [&str; 14] = [
        INVALID_INPUT,
        INVALID_PARAMS,
        COMPUTE_FAILED,
        PANIC,
        SEQUENCE_GAP,
        STALE_GENERATION,
        UNKNOWN_SESSION,
        LIMIT_EXCEEDED,
        INVALID_OUTPUT,
        PROTOCOL,
        UNAVAILABLE,
        TIMEOUT,
        CRASHED,
        INCOMPATIBLE,
    ];

    /// Codes a library may report itself via `STATUS_ERROR`. Transport and
    /// session codes are reserved for the host.
    const LIBRARY: [&str; 7] =
        [INVALID_INPUT, INVALID_PARAMS, COMPUTE_FAILED, SEQUENCE_GAP, STALE_GENERATION, LIMIT_EXCEEDED, INVALID_OUTPUT];

    /// Returns the canonical `&'static` code if `code` is a documented code.
    pub fn known(code: &str) -> Option<&'static str> {
        ALL.iter().copied().find(|c| *c == code)
    }
    pub fn is_known(code: &str) -> bool {
        known(code).is_some()
    }
    /// Returns the canonical code if a library may report it.
    pub fn library_allowed(code: &str) -> Option<&'static str> {
        LIBRARY.iter().copied().find(|c| *c == code)
    }

    /// Fixed, safe public message for a documented code.
    pub fn public_message(code: &str) -> &'static str {
        match code {
            INVALID_INPUT => "indicator rejected the input",
            INVALID_PARAMS => "indicator rejected the parameters",
            COMPUTE_FAILED => "indicator computation failed",
            PANIC => "indicator panicked",
            SEQUENCE_GAP => "live update sequence gap",
            STALE_GENERATION => "session generation mismatch",
            UNKNOWN_SESSION => "live session not open",
            LIMIT_EXCEEDED => "indicator limit exceeded",
            INVALID_OUTPUT => "indicator output rejected",
            PROTOCOL => "indicator protocol violation",
            UNAVAILABLE => "indicator unavailable",
            TIMEOUT => "indicator timed out",
            CRASHED => "indicator process exited",
            INCOMPATIBLE => "indicator is incompatible",
            _ => "indicator computation failed",
        }
    }
}

impl PluginError {
    /// Public error for `code` with a fixed message; unknown codes become
    /// [`codes::COMPUTE_FAILED`]. Use at transport boundaries so that no
    /// library- or host-chosen free text leaves the host.
    pub fn public_for(code: &str) -> Self {
        let c = codes::known(code).unwrap_or(codes::COMPUTE_FAILED);
        Self { code: c.to_string(), message: codes::public_message(c).to_string() }
    }
}

/// Bounded, printable-ASCII rendering of untrusted text for operator logs.
/// Never splits a UTF-8 character; non-printables become `?`.
pub fn diagnostic_text(raw: &[u8], max: usize) -> String {
    let s = String::from_utf8_lossy(&raw[..raw.len().min(max)]);
    let mut out: String = s.chars().take(max).map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' }).collect();
    if raw.len() > max {
        out.push_str("...");
    }
    out
}

// ---------------------------------------------------------------- descriptor

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Descriptor {
    /// Stable identifier, `[a-z0-9_.-]{1,64}`.
    pub id: String,
    /// Semantic version of the indicator implementation.
    pub version: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// ABI version the library was built for. Must equal [`crate::abi::ABI_VERSION`].
    pub abi: u32,
    pub context: ContextSpec,
    #[serde(default)]
    pub params: Vec<ParamSpec>,
    /// Canonical input fields actually consumed (see [`InputField`]).
    #[serde(default)]
    pub inputs: Vec<InputField>,
    pub outputs: Vec<OutputSpec>,
    /// Whether persistent live instances are supported.
    #[serde(default = "default_true")]
    pub live: bool,
}

fn default_true() -> bool {
    true
}

/// Declarative drawing tools. A package carries no computation: the host owns
/// interaction, storage and rendering of every drawn object.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DrawingPackage {
    /// Stable identifier, `[a-z0-9_.-]{1,64}`.
    pub id: String,
    pub name: String,
    pub version: String,
    /// Must equal [`crate::abi::ABI_VERSION`].
    pub abi: u32,
    /// 1..=16 tools with unique ids.
    pub tools: Vec<DrawingTool>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DrawingTool {
    /// Unique within the package, same alphabet as the package id.
    pub id: String,
    pub name: String,
    /// Ordered anchor keys: one for `horizontal`, from then to for `segment`,
    /// 2..=3 for `geometry`, whose parts refer to them by index.
    pub anchors: Vec<String>,
    pub kind: DrawingKind,
    /// Opaque `#RRGGBB`.
    pub color: String,
    /// Line width, 1..=4.
    pub width: u8,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DrawingKind {
    Horizontal,
    Segment,
    /// One object of 1..=12 parts, drawn in order over 2..=3 anchors.
    Geometry(Vec<DrawingPart>),
}

/// Accepts only the wire forms the host writes: a plain string, or a map whose
/// single key is `geometry`. The `{"horizontal": null}` enum form is rejected.
impl<'de> Deserialize<'de> for DrawingKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KindVisitor;

        impl<'de> serde::de::Visitor<'de> for KindVisitor {
            type Value = DrawingKind;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a drawing kind")
            }

            fn visit_str<E: serde::de::Error>(self, kind: &str) -> Result<Self::Value, E> {
                match kind {
                    "horizontal" => Ok(DrawingKind::Horizontal),
                    "segment" => Ok(DrawingKind::Segment),
                    _ => Err(E::custom("unknown drawing kind")),
                }
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                if map.next_key::<String>()?.as_deref() != Some("geometry") {
                    return Err(serde::de::Error::custom("unknown drawing kind"));
                }
                let parts = map.next_value()?;
                if map.next_key::<String>()?.is_some() {
                    return Err(serde::de::Error::custom("a geometry kind has exactly one key"));
                }
                Ok(DrawingKind::Geometry(parts))
            }
        }

        deserializer.deserialize_any(KindVisitor)
    }
}

/// One stroke of a `geometry` drawing. `from`, `to` and `via` are 0-based
/// indices into [`DrawingTool::anchors`]; every field is mandatory on the wire.
///
/// A part spans from the earlier to the later of `from` and `to`, then extends.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DrawingPart {
    pub op: DrawingOp,
    pub from: u8,
    /// Never equal to `from`.
    pub to: u8,
    /// Equal to `from`, except for a parallel line, where it is a third anchor.
    pub via: u8,
    /// Signed basis points, -100000..=100000. Level: price position, where
    /// `from` is 0 and `to` is 10000. Parallel line: nonzero share of the offset
    /// towards `via`, negative on the opposite side. Connecting line: 0.
    pub bps: i32,
    pub extend: DrawingExtend,
    pub label: DrawingLabel,
    /// Opaque `#RRGGBB`.
    pub color: String,
    /// Line width, 1..=4.
    pub width: u8,
    /// Opacity percent, 0..=40, of the area back to the previous part, which
    /// must then share `op`, `from`, `to` and `extend`.
    pub fill: u8,
}

/// Decoding through a string rejects the `{"line": null}` enum form.
macro_rules! drawing_tokens {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $wire:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
        #[serde(rename_all = "snake_case", try_from = "String")]
        pub enum $name {
            $($variant),+
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;

            fn try_from(token: String) -> Result<Self, Self::Error> {
                match token.as_str() {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(concat!("unknown ", stringify!($name))),
                }
            }
        }
    };
}

drawing_tokens!(
    /// A horizontal price level, or a line through two anchors.
    DrawingOp { Level = "level", Line = "line" }
);
drawing_tokens!(
    /// How far a part continues beyond its two anchors.
    DrawingExtend { None = "none", Right = "right", Both = "both" }
);
drawing_tokens!(
    /// `Price` tags the price axis; `Ratio` only shows the percentage in the
    /// plot; `Both` does both. The last two are for levels only.
    DrawingLabel { None = "none", Price = "price", Ratio = "ratio", Both = "both" }
);

// Private field decoders; the compiler keeps them in step with the public types.
#[derive(Deserialize)]
#[serde(remote = "DrawingPackage", deny_unknown_fields)]
struct DrawingPackageFields {
    id: String,
    name: String,
    version: String,
    abi: u32,
    tools: Vec<DrawingTool>,
}

#[derive(Deserialize)]
#[serde(remote = "DrawingTool", deny_unknown_fields)]
struct DrawingToolFields {
    id: String,
    name: String,
    anchors: Vec<String>,
    kind: DrawingKind,
    color: String,
    width: u8,
}

#[derive(Deserialize)]
#[serde(remote = "DrawingPart", deny_unknown_fields)]
struct DrawingPartFields {
    op: DrawingOp,
    from: u8,
    to: u8,
    via: u8,
    bps: i32,
    extend: DrawingExtend,
    label: DrawingLabel,
    color: String,
    width: u8,
    fill: u8,
}

/// Derived struct decoding also accepts positional arrays. Only objects may
/// reach the field decoders; entries are streamed, not buffered.
macro_rules! decode_object_only {
    ($target:ident, $fields:ident) => {
        impl<'de> Deserialize<'de> for $target {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct ObjectVisitor;

                impl<'de> serde::de::Visitor<'de> for ObjectVisitor {
                    type Value = $target;

                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str(concat!("a ", stringify!($target), " object"))
                    }

                    fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                        $fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                    }
                }

                deserializer.deserialize_map(ObjectVisitor)
            }
        }
    };
}

decode_object_only!(DrawingPackage, DrawingPackageFields);
decode_object_only!(DrawingTool, DrawingToolFields);
decode_object_only!(DrawingPart, DrawingPartFields);

impl DrawingPart {
    /// Finite levels and parallel lines are undefined when `from` and `to` share
    /// a time. An extended level still has a direction to run in, and an ordinary
    /// connecting line is then simply vertical.
    pub fn needs_span(&self) -> bool {
        match self.op {
            DrawingOp::Level => self.extend == DrawingExtend::None,
            DrawingOp::Line => self.via != self.from,
        }
    }
}

fn drawing_color_ok(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn check_geometry(parts: &[DrawingPart], anchors: usize) -> Result<(), &'static str> {
    if !(1..=12).contains(&parts.len()) {
        return Err("geometry must declare 1..=12 parts");
    }
    let mut previous: Option<&DrawingPart> = None;
    for part in parts {
        let known = [part.from, part.to, part.via].iter().all(|&index| usize::from(index) < anchors);
        if !known || part.from == part.to {
            return Err("geometry parts must reference declared anchors with distinct from and to");
        }
        let shape_ok = match part.op {
            DrawingOp::Level => part.via == part.from,
            DrawingOp::Line if part.via == part.from => part.bps == 0,
            DrawingOp::Line => part.via != part.to && part.bps != 0,
        };
        if !shape_ok || !(-100_000..=100_000).contains(&part.bps) {
            return Err("geometry part has an invalid via and bps combination");
        }
        if part.op == DrawingOp::Line && matches!(part.label, DrawingLabel::Ratio | DrawingLabel::Both) {
            return Err("only a geometry level may have a ratio label");
        }
        if !drawing_color_ok(&part.color) || !(1..=4).contains(&part.width) {
            return Err("geometry parts need a #RRGGBB color and a width of 1..=4");
        }
        let follows =
            previous.is_some_and(|p| (p.op, p.from, p.to, p.extend) == (part.op, part.from, part.to, part.extend));
        if part.fill > 40 || (part.fill > 0 && !follows) {
            return Err("geometry fill must be 0..=40 and follow a part with the same op, from, to and extend");
        }
        previous = Some(part);
    }
    let used = |index: usize| parts.iter().any(|p| [p.from, p.to, p.via].map(usize::from).contains(&index));
    if !(0..anchors).all(used) {
        return Err("geometry must use every declared anchor");
    }
    Ok(())
}

impl DrawingPackage {
    /// Structural validation performed by the host for stored and new packages.
    pub fn validate(&self) -> Result<(), PluginError> {
        let fail = |m: &str| Err(PluginError::new(codes::INCOMPATIBLE, m));
        // Keys may index plain JS objects, so prototype names are reserved.
        let key_ok = |s: &str| {
            (1..=64).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
                && !matches!(s, "__proto__" | "prototype" | "constructor")
        };
        let text_ok = |s: &str| s.len() <= 64 && !s.trim().is_empty() && !s.chars().any(char::is_control);

        if !key_ok(&self.id) {
            return fail("invalid drawing package id");
        }
        if !text_ok(&self.name) || !text_ok(&self.version) {
            return fail("drawing package name and version must be 1..=64 printable bytes");
        }
        if self.abi != crate::abi::ABI_VERSION {
            return fail("drawing package ABI version mismatch");
        }
        if self.tools.is_empty() || self.tools.len() > 16 {
            return fail("drawing package must declare 1..=16 tools");
        }
        let mut ids = std::collections::BTreeSet::new();
        for tool in &self.tools {
            if !key_ok(&tool.id) || !ids.insert(tool.id.as_str()) {
                return fail("invalid or duplicate drawing tool id");
            }
            if !text_ok(&tool.name) {
                return fail("drawing tool name must be 1..=64 printable bytes");
            }
            let expected = match tool.kind {
                DrawingKind::Horizontal => 1..=1,
                DrawingKind::Segment => 2..=2,
                DrawingKind::Geometry(_) => 2..=3,
            };
            let mut anchors = std::collections::BTreeSet::new();
            if !expected.contains(&tool.anchors.len())
                || !tool.anchors.iter().all(|a| key_ok(a) && anchors.insert(a.as_str()))
            {
                return fail(match tool.kind {
                    DrawingKind::Geometry(_) => "geometry anchors must be 2..=3 distinct valid keys",
                    _ => "drawing anchors must be distinct valid keys: horizontal 1, segment 2",
                });
            }
            if !drawing_color_ok(&tool.color) {
                return fail("drawing color must be #RRGGBB");
            }
            if !(1..=4).contains(&tool.width) {
                return fail("drawing width must be 1..=4");
            }
            if let DrawingKind::Geometry(parts) = &tool.kind {
                check_geometry(parts, tool.anchors.len()).or_else(fail)?;
            }
        }
        Ok(())
    }
}

/// Present values must be strings: an explicit `null` is rejected.
fn present_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

/// Bounded warm-up the host must provide before the first output bar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ContextSpec {
    /// Default number of preceding bars required.
    pub bars: u32,
    /// Per-timeframe overrides keyed by `1m`,`5m`,`15m`,`30m`,`1h`.
    #[serde(default)]
    pub per_tf: BTreeMap<String, u32>,
    /// Opt-in periodic reference inputs (see [`PeriodBaseline`]). Absent /
    /// empty = the host sends no `periods` and performs no extra lookups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<PeriodKind>,
    /// Opt-in instrument metadata projected into `OP_BOOK` snapshots (book
    /// descriptors only). Absent / empty = the host sends the exact pre-tick
    /// [`crate::book::BookSnapshot`] body (old strict decoders stay valid).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub book: Vec<BookMetaField>,
    /// Choice options that need instrument metadata: param key -> option ->
    /// fields (each declared in `book`). The host never computes with a
    /// selected option whose metadata the current source lacks; the UI shows
    /// it disabled with a reason and the configured value is kept.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub book_requires: BTreeMap<String, BTreeMap<String, Vec<BookMetaField>>>,
    /// Opt-in incremental input (book descriptors only): after a successful
    /// full `OP_BOOK` the host may send `OP_BOOK_UPDATE` with a
    /// [`crate::book::BookDelta`], handled by [`crate::Indicator::book_update`].
    /// Absent / false = full snapshots only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub book_delta: bool,
    /// Author promise (bar descriptors only): for identical scope, parameters,
    /// bars (including warm-up), `output_from` and `periods`, stateless
    /// `HISTORY` returns the same output, or the same success/error result,
    /// whatever the request `revision` is. The host may then reuse a result
    /// across revisions when all of those inputs are identical; requests that
    /// carry `periods` are not optimized. `revision` stays mandatory and every
    /// existing check still applies. Absent / false = no promise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub history_revision_invariant: bool,
    /// Opt-in request optimization hint (stateless bar `HISTORY` only): key of
    /// a declared [`ParamKind::Time`] or [`ParamKind::AnchorPoint`] parameter
    /// selecting the first bar needed, by its inclusive closing second (when
    /// the bucket width is `step`, valid closes are `step - 1` modulo `step`).
    /// A time of 0 means unset. [`ContextSpec::bars_for`] stays the maximum
    /// number of preceding bars; zero is valid and allows no extra prefix.
    ///
    /// A host may use it to fetch only the exact contiguous bars back to the
    /// anchor, and fetches nothing for an anchor that is unset, future,
    /// misaligned, over the cap, already covered, exhausted or behind a known
    /// gap. Anchors are never snapped and gaps never filled. Hosts may ignore
    /// the hint and send the full fixed prefix, so it never guarantees
    /// coverage: the plugin must still check its anchor with `anchor_span` and
    /// a limit of at most `bars_for(tf) + 1`. Absent = no hint.
    ///
    /// Declaring it is also an author promise of pre-anchor invariance. For
    /// identical scope, `revision`, parameters and end, when the exact anchor
    /// is covered and the contiguous bars from the anchor through that end are
    /// identical, changing, omitting or prepending valid earlier bars must not
    /// change the output. Values are compared by bar time from the anchor bar
    /// (included) onwards: the same values are missing and numbers are bitwise
    /// equal, whether the anchor is a warm-up bar or an output bar.
    ///
    /// Nothing is promised under partial coverage (absent anchor or a gap),
    /// when the cap cuts the span, or across different revisions. The promise
    /// concerns plugin output only and is not a host coverage guarantee. For
    /// example, a sum started at the first supplied bar breaks it, while a sum
    /// started at the first index of the `anchor_span` range keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present_string")]
    pub since: Option<String>,
    /// Opts into resumable prefix folding ([`crate::abi::OP_FOLD`]). The only
    /// accepted value is `"lines-v1"`; absent means the operation is not
    /// offered. History behaviour is unchanged either way.
    ///
    /// Requires `since` to name the descriptor's only time-like parameter, an
    /// `anchor_point`, and 1 to 4 price-pane line or styled-line plots without
    /// preview.
    ///
    /// A request may carry the one forming bar after the sealed prefix, without
    /// any finality signal; [`crate::fold`] describes how the host handles it.
    ///
    /// By declaring it the plugin promises that, for fixed params (the anchor
    /// included) and scope:
    ///
    /// * for identical continuous, ordered bars from the anchor (included), any
    ///   partition into valid chunks gives the same values and the same final
    ///   state as one logical pass, which need not fit in a single request;
    /// * output, state and errors do not depend on the request revision, which
    ///   does not make History results reusable across revisions;
    /// * equal requests produce identical result bytes, state included;
    /// * every folded value equals the History value for the same bar bit for
    ///   bit, null positions and signed zero included, on each History output
    ///   row whose contiguous bars from the anchor to that row (both included)
    ///   are identical and within the plugin's declared History span, at most
    ///   `bars_for(tf) + 1` bars. An anchor merely present in the History
    ///   window is not sufficient.
    ///
    /// The state is opaque to the host and is only meaningful to the exact
    /// module that produced it. The host cannot prove these promises from the
    /// descriptor; plugins should test them.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present_string")]
    pub fold: Option<String>,
}

/// Instrument metadata a book plugin may opt into (`context.book`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BookMetaField {
    /// Official exchange price increment ([`crate::book::BookSnapshot::tick_size`]).
    TickSize,
}

/// Calendar period whose boundary reference the host can supply.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum PeriodKind {
    /// UTC day, starting 00:00:00.
    UtcDay,
    /// UTC ISO week, starting Monday 00:00:00.
    UtcWeek,
}

/// Maximum `periods` entries in one request body.
pub const MAX_PERIODS: usize = 256;

impl PeriodKind {
    pub const fn seconds(self) -> i64 {
        match self {
            PeriodKind::UtcDay => 86_400,
            PeriodKind::UtcWeek => 604_800,
        }
    }
    /// Start (unix seconds) of the period containing unix second `t`.
    pub fn start_of(self, t: i64) -> i64 {
        // 1970-01-05 00:00 UTC is a Monday.
        let off = if self == PeriodKind::UtcWeek { 4 * 86_400 } else { 0 };
        (t - off).div_euclid(self.seconds()) * self.seconds() + off
    }
}

/// Bar timeframe length in seconds for the canonical scope timeframes.
pub fn tf_seconds(tf: &str) -> Option<i64> {
    Some(match tf {
        "1m" => 60,
        "5m" => 300,
        "15m" => 900,
        "30m" => 1800,
        "1h" => 3600,
        _ => return None,
    })
}

/// Period start of the canonical bar `time` (last second of its bucket).
pub fn bar_period_start(kind: PeriodKind, tf_secs: i64, time: i64) -> i64 {
    kind.start_of(time - tf_secs + 1)
}

/// Host-supplied boundary reference for one period: `value` is the scope's
/// established cumulative CVD (source `cvd_usdt`, aggregate `ac`) of the
/// EXACT canonical bar at `start - 1` of the same scope, or `null` when that
/// bar is absent, invalid or unavailable. Never inferred from an earlier bar.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PeriodBaseline {
    pub kind: PeriodKind,
    pub start: i64,
    /// Required on the wire (explicit `null`), never defaulted.
    #[serde(deserialize_with = "required_option")]
    pub value: Option<f64>,
}

fn required_option<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    <Option<f64> as Deserialize>::deserialize(d)
}

/// Admission of a request's `periods` against the descriptor and the output
/// bars. `None` (field absent) for a periods-declaring descriptor means the
/// host lacks the capability: rejected, never treated as nulls.
pub fn check_periods(
    declared: &[PeriodKind],
    tf: &str,
    periods: Option<&[PeriodBaseline]>,
    out_times: &[i64],
) -> Result<(), PluginError> {
    let p = match (declared.is_empty(), periods) {
        (true, None) => return Ok(()),
        (true, Some(_)) => {
            return Err(PluginError::invalid_input("periods supplied to an indicator that declares none"))
        }
        (false, None) => return Err(PluginError::invalid_input("host lacks period baselines")),
        (false, Some(p)) => p,
    };
    if p.len() > MAX_PERIODS {
        return Err(PluginError::invalid_input("too many periods"));
    }
    if p.windows(2).any(|w| (w[0].kind, w[0].start) >= (w[1].kind, w[1].start)) {
        return Err(PluginError::invalid_input("periods must be strictly sorted by (kind, start)"));
    }
    for b in p {
        if !declared.contains(&b.kind) || b.kind.start_of(b.start) != b.start {
            return Err(PluginError::invalid_input("undeclared or misaligned period"));
        }
        if b.value.is_some_and(|v| !v.is_finite()) {
            return Err(PluginError::invalid_input("non-finite period baseline"));
        }
    }
    let tfs = tf_seconds(tf).ok_or_else(|| PluginError::invalid_input("periods unsupported for timeframe"))?;
    for kind in declared {
        for &t in out_times {
            let s = bar_period_start(*kind, tfs, t);
            if p.binary_search_by(|x| (x.kind, x.start).cmp(&(*kind, s))).is_err() {
                return Err(PluginError::invalid_input("missing period baseline for an output bar"));
            }
        }
    }
    Ok(())
}

impl ContextSpec {
    pub fn bars_for(&self, tf: &str) -> u32 {
        self.per_tf.get(tf).copied().unwrap_or(self.bars)
    }
    pub fn max_bars(&self) -> u32 {
        self.per_tf.values().copied().fold(self.bars, u32::max)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum InputField {
    Price,
    AggregatePrice,
    Cvd,
    AggregateCvd,
    Delta,
    AggregateDelta,
    BaseVolume,
    AggregateBaseVolume,
    QuoteVolume,
    AggregateQuoteVolume,
    Trades,
    /// Live single-source order book (`OP_BOOK`, [`crate::book::BookSnapshot`]).
    /// Exclusive: a book descriptor consumes no bar fields.
    OrderBook,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ParamSpec {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(flatten)]
    pub kind: ParamKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamKind {
    Int {
        default: i64,
        min: i64,
        max: i64,
    },
    Float {
        default: f64,
        min: f64,
        max: f64,
    },
    Bool {
        default: bool,
    },
    Choice {
        default: String,
        options: Vec<String>,
    },
    /// UTC epoch seconds, `0..=`[`MAX_PARAM_TIME`]. Integers only: a fractional
    /// time is rejected, never truncated. Bar descriptors only.
    Time {
        default: i64,
    },
    /// Positive finite price. Bar descriptors only.
    Price {
        default: f64,
    },
    /// `#RRGGBB`, accepted in either case and resolved to lowercase. Bar
    /// descriptors only.
    Color {
        default: String,
    },
    /// One `{time, price}` chart coordinate. Bar descriptors only.
    AnchorPoint {
        #[serde(deserialize_with = "anchor_object")]
        default: AnchorPoint,
    },
}

/// Latest accepted [`ParamKind::Time`] value: 9999-12-31T23:59:59Z.
pub const MAX_PARAM_TIME: i64 = 253_402_300_799;

/// Chart coordinate of a [`ParamKind::AnchorPoint`] parameter. Both fields are
/// mandatory and follow the [`ParamKind::Time`] and [`ParamKind::Price`] rules.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AnchorPoint {
    /// UTC epoch seconds.
    pub time: i64,
    pub price: f64,
}

impl AnchorPoint {
    fn is_valid(&self) -> bool {
        valid_time(self.time) && valid_price(self.price)
    }
}

/// Derived struct deserialization also accepts `[time, price]`; the wire form
/// is an object only.
fn anchor_object<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AnchorPoint, D::Error> {
    struct ObjectOnly;
    impl<'de> serde::de::Visitor<'de> for ObjectOnly {
        type Value = AnchorPoint;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a {time, price} object")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<AnchorPoint, A::Error> {
            AnchorPoint::deserialize(serde::de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(ObjectOnly)
}

fn valid_time(t: i64) -> bool {
    (0..=MAX_PARAM_TIME).contains(&t)
}

fn valid_price(p: f64) -> bool {
    p.is_finite() && p > 0.0
}

fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

impl ParamKind {
    /// Whether the default of a bar-only chart parameter is valid; `None` for
    /// the kinds every descriptor may declare.
    fn chart_default_ok(&self) -> Option<bool> {
        match self {
            ParamKind::Time { default } => Some(valid_time(*default)),
            ParamKind::Price { default } => Some(valid_price(*default)),
            ParamKind::Color { default } => Some(valid_color(default)),
            ParamKind::AnchorPoint { default } => Some(default.is_valid()),
            ParamKind::Int { .. } | ParamKind::Float { .. } | ParamKind::Bool { .. } | ParamKind::Choice { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Pane {
    /// Overlay on the price chart.
    Price,
    /// Plugin's own pane (shared by outputs with the same `pane_group`).
    Separate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OutputSpec {
    pub key: String,
    #[serde(default)]
    pub label: String,
    pub pane: Pane,
    #[serde(default)]
    pub pane_group: Option<String>,
    /// CSS colour hint(s); purely presentational.
    #[serde(default)]
    pub colors: Vec<String>,
    /// Optional line widths in CSS pixels (1..=MAX_LINE_WIDTH). Empty = renderer
    /// default; one value = whole series; for `segmented_lines` exactly
    /// `layers` values give per-layer widths. Presentational only.
    #[serde(default)]
    pub widths: Vec<u8>,
    /// Non-drawn metric: values are an ordinary `line` column shown only in
    /// readouts/legends with this output's label/pane. Requires `type: line`.
    #[serde(default)]
    pub readout_only: bool,
    #[serde(flatten, deserialize_with = "output_kind")]
    pub kind: OutputKind,
}

/// Decoding side of [`OutputSpec::kind`]: reads `preview` next to every output
/// type, so a promise on a type that cannot carry it is an error, not ignored.
#[derive(Deserialize)]
struct OutputKindWire {
    #[serde(default, deserialize_with = "known_preview")]
    preview: Option<Preview>,
    #[serde(flatten)]
    kind: OutputKind,
}

/// Hands a known preview to the `styled_line` it sits on; rejects it elsewhere.
fn output_kind<'de, D: serde::Deserializer<'de>>(d: D) -> Result<OutputKind, D::Error> {
    let OutputKindWire { preview: promised, mut kind } = OutputKindWire::deserialize(d)?;
    match (&mut kind, promised) {
        (OutputKind::StyledLine { preview, .. }, promised) => *preview = promised,
        (_, Some(_)) => return Err(serde::de::Error::custom("segment preview needs a styled_line output")),
        (_, None) => {}
    }
    Ok(kind)
}

/// Upper bound for [`OutputSpec::widths`] entries.
pub const MAX_LINE_WIDTH: u8 = 16;
/// Maximum [`OutputKind::Marker`] outputs per descriptor.
pub const MAX_MARKER_OUTPUTS: usize = 8;
/// Upper bound (percent) for [`OutputKind::Band`] `fill_opacity`.
pub const MAX_FILL_OPACITY: u8 = 100;
/// Upper bound (decimal places) for [`OutputKind::Readout`] `precision`.
pub const MAX_READOUT_PRECISION: u8 = 8;

/// Stroke pattern of a [`OutputKind::StyledLine`] or of both edges of a
/// [`OutputKind::Band`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// Author promise about the shape of a [`OutputKind::StyledLine`], letting the
/// host preview it while an anchor is placed or dragged.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Preview {
    /// The output is the straight segment between two distinct declared
    /// [`ParamKind::AnchorPoint`] parameters, linear in canonical bar time, on
    /// every bar from one to the other, both included. Either anchor may be the
    /// earlier one; on the same bar the one value is the price of `to`.
    /// At most one per descriptor.
    Segment { from: String, to: String },
}

/// Decoding side of [`Preview`]: tolerates kinds this SDK does not know, whose
/// members may have any type. Not a tagged enum, because that would also accept
/// a numeric `kind` as a variant index.
#[derive(Deserialize)]
struct PreviewWire {
    kind: String,
    from: Option<AnchorWire>,
    to: Option<AnchorWire>,
    /// Ignores other members. The `flatten` is what matters: it makes the derive
    /// accept maps only, where a plain struct also decodes from an array.
    #[serde(flatten)]
    _tail: serde::de::IgnoredAny,
}

/// A `from`/`to` member of any type, of which only a string is kept. Not a
/// `serde_json::Value`, because decoding one here only adds WASM size.
#[derive(Deserialize)]
#[serde(untagged)]
enum AnchorWire {
    Key(String),
    Other(serde::de::IgnoredAny),
}

/// An unknown kind is no preview; a malformed known kind is an error.
fn known_preview<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Preview>, D::Error> {
    use serde::de::Error;
    let anchor = |name: &'static str, value: Option<AnchorWire>| match value {
        Some(AnchorWire::Key(key)) => Ok(key),
        Some(AnchorWire::Other(_)) => Err(D::Error::custom(format_args!("segment preview `{name}` must be a string"))),
        None => Err(D::Error::missing_field(name)),
    };
    Ok(match Option::<PreviewWire>::deserialize(d)? {
        Some(PreviewWire { kind, from, to, .. }) if kind == "segment" => {
            Some(Preview::Segment { from: anchor("from", from)?, to: anchor("to", to)? })
        }
        _ => None,
    })
}

/// Fixed marker glyph of a [`OutputKind::Marker`]. Markers carry no text.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MarkerShape {
    Circle,
    Square,
    Diamond,
    ArrowUp,
    ArrowDown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutputKind {
    Line,
    Histogram,
    /// Filled band between `upper` and `lower`.
    DualRange,
    /// `layers` independent horizontal step lines. A `null` breaks a segment;
    /// `tail_marker` asks the renderer to label the last value of each layer.
    SegmentedLines {
        layers: u32,
        #[serde(default)]
        tail_marker: bool,
    },
    /// Price-level rows (not time-aligned) produced by `OP_BOOK` from an
    /// [`InputField::OrderBook`] input; drawn by the generic price-level panel.
    PriceLevels,
    /// Line with a stroke pattern; payload [`SeriesValues::Line`], a `null` is
    /// a gap. `widths[0]` is the stroke width.
    StyledLine {
        /// Absent = solid.
        #[serde(default)]
        style: StrokeStyle,
        /// Key of a declared [`ParamKind::Color`] parameter whose value
        /// replaces `colors[0]` when drawn. Never affects computed values.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_param: Option<String>,
        /// Price pane only. Absent or of an unknown kind = no promise.
        #[serde(default, deserialize_with = "known_preview", skip_serializing_if = "Option::is_none")]
        preview: Option<Preview>,
    },
    /// One continuously filled band with both edges stroked; payload
    /// [`SeriesValues::DualRange`], a `null` on either edge is a gap.
    /// `colors` are upper edge, lower edge, fill (fill falls back to the
    /// first); `widths[0]` is the stroke width of both edges.
    Band {
        /// Pattern of both edges. Absent = solid.
        #[serde(default)]
        style: StrokeStyle,
        /// Fill opacity in percent (0..=[`MAX_FILL_OPACITY`]); 0 = outline only.
        fill_opacity: u8,
        /// As in [`OutputKind::StyledLine`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_param: Option<String>,
    },
    /// One glyph at the value of each non-null bar; payload
    /// [`SeriesValues::Line`]. At most [`MAX_MARKER_OUTPUTS`] per descriptor;
    /// the renderer draws up to the 256 most recent visible points of each.
    Marker {
        shape: MarkerShape,
        /// As in [`OutputKind::StyledLine`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_param: Option<String>,
    },
    /// Value shown only as text and never drawn as a series, in either pane;
    /// payload [`SeriesValues::Line`]. Independent of the older
    /// [`OutputSpec::readout_only`], which stays limited to `line`.
    Readout {
        /// Decimal places shown (0..=[`MAX_READOUT_PRECISION`]).
        precision: u8,
    },
}

impl OutputKind {
    /// Colour parameter key referenced by this output, if any.
    pub fn color_param(&self) -> Option<&str> {
        match self {
            OutputKind::StyledLine { color_param, .. }
            | OutputKind::Band { color_param, .. }
            | OutputKind::Marker { color_param, .. } => color_param.as_deref(),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- params

/// Parameters after defaults/range validation against the descriptor.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParamValues(pub Map<String, Value>);

impl ParamValues {
    pub fn int(&self, k: &str) -> Option<i64> {
        self.0.get(k).and_then(Value::as_i64)
    }
    pub fn float(&self, k: &str) -> Option<f64> {
        self.0.get(k).and_then(Value::as_f64)
    }
    pub fn bool(&self, k: &str) -> Option<bool> {
        self.0.get(k).and_then(Value::as_bool)
    }
    pub fn choice(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(Value::as_str)
    }
    /// [`ParamKind::Time`] value in UTC epoch seconds; `None` if absent or invalid.
    pub fn time(&self, k: &str) -> Option<i64> {
        self.int(k).filter(|t| valid_time(*t))
    }
    /// [`ParamKind::Price`] value; `None` if absent or invalid.
    pub fn price(&self, k: &str) -> Option<f64> {
        self.float(k).filter(|p| valid_price(*p))
    }
    /// [`ParamKind::Color`] value, lowercase `#rrggbb` once resolved; `None` if
    /// absent or invalid.
    pub fn color(&self, k: &str) -> Option<&str> {
        self.choice(k).filter(|c| valid_color(c))
    }
    /// [`ParamKind::AnchorPoint`] value; `None` if absent or invalid.
    pub fn anchor_point(&self, k: &str) -> Option<AnchorPoint> {
        self.0.get(k).and_then(|v| anchor_object(v).ok()).filter(AnchorPoint::is_valid)
    }
}

/// Fill defaults and validate raw JSON parameters. Unknown keys are rejected.
pub fn resolve_params(desc: &Descriptor, raw: &[u8]) -> Result<ParamValues, PluginError> {
    let raw: Map<String, Value> = if raw.iter().all(u8::is_ascii_whitespace) {
        Map::new()
    } else {
        serde_json::from_slice(raw)
            .map_err(|e| PluginError::invalid_params(format!("params must be a JSON object: {e}")))?
    };
    for k in raw.keys() {
        if !desc.params.iter().any(|p| &p.key == k) {
            return Err(PluginError::invalid_params(format!("unknown parameter `{k}`")));
        }
    }
    let mut out = Map::new();
    for p in &desc.params {
        let v = raw.get(&p.key);
        let resolved = match &p.kind {
            ParamKind::Int { default, min, max } => {
                let x = match v {
                    None => *default,
                    Some(v) => v
                        .as_i64()
                        .ok_or_else(|| PluginError::invalid_params(format!("`{}` must be an integer", p.key)))?,
                };
                if x < *min || x > *max {
                    return Err(PluginError::invalid_params(format!("`{}` out of range [{min}, {max}]", p.key)));
                }
                Value::from(x)
            }
            ParamKind::Float { default, min, max } => {
                let x = match v {
                    None => *default,
                    Some(v) => v
                        .as_f64()
                        .ok_or_else(|| PluginError::invalid_params(format!("`{}` must be a number", p.key)))?,
                };
                if !x.is_finite() || x < *min || x > *max {
                    return Err(PluginError::invalid_params(format!("`{}` out of range [{min}, {max}]", p.key)));
                }
                Value::from(x)
            }
            ParamKind::Bool { default } => Value::from(match v {
                None => *default,
                Some(v) => {
                    v.as_bool().ok_or_else(|| PluginError::invalid_params(format!("`{}` must be a boolean", p.key)))?
                }
            }),
            ParamKind::Choice { default, options } => {
                let x = match v {
                    None => default.clone(),
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| PluginError::invalid_params(format!("`{}` must be a string", p.key)))?
                        .to_string(),
                };
                if !options.contains(&x) {
                    return Err(PluginError::invalid_params(format!("`{}` not an allowed option", p.key)));
                }
                Value::from(x)
            }
            ParamKind::Time { default } => {
                let x = match v {
                    None => *default,
                    Some(v) => v.as_i64().ok_or_else(|| {
                        PluginError::invalid_params(format!("`{}` must be integer UTC epoch seconds", p.key))
                    })?,
                };
                if !valid_time(x) {
                    return Err(PluginError::invalid_params(format!("`{}` out of range [0, {MAX_PARAM_TIME}]", p.key)));
                }
                Value::from(x)
            }
            ParamKind::Price { default } => {
                let x = match v {
                    None => *default,
                    Some(v) => v
                        .as_f64()
                        .ok_or_else(|| PluginError::invalid_params(format!("`{}` must be a number", p.key)))?,
                };
                if !valid_price(x) {
                    return Err(PluginError::invalid_params(format!("`{}` must be a positive finite price", p.key)));
                }
                Value::from(x)
            }
            ParamKind::Color { default } => {
                let x = match v {
                    None => default.as_str(),
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| PluginError::invalid_params(format!("`{}` must be a string", p.key)))?,
                };
                if !valid_color(x) {
                    return Err(PluginError::invalid_params(format!("`{}` must be a #RRGGBB color", p.key)));
                }
                Value::from(x.to_ascii_lowercase())
            }
            ParamKind::AnchorPoint { default } => {
                let x = match v {
                    None => *default,
                    Some(v) => anchor_object(v).map_err(|e| {
                        PluginError::invalid_params(format!("`{}` must be a {{time, price}} object: {e}", p.key))
                    })?,
                };
                if !x.is_valid() {
                    return Err(PluginError::invalid_params(format!(
                        "`{}` needs time in [0, {MAX_PARAM_TIME}] and a positive finite price",
                        p.key
                    )));
                }
                let mut point = Map::new();
                point.insert("time".into(), Value::from(x.time));
                point.insert("price".into(), Value::from(x.price));
                Value::Object(point)
            }
        };
        out.insert(p.key.clone(), resolved);
    }
    Ok(ParamValues(out))
}

// ---------------------------------------------------------------- input

/// Canonical OHLC + flow bar delivered to indicators. `time` is the canonical
/// CVD bar time exactly as stored and charted by the host: unix seconds of the
/// **last second of the bucket** (e.g. the 1m bucket [00:00, 01:00) has
/// `time` = 00:00:59). Indicators must treat it as an opaque, strictly
/// increasing key and never shift it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct InputBar {
    pub time: i64,
    pub po: f64,
    pub ph: f64,
    pub pl: f64,
    pub price_close: f64,
    pub apo: f64,
    pub aph: f64,
    pub apl: f64,
    pub apc: f64,
    /// Established cumulative CVD (quote units) from persistence; not recomputed.
    pub cvd_usdt: f64,
    pub ac: f64,
    pub delta_usdt: f64,
    pub ad: f64,
    pub bvb: f64,
    pub abvb: f64,
    pub svb: f64,
    pub asvb: f64,
    pub buy_volume_usdt: f64,
    pub agb: f64,
    pub sell_volume_usdt: f64,
    pub ags: f64,
    pub trades: u64,
}

impl InputBar {
    pub fn is_finite(&self) -> bool {
        [
            self.po,
            self.ph,
            self.pl,
            self.price_close,
            self.apo,
            self.aph,
            self.apl,
            self.apc,
            self.cvd_usdt,
            self.ac,
            self.delta_usdt,
            self.ad,
            self.bvb,
            self.abvb,
            self.svb,
            self.asvb,
            self.buy_volume_usdt,
            self.agb,
            self.sell_volume_usdt,
            self.ags,
        ]
        .iter()
        .all(|v| v.is_finite())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Per-source (single exchange/market) view.
    Source,
    /// Aggregate view across the market category.
    Aggregate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Scope {
    pub exchange: String,
    pub market: String,
    pub symbol: String,
    pub tf: String,
    pub mode: Mode,
}

/// Body of `OP_HISTORY`. `bars[..output_from]` is warm-up only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryRequest {
    pub scope: Scope,
    pub revision: u64,
    pub output_from: usize,
    pub bars: Vec<InputBar>,
    /// Boundary references covering every period of `bars[output_from..]`;
    /// present only for descriptors declaring `context.periods`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<Vec<PeriodBaseline>>,
}

/// Body of `OP_LIVE_INIT`: bounded warm-up window (oldest first).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LiveInit {
    pub scope: Scope,
    pub revision: u64,
    pub bars: Vec<InputBar>,
    /// As [`HistoryRequest::periods`], covering the output (last) bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<Vec<PeriodBaseline>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LiveOp {
    /// New bucket strictly after the last known bar.
    Append { bar: InputBar },
    /// Correction of an existing bucket (usually the forming bar). Replaces,
    /// never accumulates.
    Replace { bar: InputBar },
}

/// Body of `OP_LIVE_UPDATE`. `seq` must be exactly previous `seq + 1`
/// (`LiveInit` sets 0).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LiveUpdate {
    pub revision: u64,
    pub seq: u64,
    pub ops: Vec<LiveOp>,
    /// As [`HistoryRequest::periods`], covering the recomputed output bars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<Vec<PeriodBaseline>>,
}

// ---------------------------------------------------------------- output

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SeriesValues {
    Line { values: Vec<Option<f64>> },
    Histogram { values: Vec<Option<f64>> },
    DualRange { upper: Vec<Option<f64>>, lower: Vec<Option<f64>> },
    SegmentedLines { layers: Vec<Vec<Option<f64>>> },
}

/// Result of history / live operations. All columns are aligned to `times`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Output {
    pub times: Vec<i64>,
    pub series: BTreeMap<String, SeriesValues>,
}

fn check_col(key: &str, col: &[Option<f64>], n: usize) -> Result<(), PluginError> {
    if col.len() != n {
        return Err(PluginError::new(codes::INVALID_OUTPUT, format!("`{key}` has {} values, expected {n}", col.len())));
    }
    if col.iter().flatten().any(|v| !v.is_finite()) {
        return Err(PluginError::new(codes::INVALID_OUTPUT, format!("`{key}` contains non-finite value")));
    }
    Ok(())
}

impl Output {
    /// Strictly validate against the descriptor and the expected time axis.
    pub fn validate(&self, desc: &Descriptor, expected_times: Option<&[i64]>) -> Result<(), PluginError> {
        if let Some(t) = expected_times {
            if self.times.as_slice() != t {
                return Err(PluginError::new(codes::INVALID_OUTPUT, "output times do not match requested bars"));
            }
        }
        if self.times.windows(2).any(|w| w[0] >= w[1]) {
            return Err(PluginError::new(codes::INVALID_OUTPUT, "output times must be strictly increasing"));
        }
        let n = self.times.len();
        if self.series.len() != desc.outputs.len() {
            return Err(PluginError::new(codes::INVALID_OUTPUT, "output series set differs from descriptor"));
        }
        for spec in &desc.outputs {
            let v = self
                .series
                .get(&spec.key)
                .ok_or_else(|| PluginError::new(codes::INVALID_OUTPUT, format!("missing output `{}`", spec.key)))?;
            match (&spec.kind, v) {
                (
                    OutputKind::Line
                    | OutputKind::StyledLine { .. }
                    | OutputKind::Marker { .. }
                    | OutputKind::Readout { .. },
                    SeriesValues::Line { values },
                )
                | (OutputKind::Histogram, SeriesValues::Histogram { values }) => check_col(&spec.key, values, n)?,
                (OutputKind::DualRange | OutputKind::Band { .. }, SeriesValues::DualRange { upper, lower }) => {
                    check_col(&spec.key, upper, n)?;
                    check_col(&spec.key, lower, n)?;
                }
                (OutputKind::SegmentedLines { layers: want, .. }, SeriesValues::SegmentedLines { layers }) => {
                    if layers.len() != *want as usize {
                        return Err(PluginError::new(
                            codes::INVALID_OUTPUT,
                            format!("`{}` layer count mismatch", spec.key),
                        ));
                    }
                    for l in layers {
                        check_col(&spec.key, l, n)?;
                    }
                }
                _ => {
                    return Err(PluginError::new(
                        codes::INVALID_OUTPUT,
                        format!("`{}` kind differs from descriptor", spec.key),
                    ))
                }
            }
        }
        Ok(())
    }
}

impl Descriptor {
    /// Order-book descriptor: consumes [`InputField::OrderBook`] and is invoked
    /// only with `OP_BOOK` (and `OP_BOOK_UPDATE` if it declares
    /// `context.book_delta`), never with bar operations.
    pub fn is_book(&self) -> bool {
        self.inputs.contains(&InputField::OrderBook)
    }

    /// Time selected by the [`ContextSpec::since`] parameter, in UTC epoch
    /// seconds; `None` if undeclared or unset (0). Expects a validated
    /// descriptor and resolved `params`. Alignment and coverage are not checked.
    pub fn history_anchor(&self, params: &ParamValues) -> Option<i64> {
        let key = self.context.since.as_deref()?;
        params.time(key).or_else(|| params.anchor_point(key).map(|a| a.time)).filter(|t| *t > 0)
    }

    /// Structural validation performed by the host at load time.
    pub fn validate(&self) -> Result<(), PluginError> {
        let levels = self.outputs.iter().filter(|o| o.kind == OutputKind::PriceLevels).count();
        if self.is_book() {
            if self.inputs.len() != 1 || self.outputs.len() != 1 || levels != 1 || self.live {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "order_book descriptor needs one price_levels output, no bar inputs and live=false",
                ));
            }
        } else if levels != 0 {
            return Err(PluginError::new(codes::INCOMPATIBLE, "price_levels output requires the order_book input"));
        }
        let ok_id = !self.id.is_empty()
            && self.id.len() <= 64
            && self.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b));
        if !ok_id {
            return Err(PluginError::new(codes::INCOMPATIBLE, "invalid indicator id"));
        }
        if self.abi != crate::abi::ABI_VERSION {
            return Err(PluginError::new(codes::INCOMPATIBLE, "descriptor ABI version mismatch"));
        }
        if self.outputs.is_empty() || self.outputs.len() > 64 {
            return Err(PluginError::new(codes::INCOMPATIBLE, "descriptor must declare 1..=64 outputs"));
        }
        if self.outputs.iter().filter(|o| matches!(o.kind, OutputKind::Marker { .. })).count() > MAX_MARKER_OUTPUTS {
            return Err(PluginError::new(codes::INCOMPATIBLE, "descriptor must declare at most 8 marker outputs"));
        }
        let mut keys = std::collections::BTreeSet::new();
        let mut has_segment = false;
        for o in &self.outputs {
            if o.key.is_empty() || !keys.insert(o.key.as_str()) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "duplicate or empty output key"));
            }
            let layers_n = match o.kind {
                OutputKind::SegmentedLines { layers, .. } => layers as usize,
                _ => 1,
            };
            if !(o.widths.is_empty() || o.widths.len() == 1 || o.widths.len() == layers_n) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "widths must have 0, 1 or one-per-layer entries"));
            }
            if o.widths.iter().any(|w| *w == 0 || *w > MAX_LINE_WIDTH) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "widths must be within 1..=16"));
            }
            if o.readout_only && o.kind != OutputKind::Line {
                return Err(PluginError::new(codes::INCOMPATIBLE, "readout_only requires a line output"));
            }
            if let OutputKind::SegmentedLines { layers, .. } = o.kind {
                if layers == 0 || layers > 32 {
                    return Err(PluginError::new(codes::INCOMPATIBLE, "segmented_lines layers must be 1..=32"));
                }
            }
            if matches!(o.kind, OutputKind::Band { fill_opacity, .. } if fill_opacity > MAX_FILL_OPACITY) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "band fill_opacity must be 0..=100"));
            }
            if matches!(o.kind, OutputKind::Readout { precision } if precision > MAX_READOUT_PRECISION) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "readout precision must be 0..=8"));
            }
            // A book descriptor cannot declare a styled_line at all (checked above).
            if let OutputKind::StyledLine { preview: Some(Preview::Segment { from, to }), .. } = &o.kind {
                if has_segment {
                    return Err(PluginError::new(codes::INCOMPATIBLE, "at most one segment preview per descriptor"));
                }
                has_segment = true;
                let anchor = |key: &str| {
                    !key.is_empty()
                        && self.params.iter().any(|p| p.key == key && matches!(p.kind, ParamKind::AnchorPoint { .. }))
                };
                if o.pane != Pane::Price || from == to || !anchor(from) || !anchor(to) {
                    return Err(PluginError::new(
                        codes::INCOMPATIBLE,
                        "segment preview needs the price pane and two distinct anchor_point params",
                    ));
                }
            }
            if let Some(key) = o.kind.color_param() {
                if !self.params.iter().any(|p| p.key == key && matches!(p.kind, ParamKind::Color { .. })) {
                    return Err(PluginError::new(codes::INCOMPATIBLE, "color_param must name a declared color param"));
                }
            }
        }
        let mut pk = self.context.periods.clone();
        pk.sort();
        pk.dedup();
        if pk.len() != self.context.periods.len() || (!pk.is_empty() && self.is_book()) {
            return Err(PluginError::new(codes::INCOMPATIBLE, "duplicate periods or periods on a book descriptor"));
        }
        if self.context.max_bars() > MAX_CONTEXT_BARS {
            return Err(PluginError::new(codes::INCOMPATIBLE, "declared context exceeds host maximum"));
        }
        let mut bk = self.context.book.clone();
        bk.sort();
        bk.dedup();
        if bk.len() != self.context.book.len() || (!bk.is_empty() && !self.is_book()) {
            return Err(PluginError::new(
                codes::INCOMPATIBLE,
                "duplicate book metadata or book metadata on a bar descriptor",
            ));
        }
        if self.context.book_delta && !self.is_book() {
            return Err(PluginError::new(codes::INCOMPATIBLE, "book_delta requires the order_book input"));
        }
        if self.context.history_revision_invariant && self.is_book() {
            return Err(PluginError::new(
                codes::INCOMPATIBLE,
                "history_revision_invariant is not allowed on a book descriptor",
            ));
        }
        if let Some(key) = &self.context.since {
            if self.is_book()
                || self.live
                || !self.context.periods.is_empty()
                || self.context.history_revision_invariant
            {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "since requires a bar descriptor with live=false, no periods and no history_revision_invariant",
                ));
            }
            let declared = !key.is_empty()
                && self
                    .params
                    .iter()
                    .any(|p| &p.key == key && matches!(p.kind, ParamKind::Time { .. } | ParamKind::AnchorPoint { .. }));
            if !declared {
                return Err(PluginError::new(codes::INCOMPATIBLE, "since must name a time or anchor_point param"));
            }
        }
        if let Some(mode) = &self.context.fold {
            if mode.as_str() != "lines-v1" {
                return Err(PluginError::new(codes::INCOMPATIBLE, "fold must be \"lines-v1\" when present"));
            }
            if self.is_book() || self.live || !self.context.periods.is_empty() {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "fold requires a bar descriptor with live=false and no periods",
                ));
            }
            let mut time_params =
                self.params.iter().filter(|p| matches!(p.kind, ParamKind::Time { .. } | ParamKind::AnchorPoint { .. }));
            let anchored = match (self.context.since.as_deref(), time_params.next(), time_params.next()) {
                (Some(key), Some(p), None) => p.key == key && matches!(p.kind, ParamKind::AnchorPoint { .. }),
                _ => false,
            };
            if !anchored {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "fold requires since to name the only time or anchor_point param, which must be an anchor_point",
                ));
            }
            let lines_only = self.outputs.iter().all(|o| {
                !o.readout_only
                    && o.pane == Pane::Price
                    && matches!(o.kind, OutputKind::Line | OutputKind::StyledLine { preview: None, .. })
            });
            if !(1..=4).contains(&self.outputs.len()) || !lines_only {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "fold requires 1 to 4 visible price-pane line or styled_line outputs without preview",
                ));
            }
        }
        let mut pkeys = std::collections::BTreeSet::new();
        for p in &self.params {
            if !pkeys.insert(p.key.as_str()) {
                return Err(PluginError::new(codes::INCOMPATIBLE, "duplicate parameter key"));
            }
            match p.kind.chart_default_ok() {
                Some(_) if self.is_book() => {
                    return Err(PluginError::new(
                        codes::INCOMPATIBLE,
                        "time, price, color and anchor_point parameters require a bar descriptor",
                    ));
                }
                Some(false) => {
                    return Err(PluginError::new(codes::INCOMPATIBLE, "invalid chart parameter default"));
                }
                _ => {}
            }
        }
        for (key, by_opt) in &self.context.book_requires {
            let options = self.params.iter().find_map(|p| match &p.kind {
                ParamKind::Choice { options, .. } if &p.key == key => Some(options),
                _ => None,
            });
            let ok = options.is_some_and(|o| {
                by_opt
                    .iter()
                    .all(|(opt, f)| o.contains(opt) && !f.is_empty() && f.iter().all(|x| self.context.book.contains(x)))
            });
            if !ok {
                return Err(PluginError::new(
                    codes::INCOMPATIBLE,
                    "book_requires must name a choice option and declared context.book metadata",
                ));
            }
        }
        Ok(())
    }

    /// Instrument metadata the resolved parameters need (sorted, deduped).
    pub fn book_requirements(&self, params: &ParamValues) -> Vec<BookMetaField> {
        let mut out = Vec::new();
        for (key, by_opt) in &self.context.book_requires {
            if let Some(f) = params.choice(key).and_then(|o| by_opt.get(o)) {
                out.extend(f.iter().copied());
            }
        }
        out.sort();
        out.dedup();
        out
    }
}
