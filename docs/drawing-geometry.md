# Drawing geometry

Declare levels, lines, channels and filled zones that the host draws without running plugin code.

**Jump to:** [declare a tool](#declaring-a-tool) · [position and time](#position-and-time) ·
[labels](#labels) · [test](#test-the-package) · [limits](#compatibility-and-limits)

## Build one package

[Drawing Tools](https://github.com/k0Iry/cvd-indicators/tree/master/examples/drawing-tools) is a
complete package in the separate `cvd-indicators` repository, not this SDK. Paths to it below are
relative to a checkout of that repository. Build from that checkout's
root (so Cargo picks up the WASM memory limit):

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path examples/drawing-tools/Cargo.toml \
  --target wasm32-unknown-unknown --release --target-dir ../drawing-tools
out="$PWD/../drawing-tools/wasm32-unknown-unknown/release"
```

Import `drawing_tools.wasm` from `$out` in **Indicators**. One file adds nine tools to
**Draw**. To change a tool, edit its Rust declaration,
rebuild and reimport. In the current browser UI, a compatible
replacement, such as a color change, keeps saved drawings; an incompatible one is rejected if it
affects them. For a separate experiment, change the package ID and name before importing.

## Examples

Start in `examples/drawing-tools/src/lib.rs`; the files below are beside it. Each entry in `package().tools`
is a menu item, not a running indicator. A placed object owns its anchors. The host
handles preview, editing and export without calling the module on each frame.

* Levels (`levels.rs`): compare retracement with extension.
  Change a `bps` value to move a level, or generate a list as in the 12-level ladder.
* Channels (`channels.rs`): a third point sets the offset.
  Compare the midline at `5000` with the opposite rail at `-10000`.
* Zones (`zones.rs`): Range Box adds a diagonal to a finite
  band. Risk Reward uses two pairs of levels, one per exit. Repeating the entry level
  lets each fill share its exit's time span.

None of these requires a tool-specific host API.

## Declaring a tool

[Drawing packages](plugin-api-v1.md#drawing-packages) use ABI 1. A geometry tool has 2 or 3 anchors, in the order the user picks them, and 1 to 12 parts:

```json
{"id": "levels", "name": "My Levels", "anchors": ["start", "end"],
 "kind": {"geometry": [
   {"op": "level", "from": 0, "to": 1, "via": 0, "bps": 3820, "extend": "both",
    "label": "ratio", "color": "#d946ef", "width": 2, "fill": 0}
 ]},
 "color": "#475569", "width": 2}
```

The same part in Rust, inside `DrawingKind::Geometry(vec![...])`:

```rust
DrawingPart {
    op: DrawingOp::Level, from: 0, to: 1, via: 0, bps: 3820,
    extend: DrawingExtend::Both, label: DrawingLabel::Ratio,
    color: "#d946ef".into(), width: 2, fill: 0,
}
```

The tool's own `color` and `width` are still required and apply to its anchors. Each part
sets its own stroke. Every part field is required and numbers must be
whole. Unknown fields and out-of-range values are rejected.

| Field | Values | Meaning |
| --- | --- | --- |
| `op` | `level`, `line` | A horizontal level or a straight line |
| `from`, `to` | anchor index | Two different anchors, counted from 0 |
| `via` | anchor index | Same as `from`, except for a parallel line |
| `bps` | -100000 to 100000 | Signed position in hundredths of a percent |
| `extend` | `none`, `right`, `both` | Where the stroke continues past its two anchors |
| `label` | `none`, `price`, `ratio`, `both` | See [Labels](#labels) |
| `color` | `#RRGGBB` | Stroke and fill colour |
| `width` | 1 to 4 | Stroke width |
| `fill` | 0 to 40 | Fill opacity in percent; 0 is no fill |

* **Level:** `via` equals `from`. `bps` moves the price from `from` (0) to `to` (10000), so
  3820 is 38.2% of the way. Swap `from` and `to` to measure from the other end.
  Values below 0 or above 10000 lie outside the two prices: 16180 is 161.8% and -2360 is
  -23.6%.
* **Connecting line:** `via` equals `from` and `bps` is 0.
* **Parallel line:** `via` is a third anchor and `bps` is not 0. The line through `from`
  and `to` is shifted by that share of its price distance to `via`, measured at the candle
  of `via`. 5000 is halfway and 10000 passes through `via`. A negative
  value shifts the line to the opposite side.
* **Fill:** covers the area between a part and the one before it in the list. Both must
  have the same `op`, `from`, `to` and `extend`; the first part cannot have a fill.
* Every anchor must be used by at least one part.

## Position and time

Each stroke runs from the earlier to the later of its `from` and `to` candles, then follows
`extend`. Positions count candles, not elapsed time: a gap adds no width, and lines are
straight per candle.

The host controls snapping to a candle's OHLC prices; a tool has no field for it. The
horizontal shorthand does not snap.

A connecting line with both points on one candle is a finite vertical stroke without a
price label. A level that extends `right` or `both` also works with both points on one
candle: it stays horizontal and continues from that candle.

A level with `extend` set to `none`, and any parallel line, needs `from` and `to` on two
different candles. If one part of a drawing breaks this rule, the chart refuses the whole
placement or edit and says why. A refused placement creates nothing, and a refused edit
leaves the drawing at its previous points.

## Labels

* `price` shows the stroke's price at the newest loaded candle on the price axis, if the
  stroke reaches that candle.
* `ratio` shows only the percentage, in the plot, such as 38.2%, -0.01% or 161.8%.
* `both` shows the percentage in the plot and the price on the axis, as for `price`.
* `none` shows neither.

`ratio` and `both` are for levels only.

Price labels share the axis with all other labels.
When levels are close together, some may be offset or show only a tick.
A percentage that would run into a neighbouring stroke is left out. This does not affect
the price labels and ticks.

## Test the package

From the `cvd-indicators` root, run
`cargo test --locked --manifest-path examples/drawing-tools/Cargo.toml`.
Then import the built file and place each tool you changed, including with points on the
same candle and in reverse order.

## Compatibility and limits

* Existing packages keep working without a rebuild. A package that uses geometry, including
  Drawing Tools 1.1.0 and later, needs an updated host; older hosts reject it.
* In Rust, `DrawingKind` is no longer `Copy`. Borrow or clone it, and handle `Geometry` in
  exhaustive matches.
* `bps` reaches at most 10 times the anchor distance in either direction. A stroke outside
  the visible price range is not shown, and the price scale does not grow to include it.
* Curves and custom text are not supported.
* The host decides how long drawings are kept; see
  [what the browser keeps](../README.md#what-the-browser-keeps). Each drawing counts as one toward the shared limit of 32,
  however many parts it has.
