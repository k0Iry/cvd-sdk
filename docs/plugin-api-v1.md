# CVD plugin JSON reference (v1)

Shared data types for SDK and browser-WASM indicators. For build/import steps,
use the [authoring guide](../README.md#write-your-own-plugin);
for module exports, limits and isolation, use the [WASM contract](plugin-wasm-v1.md).
Modules run in the browser host; there is no server-side or native runner.

| To | Read |
|---|---|
| Declare an indicator | [Descriptor](#4-descriptor) |
| Add pickers, styled lines, bands, markers or readouts | [Chart vocabulary](#chart-vocabulary) |
| Calculate from a picked bar | [Counting from an exact anchor](#counting-from-an-exact-anchor-rust), [Context since an anchor](#context-since-an-anchor) |
| Show a line while its points are dragged | [Segment preview](#segment-preview) |
| Declare drawing tools without computation | [Drawing packages](#drawing-packages) |
| Read bar fields | [Canonical input](#5-canonical-input-inputbar) |
| Handle requests and return output | [Operations](#6-operations-bodies-are-json) |
| Extend a long calculation from saved state | [Resumable fold](#resumable-fold) |
| Implement and export in Rust | [Authoring](#authoring), [Book indicators](#book-indicators) |

Definitions: [`model.rs`](../crates/indicator-sdk/src/model.rs) and
[`author.rs`](../crates/indicator-sdk/src/author.rs). `ComputeContext.phase`
explicitly distinguishes `History`, `LiveInit` and `LiveUpdate`; do not infer
phase from call counts. It is an in-process SDK field, not a JSON field.
The SDK enables `serde_json/float_roundtrip` for bit-exact finite `f64` values.

## 4. Descriptor

```json
{ "id": "sample.channel", "version": "1.0.0", "name": "…", "description": "…", "abi": 1,
  "context": { "bars": 500, "per_tf": { "1h": 300 } },
  "params":  [ { "key": "length", "label": "Length", "type": "int", "default": 20, "min": 1, "max": 500 } ],
  "inputs":  [ "price", "aggregate_price", "delta", "aggregate_delta" ],
  "outputs": [ { "key": "sma", "label": "SMA", "pane": "price", "pane_group": null, "colors": ["#f5a623"], "type": "line" },
               { "key": "channel", "pane": "price", "type": "dual_range" },
               { "key": "delta", "pane": "separate", "pane_group": "flow", "type": "histogram" },
               { "key": "extremes", "pane": "price", "widths": [2, 1], "type": "segmented_lines", "layers": 2, "tail_marker": true },
               { "key": "total", "label": "Total (quote)", "pane": "separate", "pane_group": "flow", "readout_only": true, "type": "line" } ],
  "live": true }
```

* `id`: `[a-z0-9_.-]{1,64}`. Param types: `int | float | bool | choice`
  (`options`), plus `time | price | color | anchor_point` for bar descriptors
  ([chart vocabulary](#chart-vocabulary)). Unknown parameter keys are rejected.
* `context.bars` (optionally per timeframe `1m 5m 15m 30m 1h`) is the bounded
  warm-up the host supplies **before** the first requested output bar. Max 8192.
  Required context comes from this declaration, never from host constants.
* `context.since: string` (optional, omitted when unset; bar descriptors with
  `live: false` only, which may also declare `fold`) — key of a `time` or
  `anchor_point` parameter. Hints that context is needed only back to that time; see
  [Context since an anchor](#context-since-an-anchor).
* `context.fold: "lines-v1"` (optional, omitted when unset; anchored line descriptors
  only) — opts in to the [resumable fold](#resumable-fold).
* `context.book_delta: bool` (default `false`, omitted when false; book
  descriptors only) — opts in to
  [incremental book updates](plugin-wasm-v1.md#incremental-book-updates-op-5-optional).
* Output kinds: `line`, `histogram`, `dual_range` (upper/lower pair: a
  dual-range histogram in a separate pane, two unfilled edge lines on price),
  `segmented_lines` (`layers` 1..=32 independent horizontal step lines; `null`
  breaks a segment; `tail_marker` asks the renderer to label the last value),
  and `styled_line`, `band`, `marker`, `readout`
  ([chart vocabulary](#chart-vocabulary)).
  Renderers dispatch on kind, never on indicator id.
* Optional presentation metadata (omitted = default):
  * `widths: [u8]` — line widths in px, each 1..=16. `[]` = renderer default,
    one value = whole series, for `segmented_lines` exactly `layers` values =
    per-layer widths.
  * `readout_only: bool` (default `false`) — the output is an ordinary `line`
    column that is **not drawn**; it is shown only in readouts/legends with its
    label and pane (e.g. a quote-volume Total). Only valid with `type: line`.
  Invalid descriptors are rejected; browser-host errors are defined in the
  [WASM contract](plugin-wasm-v1.md#6-runtime-failures-and-isolation).
* The import notice starts with `invalid plugin descriptor`. For these limits it
  adds a fixed host text; only the first problem found is reported:

  | Field | Limit |
  |---|---|
  | `outputs` | 1..=64 |
  | `marker` outputs | at most 8 |
  | `widths` entries | 1..=16 |
  | `segmented_lines` `layers` | 1..=32 |
  | `band` `fill_opacity` | 0..=100 |
  | `readout` `precision` | 0..=8 |
  | `context.bars` | at most 8192 |

  Other faults keep the generic text. Plugin-supplied text is never shown there.
* A valid descriptor can still be refused by the
  layout budget: 3 separate panes
  per indicator, 5 panes and 64 series for all enabled ones. One over a limit by itself
  cannot be imported; otherwise the page budget applies on enabling. Use `pane_group`
  to share a pane.
* A running indicator is paused (not faulted) while its declared outputs times the
  bars cached in the page exceed the
  value budget: 1,500,000 values per indicator,
  2,500,000 per page. It resumes by itself. An output costs 1 per bar, a
  `dual_range` or `band` 2, a `segmented_lines` one per layer; `readout` and
  `readout_only` outputs count too.

### Chart vocabulary

Bar descriptors only. Fragment (the other descriptor fields are unchanged):

```json
{ "params": [
    { "key": "anchor", "label": "Anchor", "type": "anchor_point", "default": { "time": 0, "price": 1.0 } },
    { "key": "since", "label": "Level since", "type": "time", "default": 0 },
    { "key": "level", "label": "Level", "type": "price", "default": 30000.0 },
    { "key": "ink", "label": "Ray color", "type": "color", "default": "#008b83" } ],
  "outputs": [
    { "key": "ray", "pane": "price", "colors": ["#008b83"], "widths": [2], "type": "styled_line", "style": "dashed", "color_param": "ink" },
    { "key": "channel", "pane": "price", "colors": ["#5b8def", "#9b6dd6", "#7a7fe0"], "widths": [1], "type": "band", "style": "solid", "fill_opacity": 12 },
    { "key": "pin", "pane": "price", "colors": ["#d81b60"], "type": "marker", "shape": "diamond" },
    { "key": "gap", "label": "Close - level", "pane": "price", "type": "readout", "precision": 2 } ] }
```

**Parameters.** `default` is mandatory and follows the same rules as a set value.

| `type` | Value | `ParamValues` getter |
|---|---|---|
| `time` | integer UTC epoch seconds, 0..=253402300799; fractions are rejected | `time` |
| `price` | finite number > 0, no currency attached; use `float` for offsets or spreads | `price` |
| `color` | `#RRGGBB`, either case; delivered in lowercase | `color` |
| `anchor_point` | object with exactly `time` and `price`, same rules; no array form | `anchor_point` |

**Outputs.** The descriptor `type` is not always the payload `type`:

| Descriptor `type` | Fields | Payload | Drawn as |
|---|---|---|---|
| `styled_line` | `style`, `color_param`, `preview` (do not put a `segment` preview on any other output type: the descriptor is rejected) | `line` | one line, no price line or last-value label; `widths[0]` = stroke |
| `band` | `style`, `fill_opacity` (required, integer 0..=100), `color_param` | `dual_range` | one filled band with both edges stroked; `widths[0]` = stroke, opacity 0 = outline only |
| `marker` | `shape` (required), `color_param` | `line` | one glyph per non-null bar, at its value; `widths[0]` = radius, default 4, drawn within 2..8 px |
| `readout` | `precision` (required, integer 0..=8 decimals) | `line` | text only, in either pane |

* `style`: `solid` (default), `dashed`, `dotted`. `shape`: `circle`, `square`,
  `diamond`, `arrow_up`, `arrow_down`. Markers carry no text.
* `null` is a gap; a `styled_line` never bridges it. For a `band`, `null` on either edge
  is a gap in the whole band.
* `band` colors are upper edge, lower edge, fill; a missing one uses the first.
* `color_param` (optional) names a declared `color` parameter. Its value replaces
  `colors[0]` when drawing; it does not change the descriptor or the results.
* `preview` (optional, `styled_line` only) declares a live
  [segment preview](#segment-preview).
* At most 8 `marker` outputs per descriptor. Each draws up to its 256 most recent
  visible points.
* `precision` formats the readout text only; send the unrounded value.
* `pane: "price"` outputs do not control the scale. The viewer's
  price scale mode decides how far they may extend
  it, so a distant level can be off-screen.
* `dual_range` is not a continuous band and keeps its old drawing. Use `band` for
  a fill. `readout_only` still applies to `line` only; `readout` is separate.

**Times and anchors.** A picked time is the exact `time` of the selected bar: the
last second of its bucket, not its open and not local time.

* That second may not exist on another timeframe. Use `bar.time >= anchor.time`
  for "from the anchor on"; `==` matches only a bar with that exact time.
* Reserve a default such as `time: 0` for "not picked yet" and output `null` for it.
* One value applies to every source, symbol, timeframe and mode. Nothing is
  converted: a price picked on one symbol or in USDT stays the same number on the
  next symbol or in USDC.
* The form may show a picked price shortened; the plugin receives the exact number.
  Time labels in the form are display only, too.
* A time parameter never requests history. The plugin sees only the requested bars
  and its declared `context`. If the anchor is older than that, a sum "since the
  anchor" is incomplete; output `null` rather than a partial total.

**Boundary.** These are declarations and plain values. A plugin cannot start a
pick, see pointer events, or reach the DOM, canvas, storage or network. The host
owns the form, picking and drawing.

**Compatibility.** The ABI number stays 1; old descriptors and payloads serialize
as before.

| Plugin | Host | Result |
|---|---|---|
| existing `.wasm` | current | works unchanged, no rebuild |
| new SDK, older types only | older | works |
| any type from this section | older | import rejected (unknown type) |
| any type from this section | current | works |

Rust code that matches `ParamKind` or `OutputKind` exhaustively needs new arms
after an SDK update.

### Context since an anchor

`context.since` names the parameter that holds the start time. It lets a host request
only the bars back to that anchor instead of the full fixed prefix:

```json
{ "id": "sample.since", "version": "1.0.0", "name": "Since anchor",
  "description": "Bars since an exact anchor", "abi": 1,
  "context": { "bars": 500, "per_tf": { "1h": 300 }, "since": "anchor" },
  "params":  [ { "key": "anchor", "label": "Anchor", "type": "anchor_point", "default": { "time": 0, "price": 1.0 } } ],
  "inputs":  [ "price" ],
  "outputs": [ { "key": "count", "label": "Bars", "pane": "separate", "type": "line" } ],
  "live": false }
```

* The value must be the nonempty key of a declared `time` or `anchor_point` parameter.
  `null` and non-string values are rejected; omit the key instead.
* It is valid only for history-only bar descriptors, meaning `live: false`, with no
  `periods` or `history_revision_invariant`. `per_tf` is allowed, and so is
  [`context.fold`](#resumable-fold) under its own rules.
* `context.bars`, or its `per_tf` override, remains the maximum number of preceding bars.
  `0` is valid and means no extra prefix.
* A parameter time of `0` means unset. Other times are inclusive closing seconds: for a
  bucket of `step` seconds, a valid close satisfies `time % step == step - 1`. The host
  never snaps the time to a bar or fills missing bars.
* The hint causes no extra fetch when the anchor is unset, in the future, misaligned,
  beyond the maximum, already covered, past the end of available history, or behind a
  known gap.

`since` is an optimization hint, not a coverage guarantee. A host may ignore it and send
the full fixed prefix, or send fewer bars that do not reach the anchor. Do not use it if
an output needs warm-up bars from before the anchor. The plugin must still check coverage:
in Rust, call `input.anchor_span(start, limit)` with `limit` no greater than
`context.bars_for(tf) + 1`.

#### Pre-anchor invariance

Declaring `since` is also an author promise: bars before the anchor do not affect the
result. Take two requests with the same scope, `revision`, parameters and end, where both
contain the exact anchor and identical, contiguous bars from the anchor through that end.
Changing, omitting or prepending valid earlier bars must not change the output:

* Compare values by bar time, for every bar at or after the anchor that both requests
  output, including the anchor bar itself.
* Missing values must be missing in both, and numbers must be bitwise equal. A rounding
  difference breaks the promise.
* It holds whether the anchor arrives as a warm-up bar or as an output bar, so a
  different `output_from` must not change the value of a given bar.

There is no promise when either request covers the anchor only partially (absent anchor or
a gap), when the span is cut by the cap, or when the revisions differ. The promise is about
plugin output only. It does not oblige the host to deliver the anchor, so the coverage
check above is still required. No additional descriptor field is involved.

For example, in this pseudocode for a running sum since the anchor, `close` holds the
closes of the whole input and every output starts as `null`:

```text
// Invalid: starts at the first supplied bar, so the prefix changes every value.
sum = 0
for i in 0..close.len():
    sum += close[i]
    if i >= output_from: out[i - output_from] = sum

// Valid: starts at the exact anchor, even when it is a warm-up bar.
span = input.anchor_span(start, limit)
sum = 0
for i in span.range:
    sum += close[i]
    if i >= output_from: out[i - output_from] = sum
```

Summing from the first supplied bar and then subtracting the pre-anchor total is also
invalid: it is equal on paper, but floating-point rounding still depends on the prefix.

The ABI stays at 1 and existing WASM modules are unaffected. In Rust the field is
`ContextSpec.since: Option<String>`; exhaustive `ContextSpec` literals must add
`since: None` or `..Default::default()`. Documenting the field here does not mean that
a given host release implements the optimization.

### Counting from an exact anchor (Rust)

For a calculation that needs **every bar** from a picked time, call
[`input.anchor_span(start, limit)`](../crates/indicator-sdk/src/anchor.rs) once per request.
The returned `range` indexes the whole input, including warm-up. It starts at the exact
anchor and stops before the first missing step or the first bar beyond `limit` (anchor
included). Emit only for `input.output_from..`; use `null` outside the range. For example,
with the anchor two bars before the first output, the first count is **3**, not 1.

* `stop == None` means the range reached the end of **this input**, not that the source
  is complete. `Gap` and `OverCap` preserve the proven prefix; never restart after a hole.
* An absent anchor gives an empty range: `NotInWindow` before the input, `AfterWindow`
  after it, or `Gap` inside it. Nonpositive start, empty input and unknown timeframe are
  `Unset`, `Empty` and `UnsupportedTimeframe`, respectively.
* The helper checks time spacing, not trade quality. It cannot tell a no-trade interval
  from lost data. It neither fetches rows nor sees the viewport. Do not reuse a range
  across requests, even if the count is unchanged. No ABI or descriptor change is needed.

The history-only [anchor-count example](../examples/anchor-count/src/lib.rs) declares 64
warm-up bars and caps the count at 65. That bound belongs to the example, not the SDK.

### Segment preview

Optional. A `styled_line` in the `price` pane can declare that it is the segment between
two anchors. The chart then draws that segment itself while the user places or drags
either anchor. The plugin is not called for the preview; it computes once, after the
points are committed.

```json
{ "key": "segment", "pane": "price", "type": "styled_line",
  "preview": { "kind": "segment", "from": "start", "to": "end" } }
```

`from` and `to` are the keys of two different `anchor_point` parameters. In Rust, set
`preview: Some(Preview::Segment { from: "start".into(), to: "end".into() })` on
`OutputKind::StyledLine`.

The declaration is an author promise about that output:

* It is the straight segment between the `from` and `to` anchors, linear in canonical bar time (not
  in bar count), with a value on every bar from one anchor to the other, both included,
  and `null` elsewhere.
* The order of the anchors does not matter.
* With both anchors on the same bar it is one value, the price of `to`.

The descriptor is rejected if `from` or `to` is missing, is not a string or does not name
an `anchor_point` parameter, if both name the same one, or if more than one output
declares a segment preview. An unknown preview `kind` is ignored: the output works
without a preview.

Other price outputs and other anchors are allowed. They have no preview, so those outputs
change only when the plugin computes again.

Do not declare it for a ray, an extended line or a curve: the preview would differ from
the result. The host never infers it. Without it, the last computed output stays drawn
during a drag.

The ABI number stays 1. Existing modules keep working without a preview, including those
built with the former `context.segment_preview` flag, which no longer has any effect. To
add a preview, declare it on the output, rebuild and import the new file. When recompiling,
`OutputKind::StyledLine` literals must add `preview` (`None` for no preview), and
`ContextSpec` literals must drop `segment_preview`.

For lines that need no computation, declare a [drawing package](#drawing-packages) instead.

### Drawing packages

A module can declare drawing tools instead of an indicator. It returns this object in
place of a descriptor, and the host places, moves and draws every object:

```json
{
  "id": "basic_lines", "name": "Basic Lines", "version": "1.0.0", "abi": 1,
  "tools": [
    {"id": "horizontal", "name": "Horizontal Line", "anchors": ["price"],
     "kind": "horizontal", "color": "#2563eb", "width": 2},
    {"id": "trend", "name": "Trend Line", "anchors": ["start", "end"],
     "kind": "segment", "color": "#c2410c", "width": 2}
  ]
}
```

In Rust, write a `fn package() -> DrawingPackage` and export it with
`export_drawing_tools!(package);`.

* All fields are required and unknown fields are rejected, so a package cannot also
  declare indicator, bar or book fields.
* Package ids, tool ids and anchor keys match `[a-z0-9_.-]{1,64}`. `__proto__`,
  `prototype` and `constructor` are rejected.
* Names and `version` are 1 to 64 bytes, not blank, without control characters.
* `abi` is 1. There are 1 to 16 tools, with unique ids.
* `horizontal` has exactly one anchor. `segment` has exactly two different ones, in the
  order from, to. The order does not affect the drawing: one straight stroke starts at the
  earlier point, passes through the later one and continues right to the edge of the price
  pane, across gaps. It is straight per candle, not per unit of time. When both points are
  on the same candle, it is a vertical stroke between them and is not extended. A computed
  [segment preview](#segment-preview) instead follows the bars, breaks at gaps and stays
  between its two ends.
* `kind` can also be `{"geometry": [...]}`, with two or three anchors and up to 12 strokes
  that declare their own signed position, extension, label and fill. A level can show its
  percentage, its price or both. See
  [Drawing geometry](drawing-geometry.md).
* For `segment`, the extension and its price label come from the host, with no field to declare or turn
  them off. This changes how `segment` tools in already imported packages look, without a
  rebuild or a new import. Computed indicator outputs are unaffected.
* `color` is an opaque `#RRGGBB` and `width` an integer from 1 to 4.
* Snapping to OHLC is a host control, not a package field. The `horizontal` shorthand does
  not snap.

The host applies the same checks to a new import and to a stored package. It gives no
meaning to particular tool ids. Saving drawings is
host behavior with no package field; for the current UI, see
[what the browser keeps](../README.md#what-the-browser-keeps). To build a complete package, follow
[Drawing geometry](drawing-geometry.md#build-one-package).

## 5. Canonical input (`InputBar`)

`time` is the canonical CVD bar time exactly as stored and charted: unix
**seconds of the last second of the bucket** (1m bucket starting 00:00 has
`time` = 00:00:59). Treat it as an opaque strictly increasing key. Names reuse
the established CVD bar wire names:

| field | meaning |
|---|---|
| `time` | canonical bar time (bucket-end second) |
| `po ph pl price_close` | source OHLC |
| `apo aph apl apc` | aggregate OHLC |
| `cvd_usdt` / `ac` | established cumulative CVD (source / aggregate) from persistence — plugins project it, never recompute it |
| `delta_usdt` / `ad` | per-bar delta (source / aggregate) |
| `bvb svb` / `abvb asvb` | base buy/sell volume (source / aggregate) |
| `buy_volume_usdt sell_volume_usdt` / `agb ags` | quote buy/sell volume |
| `trades` | trade count |

Indicator outputs (e.g. historical `lt/lb/alt/alb`) are **not** input. Source
quality observation stays in the host and is not part of plugin input. Plugins
receive no credentials, SQL, browser or network authority.

`Scope = { exchange, market, symbol, tf, mode: "source" | "aggregate" }`.

## 6. Operations (bodies are JSON)

* `HISTORY` — `{scope, revision, output_from, bars}`: stateless. A fresh
  instance is created, invoked once and destroyed. `bars[..output_from]` are
  warm-up; output `times` must equal `bars[output_from..].time`.
  Optional `context.history_revision_invariant: true` (bar descriptors only;
  absent = `false`, omitted when `false`, no ABI version change) is an author
  promise: when `scope`, parameters, `bars` (including warm-up), `output_from`
  and `periods` are all identical, changing only `revision` changes neither
  the `HISTORY` output nor whether the call succeeds or fails, nor the error.
  The host may then reuse a result across revisions, but only when all of
  those inputs are identical. A descriptor that declares `periods` may set the
  flag, but the host does not apply the optimization to it. `revision` remains
  mandatory in every request and no validation or live revision/sequence check
  is relaxed. Do not set the flag if output or errors depend on `revision`.
  A non-boolean value, or `true` on an `order_book` descriptor, is rejected.
  Rust source note: `ContextSpec` literals that list every field without
  `..Default::default()` must add `history_revision_invariant` when
  recompiled against this SDK; already built modules are unaffected.
* `LIVE_INIT` — `{scope, revision, bars}`: creates persistent live state with a
  bounded window (`context + 1 + 64` bars kept). Output: the last bar.
* `LIVE_UPDATE` — `{revision, seq, ops:[{op:"append"|"replace", bar}]}`.
  `seq` must be exactly previous + 1 (init = 0) else `sequence_gap`; revision
  mismatch → `stale_generation`. `append` must be strictly after the last bar;
  `replace` overwrites a bar in the window (never accumulates). A rejected
  delta leaves state unchanged. Output covers first touched bar → window end.
* `FOLD` — `{scope, revision, anchor, through, state, bars}`: optional and stateless.
  Extends an anchored prefix by one chunk and returns `{output, state}`, where `output`
  has the form below. Only for descriptors that declare `context.fold`; see
  [Resumable fold](#resumable-fold).

Output is `{times, series}`. `series` is keyed by descriptor output key; its
set of keys must match the descriptor exactly. Each entry has a `type` and:

| Descriptor type | Entry `type` | Value fields |
|---|---|---|
| `line`, `styled_line`, `marker`, `readout` | `line` | `values` |
| `histogram` | `histogram` | `values` |
| `dual_range`, `band` | `dual_range` | `upper`, `lower` |
| `segmented_lines` | `segmented_lines` | `layers` (one array per declared layer) |

For example, a `band` and a `marker` over two bars:

```json
{ "times": [1700000099, 1700000159],
  "series": { "channel": { "type": "dual_range", "upper": [30045.0, null], "lower": [29955.0, null] },
              "pin": { "type": "line", "values": [null, 30010.5] } } }
```

Every value array aligns one-for-one with `times`; values are finite numbers
or `null`, never NaN/Infinity. Errors use `PluginError {code, message}`; messages
are limited to 512 bytes and must not expose host diagnostics. Browser-host
revision guards and failures are specified in the
[WASM contract](plugin-wasm-v1.md#5-history-and-live-semantics).

### Resumable fold

`FOLD` (operation 6) computes an anchored line indicator chunk by chunk. The host passes
back the state returned for the prefix, so earlier bars are not sent again. `HISTORY` is
unchanged.

**Descriptor.** `context.fold` must be exactly `"lines-v1"`, and:

* the descriptor is for bars, with `live: false` and no `periods`;
* `context.since` names an `anchor_point`, which is the only `time` or `anchor_point`
  parameter (`since` also excludes `history_revision_invariant`);
* there are 1 to 4 outputs, all `line` or `styled_line` in the `price` pane, without
  `readout_only` or `preview`.

An absent key means the operation is not offered; `null` is rejected. The ABI number stays
1 and existing modules need no rebuild. A reader that ignores unknown `context` keys sees
an ordinary History indicator. A strict reader that rejects unknown keys refuses the whole
descriptor, so omit the field for such hosts. Exhaustive Rust `ContextSpec` literals must
add `fold: None` or `..Default::default()`; exhaustive patterns must add `fold` or `..`.

**Request.** All six keys are required. An initial request sends `"state": null`; it does
not omit the key:

| Field | Value |
|---|---|
| `scope` | `Scope`; its timeframe must be supported and defines a positive `step` in seconds |
| `revision` | unsigned 64-bit integer |
| `anchor` | signed 64-bit integer > 0 with `anchor % step == step - 1`, equal to the time of the `since` parameter |
| `through` | signed 64-bit integer; `0` if and only if `state` is `null`, otherwise the time of the last bar in the sealed prefix |
| `state` | `null` initially, then the string returned for the sealed prefix, unchanged |
| `bars` | array of 1 to 1024 `InputBar` |

The first bar is at `anchor` initially and at `through + step` on resume. Each later bar is
exactly `step` after the previous one. A resumed `through` is on the same grid, at or after
`anchor`. Every required bar time must fit in a signed 64-bit integer; overflow is rejected,
never wrapped. State is 1 to 4096 bytes, written as lowercase hex without JSON escapes.

**Result.** `output` and `state` are both required, and `state` is never null. `output.times`
must equal the times of the request's `bars`. The result is compact JSON in this exact form,
with `series` keys in sorted order:

```json
{"output":{"times":[59],"series":{"trace":{"type":"line","values":[1.0]}}},"state":"ab"}
```

Here `ab` is an arbitrary one-byte state that shows the codec, not the state schema of the
example module. Readers must compare the original bytes with the canonical re-encoding, as
`fold::decode_result` does. This byte check applies to results only. Requests have no
canonical spelling: send the keyed form above, but do not treat decoder acceptance as proof
that a request used it.

**Limits.** A request is at most 1,048,576 bytes, checked before parsing. Bars are counted
while decoding, and the state length is checked before its bytes are allocated. A result is
at most 262,144 bytes, checked after encoding and again before a reader parses it. These
limits do not bound total heap use. Hosts need their own element budget and must validate
`output` against the descriptor.

The `export_fold!` adapter validates `output`, including that numbers are finite, before
encoding. The raw codec does not: callers of `fold::encode_result` must reject non-finite
numbers first.

**Author promises.** For the same module, scope, parameters and anchor:

* Given identical, continuous, ordered bars from the inclusive anchor, every valid
  partition into chunks gives the same values and final state as one logical pass, bit for
  bit, including null positions and the sign of zero. That pass may be longer than a single
  call allows.
* Output, state and errors do not depend on `revision`, and equal requests give identical
  result bytes. This does not permit reuse of `HISTORY` results across revisions.
* A folded value is bitwise equal to the `HISTORY` value for the same bar, including null
  positions and the sign of zero. This covers only rows that `HISTORY` actually outputs and
  whose identical, contiguous prefix, from the anchor to that row inclusive, is in its input
  and within the plugin's declared `HISTORY` span. That span includes the anchor bar and is
  at most `context.bars_for(tf) + 1` bars; if the plugin declares a smaller one, the smaller
  one applies. Presence of the anchor alone is not enough.

**Checkpoints.** A sealed checkpoint is the initial `through: 0` and `state: null`, or the
`state` of an accepted result with the time of its last bar as `through`, where every bar
from the anchor on is a verified close. The host must bind it to the exact module and
capability, resolved parameters, `scope`, anchor and verified unchanged prefix, and to any
source and series identity that `scope` does not express. Provenance cannot be inferred from
the time grid or the state schema: a state from other data can pass every check.

After a correction, discard every value at or after the corrected bar and every checkpoint
whose `through` is at or after it. Then refold the whole suffix from the latest remaining
sealed checkpoint. An error or rejected result never advances a checkpoint.

**Forming bar.** The host may also evaluate the one forming bar that comes next, alone in
its request. Every replacement starts from the same sealed `state` and `through`, and every
provisional state is discarded. Once the close is verified, evaluate that bar again from the
sealed checkpoint; only this accepted result advances it. The request has no finality or
preview signal, and the invocation, time and chunk length cannot prove that a bar is closed.
This is neither a live operation nor a [segment preview](#segment-preview).

## Authoring

Implement `cvd_indicator_sdk::Indicator` once, choosing the data domain, and
export it with `export_indicator!`:

```rust
impl Indicator for MyType {
    type Domain = Bars; // or Book
    fn descriptor() -> Descriptor { /* ... */ }
    fn new(params: &ParamValues) -> Result<Self, PluginError> { /* ... */ }
    fn compute(&mut self, i: BarsInput<'_>) -> Result<SeriesSet, PluginError> { /* ... */ }
}
export_indicator!(Bars: MyType);
```

A `Book` indicator's `compute` takes `&BookSnapshot` and returns `PriceLevels`
(see [Book indicators](#book-indicators)).
The macro emits the [WASM ABI](plugin-wasm-v1.md) exports on `wasm32` only;
there is no native C ABI. Native tests drive `author::Instance` or
`wasm::WasmGlue` directly. A module's descriptor must match its `Domain`
(a `Book` descriptor declares `order_book`; a `Bars` one must not): both
`cvd_describe` and `cvd_create` reject a mismatch as `incompatible`.

For a [resumable fold](#resumable-fold), also implement `fold::Fold`, set `context.fold`
and `context.since`, and replace the export with `export_fold!(MyType);`. Each step is
explicit: implementing the trait does not change the descriptor. With `export_indicator!`,
a descriptor that declares `fold` still loads, but operation 6 is unknown to the module.
With `export_fold!` but no `context.fold`, every fold call returns an error.

The state must hold everything needed to continue, because each call builds a fresh
indicator. Version its bytes and reject any you do not recognize. Sharing one step function
between `compute` and `fold` helps keep them bitwise equal; test several partitions. See the
[fold-lines example](../examples/fold-lines/src/lib.rs). Native tests can drive
`fold::FoldGlue`.

### Book indicators

A snapshot-only `Book` indicator needs only `compute`, which receives the full
book on every call:

```rust
use cvd_indicator_sdk::*;

const DEPTH: usize = 20;

/// Best `DEPTH` levels per side, highest price first.
fn top_rows(book: &BookSnapshot) -> Vec<PriceLevelRow> {
    let asks = book.asks.iter().take(DEPTH).rev().map(|l| PriceLevelRow { price: l[0], bid: 0.0, ask: l[1] });
    let bids = book.bids.iter().take(DEPTH).map(|l| PriceLevelRow { price: l[0], bid: l[1], ask: 0.0 });
    asks.chain(bids).collect()
}

fn levels(book: &BookSnapshot, rows: Vec<PriceLevelRow>) -> PriceLevels {
    PriceLevels { unit: book.base.clone(), best_bid: book.bids[0][0], best_ask: book.asks[0][0], rows }
}

struct TopBook;

impl Indicator for TopBook {
    type Domain = Book;
    fn descriptor() -> Descriptor { /* order_book input, one price_levels output */ }
    fn new(_: &ParamValues) -> Result<Self, PluginError> { Ok(TopBook) }
    fn compute(&mut self, book: &BookSnapshot) -> Result<PriceLevels, PluginError> {
        Ok(levels(book, top_rows(book)))
    }
}
export_indicator!(Book: TopBook);
```

To reuse work between calls, set `context.book_delta` and also implement
`book_update`. The same indicator, rebuilding rows only when a change can
affect them:

```rust
use cvd_indicator_sdk::{book::BookDelta, *};

struct TopBook { rows: Vec<PriceLevelRow> }

impl Indicator for TopBook {
    type Domain = Book;
    fn descriptor() -> Descriptor {
        // as before, plus:
        // context: ContextSpec { book_delta: true, ..Default::default() }
    }
    fn new(_: &ParamValues) -> Result<Self, PluginError> { Ok(TopBook { rows: Vec::new() }) }

    /// Full book: replace all cached state.
    fn compute(&mut self, book: &BookSnapshot) -> Result<PriceLevels, PluginError> {
        self.rows = top_rows(book);
        Ok(levels(book, self.rows.clone()))
    }

    /// `book` is the validated NEW full book, `delta` what changed.
    fn book_update(&mut self, book: &BookSnapshot, delta: &BookDelta) -> Result<PriceLevels, PluginError> {
        let visible = self.rows.len() < 2 * DEPTH
            || delta.asks.iter().any(|l| l[0] <= self.rows[0].price)
            || delta.bids.iter().any(|l| l[0] >= self.rows[self.rows.len() - 1].price);
        if visible {
            self.rows = top_rows(book);
        }
        Ok(levels(book, self.rows.clone()))
    }
}
export_indicator!(Book: TopBook);
```

* Always return the complete `PriceLevels`; for the same book, `compute` and
  `book_update` should return the same result.
* A delta does not carry the previous quantity. Running sums must keep the old
  value per level, or be recomputed from `book`.
* The default `book_update` returns an unsupported error, so opting in without
  implementing it fails on the first delta.
* Opt in only if it saves work. An indicator that rescans the whole book on
  every call gains nothing over plain `compute`.

Exact wire, validation and error
rules: [WASM contract §5a](plugin-wasm-v1.md#incremental-book-updates-op-5-optional).
