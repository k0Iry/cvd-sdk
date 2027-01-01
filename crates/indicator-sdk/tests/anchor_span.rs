//! `BarsInput::anchor_span`: exact anchor, proven cadence, explicit stop reason.

use cvd_indicator_sdk::{
    AnchorSpan, AnchorStop, BarsInput, ComputeContext, ComputePhase, InputBar, Mode, ParamValues, Scope,
};
use std::ops::Range;

/// Every `output_from` must yield the same input-relative span.
#[track_caller]
fn span(tf: &str, times: &[i64], start: i64, limit: usize) -> AnchorSpan {
    let scope = Scope {
        exchange: "binance".into(),
        market: "spot".into(),
        symbol: "BTCUSDT".into(),
        tf: tf.into(),
        mode: Mode::Source,
    };
    let params = ParamValues::default();
    let ctx = ComputeContext {
        scope: &scope,
        revision: 1,
        params: &params,
        context_bars: 64,
        phase: ComputePhase::History,
        periods: &[],
    };
    let bars: Vec<InputBar> = times.iter().map(|&time| InputBar { time, ..Default::default() }).collect();
    let at = |output_from| BarsInput { ctx: &ctx, bars: &bars, output_from }.anchor_span(start, limit);
    let first = at(0);
    for from in 1..=bars.len() {
        assert_eq!(at(from), first, "output_from={from}");
    }
    first
}

#[track_caller]
fn check(tf: &str, times: &[i64], start: i64, limit: usize, range: Range<usize>, stop: Option<AnchorStop>) {
    assert_eq!(span(tf, times, start, limit), AnchorSpan { range, stop });
}

#[test]
fn missing_anchor_reasons_follow_documented_order() {
    let t = [120, 180, 300];
    check("2h", &[], 0, 0, 0..0, Some(AnchorStop::Unset));
    check("1m", &t, i64::MIN, 9, 0..0, Some(AnchorStop::Unset));
    check("2h", &[], 60, 0, 0..0, Some(AnchorStop::Empty));
    check("2h", &t, 60, 0, 0..0, Some(AnchorStop::UnsupportedTimeframe));
    check("2h", &t, 180, 9, 0..0, Some(AnchorStop::UnsupportedTimeframe));
    check("1m", &t, 119, 0, 0..0, Some(AnchorStop::NotInWindow));
    check("1m", &t, 301, 0, 0..0, Some(AnchorStop::AfterWindow));
    check("1m", &t, 240, 0, 0..0, Some(AnchorStop::Gap)); // absent row
    check("1m", &t, 181, 9, 0..0, Some(AnchorStop::Gap)); // never snapped
}

#[test]
fn cadence_and_limit_boundaries() {
    // Gaps at 60->240 (before the anchor) and 360->480 (after it).
    let t = [60, 240, 300, 360, 480, 540];
    check("1m", &t, 240, 9, 1..4, Some(AnchorStop::Gap)); // no resume after a gap
    check("1m", &t, 240, 4, 1..4, Some(AnchorStop::Gap)); // gap before the cap
    check("1m", &t, 240, 3, 1..4, Some(AnchorStop::OverCap)); // cap checked before cadence
    check("1m", &t, 240, 2, 1..3, Some(AnchorStop::OverCap));
    check("1m", &t, 300, 0, 2..2, Some(AnchorStop::OverCap));
    check("1m", &t, 480, 2, 4..6, None); // exact limit, no next row
    check("1m", &t, 480, 1, 4..5, Some(AnchorStop::OverCap));
    check("1m", &t, 540, 1, 5..6, None);
    check("1m", &t, 540, 0, 5..5, Some(AnchorStop::OverCap));
    // Endpoints look regular, but the actual rows do not.
    check("1m", &[60, 130, 180], 60, 9, 0..1, Some(AnchorStop::Gap));
}

#[test]
fn every_timeframe_uses_its_own_step_without_epoch_alignment() {
    for (tf, step) in [("1m", 60), ("5m", 300), ("15m", 900), ("30m", 1800), ("1h", 3600)] {
        let t = [7, 7 + step, 7 + 2 * step, 7 + 3 * step];
        check(tf, &t, 7 + step, 3, 1..4, None);
        check(tf, &[7, 7 + step - 1], 7, 9, 0..1, Some(AnchorStop::Gap));
        check(tf, &[7, 7 + step + 1], 7, 9, 0..1, Some(AnchorStop::Gap));
    }
    // An anchor valid on 1m is not projected onto another timeframe.
    check("5m", &[60, 120, 180], 120, 9, 1..2, Some(AnchorStop::Gap));
}

#[test]
fn extreme_times_and_limits_do_not_overflow() {
    const MAX: i64 = i64::MAX;
    check("1m", &[MAX - 120, MAX - 60, MAX], MAX - 60, usize::MAX, 1..3, None);
    check("1h", &[MAX], MAX, 1, 0..1, None);
    check("1h", &[1, MAX], 1, usize::MAX, 0..1, Some(AnchorStop::Gap));
    check("1h", &[1, 3601], MAX, usize::MAX, 0..0, Some(AnchorStop::AfterWindow));
}
