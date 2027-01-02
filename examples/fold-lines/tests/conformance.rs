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
