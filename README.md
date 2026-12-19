# Mycelium

Mycelium is being built as a protocol, developer toolchain, and compatible host system. Developers keep their existing source projects, add Mycelium integration, then use Mycelium to produce a signed release that a launcher, website, or other host can run without a separate per-app OS installation.

## Current implementation slice

The Rust workspace currently provides:

- `mycelium-core`: v0 release metadata, canonical payload hashing, Ed25519 signing and verification, artifact checks, static publisher pins, signed key-transition proofs, local trust-state validation/advancement, and an optional SemVer release-version floor policy.
- `mycelium-trust-store`: persistent OS credential-store backends for publisher trust state and the user's native launcher catalog, using the open-source `keyring` project (macOS Keychain, Windows Credential Manager, and Linux Secret Service). Catalog locations are kept separate from publisher trust and do not establish trust. Neither is a hardware monotonic counter; credential-store reset/restore or OS-account compromise can roll state back.
- `mycelium` CLI: `init`, `keygen`, `build`, `publish`, `run`, `verify`, `pin`, `fingerprint`, `transition`, `verify-transition`, `trust-state-init`, `trust-state-advance`, `trust-store-init`, `trust-store-advance`, optional HTTPS `discover`, and protected `catalog add/list/remove/launch` workflows for existing projects and publisher trust. It runs only a developer-configured build command; it does not generate app source. `publish` verifies a built release against its included public key and copies it atomically to a new local web-root or mounted publisher directory; it does not upload to a remote service or establish independent publisher trust. `run --origin https://…/` fetches a direct static release over HTTPS into bounded transient staging, checks publisher trust and release signature before fetching the artifact, streams and hashes the artifact to disk under its signed size limit, and does not persist a cache. `run --release-state <file>` optionally enforces a SemVer rollback floor after authenticating the release and verifying its artifact. `verify` can check a signature and artifact against no pin, an independently trusted `--pin`, or a `--state` file; `verify --release-state <file>` requires `--pin` or `--state` and checks/updates the optional SemVer floor. An unpinned check does not establish publisher identity; release-version rollback is not enforced unless a release-state file is explicitly supplied.
- `mycelium-sdk` (Rust) and `sdk/c`: initial guest-side declarations and checked convenience wrappers for the proposed host ABI.
- `mycelium-host`: an isolated Wasmi ABI v0 executor with module/import/export checks, fuel and resource limits, app-pin- or trust-state-bound startup, and a live guest session that accepts events without restarting the Wasm instance.
- `mycelium-desktop-host`: an experimental native shell using the open-source egui/eframe toolkit. It loads a local release directory, checks its publisher key against a separately supplied pin, trust-state file, or OS credential-store state, optionally checks and atomically updates a caller-maintained release-version floor, runs the live session, renders structured UI through trusted widgets, and displays bounded RGBA frames. File trust-state mode is not protected; OS credential-store mode is not rollback-proof against credential-store restore or OS-account compromise.
- `web-host/`: experimental static browser launcher/host prototypes. The launcher supports search and user-saved shortcuts to developer-controlled origins; the host independently pins an app/key, verifies signed releases and artifact hashes before loading, checks ABI v0 signatures and a declared 64 MiB memory ceiling, runs WebAssembly in a worker, and renders validated UI/frame output. It implements an opt-in, narrowly scoped HTTPS request profile with CORS, no ambient cookies, redirects rejected, bounded request/response rates and sizes, and per-launch consent. Launch transfers are cancellable; a mutable browser-local SemVer floor rejects stale releases. Real Chromium CI tests cover cross-origin launch/embedding, CSP parent policy, the mock API flow, cold transfers, interruption, rollback, offline, and 503 behavior. This remains a prototype, not a production security boundary: local storage is not secure rollback protection, and CPU/table/host-call controls, production deployment, revocation, and independent security review remain incomplete.
- `docs/protocol`: initial release, ABI, publisher key-transition, local trust-state, and experimental release-version-state proposals/schemas.

This is **not yet a complete Mycelium product or production host**. The experimental CLI now has optional HTTPS discovery of untrusted index locators and an OS-credential-store-backed native launcher catalog; these are not a Mycelium-operated public directory, do not create publisher trust, and have no graphical catalog UI. `catalog launch` still fetches the selected app from its publisher's HTTPS origin into transient staging. Peer-to-peer transport, automatic HTTPS mirror failover, and offline caching are not implemented. OS credential-store-backed publisher trust and catalog state are not hardware monotonic state; store reset/restore or OS-account compromise can alter/roll back data. Optional release-version state can reject SemVer downgrades, but an ordinary file can itself be edited, deleted, or restored from backup; rollback protection requires a protected monotonic store. The native reference host currently rejects signed releases requesting network egress or persistent storage. The experimental browser host now has an opt-in, scoped HTTPS network profile, but persistent storage, revocation/recovery, and broader app distribution are not implemented. Guest entrypoints run synchronously under fuel limits, which are not wall-clock deadlines; host UI event-rate policy remains a caller responsibility. CI runs the workspace suite, builds and executes test-only Rust and C++ guest fixtures through the native host, builds the Rust guest SDK for `wasm32-unknown-unknown`, and checks the C/C++ native wrappers. No sample app has been created; existing developer apps are not modified.

## Developer workflow (intended)

1. In an existing app repository, run `mycelium init` and configure its existing build command and Wasm artifact path.
2. Integrate the Mycelium SDK/ABI into that app. Optionally set `release_origins` in the generated `mycelium.json` project config to a list of canonical HTTPS release-directory URLs, for example `["https://publisher.example/apps/demo/"]`; this list is included in the signature and hosts must reject launches from unlisted directories. Omit the field (or leave it empty) for legacy-compatible, unbound releases.
3. Run the configured project build through `mycelium build`, which validates the module and emits `dist/mycelium/` containing a signed release descriptor, publisher public key, and Wasm artifact. The release directory must not already exist: output is staged and published as a complete directory, and existing output is not overwritten.
4. Publish the release directory at a developer-controlled HTTPS origin. For a locally mounted web root or sync folder, `mycelium publish --release-dir dist/mycelium --destination /srv/www/apps/demo/v0.1.0 --origin https://publisher.example/apps/demo/v0.1.0/` validates the release/artifact and atomically stages a new directory. This does not perform a remote upload; use the publisher's storage/deployment mechanism to place that directory at the advertised origin. An optional public HTTPS index can list publisher origins using [`docs/protocol/discovery-index-v0.md`](docs/protocol/discovery-index-v0.md); index results are untrusted locators and the publisher-signed release is verified before display. Peer-to-peer transport and automatic mirror failover remain unimplemented.
5. Build the experimental host and invoke it through `mycelium run`. The CLI requires an explicit host binary and one trust source. Local mode requires `--release` and a key; HTTPS mode uses `--origin` and fetches the publisher key from that origin unless `--key` is supplied. It never auto-trusts the downloaded key.

   ```sh
   cargo build -p mycelium-desktop-host
   cargo run -p mycelium-cli -- run \
     --release dist/mycelium/release.json \
     --key dist/mycelium/publisher.public.json \
     --host-binary target/debug/mycelium-desktop-host \
     --pin /path/to/independently-trusted-pin.json
   ```

   To launch from a publisher-controlled static HTTPS directory instead of local files, replace `--release` with `--origin`. The directory must contain `release.json`, `publisher.public.json`, and the artifact path named in the signed descriptor. The CLI disables redirects, bounds each response, verifies the signature against the chosen trust source before fetching the artifact, and stages files temporarily until the host exits; it does not create a persistent cache.

   ```sh
   cargo run -p mycelium-cli -- run \
     --origin https://publisher.example/apps/demo/ \
     --host-binary target/debug/mycelium-desktop-host \
     --pin /path/to/independently-trusted-pin.json
   ```

   Use `--state /path/to/trust-state.json` for caller-maintained state, or initialize OS credential-store-backed state once from an independently confirmed pin and choose `--os-trust-store`:

   ```sh
   mycelium trust-store-init --pin /path/to/independently-trusted-pin.json
   cargo run -p mycelium-cli -- run \
     --release dist/mycelium/release.json \
     --key dist/mycelium/publisher.public.json \
     --host-binary target/debug/mycelium-desktop-host \
     --os-trust-store
   ```

   The optional CLI discovery command reads a self-hosted HTTPS index and verifies matching publisher-signed release metadata without downloading Wasm. Discovery only locates apps; independently compare the displayed key fingerprint before initializing OS trust. Then save a native launcher shortcut and launch it on demand:

   ```sh
   mycelium discover --index https://directory.example/mycelium-index.json --query demo
   mycelium trust-store-init --pin /path/to/independently-verified-pin.json
   mycelium catalog add --app-id studio.demo --name Demo --origin https://publisher.example/apps/demo/
   mycelium catalog list
   mycelium catalog launch --app-id studio.demo --host-binary target/debug/mycelium-desktop-host
   ```

   `catalog add` refuses entries without OS-backed publisher trust; the catalog stores only the user-selected location and name in the OS credential store. Launch still verifies the signed release and artifact before running. Removing an entry leaves trust state intact; remove trust separately through the OS credential manager if needed. This prototype has no desktop catalog window, peer-to-peer fetching, or automatic mirror fallback.

   On key rotation, run `mycelium trust-store-advance --transition ... --previous-key ... --next-key ...` before launching the successor release. This uses the OS credential service, not a hardware monotonic counter; it cannot prevent rollback after store reset/restore or OS-account compromise. A `--state` file remains available for testing but is not protected.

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

This sandbox currently has no Rust toolchain, so these Cargo commands are configured in `.github/workflows/rust.yml`; the workflow also runs browser-host unit tests and a real Chromium HTTPS/CORS conformance fixture. That test is limited to generated local test origins and does not establish production-origin isolation or a security certification. See [`docs/mycelium-security-boundaries.md`](docs/mycelium-security-boundaries.md) for the intended threat boundaries and explicit non-goals. In particular, signatures are not malware detection, Wasm is not secrecy, the PDF host is not implemented, and the browser network demo is not Gmail/OAuth support.
