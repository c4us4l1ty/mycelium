# Mycelium

Mycelium is being built as a protocol, developer toolchain, and compatible host system. Developers keep their existing source projects, add Mycelium integration, then use Mycelium to produce a signed release that a launcher, website, or other host can run without a separate per-app OS installation.

## Current implementation slice

The Rust workspace currently provides:

- `mycelium-core`: v0 release metadata, canonical payload hashing, Ed25519 signing and verification, artifact checks, static publisher pins, signed key-transition proofs, and local trust-state validation/advancement.
- `mycelium` CLI: `init`, `keygen`, `build`, `verify`, `pin`, `fingerprint`, `transition`, `verify-transition`, `trust-state-init`, and `trust-state-advance` for existing projects and publisher trust workflows. It runs only a developer-configured build command; it does not generate app source. `verify` can check a signature and artifact against no pin, an independently trusted `--pin`, or `--state`. An unpinned check does not establish publisher identity; local trust state is not protected against tampering or rollback by this CLI and does not enforce release-version rollback.
- `mycelium-sdk` (Rust) and `sdk/c`: initial guest-side declarations for the proposed host ABI.
- `docs/protocol`: initial release, ABI, publisher key-transition, and local trust-state proposals/schemas.

This is **not yet a complete Mycelium runtime or production system**. A compatible host/runtime and complete verify-to-execution path, ledger adapter, discovery and transport, network capability enforcement, revocation/recovery, protected host trust state, and end-to-end app integration remain unfinished. CI compiles the Rust guest SDK for `wasm32-unknown-unknown` and runs C/C++ native header syntax checks; C/C++ Wasm compilation and end-to-end host integration remain pending. No sample app has been created; the existing developer apps are not modified.

## Developer workflow (intended)

1. In an existing app repository, run `mycelium init` and configure its existing build command and Wasm artifact path.
2. Integrate the Mycelium SDK/ABI into that app.
3. Run the configured project build through `mycelium build`, which validates the module and emits `dist/mycelium/` containing a signed release descriptor, publisher public key, and Wasm artifact. The release directory must not already exist: output is staged and published as a complete directory, and existing output is not overwritten.
4. Publish that release directory at a developer-controlled origin. Hosts will resolve and verify it at launch; they do not install a separate per-app OS package.

The current target is `wasm32-unknown-unknown` with ABI `mycelium.host.v0`. The ABI and the host implementation are still under active design.

## Build and test

Rust 1.88+ and Cargo are required:

```sh
cargo test --workspace
cargo build -p mycelium-sdk --target wasm32-unknown-unknown
cargo run -p mycelium-cli -- --help
# From an existing app repository:
cargo run --manifest-path /path/to/mycelium/Cargo.toml -p mycelium-cli -- init
```

This sandbox currently has no Rust toolchain, so these commands are also configured in `.github/workflows/rust.yml`. The workflow compiles/tests the workspace and builds the Rust SDK for the Wasm target. No production-security claim is made by this initial implementation.
