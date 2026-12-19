# Mycelium

Mycelium is being built as a protocol, developer toolchain, and compatible host system. Developers keep their existing source projects, add Mycelium integration, then use Mycelium to produce a signed release that a launcher, website, or other host can run without a separate per-app OS installation.

## Current implementation slice

The Rust workspace currently provides:

- `mycelium-core`: v0 release metadata, canonical payload hashing, Ed25519 signing and verification, artifact checks, static publisher pins, signed key-transition proofs, and local trust-state validation/advancement.
- `mycelium` CLI: `init`, `keygen`, `build`, `verify`, `pin`, `fingerprint`, `transition`, `verify-transition`, `trust-state-init`, and `trust-state-advance` for existing projects and publisher trust workflows. It runs only a developer-configured build command; it does not generate app source. `verify` can check a signature and artifact against no pin, an independently trusted `--pin`, or `--state`. An unpinned check does not establish publisher identity; local trust state is not protected against tampering or rollback by this CLI and does not enforce release-version rollback.
- `mycelium-sdk` (Rust) and `sdk/c`: initial guest-side declarations and checked convenience wrappers for the proposed host ABI.
- `mycelium-host`: an isolated Wasmi ABI v0 executor with module/import/export checks, fuel and resource limits, app-pin- or trust-state-bound startup, and a live guest session that accepts events without restarting the Wasm instance.
- `mycelium-desktop-host`: an experimental native shell using the open-source egui/eframe toolkit. It loads a local release directory, checks its publisher key against a separately supplied pin or trust-state file, runs the live session, renders structured UI through trusted widgets, and displays bounded RGBA frames. Supplied trust-state files are not protected against local tampering or rollback.
- `docs/protocol`: initial release, ABI, publisher key-transition, and local trust-state proposals/schemas.

This is **not yet a complete Mycelium product or production host**. The desktop host is local-file-only: remote discovery/transport, protected persistent trust state and rollback policy, network/storage capabilities, revocation/recovery, and app distribution are not implemented. Guest entrypoints run synchronously under fuel limits, which are not wall-clock deadlines; host UI event-rate policy remains a caller responsibility. CI runs the workspace suite, builds the Rust guest SDK for `wasm32-unknown-unknown`, and checks the C/C++ native wrappers. No sample app has been created; existing developer apps are not modified.

## Developer workflow (intended)

1. In an existing app repository, run `mycelium init` and configure its existing build command and Wasm artifact path.
2. Integrate the Mycelium SDK/ABI into that app.
3. Run the configured project build through `mycelium build`, which validates the module and emits `dist/mycelium/` containing a signed release descriptor, publisher public key, and Wasm artifact. The release directory must not already exist: output is staged and published as a complete directory, and existing output is not overwritten.
4. Publish that release directory at a developer-controlled origin. Remote resolution and fetching are not implemented by the current desktop host.
5. For a local native test, run the experimental host with either a pin obtained and trusted independently or an existing trust-state file:

   ```sh
   cargo run -p mycelium-desktop-host -- \
     --release dist/mycelium/release.json \
     --key dist/mycelium/publisher.public.json \
     --pin /path/to/independently-trusted-pin.json
   ```

   To use key-transition state initialized from a trusted pin, replace `--pin` with `--state /path/to/trust-state.json`. The state file is caller-maintained and is not protected against local tampering or rollback; this is not a secure persistent trust store.

The current guest target is `wasm32-unknown-unknown` with ABI `mycelium.host.v0`. The ABI and compatible-host ecosystem are still under active development.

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
