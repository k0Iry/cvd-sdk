//! PUBLIC generic fold fixture (no private algorithm).
//! An order-sensitive running f64 sum of a scalar, counted from the bar whose
//! time equals `start`. Every 17th input is null; otherwise every 13th is -0.0;
//! otherwise the value is the sum so far.
//!
//! History and fold share `Acc::step`, so a fold resumed from any prefix is
//! bit-identical to one uninterrupted pass.
use cvd_indicator_sdk::fold::Fold;
use cvd_indicator_sdk::*;

pub const CONTEXT: u32 = 8192;
/// Largest History span, anchor bar included.
pub const LIMIT: usize = CONTEXT as usize + 1;

/// Version byte, count (u64 LE), sum (f64 bits LE).
pub const STATE_LEN: usize = 17;
const STATE_VERSION: u8 = 1;

#[derive(Default)]
struct Acc {
    count: u64,
    sum: f64,
}

impl Acc {
    fn step(&mut self, value: f64) -> Result<Option<f64>, PluginError> {
        self.count = self.count.checked_add(1).ok_or_else(|| PluginError::compute("fold count overflow"))?;
        self.sum += value;
        if !self.sum.is_finite() {
            return Err(PluginError::compute("fold sum is not finite"));
        }
        Ok(if self.count.is_multiple_of(17) {
            None
        } else if self.count.is_multiple_of(13) {
            Some(-0.0)
        } else {
            Some(self.sum)
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(STATE_LEN);
        out.push(STATE_VERSION);
        out.extend_from_slice(&self.count.to_le_bytes());
        out.extend_from_slice(&self.sum.to_bits().to_le_bytes());
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self, PluginError> {
        if bytes.len() != STATE_LEN || bytes[0] != STATE_VERSION {
            return Err(PluginError::invalid_input("malformed fold state"));
        }
        let mut count = [0u8; 8];
        let mut sum = [0u8; 8];
        count.copy_from_slice(&bytes[1..9]);
        sum.copy_from_slice(&bytes[9..STATE_LEN]);
        let acc = Self { count: u64::from_le_bytes(count), sum: f64::from_bits(u64::from_le_bytes(sum)) };
        // A state always follows at least one folded bar.
        if acc.count == 0 || !acc.sum.is_finite() {
            return Err(PluginError::invalid_input("malformed fold state"));
        }
        Ok(acc)
    }
}

fn trace(values: Vec<Option<f64>>) -> SeriesSet {
    SeriesSet::from([("trace".to_owned(), SeriesValues::Line { values })])
}

pub struct FoldLines {
    start: i64,
}

impl Indicator for FoldLines {
    type Domain = Bars;

    fn descriptor() -> Descriptor {
        Descriptor {
            id: "fixture.fold_lines".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            name: "Fold lines fixture".into(),
            description: "public test fixture: resumable running sum from an exact anchor".into(),
            abi: abi::ABI_VERSION,
            context: ContextSpec {
                bars: CONTEXT,
                since: Some("start".into()),
                fold: Some("lines-v1".into()),
                ..Default::default()
            },
            params: vec![ParamSpec {
                key: "start".into(),
                label: "Start".into(),
                // Time 0 means "not picked yet": every value is null.
                kind: ParamKind::AnchorPoint { default: AnchorPoint { time: 0, price: 1.0 } },
            }],
            inputs: vec![InputField::Price],
            outputs: vec![OutputSpec {
                key: "trace".into(),
                label: "Trace".into(),
                pane: Pane::Price,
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
        Ok(Self { start: params.anchor_point("start").map(|a| a.time).unwrap_or(0) })
    }

    fn compute(&mut self, input: BarsInput<'_>) -> Result<SeriesSet, PluginError> {
        // The span indexes `input.bars`, warm-up included, not the output rows.
        let span = input.anchor_span(self.start, LIMIT).range;
        let mut values = vec![None; input.bars.len().saturating_sub(input.output_from)];
        let mut acc = Acc::default();
        for (i, bar) in input.bars.iter().enumerate().take(span.end).skip(span.start) {
            let value = acc.step(bar.price_close)?;
            if let Some(row) = i.checked_sub(input.output_from) {
                values[row] = value;
            }
        }
        Ok(trace(values))
    }
}

impl Fold for FoldLines {
    /// The adapter has already validated the grid, anchor and prefix end.
    fn fold(
        &self,
        _scope: &Scope,
        bars: &[InputBar],
        state: Option<&[u8]>,
    ) -> Result<(SeriesSet, Vec<u8>), PluginError> {
        let mut acc = match state {
            Some(bytes) => Acc::decode(bytes)?,
            None => Acc::default(),
        };
        let values = bars.iter().map(|bar| acc.step(bar.price_close)).collect::<Result<Vec<_>, _>>()?;
        Ok((trace(values), acc.encode()))
    }
}

// Exports every operation, History included, through `FoldGlue`.
export_fold!(FoldLines);
