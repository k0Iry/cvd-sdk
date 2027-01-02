# Browser WASM plugin guide — `cvd-wasm` v1

A CVD indicator plugin is a standalone `wasm32-unknown-unknown` module. A
visitor imports it locally in the browser (Indicators → Import). The server
never loads, stores or runs plugins. It only serves base data. Plugins have no
imports, so they cannot reach the network.

This document defines the WASM module and browser-host contract. The shared
[JSON reference](plugin-api-v1.md) defines descriptors, bars, requests and outputs.

## 1. Quick start (Rust SDK)

Follow the [authoring guide](../README.md#write-your-own-plugin) to copy
[`examples/anchor-count`](../examples/anchor-count) (history only), pin the SDK, set the
memory limit, build the module and import it.
The SDK's `export_indicator!` supplies the exports; no wasm-bindgen or JS glue is
needed. Two kinds of module use another macro instead: `export_fold!` for
resumable folds (§5b) and `export_drawing_tools!` for
[drawing packages](plugin-api-v1.md#drawing-packages).

| To | Read |
|---|---|
| Fix a rejected module | [Module profile](#3-module-profile), [error codes](#6-runtime-failures-and-isolation) |
| Implement the ABI without the SDK | [Exports](#4-exports-advanced-abi-reference) |
| Get history and live updates right | [History and live semantics](#5-history-and-live-semantics) |
| Read the live order book | [Order-book plugins](#5a-live-order-book-plugins-op-4), [incremental updates](#incremental-book-updates-op-5-optional) |
| Resume from saved state | [Resumable folds](#5b-resumable-folds-op-6-optional) |
| Check deadlines and recovery | [Runtime, failures and isolation](#6-runtime-failures-and-isolation) |

Shared fields:
[Descriptor](plugin-api-v1.md#4-descriptor) ·
[Canonical input](plugin-api-v1.md#5-canonical-input-inputbar).

## 2. Base data your plugin sees

- Bars are canonical and renderable only, scoped to the requested source and
  timeframe.
- A missing or invalidated bucket is *missing*, not zero. The host never
  passes a window that bridges an invalid bucket; such a request ends as
  `unavailable` / `invalid_input_window` and earlier values are withdrawn.
- Cumulative CVD (`cvd_usdt`, aggregate `ac`) is computed by the server and is
  authoritative. Do not recompute it.

Network producer-epoch and invalidation recovery are the host's job. The
request revision and `seq` rules in §5 remain part of this ABI.

## 3. Module profile

The host checks the module in the plugin Worker before `WebAssembly.compile`.
Compile remains the final validity check.

- File ≤ 16 MiB; magic `\0asm`, version 1 (core module, not a component).
- No imports (`forbidden_import`). No start section (`forbidden_start`).
- Exactly one defined memory, exported as `memory`; not shared, not memory64;
  initial ≤ 256 pages (16 MiB); **declared max required**, ≤ 8192 pages
  (512 MiB) (`bad_memory`). The browser enforces the max on every grow.
- At most one table, `funcref` only; **declared max required**, ≤ 65 536 and
  ≥ min (`bad_table` / `resource_limit`).
- Counts: types ≤ 4096 (arity ≤ 64), functions ≤ 100 000, exports ≤ 64
  (`resource_limit`). Sections 0 (custom), 1–7 and 9–12 only; others →
  `unsupported_feature`.
- Exports: exactly the set below, plus optional globals `__data_end` and
  `__heap_base`. Others → `unexpected_export`; missing or wrong types →
  `missing_export` / `bad_signature`.

## 4. Exports (advanced ABI reference)

All scalars are `i32`.

| export | signature | meaning |
|---|---|---|
| `memory` | memory 0 | private linear memory |
| `cvd_wasm_abi_version` | `() -> i32` | returns 1 |
| `cvd_alloc` | `(len) -> ptr` | input buffer, `1..=32 MiB`; 0 = failure |
| `cvd_dealloc` | `(ptr, len)` | frees a `cvd_alloc` buffer |
| `cvd_describe` | `() -> status` | Descriptor JSON, or a [drawing package](plugin-api-v1.md#drawing-packages), in the result slot |
| `cvd_create` | `(ptr, len) -> status` | creates the one instance from params JSON; a second call → 3 |
| `cvd_invoke` | `(op, ptr, len) -> status` | op 1 History, 2 LiveInit, 3 LiveUpdate; op 4 Book (full snapshot) only for descriptors declaring the `order_book` input + `price_levels` output (§5a; bar plugins reject it); op 5 BookUpdate only for book descriptors that also set `context.book_delta` (§5a); op 6 Fold only for bar descriptors that set `context.fold` (§5b). |
| `cvd_destroy` | `() -> ()` | idempotent |
| `cvd_result_ptr` / `cvd_result_len` | `() -> i32` | location of the last result |

Status: 0 OK, 1 ERROR (`PluginError` JSON in the result slot), 2 PANIC
(reserved; a wasm panic is a trap), 3 INVALID_ARGUMENT.

A drawing package uses the same ABI 1. The host calls its `cvd_describe` and
`cvd_create` only at import, within the usual limits, and never calls `cvd_invoke`.
Placing, moving or deleting a drawing runs no guest code.

**Buffers and results.**

- The host calls `cvd_alloc(n)`, checks `ptr != 0 && ptr + n ≤ memory size`,
  writes the input, and calls the export.
- The result slot is valid from the return of `cvd_describe` / `cvd_create` /
  `cvd_invoke`. Calling `cvd_result_ptr` / `cvd_result_len` does **not**
  invalidate it; any other subsequent export call, including `cvd_dealloc`,
  may. The host therefore **copies the result before** calling `cvd_dealloc`.
  A trap in `cvd_dealloc` is a fatal `trap`.
- A zero-length region passes the region check, and a successful `cvd_create`
  may return an empty result. A successful `cvd_describe` / `cvd_invoke` must
  still return valid Descriptor / Output JSON, or for op 6 the wrapper in §5b;
  empty bytes fail validation.
- Result regions are bounds-checked in 64-bit arithmetic; a bad region is the
  fatal `invalid_output_region`.

**Size limits.** Input ≤ 32 MiB, output ≤ 32 MiB, descriptor ≤ 256 KiB,
params ≤ 64 KiB, memory ≤ 512 MiB (checked after each call: `memory_limit`).
Op 6 has tighter input and output limits (§5b).

## 5. History and live semantics

- **History (op 1) is stateless.** It runs on a fresh instance built from the
  params given to `cvd_create`, then drops it. It never reads or changes the
  live instance. Identical requests must return identical bytes.
- **Revision-invariant history (optional).** A bar descriptor may set
  `context.history_revision_invariant: true` to promise that history output and
  success/error do not depend on the request `revision` alone, given identical
  scope, params, bars (including warm-up), `output_from` and `periods`. The host
  may then reuse a result across revisions for identical inputs; it skips this
  optimization for contexts with `periods`. Absent means `false`. The request
  still carries `revision`, all existing checks still apply, live ops are
  unaffected, and the ABI version is unchanged. `true` on an `order_book`
  descriptor is rejected.
- **Live (op 2/3)** runs on the one persistent instance from `cvd_create`.
  LiveInit requires `descriptor.live`.
- Non-SDK modules must follow the same rule.

**Output shape.** Output must validate against the descriptor and the expected
times: `bars[output_from..]` for History, the last bar for LiveInit, and the
touched suffix of the live window for LiveUpdate.

**Live guards** (the host mirrors the SDK):

- the window is capped at `context.bars_for(tf) + 1 + LIVE_REPLACE_SLACK`;
- the revision is fixed per session (`stale_revision`);
- `seq` must be exactly last + 1 (`sequence_gap`);
- a replace must target a bar inside the window; if the earliest touched bar
  was already trimmed, the update fails (`delta exceeds live window`).

Host live state changes only after a validated OK. Rejections and
`plugin_error` leave it unchanged.

## 5a. Live order-book plugins (op 4)

A book plugin uses the same exports and ABI version. Its descriptor declares
`"inputs": ["order_book"]`, exactly one output with `"type": "price_levels"`
and `"live": false`; it never receives bar operations, and bar plugins never
receive op 4 or 5. Implement `cvd_indicator_sdk::Indicator` with `type Domain = Book`
(`compute(&mut self, &BookSnapshot) -> PriceLevels`) and call
`export_indicator!(Book: MyBook)`; the instance persists across snapshots.

- **Input (`BookSnapshot`)**: one source only (`source.exchange/market/symbol`,
  `base`, `quote`), `generation`, `seq`, `bids` best first and `asks` best
  first as `[price, base_quantity]` (at most `MAX_BOOK_LEVELS` = 5000 per
  side), positive exchange time, and `coverage.bid_floor/ask_ceiling`
  (positive, `bid_floor < ask_ceiling`). Quantities are always base-asset
  units (inverse/contract venues are converted by the server). `seq` is an
  opaque revision scoped to the source and `generation`: only order within one
  generation is meaningful; it may be the exchange's update id or a server
  revision. Coverage is exactly the levels supplied, not the venue's full
  book: e.g. Binance futures publish at most 1000 levels per side, spot and
  Coinbase up to 5000 (Coinbase as a window anchored at the mid). Levels
  outside coverage are unknown, not zero. Only live, validated books are
  delivered; syncing/stale books are withdrawn by the host.
- **Output (`PriceLevels`)**: `unit`, `best_bid`/`best_ask` echoing the input,
  and 1–400 `rows` of `{price, bid, ask}` strictly descending by price, with
  positive prices. A grouped bucket may extend past the supplied coverage edge.
- The host checks structure, resources, source and BBO; it does not recompute
  the plugin's grouping or quantities. Rows are the plugin's view of the
  supplied depth. A parameter the current book cannot satisfy (for example a
  price group wider than the bid price) should return `invalid_params`; the
  panel shows the fault and recovers when the parameters change.
- The server serves BTC and ETH books (`/book` WebSocket, memory only) for the
  configured Binance spot/USDⓈ-M/COIN-M, Coinbase Exchange spot and Coinbase
  DRB USDC perpetual sources; other sources show "unavailable".

### Incremental book updates (op 5, optional)

Op 5 uses the same exports as op 4. A book descriptor opts in with `"context": { "bars": 0, "book_delta": true }`.
The field defaults to `false`, is omitted when false, and is invalid on a bar
descriptor. The input sent to the plugin is the only thing that changes; the
result is the same complete `PriceLevels`, never a patch.

| | without `book_delta` | with `book_delta: true` |
|---|---|---|
| op 4 | every call, full `BookSnapshot` | initialises or resets the basis |
| op 5 | never sent | may be sent after a successful op 4 or op 5 |

The host may send op 4 instead of op 5 at any time, and does so whenever it has
no accepted basis (first call, reload, resync, source or generation change,
tick-size change, after an error). A plugin must therefore always support op 4.

**Input (`BookDelta`)** has the same flat fields as `BookSnapshot`, plus
`base_seq`; `bids`/`asks` hold only the changed levels. Given this accepted
basis (op 4):

```json
{ "source": { "exchange": "binance", "market": "usdm", "symbol": "BTC" },
  "base": "BTC", "quote": "USDT", "generation": 1, "seq": 5,
  "exchange_time_ms": 1700000000000,
  "bids": [[100.0, 1.0], [99.0, 2.0]],
  "asks": [[101.0, 3.0], [102.0, 4.0]],
  "coverage": { "bid_floor": 99.0, "ask_ceiling": 102.0 } }
```

this delta (op 5) changes the 100 bid, removes the 99 bid and adds a 98.5 bid
and a 101.5 ask:

```json
{ "source": { "exchange": "binance", "market": "usdm", "symbol": "BTC" },
  "base": "BTC", "quote": "USDT", "generation": 1, "base_seq": 5, "seq": 9,
  "exchange_time_ms": 1700000000250,
  "bids": [[100.0, 1.5], [99.0, 0.0], [98.5, 2.0]],
  "asks": [[101.5, 0.75]],
  "coverage": { "bid_floor": 98.5, "ask_ceiling": 102.0 } }
```

and yields this new full book:

```json
{ "source": { "exchange": "binance", "market": "usdm", "symbol": "BTC" },
  "base": "BTC", "quote": "USDT", "generation": 1, "seq": 9,
  "exchange_time_ms": 1700000000250,
  "bids": [[100.0, 1.5], [98.5, 2.0]],
  "asks": [[101.0, 3.0], [101.5, 0.75], [102.0, 4.0]],
  "coverage": { "bid_floor": 98.5, "ask_ceiling": 102.0 } }
```

**Validation.** Host and SDK check every delta independently, each against its
own retained basis:

- `source`, `base`, `quote`, `generation` and `tick_size` (including its
  absence) equal the basis.
- `base_seq` equals the basis `seq`, and `seq > base_seq`. `seq` is opaque:
  gaps are normal, because one delta may cover several server revisions.
- Each patch is `[price, base_quantity]` with the **absolute** new quantity,
  not a difference. 0 removes the level; removing a level that is not in the
  basis is an error.
- Each side is strictly ordered best first with unique prices, at most
  2 × `MAX_BOOK_LEVELS` patches. One or both sides may be empty.
- `exchange_time_ms` and `coverage` replace the old values. The merged book must
  pass every `BookSnapshot` check above, so levels that fall outside new
  coverage must be removed explicitly.

**State and errors.**

- The basis advances only after a successful call: the new full book becomes
  the basis of the next delta. Op 5 without a basis is rejected.
- Any op 4 or op 5 error loses the basis. The next call must be op 4; a failed
  delta is never retried or patched over.
- Op 4 fully replaces plugin state. Caches must not carry anything over from
  earlier books, including state left half-updated by a failed op 5.
- Output is validated against the new full book, so `best_bid`/`best_ask` echo
  that book, not the patch.
- The host and an SDK plugin each retain one full book for an opted-in
  instance, not a history. Plugins that do not opt in retain nothing extra.

Op 5 is not the server's `/book` `book_delta` frame. The panel still rebuilds
full depth from those; the two formats have separate rules.

**SDK.** Opt in through the descriptor and implement `book_update`; see
[book authoring](plugin-api-v1.md#book-indicators). The SDK validates the delta,
merges it (`BookDelta::apply`) and passes both the new full book and the change.
Modules written without the SDK must keep the basis and apply the rules above
themselves.

## 5b. Resumable folds (op 6, optional)

A bar descriptor opts in with `context.fold: "lines-v1"`. See the
[fold contract](plugin-api-v1.md#resumable-fold) for requirements and request
fields. ABI version 1 and ops 1–5 are unchanged.

**SDK.** Implement `Fold` and call `export_fold!(T)` **instead of**
`export_indicator!`; see [`examples/fold-lines`](../examples/fold-lines). With the
wrong macro, describe, create and op 1 can work, but op 6 returns status 3.
`export_fold!` checks the `Fold` bound only on `wasm32`, so build that target too.

- **Calls.** Each fold uses a fresh indicator built from the `cvd_create` params.
  A rejected second create retains those params; `cvd_destroy` clears them and the
  result. Every op 6 call hides the previous result, even if it fails.
- **Result.** Success returns `{"output": <Output>, "state": "<lowercase hex>"}`,
  not a bare Output. The output covers exactly the request bars.
- **Limits.** Request ≤ 1 MiB with 1–1024 bars; result ≤ 256 KiB; decoded state
  1–4096 bytes.
- **Committed rows.** Advance the sealed `state` and `through` only after accepting
  the result for a verified closed prefix.
- **Provisional row.** The host may also evaluate one forming row, the next after
  `through`. Nothing marks it as forming: invocation, time and length never prove
  finality. Evaluate each replacement from the same sealed `state` and `through`,
  and discard every provisional state. Re-evaluate the verified close from the
  sealed checkpoint. This is neither a live op (2/3) nor a drawing preview.
- **Equivalence.** For fixed scope, params and anchor, and identical continuous
  bars from the inclusive anchor, any valid chunking gives the same values and
  final state as one logical pass, which may exceed the limit of a single call.
- **History parity.** Values match bit for bit, including null positions and signed
  zero, only on actual History output rows whose identical contiguous
  anchor-to-row prefix fits the declared span (at most `bars_for(tf) + 1` bars,
  anchor included). An anchor being present is not enough.
- **Revision.** Output, state and errors do not depend on `revision`. This gives no
  permission to reuse History results across revisions.

**Host checks.** Check the status and bound the result region before copying, for
errors too. On status 0, enforce an element budget before parsing, require the
original bytes to be the canonical encoding, then check times, keys, kinds, lengths
and finite values against the request and descriptor; the raw codec does not check
the descriptor. Status 1 or 3 commits nothing and is not a general cue to fall back
to History. Traps remain fatal (§6).

## 6. Runtime, failures and isolation

- Each instance runs in its own Worker with its own memory and an empty import
  object. No plugin JS is run, and untrusted bytes are never parsed on the UI
  thread. At most one request is in flight per instance (`busy`).
- Any trap is fatal: the Worker is terminated and the instance retired.
- Default deadlines: compile + validate 10 s; instantiate + describe +
  create 5 s; each compute 5 s. Overrides must be known keys in
  (0, 60000] ms (`bad_limits`). Expiry → `deadline` (fatal).
- Cancellation is physical. Superseding a running request rejects it with
  `superseded` and terminates that Worker.
- After any fatal error (`superseded`, `deadline`, `trap`, …) or `disable`,
  the instance is stale. The app must load it again and, for live, resend
  LiveInit before LiveUpdate. No old state survives.
- A plugin error is reported as `plugin_error` with `<public code>: <fixed
  message>`.

Error codes: `module_too_large, bad_magic, bad_module, malformed_module,
forbidden_import, forbidden_start, bad_memory, bad_table, resource_limit,
unsupported_feature, missing_export, bad_signature, unexpected_export,
abi_mismatch, bad_descriptor, invalid_output_region, invalid_output,
plugin_error, invalid_input, input_too_large, sequence_gap, stale_revision,
memory_limit, trap, deadline, poisoned, stale, busy, superseded, disabled,
replaced, worker_failed, post_failed, bad_limits, bad_command, lifecycle`.

Host internals (Worker messages, fence controller, host FFI) are not part of
the author contract.
