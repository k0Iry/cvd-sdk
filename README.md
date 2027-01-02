# cvd-sdk

Rust SDK for writing CVD indicator plugins. An indicator is an ordinary Rust crate that builds to a WebAssembly module and runs in the browser inside a CVD host.

This repository contains:

- [`crates/indicator-sdk`](crates/indicator-sdk): the `cvd-indicator-sdk` crate, with the authoring types and the browser WASM plugin ABI.
- [`examples/anchor-count`](examples/anchor-count): a small, complete plugin that computes history only (`live: false`).
- [`examples/fold-lines`](examples/fold-lines): a plugin that also supports the optional resumable fold, which extends a closed prefix from a compact state.

The host application is not included. More indicators are maintained in [k0Iry/cvd-indicators](https://github.com/k0Iry/cvd-indicators).

## Quickstart

Install Rust through [rustup](https://rustup.rs), which picks up the toolchain pinned in this repository. Then, from the repository root, add the WASM target:

```sh
rustup target add wasm32-unknown-unknown
```

Test the SDK natively and check that it builds for WASM:

```sh
cargo test --locked
cargo build --locked --target wasm32-unknown-unknown --profile wasm-release
```

Each example is its own workspace with its own lockfile, so run its commands from its directory. For `anchor-count`:

```sh
cd examples/anchor-count
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
```

The plugin is written to `target/wasm32-unknown-unknown/release/anchor_count.wasm`, relative to the example directory.

For `fold-lines`, start again from the repository root:

```sh
cd examples/fold-lines
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
```

The plugin is written to `target/wasm32-unknown-unknown/release/fold_lines.wasm`, relative to that directory.

### Import and apply

Import the `.wasm` file into a CVD host that supports the SDK's ABI version, then apply the indicator to a chart. For `anchor-count`, also set **Start** to the exact time of a bar in the loaded window. Until you do, every value is null and nothing is drawn.

## Write your own plugin

Start from `examples/anchor-count`. Its source shows the whole shape of a plugin: a `Descriptor`, parameters, and an `Indicator` implementation.

To support [resumable fold](docs/plugin-api-v1.md#resumable-fold), start from `examples/fold-lines` instead. It sets `context.fold`, implements `Fold`, and exports the plugin with `export_fold!(T)` in place of `export_indicator!(Bars: T)`.

In your own repository, depend on the SDK by Git revision. Replace `<commit-sha>` with the full SHA of the commit you want to use:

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

Cargo ignores profiles defined by dependencies, so the release profile must be in your own workspace root. Run `cargo build` once to create `Cargo.lock`, commit it, and use `--locked` from then on.

### Keep the WASM memory limit

The maximum memory setting for WASM builds is in [`.cargo/config.toml`](.cargo/config.toml). Cargo does not read configuration from dependencies, so a downstream plugin does not inherit it:

1. Copy `.cargo/config.toml` from the SDK revision you pinned to `.cargo/config.toml` in your repository root. If you already have that file, merge the settings.
2. Run Cargo from your repository root or a directory below it. Cargo finds configuration from the current directory upward, not from `--manifest-path`.
3. Leave the `RUSTFLAGS` environment variable unset for WASM builds. It takes precedence over `rustflags` set in the configuration file.

When you change the SDK revision, check whether this file changed too.

## Documentation

- API reference: run `cargo doc --locked --no-deps --open` from the repository root.
- [Plugin data and operations](docs/plugin-api-v1.md)
- [WebAssembly ABI](docs/plugin-wasm-v1.md)
- [Drawing geometry](docs/drawing-geometry.md)

## Provenance

The SDK crate was extracted unchanged from `k0Iry/cvd-core` at commit `1ecfefa33c93e9b37abdb5282c1c0346539f95a9`. The example comes from `tests/fixtures/wasm/anchor-count` at the same commit, with its SDK dependency path adjusted for this repository.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
