//! Native conformance checks for the fold operation, driven through raw JSON.

use cvd_indicator_sdk::{abi, fold};
use fold_lines::FoldLines;

type Glue = fold::FoldGlue<FoldLines>;

const PARAMS: &str = r#"{"start":{"time":59,"price":1}}"#;
const ANCHOR: i64 = 59;
const STEP: i64 = 60;

fn close(index: i64) -> i64 {
    ANCHOR + STEP * index
}

fn bar(time: i64, price: &str) -> String {
    format!(
        r#"{{"time":{time},"po":{price},"ph":{price},"pl":{price},"price_close":{price},"apo":{price},"aph":{price},"apl":{price},"apc":{price},"cvd_usdt":0,"ac":0,"delta_usdt":0,"ad":0,"bvb":0,"abvb":0,"svb":0,"asvb":0,"buy_volume_usdt":0,"agb":0,"sell_volume_usdt":0,"ags":0,"trades":0}}"#
    )
}

fn bars(from: i64, to: i64) -> String {
    (from..to).map(|i| bar(close(i), &format!("{}.1", i % 7 + 1))).collect::<Vec<_>>().join(",")
}

fn request(revision: u64, anchor: i64, through: i64, state: Option<&str>, rows: &str) -> String {
    let state = state.map_or_else(|| "null".to_owned(), |s| format!("\"{s}\""));
    format!(
        r#"{{"scope":{{"exchange":"binance","market":"spot","symbol":"BTCUSDT","tf":"1m","mode":"source"}},"revision":{revision},"anchor":{anchor},"through":{through},"state":{state},"bars":[{rows}]}}"#
    )
}

fn initial(revision: u64, count: i64) -> String {
    request(revision, ANCHOR, 0, None, &bars(0, count))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().flat_map(|b| [b >> 4, b & 15]).map(|n| char::from_digit(u32::from(n), 16).unwrap()).collect()
}

fn create(glue: &mut Glue, params: &str) -> i32 {
    glue.create(params.as_bytes())
}

fn invoke(glue: &mut Glue, raw: &str) -> Option<Vec<u8>> {
    (glue.invoke(abi::OP_FOLD, raw.as_bytes()) == abi::STATUS_OK).then(|| glue.result().to_vec())
}

fn run(raw: &str) -> Option<Vec<u8>> {
    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    invoke(&mut glue, raw)
}

fn state_of(bytes: &[u8]) -> Vec<u8> {
    fold::decode_result(bytes).unwrap().1
}

/// Decodes the only trace, keeping exact float bits.
fn values(bytes: &[u8]) -> Vec<Option<u64>> {
    let output = fold::decode_result(bytes).unwrap().0;
    let cvd_indicator_sdk::SeriesValues::Line { values } = &output.series["trace"] else {
        panic!("trace is not a line");
    };
    values.iter().map(|v| v.map(f64::to_bits)).collect()
}

#[test]
fn split_matches_whole() {
    let whole = run(&initial(1, 64)).unwrap();
    let expected = values(&whole);
    assert_eq!(expected.len(), 64);
    assert!(expected.contains(&None));
    assert!(expected.contains(&Some((-0.0_f64).to_bits())));

    for cuts in [vec![1, 64], vec![12, 13, 64], vec![16, 17, 64], vec![30, 51, 64]] {
        let mut from = 0;
        let mut state: Option<String> = None;
        let mut joined = Vec::new();
        for to in cuts {
            let through = if from == 0 { 0 } else { close(from - 1) };
            let raw = request(1, ANCHOR, through, state.as_deref(), &bars(from, to));
            let bytes = run(&raw).unwrap();
            joined.extend(values(&bytes));
            state = Some(hex(&state_of(&bytes)));
            from = to;
        }
        assert_eq!(joined, expected);
        assert_eq!(state.unwrap(), hex(&state_of(&whole)));
    }
}

#[test]
fn repeat_is_identical_and_revision_is_not_folded() {
    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    let first = invoke(&mut glue, &initial(1, 40)).unwrap();
    let again = invoke(&mut glue, &initial(1, 40)).unwrap();
    assert_eq!(first, again);

    let changed = invoke(&mut glue, &initial(2, 40)).unwrap();
    assert_eq!(values(&first), values(&changed));
    assert_eq!(state_of(&first), state_of(&changed));
}

#[test]
fn lifecycle() {
    let raw = initial(1, 2);
    let mut glue = Glue::new();
    assert!(invoke(&mut glue, &raw).is_none());

    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    assert!(invoke(&mut glue, &raw).is_some());
    assert_ne!(glue.invoke(u32::MAX, raw.as_bytes()), abi::STATUS_OK);

    glue.destroy();
    assert!(invoke(&mut glue, &raw).is_none());

    let mut bad = Glue::new();
    assert_ne!(create(&mut bad, "{"), abi::STATUS_OK);
}

#[test]
fn anchor_must_match_params() {
    let raw = request(1, close(1), 0, None, &bars(1, 4));
    assert!(fold::decode_request(raw.as_bytes()).is_ok());
    assert!(run(&raw).is_none());
}

#[test]
fn rejects_bad_grid_and_row_counts() {
    let off_grid = bar(ANCHOR + 1, "1.1");
    for raw in [
        request(1, ANCHOR, 0, None, &off_grid),
        request(1, ANCHOR, 0, None, &bars(1, 3)),
        request(1, ANCHOR, 0, None, ""),
        request(1, ANCHOR, close(0), Some("00"), &bars(2, 4)),
        request(1, ANCHOR, close(0), None, &bars(1, 3)),
        request(1, ANCHOR, 0, Some("00"), &bars(0, 2)),
        initial(1, 1025),
        // Anchor and first close agree with each other but are both off grid.
        request(1, close(0) + 1, 0, None, &bars(0, 1).replace(&close(0).to_string(), &(close(0) + 1).to_string())),
    ] {
        assert!(fold::decode_request(raw.as_bytes()).is_err());
        assert!(run(&raw).is_none());
    }
    assert_eq!(values(&run(&initial(1, 1024)).unwrap()).len(), 1024);
}

#[test]
fn rejects_invalid_state() {
    let next = |state: &str| request(1, ANCHOR, close(0), Some(state), &bars(1, 3));
    for state in ["", "0", "zz", "AB"] {
        let raw = next(state);
        assert!(fold::decode_request(raw.as_bytes()).is_err());
        assert!(run(&raw).is_none());
    }

    // Well-formed on the wire, but not this module's schema.
    let foreign = next("00");
    assert!(fold::decode_request(foreign.as_bytes()).is_ok());
    assert!(run(&foreign).is_none());
}

#[test]
fn state_size_limits() {
    let request_with = |size: usize| request(1, ANCHOR, close(0), Some(&"ab".repeat(size)), &bars(1, 2));
    let decoded = fold::decode_request(request_with(4096).as_bytes()).unwrap();
    assert_eq!(decoded.state.unwrap(), vec![0xab; 4096]);
    assert!(fold::decode_request(request_with(4097).as_bytes()).is_err());

    let bytes = run(&initial(1, 2)).unwrap();
    let output = || fold::decode_result(&bytes).unwrap().0;
    let largest = fold::encode_result(output(), vec![0xff; 4096]).unwrap();
    assert!(largest.len() <= fold::MAX_FOLD_OUTPUT);
    assert_eq!(state_of(&largest), vec![0xff; 4096]);
    assert!(fold::encode_result(output(), vec![0xff; 4097]).is_err());
    assert!(fold::encode_result(output(), Vec::new()).is_err());
}

#[test]
fn result_wire_is_canonical() {
    let bytes = run(&initial(1, 20)).unwrap();
    let (output, state) = fold::decode_result(&bytes).unwrap();
    let digits = hex(&state);
    assert_eq!(fold::encode_result(output, state).unwrap(), bytes);

    let text = String::from_utf8(bytes).unwrap();
    let code = u32::from(digits.as_bytes()[0]);
    let rest = &digits[1..];
    let plain = format!(r#""state":"{digits}""#);
    let escaped = text.replace(&plain, &format!(r#""state":"\u{code:04x}{rest}""#));
    assert_ne!(escaped, text);
    assert!(fold::decode_result(escaped.as_bytes()).is_err());
    assert!(fold::decode_result(format!("{text} ").as_bytes()).is_err());
}

/// Comma-separated consecutive bars, all priced 1.
fn ones(from: i64, to: i64) -> String {
    (from..to).map(|i| bar(close(i), "1")).collect::<Vec<_>>().join(",")
}

fn times_of(bytes: &[u8]) -> Vec<i64> {
    fold::decode_result(bytes).unwrap().0.times
}

/// Runs the real `OP_HISTORY` and wraps its untouched output bytes in a fold
/// result with a dummy state, solely so the shared helpers can decode them.
fn history(output_from: usize, rows: &str) -> Vec<u8> {
    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    let raw = format!(
        r#"{{"scope":{{"exchange":"binance","market":"spot","symbol":"BTCUSDT","tf":"1m","mode":"source"}},"revision":1,"output_from":{output_from},"bars":[{rows}]}}"#
    );
    assert_eq!(glue.invoke(abi::OP_HISTORY, raw.as_bytes()), abi::STATUS_OK);
    let output = std::str::from_utf8(glue.result()).unwrap();
    format!(r#"{{"output":{output},"state":"00"}}"#).into_bytes()
}

/// Folds bars priced 1 in chunks ending before each cut. Returns the joined
/// times, the joined value bits and the last state.
fn fold_ones(cuts: &[i64]) -> (Vec<i64>, Vec<Option<u64>>, String) {
    let (mut from, mut through, mut state) = (0, 0, None::<String>);
    let (mut times, mut joined) = (Vec::new(), Vec::new());
    for &to in cuts {
        let bytes = run(&request(1, ANCHOR, through, state.as_deref(), &ones(from, to))).unwrap();
        times.extend(times_of(&bytes));
        joined.extend(values(&bytes));
        state = Some(hex(&state_of(&bytes)));
        (from, through) = (to, close(to - 1));
    }
    (times, joined, state.unwrap())
}

/// 8195 bars in chunks of at most `MAX_FOLD_ROWS`.
const FULL_CHUNKS: [i64; 9] = [1024, 2048, 3072, 4096, 5120, 6144, 7168, 8192, 8195];

#[test]
fn forming_row_is_reevaluated_from_the_sealed_state() {
    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    let mut step = |through: i64, state: Option<&str>, rows: &str| {
        let bytes = invoke(&mut glue, &request(1, ANCHOR, through, state, rows)).unwrap();
        (values(&bytes), hex(&state_of(&bytes)))
    };
    let one = |value: f64| vec![Some(value.to_bits())];

    let (first, sealed) = step(0, None, &bar(close(0), "1"));
    assert_eq!(first, one(1.0));

    // Each replacement starts from the same sealed state and `through`.
    let (value, provisional) = step(close(0), Some(&sealed), &bar(close(1), "2"));
    assert_eq!(value, one(3.0));
    let (value, _) = step(close(0), Some(&sealed), &bar(close(1), "3"));
    assert_eq!(value, one(4.0));

    // Negative control: the wire cannot detect a provisional state passed with
    // the old `through`, so the forming row is counted twice.
    let (value, _) = step(close(0), Some(&provisional), &bar(close(1), "3"));
    assert_eq!(value, one(6.0));

    // The verified close is evaluated again from the sealed state. Only its own
    // state advances the prefix.
    let (closed, accepted) = step(close(0), Some(&sealed), &bar(close(1), "4"));
    assert_eq!(closed, one(5.0));
    assert_ne!(accepted, provisional);
    let (next, last) = step(close(1), Some(&accepted), &bar(close(2), "7"));
    assert_eq!(next, one(12.0));

    let rows = [bar(close(0), "1"), bar(close(1), "4"), bar(close(2), "7")].join(",");
    let whole = run(&request(1, ANCHOR, 0, None, &rows)).unwrap();
    assert_eq!([first, closed, next].concat(), values(&whole));
    assert_eq!(last, hex(&state_of(&whole)));
}

#[test]
fn valid_partitions_match_beyond_one_request() {
    let full = fold_ones(&FULL_CHUNKS);
    assert_eq!(full.0, (0..8195).map(close).collect::<Vec<_>>());

    let shifted = [3, 1027, 2051, 3075, 4099, 5123, 6147, 7171, 8195];
    let uneven = [1, 13, 17, 1000, 2000, 3000, 4000, 5000, 6000, 7000, 8000, 8193, 8195];
    assert_eq!(fold_ones(&shifted), full);
    assert_eq!(fold_ones(&uneven), full);
}

#[test]
fn history_parity_covers_signed_zero_and_null() {
    let page = history(0, &ones(0, 20));
    let (times, folded, _) = fold_ones(&[20]);
    assert_eq!(times_of(&page), times);
    assert_eq!(values(&page), folded);
    assert_eq!(folded[12], Some((-0.0_f64).to_bits()));
    assert_eq!(folded[16], None);
}

#[test]
fn history_parity_ends_at_the_declared_span() {
    // The anchor is supplied, but only the first output row has an
    // anchor-to-row prefix within the declared 8193 bars.
    let page = history(8192, &ones(0, 8195));
    let (times, folded, _) = fold_ones(&FULL_CHUNKS);
    assert_eq!(times_of(&page), times[8192..]);
    assert_eq!(times.last(), Some(&491_699));

    let boundary = Some(8193.0_f64.to_bits());
    assert_eq!(values(&page), [boundary, None, None]);
    // Row 8194 is null in the fold too, but only because it is a 17th input.
    assert_eq!(folded[8192..], [boundary, None, Some(8195.0_f64.to_bits())]);
}

fn guard_page() -> String {
    initial(1, 2).replace(r#""anchor":59,"through":0,"state":null"#, r#""output_from":0"#)
}

fn guard_output(key: &str) -> cvd_indicator_sdk::Output {
    let line = cvd_indicator_sdk::SeriesValues::Line { values: vec![Some(1.0)] };
    cvd_indicator_sdk::Output { times: vec![ANCHOR], series: [(key.to_owned(), line)].into() }
}

fn guard_resize_outputs(descriptor: &mut cvd_indicator_sdk::Descriptor, count: usize) {
    for index in descriptor.outputs.len()..count {
        let mut extra = descriptor.outputs[0].clone();
        extra.key = format!("trace{index}");
        descriptor.outputs.push(extra);
    }
}

#[test]
fn plain_glue_rejects_fold() {
    use cvd_indicator_sdk::{wasm::WasmGlue, Indicator};

    assert!(FoldLines::descriptor().validate().is_ok());
    let mut glue = WasmGlue::<FoldLines>::new();
    assert_eq!(glue.describe(), abi::STATUS_OK);
    assert_eq!(glue.create(PARAMS.as_bytes()), abi::STATUS_OK);
    assert_eq!(glue.invoke(abi::OP_HISTORY, guard_page().as_bytes()), abi::STATUS_OK);
    assert!(glue.result().starts_with(br#"{"times":[59,119],"#));

    assert_eq!(glue.invoke(abi::OP_FOLD, initial(1, 2).as_bytes()), abi::STATUS_INVALID_ARGUMENT);
    assert!(glue.result().is_empty());
}

#[test]
fn rejected_create_keeps_params_and_stale_results_are_hidden() {
    let raw = initial(1, 2);
    let moved = request(1, close(1), 0, None, &bars(1, 3));
    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    let folded = invoke(&mut glue, &raw).unwrap();

    assert_eq!(create(&mut glue, &PARAMS.replace("59", "119")), abi::STATUS_INVALID_ARGUMENT);
    assert!(glue.result().is_empty());
    assert_eq!(invoke(&mut glue, &raw).unwrap(), folded);

    // The rejected parameters would have accepted this anchor.
    assert_eq!(glue.invoke(abi::OP_FOLD, moved.as_bytes()), abi::STATUS_ERROR);
    assert!(!glue.result().is_empty());
    assert!(fold::decode_result(glue.result()).is_err());

    assert_eq!(glue.invoke(abi::OP_HISTORY, guard_page().as_bytes()), abi::STATUS_OK);
    assert!(glue.result().starts_with(br#"{"times":[59,119],"#));
    assert_eq!(invoke(&mut glue, &raw).unwrap(), folded);

    assert_eq!(glue.invoke(u32::MAX, raw.as_bytes()), abi::STATUS_INVALID_ARGUMENT);
    assert!(glue.result().is_empty());
    assert_eq!(invoke(&mut glue, &raw).unwrap(), folded);

    glue.destroy();
    assert!(glue.result().is_empty());
    assert_eq!(glue.invoke(abi::OP_FOLD, raw.as_bytes()), abi::STATUS_INVALID_ARGUMENT);
    assert!(glue.result().is_empty());
}

#[test]
fn descriptor_matrix() {
    use cvd_indicator_sdk::OutputKind::{Histogram, StyledLine};
    use cvd_indicator_sdk::{Descriptor, Indicator, Pane};

    let accepted: [fn(&mut Descriptor); 3] = [
        |d| d.context.fold = None,
        |d| guard_resize_outputs(d, 4),
        |d| d.outputs[0].kind = StyledLine { style: Default::default(), color_param: None, preview: None },
    ];
    let rejected: [fn(&mut Descriptor); 12] = [
        |d| d.context.fold = Some("lines-v2".into()),
        |d| d.context.fold = Some(String::new()),
        |d| d.context.since = None,
        |d| d.context.since = Some("other".into()),
        |d| d.context.history_revision_invariant = true,
        |d| d.live = true,
        |d| {
            let mut extra = d.params[0].clone();
            extra.key = "other".into();
            d.params.push(extra);
        },
        |d| d.outputs.clear(),
        |d| guard_resize_outputs(d, 5),
        |d| d.outputs[0].readout_only = true,
        |d| d.outputs[0].pane = Pane::Separate,
        |d| d.outputs[0].kind = Histogram,
    ];
    for (valid, cases) in [(true, &accepted[..]), (false, &rejected[..])] {
        for (index, mutate) in cases.iter().enumerate() {
            let mut descriptor = FoldLines::descriptor();
            mutate(&mut descriptor);
            assert_eq!(descriptor.validate().is_ok(), valid, "valid={valid} case {index}");
        }
    }
}

#[test]
fn request_size_limit() {
    let mut raw = initial(1, 2);
    let expected = run(&raw).unwrap();
    raw.push_str(&" ".repeat(1_048_576 - raw.len()));
    assert_eq!(raw.len(), fold::MAX_FOLD_INPUT);
    assert!(fold::decode_request(raw.as_bytes()).is_ok());

    let mut glue = Glue::new();
    assert_eq!(create(&mut glue, PARAMS), abi::STATUS_OK);
    assert_eq!(invoke(&mut glue, &raw).unwrap(), expected);

    raw.push(' ');
    assert!(fold::decode_request(raw.as_bytes()).is_err());
    assert_eq!(glue.invoke(abi::OP_FOLD, raw.as_bytes()), abi::STATUS_INVALID_ARGUMENT);
    assert!(glue.result().is_empty());
}

#[test]
fn result_size_limit() {
    let state = || vec![0xab];
    let overhead = fold::encode_result(guard_output("k"), state()).unwrap().len() - 1;
    let mut key = "k".repeat(262_144 - overhead);
    let bytes = fold::encode_result(guard_output(&key), state()).unwrap();
    assert_eq!(bytes.len(), fold::MAX_FOLD_OUTPUT);
    assert_eq!(fold::decode_result(&bytes).unwrap(), (guard_output(&key), state()));

    key.push('k');
    assert!(fold::encode_result(guard_output(&key), state()).is_err());
    let over = String::from_utf8(bytes).unwrap().replacen("kk", "kkk", 1);
    assert_eq!(over.len(), fold::MAX_FOLD_OUTPUT + 1);
    assert!(fold::decode_result(over.as_bytes()).is_err());
}

#[test]
fn result_wire_vector() {
    let wire = r#"{"output":{"times":[59],"series":{"trace":{"type":"line","values":[1.0]}}},"state":"ab"}"#;
    assert_eq!(fold::encode_result(guard_output("trace"), vec![0xab]).unwrap(), wire.as_bytes());
    assert_eq!(fold::decode_result(wire.as_bytes()).unwrap(), (guard_output("trace"), vec![0xab]));
}
