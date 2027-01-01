use cvd_indicator_sdk::*;
use std::collections::BTreeMap;

#[test]
fn history_revision_invariant_defaults_false_and_is_omitted() {
    let d = desc();
    assert!(!d.context.history_revision_invariant);
    let v = serde_json::to_value(&d.context).unwrap();
    assert!(v.get("history_revision_invariant").is_none());
    // A context written before the field existed still decodes, as false.
    let back: ContextSpec = serde_json::from_value(v).unwrap();
    assert!(!back.history_revision_invariant);
    assert_eq!(back, d.context);
}

#[test]
fn history_revision_invariant_true_roundtrips_on_bar_descriptor() {
    let mut d = desc();
    d.context.history_revision_invariant = true;
    d.validate().unwrap();
    let v = serde_json::to_value(&d.context).unwrap();
    assert_eq!(v.get("history_revision_invariant"), Some(&serde_json::Value::Bool(true)));
    let back: ContextSpec = serde_json::from_value(v).unwrap();
    assert_eq!(back, d.context);
}

#[test]
fn history_revision_invariant_rejects_non_bool() {
    for bad in [serde_json::json!(1), serde_json::json!("true"), serde_json::Value::Null] {
        let mut v = serde_json::to_value(desc().context).unwrap();
        v["history_revision_invariant"] = bad.clone();
        assert!(serde_json::from_value::<ContextSpec>(v).is_err(), "accepted {bad}");
    }
}

/// Wire form of a stateless bar descriptor whose context carries `since`.
fn since_wire(since: serde_json::Value) -> serde_json::Value {
    let mut v = serde_json::to_value(desc()).unwrap();
    v["live"] = false.into();
    v["context"]["since"] = since;
    v["params"].as_array_mut().unwrap().extend([
        serde_json::json!({"key":"t0","label":"","type":"time","default":0}),
        serde_json::json!({"key":"a0","label":"","type":"anchor_point","default":{"time":0,"price":1.5}}),
        serde_json::json!({"key":"p0","label":"","type":"price","default":1.5}),
    ]);
    v
}

fn accepts(v: &serde_json::Value) -> bool {
    serde_json::from_value::<Descriptor>(v.clone()).is_ok_and(|d| d.validate().is_ok())
}

#[test]
fn context_since_is_omitted_when_absent() {
    let v = serde_json::to_value(desc()).unwrap();
    assert!(v["context"].get("since").is_none());
    // A descriptor written before the field existed decodes and re-encodes unchanged.
    let back: Descriptor = serde_json::from_value(v.clone()).unwrap();
    back.validate().unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), v);
}

#[test]
fn context_since_roundtrips_for_time_and_anchor_point() {
    for key in ["t0", "a0"] {
        let v = since_wire(key.into());
        let d: Descriptor = serde_json::from_value(v.clone()).unwrap();
        d.validate().unwrap();
        assert_eq!(serde_json::to_value(&d.context).unwrap(), v["context"], "{key}");
    }
}

#[test]
fn context_since_rejects_null_and_non_string() {
    for bad in [
        serde_json::Value::Null,
        serde_json::json!(1),
        serde_json::json!(true),
        serde_json::json!(["t0"]),
        serde_json::json!({"key":"t0"}),
    ] {
        let v = since_wire(bad.clone());
        assert!(serde_json::from_value::<ContextSpec>(v["context"].clone()).is_err(), "accepted {bad}");
    }
}

#[test]
fn context_since_must_name_a_time_or_anchor_point_param() {
    // Empty, undeclared, an output key, then declared parameters of other kinds.
    for bad in ["", "missing", "l", "n", "m", "p0"] {
        assert!(!accepts(&since_wire(bad.into())), "accepted {bad:?}");
    }
}

#[test]
fn context_since_allows_zero_bars_and_keeps_the_bar_cap() {
    let mut v = since_wire("t0".into());
    v["context"]["bars"] = 0.into();
    v["context"]["per_tf"]["1h"] = 0.into();
    assert!(accepts(&v));
    v["context"]["bars"] = 1_000_000.into();
    assert!(!accepts(&v));
}

// Book descriptors cannot declare time or anchor_point parameters, so no
// `since` reference can resolve there.
#[test]
fn context_since_requires_plain_stateless_history() {
    for (field, value) in [
        ("live", serde_json::json!(true)),
        ("periods", serde_json::json!(["utc_day"])),
        ("history_revision_invariant", serde_json::json!(true)),
    ] {
        let mut v = since_wire("t0".into());
        let target = if field == "live" { &mut v } else { &mut v["context"] };
        target[field] = value;
        assert!(!accepts(&v), "accepted since with {field}");
        // The same descriptor is valid without `since`.
        v["context"].as_object_mut().unwrap().remove("since");
        assert!(accepts(&v), "rejected {field} without since");
    }
}

#[test]
fn history_anchor_reads_only_the_selected_parameter() {
    let anchor = |key: &str, raw: &[u8]| {
        let d: Descriptor = serde_json::from_value(since_wire(key.into())).unwrap();
        d.validate().unwrap();
        d.history_anchor(&resolve_params(&d, raw).unwrap())
    };
    assert_eq!(anchor("t0", br#"{"t0":119}"#), Some(119));
    assert_eq!(anchor("a0", br#"{"a0":{"time":119,"price":1.5}}"#), Some(119));
    assert_eq!(anchor("a0", br#"{"a0":{"time":119,"price":2.5}}"#), Some(119));
    // Unset: defaults, explicit zero, or only the other parameter supplied.
    assert_eq!(anchor("t0", b"{}"), None);
    assert_eq!(anchor("a0", b"{}"), None);
    assert_eq!(anchor("t0", br#"{"t0":0}"#), None);
    assert_eq!(anchor("a0", br#"{"a0":{"time":0,"price":2.5}}"#), None);
    assert_eq!(anchor("t0", br#"{"a0":{"time":119,"price":1.5}}"#), None);
    assert_eq!(anchor("a0", br#"{"t0":119}"#), None);
}

fn desc() -> Descriptor {
    Descriptor {
        id: "t.x".into(),
        version: "1.0.0".into(),
        name: "x".into(),
        description: String::new(),
        abi: abi::ABI_VERSION,
        context: ContextSpec {
            bars: 10,
            per_tf: [("1h".to_string(), 3)].into(),
            periods: vec![],
            ..Default::default()
        },
        params: vec![
            ParamSpec { key: "n".into(), label: String::new(), kind: ParamKind::Int { default: 5, min: 1, max: 9 } },
            ParamSpec {
                key: "m".into(),
                label: String::new(),
                kind: ParamKind::Choice { default: "a".into(), options: vec!["a".into(), "b".into()] },
            },
        ],
        inputs: vec![InputField::Price],
        outputs: vec![
            OutputSpec {
                key: "l".into(),
                label: String::new(),
                pane: Pane::Price,
                pane_group: None,
                colors: vec![],
                widths: vec![],
                readout_only: false,
                kind: OutputKind::Line,
            },
            OutputSpec {
                key: "s".into(),
                label: String::new(),
                pane: Pane::Price,
                pane_group: None,
                colors: vec![],
                widths: vec![],
                readout_only: false,
                kind: OutputKind::SegmentedLines { layers: 2, tail_marker: true },
            },
        ],
        live: true,
    }
}

#[test]
fn descriptor_json_shape_is_stable() {
    let d = desc();
    d.validate().unwrap();
    let v = serde_json::to_value(&d).unwrap();
    assert_eq!(v["params"][0]["type"], "int");
    assert_eq!(v["outputs"][1]["type"], "segmented_lines");
    assert_eq!(v["outputs"][1]["layers"], 2);
    assert_eq!(serde_json::from_value::<Descriptor>(v).unwrap(), d);
    assert_eq!(d.context.bars_for("1h"), 3);
    assert_eq!(d.context.bars_for("1m"), 10);
}

#[test]
fn descriptor_rejections() {
    let mut d = desc();
    d.id = "Bad Id".into();
    assert!(d.validate().is_err());
    let mut d = desc();
    d.abi = 2;
    assert!(d.validate().is_err());
    let mut d = desc();
    d.outputs[1].key = "l".into();
    assert!(d.validate().is_err());
    let mut d = desc();
    d.context.bars = 1_000_000;
    assert!(d.validate().is_err());
}

#[test]
fn params_defaults_and_validation() {
    let d = desc();
    let p = resolve_params(&d, b"").unwrap();
    assert_eq!(p.int("n"), Some(5));
    assert_eq!(p.choice("m"), Some("a"));
    assert_eq!(resolve_params(&d, br#"{"n":9,"m":"b"}"#).unwrap().int("n"), Some(9));
    for bad in [&br#"{"n":10}"#[..], br#"{"m":"c"}"#, br#"{"z":1}"#, br#"{"n":1.5}"#, b"nope"] {
        assert_eq!(resolve_params(&d, bad).unwrap_err().code, codes::INVALID_PARAMS);
    }
}

#[test]
fn output_validation_is_strict() {
    let d = desc();
    let mut s = BTreeMap::new();
    s.insert("l".to_string(), SeriesValues::Line { values: vec![Some(1.0), None] });
    s.insert("s".to_string(), SeriesValues::SegmentedLines { layers: vec![vec![None, Some(2.0)], vec![None, None]] });
    let o = Output { times: vec![1, 2], series: s.clone() };
    o.validate(&d, Some(&[1, 2])).unwrap();
    assert!(o.validate(&d, Some(&[1, 3])).is_err());
    let mut bad = o.clone();
    bad.times = vec![2, 1];
    assert!(bad.validate(&d, None).is_err());
    let mut bad = o.clone();
    bad.series.insert("s".into(), SeriesValues::SegmentedLines { layers: vec![vec![None, None]] });
    assert!(bad.validate(&d, None).is_err());
    let mut bad = o.clone();
    bad.series.insert("l".into(), SeriesValues::Histogram { values: vec![None, None] });
    assert!(bad.validate(&d, None).is_err());
    let mut bad = o.clone();
    bad.series.insert("extra".into(), SeriesValues::Line { values: vec![None, None] });
    assert!(bad.validate(&d, None).is_err());
    let mut bad = o;
    bad.series.remove("s");
    assert!(bad.validate(&d, None).is_err());
}

#[test]
fn error_messages_are_bounded() {
    let e = PluginError::compute("é".repeat(1000));
    assert!(e.message.len() <= MAX_ERROR_MESSAGE);
}

#[test]
fn live_op_wire_shape() {
    let op = LiveOp::Replace { bar: InputBar { time: 5, ..Default::default() } };
    let v = serde_json::to_value(&op).unwrap();
    assert_eq!(v["op"], "replace");
    assert_eq!(v["bar"]["time"], 5);
    assert!(v["bar"].get("lt").is_none());
}

#[test]
fn output_style_metadata_is_optional_and_bounded() {
    // Older descriptors without the fields still parse with defaults.
    let v = serde_json::json!({"key":"l","pane":"price","type":"line"});
    let o: OutputSpec = serde_json::from_value(v).unwrap();
    assert!(o.widths.is_empty() && !o.readout_only);
    let mut d = desc();
    d.outputs[1].widths = vec![3, 1];
    d.outputs[0].widths = vec![2];
    d.outputs[0].readout_only = true;
    d.validate().unwrap();
    let mut bad = d.clone();
    bad.outputs[1].widths = vec![1, 2, 3];
    assert!(bad.validate().is_err());
    let mut bad = d.clone();
    bad.outputs[0].widths = vec![0];
    assert!(bad.validate().is_err());
    let mut bad = d.clone();
    bad.outputs[0].widths = vec![MAX_LINE_WIDTH + 1];
    assert!(bad.validate().is_err());
    let mut bad = d;
    bad.outputs[1].readout_only = true;
    assert!(bad.validate().is_err(), "readout_only only on line");
}
