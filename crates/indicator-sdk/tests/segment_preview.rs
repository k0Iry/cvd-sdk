//! Contract of the typed segment `preview` on the `styled_line` output it
//! describes.
use cvd_indicator_sdk::*;
use serde_json::{json, Value};

const INVALID: &str = "segment preview needs the price pane and two distinct anchor_point params";

fn segment(from: &str, to: &str) -> Value {
    json!({"kind": "segment", "from": from, "to": to})
}

/// `end` is declared before `start`, so declaration order cannot stand in for
/// the references; `plain` is an unrelated second output.
fn doc(preview: Value) -> Value {
    let anchor = |key: &str| json!({"key": key, "type": "anchor_point", "default": {"time": 0, "price": 1.0}});
    json!({
        "id": "t.d2", "version": "1.0.0", "name": "x", "abi": abi::ABI_VERSION,
        "context": {"bars": 0}, "inputs": ["price"],
        "params": [anchor("end"), anchor("start"), {"key": "p", "type": "price", "default": 1.0}],
        "outputs": [
            {"key": "seg", "pane": "price", "type": "styled_line", "preview": preview},
            {"key": "plain", "pane": "price", "type": "line"},
        ],
    })
}

fn without_preview() -> Value {
    let mut v = doc(Value::Null);
    v["outputs"][0].as_object_mut().unwrap().remove("preview");
    v
}

/// Host load path: strict decode, then structural validation.
fn load(v: Value) -> Result<Descriptor, String> {
    let d: Descriptor = serde_json::from_value(v).map_err(|e| e.to_string())?;
    d.validate().map_err(|e| e.message)?;
    Ok(d)
}

/// The descriptor as the host sees it after loading.
fn reserialized(v: Value) -> Value {
    serde_json::to_value(load(v).unwrap()).unwrap()
}

#[test]
fn segment_preview_round_trips_on_its_own_output() {
    let d = load(doc(segment("start", "end"))).unwrap();
    let v = serde_json::to_value(&d).unwrap();
    let seg = &v["outputs"][0];
    assert_eq!(seg["key"], "seg");
    assert_eq!(seg["pane"], "price");
    assert_eq!(seg["type"], "styled_line");
    assert_eq!(seg["preview"], segment("start", "end"));
    assert!(seg.get("kind").is_none(), "output kind stays flattened");
    assert!(v["outputs"][1].get("preview").is_none());
    assert_eq!(v["params"][0]["key"], "end");
    assert_eq!(load(v).unwrap(), d);
}

#[test]
fn absent_or_unknown_preview_is_no_preview() {
    for v in [without_preview(), doc(Value::Null), doc(json!({"kind": "arc", "from": 1, "via": ["x"]}))] {
        let out = reserialized(v.clone());
        assert!(out["outputs"][0].get("preview").is_none(), "{v}");
    }
}

#[test]
fn malformed_known_preview_does_not_decode() {
    for preview in [
        json!("segment"),
        // Members by position: only an object is a preview, whatever its kind.
        json!(["segment", "start", "end"]),
        json!(["unknown", 1, 2]),
        json!({"from": "start", "to": "end"}),
        // Only `kind` is wrong below: a number must not pick a variant by index.
        json!({"kind": 0, "from": "start", "to": "end"}),
        json!({"kind": 1, "from": "start", "to": "end"}),
        json!({"kind": 99, "from": "start", "to": "end"}),
        json!({"kind": true, "from": "start", "to": "end"}),
        json!({"kind": ["segment"], "from": "start", "to": "end"}),
        json!({"kind": null, "from": "start", "to": "end"}),
        json!({"kind": "segment"}),
        json!({"kind": "segment", "from": "start"}),
        json!({"kind": "segment", "to": "end"}),
        json!({"kind": "segment", "from": 1, "to": "end"}),
        json!({"kind": "segment", "from": "start", "to": null}),
    ] {
        assert!(serde_json::from_value::<Descriptor>(doc(preview.clone())).is_err(), "{preview}");
    }
    // A repeated member only exists in JSON text, not in a `Value`.
    let text =
        doc(segment("start", "end")).to_string().replace(r#""from":"start""#, r#""from":"start","from":"start""#);
    let err = serde_json::from_str::<Descriptor>(&text).unwrap_err().to_string();
    assert!(err.contains("duplicate field `from`"), "{err}");
    let text = doc(segment("start", "end")).to_string().replace(r#""preview":{"#, r#""preview":null,"preview":{"#);
    let err = serde_json::from_str::<Descriptor>(&text).unwrap_err().to_string();
    assert!(err.contains("duplicate field `preview`"), "{err}");
}

#[test]
fn segment_preview_needs_two_distinct_anchors_on_the_price_pane() {
    for (from, to) in [("start", "start"), ("nope", "end"), ("start", "nope"), ("p", "end"), ("start", "p")] {
        assert_eq!(load(doc(segment(from, to))).unwrap_err(), INVALID, "{from} -> {to}");
    }
    let mut separate = doc(segment("start", "end"));
    separate["outputs"][0]["pane"] = json!("separate");
    assert_eq!(load(separate).unwrap_err(), INVALID);
    // An empty reference is rejected even if a param has the empty key.
    let mut unnamed = doc(segment("", "end"));
    unnamed["params"][1]["key"] = json!("");
    assert_eq!(load(unnamed).unwrap_err(), INVALID);
    // A reference matching two params is ambiguous.
    let mut repeated = doc(segment("start", "end"));
    repeated["params"][2]["key"] = json!("start");
    assert_eq!(load(repeated).unwrap_err(), "duplicate parameter key");
}

#[test]
fn book_descriptor_cannot_carry_a_segment_preview() {
    let mut book = doc(segment("start", "end"));
    book["inputs"] = json!(["order_book"]);
    book["live"] = json!(false);
    book["outputs"].as_array_mut().unwrap().truncate(1);
    let err = load(book).unwrap_err();
    assert!(err.starts_with("order_book descriptor needs one price_levels output"), "{err}");
}

#[test]
fn old_context_flag_is_inert() {
    let mut v = without_preview();
    v["context"]["segment_preview"] = json!(true);
    let out = reserialized(v);
    assert!(out["context"].get("segment_preview").is_none());
    assert!(out["outputs"][0].get("preview").is_none());
}

#[test]
fn standalone_output_kind_keeps_its_preview() {
    let kind: OutputKind =
        serde_json::from_value(json!({"type": "styled_line", "preview": segment("start", "end")})).unwrap();
    assert_eq!(kind, load(doc(segment("start", "end"))).unwrap().outputs[0].kind);
}

/// Decodes raw output members both ways: as a bare kind and inside an output.
/// Raw text, because a `Value` has already lost repeats and member order.
fn decode(members: &str) -> [Result<OutputKind, String>; 2] {
    let alone = serde_json::from_str::<OutputKind>(&format!("{{{members}}}"));
    let spec = serde_json::from_str::<OutputSpec>(&format!(r#"{{"key":"seg","pane":"price",{members}}}"#));
    [alone.map_err(|e| e.to_string()), spec.map(|s| s.kind).map_err(|e| e.to_string())]
}

#[test]
fn raw_preview_decodes_in_any_member_order() {
    let promise = Preview::Segment { from: "start".into(), to: "end".into() };
    for (preview, want) in [
        (r#"{"to":"end","from":"start","kind":"segment"}"#, Some(promise)),
        (r#"{"to":[{"a":[null,1.5]}],"from":{"kind":"segment","from":1},"kind":"arc"}"#, None),
        (r#"{"kind":"arc","from":[[]],"to":false}"#, None),
    ] {
        let want = OutputKind::StyledLine { style: StrokeStyle::Solid, color_param: None, preview: want };
        for got in decode(&format!(r#""preview":{preview},"type":"styled_line""#)) {
            assert_eq!(got.unwrap(), want, "{preview}");
        }
    }
}

#[test]
fn raw_preview_errors_name_the_offending_member() {
    for (preview, want) in [
        // Repeats are errors even when null or on an unknown kind.
        (r#"null,"preview":null"#, "duplicate field `preview`"),
        (r#"{"kind":"arc","kind":"segment"}"#, "duplicate field `kind`"),
        (r#"{"from":null,"from":null,"kind":"arc"}"#, "duplicate field `from`"),
        (r#"{"to":null,"to":null,"kind":"arc"}"#, "duplicate field `to`"),
        (r#"{"to":"end","from":null,"kind":"segment"}"#, "missing field `from`"),
        (r#"{"to":"end","from":["start"],"kind":"segment"}"#, "segment preview `from` must be a string"),
        (r#"{"to":{},"from":"start","kind":"segment"}"#, "segment preview `to` must be a string"),
        (r#"["segment","start","end"]"#, "invalid type: sequence"),
    ] {
        for got in decode(&format!(r#""type":"styled_line","preview":{preview}"#)) {
            let err = got.unwrap_err();
            assert!(err.contains(want), "{preview}: {err}");
        }
    }
    // A bare `line` has no preview to read; only the output around it objects.
    let [alone, spec] = decode(r#""preview":{"to":"end","from":"start","kind":"segment"},"type":"line""#);
    assert_eq!(alone.unwrap(), OutputKind::Line);
    let err = spec.unwrap_err();
    assert!(err.contains("segment preview needs a styled_line output"), "{err}");
}

/// Unknown kinds stay harmless on any output; malformed known ones never do.
#[test]
fn preview_on_another_output_type_is_decoded_by_the_same_rules() {
    let on_line = |preview: Value| {
        let mut v = without_preview();
        v["outputs"][1]["preview"] = preview;
        v
    };
    for preview in [Value::Null, json!({"kind": "arc", "from": 1})] {
        assert_eq!(reserialized(on_line(preview.clone())), reserialized(without_preview()), "{preview}");
    }
    let err = load(on_line(json!({"kind": "segment", "from": "start"}))).unwrap_err();
    assert!(err.contains("missing field `to`"), "{err}");
}

/// The output type is checked before the references, so valid and invalid ones
/// give the author the same error.
#[test]
fn segment_preview_on_another_output_type_is_rejected() {
    for kind in [json!({"type": "line"}), json!({"type": "band", "fill_opacity": 20})] {
        for preview in [segment("start", "end"), segment("nope", "nope")] {
            let mut v = doc(preview);
            for (k, x) in kind.as_object().unwrap() {
                v["outputs"][0][k.as_str()] = x.clone();
            }
            assert_eq!(load(v).unwrap_err(), "segment preview needs a styled_line output", "{kind}");
        }
    }
}
