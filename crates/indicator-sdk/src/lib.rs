//! CVD indicator SDK (`cvd-wasm` v1).
//!
//! * [`plugin`] — the [`Indicator`] trait (domains [`Bars`] and [`Book`]) and
//!   [`export_indicator!`].
//! * [`abi`] — wire constants (statuses, operation codes).
//! * [`model`] — typed descriptors, canonical input bars and outputs.
//! * [`author`] — bar runtime (history/live windows, output validation).
//! * [`anchor`] — exact-anchor spans over bar input rows.
//! * [`book`] — order-book snapshot/delta/price-level contract.
//! * [`fold`] — resumable prefix-fold contract and `export_fold!`.
//! * [`wasm`] — the shared `cvd-wasm` v1 runtime for every domain.
//!
//! See `docs/plugin-api-v1.md` for the normative contract.

pub mod abi;
pub mod anchor;
pub mod author;
/// Live order-book plugin contract (`OP_BOOK`, opt-in `OP_BOOK_UPDATE`).
pub mod book;
/// Resumable prefix-fold plugin contract (opt-in `OP_FOLD`).
pub mod fold;
pub mod live_window;
pub mod model;
pub mod plugin;
/// Standalone browser WASM ABI (`cvd-wasm` v1) glue.
pub mod wasm;

pub use anchor::{AnchorSpan, AnchorStop};
pub use author::{ComputeContext, ComputePhase, SeriesSet};
pub use book::{BookDelta, BookSnapshot, PriceLevelRow, PriceLevels};
pub use model::*;
pub use plugin::{Bars, BarsInput, Book, Domain, Indicator};

/// SDK crate version, informational only (compatibility is decided by the
/// `cvd-wasm` ABI version).
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");
