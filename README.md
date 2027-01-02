# cvd-sdk

Rust types and a WebAssembly ABI for browser indicators and drawing tools.
This is the [SDK](crates/indicator-sdk), not the chart app. For ready-to-import
files, see [public indicators](https://github.com/k0Iry/cvd-indicators#use).

[Build an example](#quickstart) · [Write a plugin](#write-your-own-plugin) · [API and ABI](#documentation)

## Quickstart

Use [rustup](https://rustup.rs) and Rust 1.96 or later. From this repository's
root, build one example in its own workspace. Each has its own lockfile.

```sh
rustup target add wasm32-unknown-unknown
cd examples/anchor-count  # or examples/fold-lines
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
```

### Import and apply

Open **Indicators → Import** in a compatible CVD chart. Choose the file under
`target/wasm32-unknown-unknown/release/` **inside the example directory**:

- [anchor_count.wasm](examples/anchor-count): enable the indicator, pick an exact
  candle in **Params → Start** and apply. Without that bar the count is empty.
- [fold_lines.wasm](examples/fold-lines): on a fold-capable host, use **Draw →
  Computed · saved per timeframe** and pick a candle to start a price line.

### What the browser keeps

These are current **host** choices, not SDK guarantees. Files and settings stay in
this browser profile for this site. Clearing site data removes them.

| Action | After reload |
| --- | --- |
| Draw with a [geometry package](docs/plugin-api-v1.md#drawing-packages) | Saved points follow the same market and Source/Agg mode across timeframes. |
| Draw a computed indicator | The definition returns on the same market, mode and timeframe. |
| Indicators → Place, Replay, Follow or Extended | Temporary; only the saved original remains, if any. |

Compatible drawing package updates keep saved drawings; incompatible updates that
affect them are rejected. Confirming removal deletes them.

## Write your own plugin

Start from `examples/anchor-count` for a history calculation, or `examples/fold-lines`
for [resumable folds](docs/plugin-api-v1.md#resumable-fold) (`context.fold`, `Fold`,
`export_fold!(T)` instead of `export_indicator!(Bars: T)`). For geometry without
computation, use [Drawing Tools](https://github.com/k0Iry/cvd-indicators/tree/master/examples/drawing-tools).

Copy the example to your repository. Change the crate name, descriptor ID, display
name and description. Set up Cargo and the memory limit below before building.

### Set up Cargo

Replace the example's `path` dependency with a Git revision, where `<commit-sha>` is the full SHA of the commit you want to use. Your `Cargo.toml` needs these settings:

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
cvd-indicator-sdk = { git = "https://github.com/k0Iry/cvd-sdk.git", rev = "<commit-sha>" }

[profile.release]
opt-level = "s"
lto = true
panic = "abort"
codegen-units = 1
```

Profiles belong at the workspace root. Keep `[workspace]` for a standalone crate.
To join a workspace, remove that empty table, register the member and move the
profile to the root. The SDK toolchain pin does not carry over. Update `Cargo.lock`
with the new dependency, commit it and use `--locked` thereafter.

### Keep the WASM memory limit

The maximum memory setting for WASM builds is in [`.cargo/config.toml`](.cargo/config.toml). Cargo does not read configuration from dependencies, so a downstream plugin does not inherit it:

1. Copy `.cargo/config.toml` from the SDK revision you pinned to `.cargo/config.toml` in your repository root. If you already have that file, merge the settings.
2. Run Cargo from your repository root or a directory below it. Cargo finds configuration from the current directory upward, not from `--manifest-path`.
3. Leave the `RUSTFLAGS` environment variable unset for WASM builds. It takes precedence over `rustflags` set in the configuration file.

When you change the SDK revision, check whether this file changed too.

## Documentation

From the SDK repository root (not an example), check the library itself:

```sh
cargo test --locked
cargo build --locked --target wasm32-unknown-unknown --profile wasm-release
```

- API reference: run `cargo doc --locked --no-deps --open` from the repository root.
- [Plugin data and operations](docs/plugin-api-v1.md): descriptors, parameters, outputs, bars, requests and the Rust traits.
- [WebAssembly ABI](docs/plugin-wasm-v1.md): exports, limits, live and order-book rules, errors and isolation.
- [Drawing geometry](docs/drawing-geometry.md): levels, lines, channels and zones without computation.

## Provenance

The original SDK crate was extracted unchanged from `k0Iry/cvd-core` at commit `1ecfefa33c93e9b37abdb5282c1c0346539f95a9`. The `anchor-count` example comes from `tests/fixtures/wasm/anchor-count` at the same commit, with its SDK dependency path adjusted for this repository.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
