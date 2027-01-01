//! Drawing package wire contract: strict decoding, then structural validation.

use cvd_indicator_sdk::{codes, DrawingExtend, DrawingKind, DrawingLabel, DrawingOp, DrawingPackage, DrawingPart};
use serde_json::{json, Value};

fn wire() -> Value {
    json!({
        "id": "drawing_tools", "name": "Drawing Tools", "version": "1.0.0", "abi": 1,
        "tools": [
            {"id": "horizontal", "name": "Horizontal Line", "anchors": ["price"],
             "kind": "horizontal", "color": "#2563eb", "width": 2},
            {"id": "trend", "name": "Trend Line", "anchors": ["start", "end"],
             "kind": "segment", "color": "#c2410c", "width": 2}
        ]
    })
}

fn with(pointer: &str, value: Value) -> Value {
    let mut doc = wire();
    *doc.pointer_mut(pointer).expect("existing field") = value;
    doc
}

fn decode(doc: &Value) -> Result<DrawingPackage, serde_json::Error> {
    serde_json::from_str(&doc.to_string())
}

#[test]
fn valid_package_decodes_validates_and_round_trips() {
    let package = decode(&wire()).unwrap();
    package.validate().unwrap();
    assert_eq!(package.tools[0].kind, DrawingKind::Horizontal);
    assert_eq!(package.tools[1].kind, DrawingKind::Segment);
    assert_eq!(package.tools[1].anchors, ["start", "end"]);
    assert_eq!(serde_json::to_value(&package).unwrap(), wire());
}

#[test]
fn every_field_is_required_and_non_null() {
    for scope in ["", "/tools/0"] {
        let keys: Vec<String> = wire().pointer(scope).unwrap().as_object().unwrap().keys().cloned().collect();
        for key in keys {
            let mut missing = wire();
            missing.pointer_mut(scope).unwrap().as_object_mut().unwrap().remove(&key);
            assert!(decode(&missing).is_err(), "missing {scope}/{key}");
            assert!(decode(&with(&format!("{scope}/{key}"), Value::Null)).is_err(), "null {scope}/{key}");
        }
    }
}

#[test]
fn unknown_mixed_and_repeated_fields_are_rejected() {
    for key in ["extra", "context", "inputs", "outputs", "params", "live"] {
        let mut doc = wire();
        doc[key] = json!([]);
        assert!(decode(&doc).is_err(), "package field {key}");
        let mut doc = wire();
        doc["tools"][0][key] = json!([]);
        assert!(decode(&doc).is_err(), "tool field {key}");
    }
    let repeated = wire().to_string().replacen(r#""abi":1"#, r#""abi":1,"abi":1"#, 1);
    assert!(serde_json::from_str::<DrawingPackage>(&repeated).is_err());
}

#[test]
fn only_declared_objects_with_string_kinds_decode() {
    const TOOL: &str = r##"{"id":"h","name":"H","anchors":["price"],"kind":"horizontal","color":"#2563eb","width":2}"##;
    let package = |tool: &str| format!(r#"{{"id":"p","name":"P","version":"1","abi":1,"tools":[{tool}]}}"#);
    let decodes = |raw: &str| serde_json::from_slice::<DrawingPackage>(raw.as_bytes()).is_ok();
    assert!(decodes(&package(TOOL)));

    let positional_package = format!(r#"["p","P","1",1,[{TOOL}]]"#);
    assert!(!decodes(&positional_package), "positional package");
    assert!(!decodes("[]"), "empty array");
    let positional_tool = r##"["h","H",["price"],"horizontal","#2563eb",2]"##;
    assert!(!decodes(&package(positional_tool)), "positional tool");

    for kind in ["0", "1", "true", "null", r#"["horizontal"]"#, r#"{"horizontal":null}"#] {
        let tool = TOOL.replacen(r#""horizontal""#, kind, 1);
        assert_ne!(tool, TOOL);
        assert!(!decodes(&package(&tool)), "kind {kind}");
    }

    let repeated = TOOL.replacen(r#""width":2"#, r#""width":2,"width":2"#, 1);
    assert_ne!(repeated, TOOL);
    assert!(!decodes(&package(&repeated)), "repeated tool field");
}

#[test]
fn malformed_values_do_not_decode() {
    for (pointer, value) in [
        ("/abi", json!("1")),
        ("/tools", json!({})),
        ("/tools/0", Value::Null),
        ("/tools/0/anchors", json!("price")),
        ("/tools/0/anchors/0", Value::Null),
        ("/tools/0/kind", json!("Horizontal")),
        ("/tools/0/kind", json!("circle")),
        ("/tools/0/width", json!(1.5)),
        ("/tools/0/width", json!(-1)),
        ("/tools/0/width", json!(256)),
    ] {
        assert!(decode(&with(pointer, value.clone())).is_err(), "{pointer} = {value}");
    }
}

#[test]
fn structurally_invalid_packages_fail_validation() {
    for (pointer, value) in [
        ("/id", json!("")),
        ("/id", json!("Drawing")),
        ("/id", json!("a".repeat(65))),
        ("/id", json!("__proto__")),
        ("/name", json!("  ")),
        ("/name", json!("n".repeat(65))),
        ("/version", json!("")),
        ("/version", json!("1".repeat(65))),
        ("/abi", json!(2)),
        ("/tools", json!([])),
        ("/tools/0/id", json!("trend")),
        ("/tools/0/id", json!("constructor")),
        ("/tools/0/id", json!("a b")),
        ("/tools/0/name", json!("\t")),
        ("/tools/0/name", json!("n".repeat(65))),
        ("/tools/0/anchors", json!([])),
        ("/tools/0/anchors", json!(["a", "b"])),
        ("/tools/1/anchors", json!(["start"])),
        ("/tools/1/anchors", json!(["start", "start"])),
        ("/tools/1/anchors", json!(["a", "b", "c"])),
        ("/tools/1/anchors", json!(["start", "prototype"])),
        ("/tools/1/anchors", json!(["start", "End"])),
        ("/tools/0/kind", json!("segment")),
        ("/tools/1/kind", json!("horizontal")),
        ("/tools/0/color", json!("red")),
        ("/tools/0/color", json!("#25e")),
        ("/tools/0/color", json!("2563eb0")),
        ("/tools/0/color", json!("#2563eg")),
        ("/tools/0/color", json!("#2563eb80")),
        ("/tools/0/width", json!(0)),
        ("/tools/0/width", json!(5)),
    ] {
        let package = decode(&with(pointer, value.clone())).unwrap();
        let error = package.validate().expect_err(&format!("{pointer} = {value}"));
        assert_eq!(error.code, codes::INCOMPATIBLE, "{pointer} = {value}");
    }
}

#[test]
fn limits_are_inclusive_and_anchor_keys_are_scoped_per_tool() {
    let mut package = decode(&wire()).unwrap();
    package.id = "a".repeat(64);
    package.name = "n".repeat(64);
    let mut tool = package.tools[1].clone();
    package.tools = (0..16)
        .map(|i| {
            tool.id = format!("custom-{i}");
            tool.width = if i % 2 == 0 { 1 } else { 4 };
            tool.clone()
        })
        .collect();
    package.validate().unwrap();

    tool.id = "custom-16".into();
    package.tools.push(tool);
    assert_eq!(package.validate().unwrap_err().code, codes::INCOMPATIBLE);
}

const PARTS: &str = "/tools/0/kind/geometry";

/// Three anchors: a base line, its filled parallel through `c`, and a 38.2% level.
fn geometry() -> Value {
    let mut doc = wire();
    doc["tools"] = json!([{
        "id": "shape", "name": "Shape", "anchors": ["a", "b", "c"], "color": "#2563eb", "width": 2,
        "kind": {"geometry": [
            {"op": "line", "from": 0, "to": 1, "via": 0, "bps": 0, "extend": "right",
             "label": "price", "color": "#2563eb", "width": 2, "fill": 0},
            {"op": "line", "from": 0, "to": 1, "via": 2, "bps": 10000, "extend": "right",
             "label": "none", "color": "#c2410c", "width": 1, "fill": 12},
            {"op": "level", "from": 0, "to": 1, "via": 0, "bps": 3820, "extend": "none",
             "label": "ratio", "color": "#2563eb", "width": 1, "fill": 0}
        ]}
    }]);
    doc
}

fn geometry_with(pointer: &str, value: Value) -> Value {
    let mut doc = geometry();
    *doc.pointer_mut(pointer).expect("existing field") = value;
    doc
}

#[test]
fn geometry_decodes_validates_and_round_trips() {
    let package = decode(&geometry()).unwrap();
    package.validate().unwrap();
    let DrawingKind::Geometry(parts) = &package.tools[0].kind else { panic!("geometry kind") };
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[1],
        DrawingPart {
            op: DrawingOp::Line,
            from: 0,
            to: 1,
            via: 2,
            bps: 10_000,
            extend: DrawingExtend::Right,
            label: DrawingLabel::None,
            color: "#c2410c".into(),
            width: 1,
            fill: 12,
        }
    );
    assert_eq!(parts[2].op, DrawingOp::Level);
    assert_eq!(parts[2].label, DrawingLabel::Ratio);
    assert_eq!(serde_json::to_value(&package).unwrap(), geometry());
}

#[test]
fn geometry_kind_is_exactly_one_single_key_map() {
    let parts = geometry().pointer(PARTS).unwrap().to_string();
    let template = geometry_with("/tools/0/kind", json!("KIND")).to_string();
    let decodes = |kind: &str| {
        let raw = template.replacen(r#""KIND""#, kind, 1);
        assert_ne!(raw, template);
        serde_json::from_str::<DrawingPackage>(&raw).is_ok()
    };
    assert!(decodes(&format!(r#"{{"geometry":{parts}}}"#)));
    for kind in [
        r#""geometry""#.to_string(),
        "{}".to_string(),
        r#"{"geometry":null}"#.to_string(),
        r#"{"geometry":{}}"#.to_string(),
        r#"{"horizontal":null}"#.to_string(),
        r#"{"segment":[]}"#.to_string(),
        format!(r#"{{"Geometry":{parts}}}"#),
        format!(r#"["geometry",{parts}]"#),
        format!(r#"{{"geometry":{parts},"geometry":{parts}}}"#),
        format!(r#"{{"geometry":{parts},"segment":null}}"#),
        format!(r#"{{"extra":null,"geometry":{parts}}}"#),
    ] {
        assert!(!decodes(&kind), "kind {kind}");
    }
}

#[test]
fn geometry_parts_are_strict_maps() {
    let part = geometry().pointer(PARTS).unwrap()[0].clone();
    for key in part.as_object().unwrap().keys() {
        let mut missing = part.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert!(decode(&geometry_with(&format!("{PARTS}/0"), missing)).is_err(), "missing {key}");
        assert!(decode(&geometry_with(&format!("{PARTS}/0/{key}"), Value::Null)).is_err(), "null {key}");
    }
    let mut unknown = part;
    unknown["extra"] = json!(0);
    assert!(decode(&geometry_with(&format!("{PARTS}/0"), unknown)).is_err(), "unknown field");

    let raw = geometry().to_string();
    let repeated = raw.replacen(r#""bps":0"#, r#""bps":0,"bps":0"#, 1);
    assert_ne!(repeated, raw);
    assert!(serde_json::from_str::<DrawingPackage>(&repeated).is_err(), "repeated field");

    for (field, value) in [
        ("0", Value::Null),
        ("0", json!(["line", 0, 1, 0, 0, "right", "price", "#2563eb", 2, 0])),
        ("0/op", json!("Line")),
        ("0/op", json!("circle")),
        ("0/op", json!(1)),
        ("0/op", json!({"line": null})),
        ("0/extend", json!("left")),
        ("0/extend", json!({"right": null})),
        ("0/label", json!("percent")),
        ("0/label", json!({"price": null})),
        ("0/from", json!("0")),
        ("0/from", json!(-1)),
        ("0/to", json!(256)),
        ("0/via", json!(0.5)),
        ("0/bps", json!(1.5)),
        ("0/bps", json!(2_147_483_648_i64)),
        ("0/bps", json!(-2_147_483_649_i64)),
        ("0/fill", json!(-1)),
        ("0/color", json!(0)),
    ] {
        let doc = geometry_with(&format!("{PARTS}/{field}"), value.clone());
        assert!(decode(&doc).is_err(), "{field} = {value}");
    }
}

#[test]
fn structurally_invalid_geometry_fails_validation() {
    let parts = geometry().pointer(PARTS).unwrap().clone();
    let mut reversed = parts[1].clone();
    reversed["from"] = json!(1);
    reversed["to"] = json!(0);
    for (pointer, value) in [
        ("/tools/0/anchors", json!(["a"])),
        ("/tools/0/anchors", json!(["a", "b"])),
        ("/tools/0/anchors", json!(["a", "b", "c", "d"])),
        ("/tools/0/anchors", json!(["a", "b", "a"])),
        ("/tools/0/kind/geometry", json!([])),
        // Anchor `c` is no longer used.
        ("/tools/0/kind/geometry/1", parts[0].clone()),
        ("/tools/0/kind/geometry/0/from", json!(3)),
        ("/tools/0/kind/geometry/0/to", json!(3)),
        ("/tools/0/kind/geometry/0/to", json!(0)),
        ("/tools/0/kind/geometry/0/via", json!(3)),
        // Neither an ordinary line nor a parallel with an offset.
        ("/tools/0/kind/geometry/0/via", json!(1)),
        ("/tools/0/kind/geometry/0/via", json!(2)),
        ("/tools/0/kind/geometry/0/bps", json!(1)),
        ("/tools/0/kind/geometry/0/bps", json!(-1)),
        ("/tools/0/kind/geometry/1/via", json!(1)),
        ("/tools/0/kind/geometry/1/bps", json!(0)),
        ("/tools/0/kind/geometry/1/bps", json!(100_001)),
        ("/tools/0/kind/geometry/1/bps", json!(-100_001)),
        ("/tools/0/kind/geometry/2/via", json!(1)),
        ("/tools/0/kind/geometry/2/via", json!(2)),
        ("/tools/0/kind/geometry/2/bps", json!(100_001)),
        ("/tools/0/kind/geometry/2/bps", json!(-100_001)),
        ("/tools/0/kind/geometry/2/bps", json!(i32::MIN)),
        ("/tools/0/kind/geometry/0/label", json!("ratio")),
        ("/tools/0/kind/geometry/0/label", json!("both")),
        ("/tools/0/kind/geometry/1/label", json!("both")),
        ("/tools/0/kind/geometry/0/color", json!("red")),
        ("/tools/0/kind/geometry/0/color", json!("#25e")),
        ("/tools/0/kind/geometry/0/width", json!(0)),
        ("/tools/0/kind/geometry/0/width", json!(5)),
        // A fill needs a previous part with the same op, from, to and extend.
        ("/tools/0/kind/geometry/0/fill", json!(1)),
        ("/tools/0/kind/geometry/2/fill", json!(1)),
        ("/tools/0/kind/geometry/1/extend", json!("both")),
        ("/tools/0/kind/geometry/1", reversed),
        ("/tools/0/kind/geometry/1/fill", json!(41)),
    ] {
        let package = decode(&geometry_with(pointer, value.clone())).unwrap();
        let error = package.validate().expect_err(&format!("{pointer} = {value}"));
        assert_eq!(error.code, codes::INCOMPATIBLE, "{pointer} = {value}");
    }
}

#[test]
fn signed_bps_and_a_level_with_both_labels_round_trip() {
    for bps in [-100_000, -1, 1, 100_000] {
        let mut doc = geometry_with(&format!("{PARTS}/2/label"), json!("both"));
        for part in [1, 2] {
            doc["tools"][0]["kind"]["geometry"][part]["bps"] = json!(bps);
        }
        let package = decode(&doc).unwrap();
        package.validate().unwrap();
        assert_eq!(serde_json::to_value(&package).unwrap(), doc, "{bps}");
    }
}

#[test]
fn geometry_limits_are_inclusive() {
    let level = |i: i32| DrawingPart {
        op: DrawingOp::Level,
        from: 0,
        to: 1,
        via: 0,
        bps: if i == 11 { 10_000 } else { i * 900 },
        extend: DrawingExtend::Both,
        label: DrawingLabel::Price,
        color: "#2563eb".into(),
        width: 4,
        fill: if i == 0 { 0 } else { 40 },
    };
    let mut package = decode(&geometry()).unwrap();
    package.tools[0].anchors.truncate(2);
    package.tools[0].kind = DrawingKind::Geometry((0..12).map(level).collect());
    package.validate().unwrap();

    package.tools[0].kind = DrawingKind::Geometry((0..13).map(|i| level(i.min(11))).collect());
    assert_eq!(package.validate().unwrap_err().code, codes::INCOMPATIBLE);
}
