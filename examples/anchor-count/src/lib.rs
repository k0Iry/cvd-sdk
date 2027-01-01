//! PUBLIC generic count-from-anchor fixture (no private algorithm).
//! value[i] = 1-based position of bar i counted from the bar whose time equals
//! `start`. Null before the anchor, from the first gap onward, past `LIMIT`
//! bars, and everywhere when the anchor is not in the input window.
//!
//! `LIMIT` is the declared warm-up plus the output bar itself, so a fully
//! warmed page yields the same values wherever the page starts.
use cvd_indicator_sdk::*;

pub const CONTEXT: u32 = 64;
/// Largest count, anchor bar included.
pub const LIMIT: usize = CONTEXT as usize + 1;

pub struct AnchorCount {
    start: i64,
}

impl Indicator for AnchorCount {
    type Domain = Bars;

    fn descriptor() -> Descriptor {
        Descriptor {
            id: "fixture.anchor_count".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            name: "Anchor count fixture".into(),
            description: "public test fixture: contiguous bars counted from an exact anchor".into(),
            abi: abi::ABI_VERSION,
            context: ContextSpec { bars: CONTEXT, ..Default::default() },
            params: vec![ParamSpec {
                key: "start".into(),
                label: "Start".into(),
                // 0 means "not picked yet": every value is null.
                kind: ParamKind::Time { default: 0 },
            }],
            inputs: vec![InputField::Price],
            outputs: vec![OutputSpec {
                key: "count".into(),
                label: "Count".into(),
                pane: Pane::Separate,
                pane_group: None,
                colors: vec![],
                widths: vec![],
                readout_only: false,
                kind: OutputKind::Line,
            }],
            live: false,
        }
    }

    fn new(params: &ParamValues) -> Result<Self, PluginError> {
        Ok(Self { start: params.time("start").unwrap_or(0) })
    }

    fn compute(&mut self, input: BarsInput<'_>) -> Result<SeriesSet, PluginError> {
        // The span indexes `input.bars`, warm-up included, not the output rows.
        let span = input.anchor_span(self.start, LIMIT).range;
        let values = (input.output_from..input.bars.len())
            .map(|i| span.contains(&i).then(|| (i - span.start + 1) as f64))
            .collect();
        Ok(SeriesSet::from([("count".to_owned(), SeriesValues::Line { values })]))
    }
}

export_indicator!(Bars: AnchorCount);

#[cfg(test)]
mod tests {
    use super::*;
    use cvd_indicator_sdk::author::Instance;

    fn instance(start: i64) -> Instance<AnchorCount> {
        Instance::create(format!(r#"{{"start":{start}}}"#).as_bytes()).unwrap()
    }

    fn minutes(range: std::ops::RangeInclusive<i64>) -> Vec<i64> {
        range.map(|minute| minute * 60).collect()
    }

    fn counts(range: std::ops::RangeInclusive<u32>) -> Vec<Option<f64>> {
        range.map(|n| Some(f64::from(n))).collect()
    }

    fn page(
        plugin: &mut Instance<AnchorCount>,
        tf: &str,
        revision: u64,
        output_from: usize,
        times: &[i64],
    ) -> Vec<Option<f64>> {
        let request = HistoryRequest {
            scope: Scope {
                exchange: "test".into(),
                market: "spot".into(),
                symbol: "BTC".into(),
                tf: tf.into(),
                mode: Mode::Source,
            },
            revision,
            output_from,
            bars: times.iter().map(|&time| InputBar { time, ..Default::default() }).collect(),
            periods: None,
        };
        let out = plugin.history(&request).unwrap();
        match &out.series["count"] {
            SeriesValues::Line { values } => values.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn run(start: i64, output_from: usize, times: &[i64]) -> Vec<Option<f64>> {
        page(&mut instance(start), "1m", 1, output_from, times)
    }

    #[test]
    fn counts_from_the_anchor_through_warmup() {
        let times = minutes(1..=6);
        assert_eq!(run(120, 0, &times), [vec![None], counts(1..=5)].concat());
        // The anchor sits in warm-up; only requested rows are returned.
        assert_eq!(run(120, 3, &times), counts(3..=5));
    }

    #[test]
    fn an_unset_or_absent_anchor_is_never_snapped() {
        let times = minutes(1..=6);
        for start in [0, 30, 150, 420] {
            assert_eq!(run(start, 0, &times), vec![None; 6], "start {start}");
        }
        // A 1m close absent from the 5m window is not projected onto it.
        let five = [300, 600, 900];
        assert_eq!(page(&mut instance(600), "5m", 1, 0, &five), [None, Some(1.0), Some(2.0)]);
        assert_eq!(page(&mut instance(660), "5m", 1, 0, &five), [None; 3]);
    }

    #[test]
    fn dropping_and_restoring_the_oldest_bars_keeps_the_anchor_fixed() {
        let mut plugin = instance(180);
        let full = [vec![None; 2], counts(1..=6)].concat();
        assert_eq!(page(&mut plugin, "1m", 1, 0, &minutes(1..=8)), full);
        assert_eq!(page(&mut plugin, "1m", 1, 0, &minutes(3..=8)), counts(1..=6));
        // The anchor left the window: no restart at the new first bar.
        assert_eq!(page(&mut plugin, "1m", 1, 0, &minutes(4..=8)), vec![None; 5]);
        assert_eq!(page(&mut plugin, "1m", 1, 0, &minutes(1..=8)), full);
    }

    #[test]
    fn a_gap_ends_the_count_for_good() {
        let times = [60, 120, 240, 300];
        assert_eq!(run(120, 0, &times), [None, Some(1.0), None, None]);
        // A gap before the anchor is irrelevant.
        assert_eq!(run(240, 0, &times), [None, None, Some(1.0), Some(2.0)]);
    }

    #[test]
    fn the_cap_is_inclusive() {
        assert_eq!(run(60, 0, &minutes(1..=65)), counts(1..=65));
        assert_eq!(run(60, 0, &minutes(1..=70)), [counts(1..=65), vec![None; 5]].concat());
    }

    #[test]
    fn values_depend_on_neither_page_origin_nor_later_bars() {
        let times = minutes(1..=140);
        let warmup = CONTEXT as usize;
        let mut plugin = instance(50 * 60);
        let full = page(&mut plugin, "1m", 1, 0, &times);
        for from in warmup..times.len() {
            let warmed = page(&mut plugin, "1m", 1, warmup, &times[from - warmup..]);
            assert_eq!(warmed, full[from..], "page from {from}");
        }
        for end in 1..=times.len() {
            assert_eq!(page(&mut plugin, "1m", 1, 0, &times[..end]), full[..end], "end {end}");
        }
    }

    #[test]
    fn each_revision_is_counted_from_its_own_bars() {
        let mut plugin = instance(60);
        assert_eq!(page(&mut plugin, "1m", 1, 0, &[60, 120, 240]), [Some(1.0), Some(2.0), None]);
        // The missing bar is backfilled, then removed again.
        assert_eq!(page(&mut plugin, "1m", 2, 0, &[60, 120, 180, 240]), counts(1..=4));
        assert_eq!(page(&mut plugin, "1m", 3, 0, &[60, 120, 240]), [Some(1.0), Some(2.0), None]);
    }
}
