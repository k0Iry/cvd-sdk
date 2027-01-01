//! Exact-anchor spans over the input rows of one bar request.

use std::ops::Range;

use crate::{tf_seconds, BarsInput};

/// Why an [`AnchorSpan`] is empty or ends before the last input row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnchorStop {
    /// `start <= 0`: no anchor selected.
    Unset,
    /// The request has no input rows.
    Empty,
    /// The scope timeframe has no known bar length.
    UnsupportedTimeframe,
    /// The anchor precedes the first input row. It may exist in older history;
    /// this request cannot tell.
    NotInWindow,
    /// The anchor is later than the last input row.
    AfterWindow,
    /// The anchor row is absent inside the input (empty range), or a row after
    /// the anchor is missing (range ends before the gap).
    Gap,
    /// More input rows follow, but `limit` rows were already admitted.
    OverCap,
}

/// Continuous input rows starting exactly at an anchor.
///
/// `range` indexes [`BarsInput::bars`], warm-up rows included. It is not
/// relative to `output_from` and is valid for this request only: never cache it
/// across revisions, scopes or pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorSpan {
    /// Proven rows; `0..0` when the anchor row was not found.
    pub range: Range<usize>,
    /// `None` when the span reaches the last input row. That says nothing about
    /// rows missing after the input. With [`AnchorStop::Gap`] or
    /// [`AnchorStop::OverCap`], rows already in `range` remain valid.
    pub stop: Option<AnchorStop>,
}

impl AnchorSpan {
    fn missing(stop: AnchorStop) -> Self {
        Self { range: 0..0, stop: Some(stop) }
    }
}

impl BarsInput<'_> {
    /// Returns up to `limit` consecutive rows from the bar whose time is exactly
    /// `start`, the anchor row included.
    ///
    /// The anchor is never snapped to a nearby bar, so a time picked on one
    /// timeframe may not resolve on another. Rows after the first gap are never
    /// admitted, and gaps before the anchor are ignored. To reach an anchor
    /// `limit - 1` bars before the first output row, declare at least that much
    /// warm-up context.
    pub fn anchor_span(&self, start: i64, limit: usize) -> AnchorSpan {
        let bars = self.bars;
        if start <= 0 {
            return AnchorSpan::missing(AnchorStop::Unset);
        }
        let (Some(first), Some(last)) = (bars.first(), bars.last()) else {
            return AnchorSpan::missing(AnchorStop::Empty);
        };
        let Some(step) = tf_seconds(&self.ctx.scope.tf) else {
            return AnchorSpan::missing(AnchorStop::UnsupportedTimeframe);
        };
        if start < first.time {
            return AnchorSpan::missing(AnchorStop::NotInWindow);
        }
        if start > last.time {
            return AnchorSpan::missing(AnchorStop::AfterWindow);
        }
        let Ok(from) = bars.binary_search_by_key(&start, |bar| bar.time) else {
            return AnchorSpan::missing(AnchorStop::Gap);
        };

        let mut end = from;
        let mut stop = None;
        while end < bars.len() {
            // The cap wins over cadence: the first row past it is not inspected.
            if end - from == limit {
                stop = Some(AnchorStop::OverCap);
                break;
            }
            if end > from && bars[end].time.checked_sub(bars[end - 1].time) != Some(step) {
                stop = Some(AnchorStop::Gap);
                break;
            }
            end += 1;
        }
        AnchorSpan { range: from..end, stop }
    }
}
