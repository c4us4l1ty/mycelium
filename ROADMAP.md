# Mycelium Roadmap

> **Status:** Working roadmap for review. This is an execution plan, not a claim that any component is implemented. `Spore`, the ABI surface, and the exact ledger implementation remain provisional until tested.
>
> For the sequenced, evidence-based closeout plan for Phases 1–3, see [`docs/phase1-3-completion-roadmap.md`](docs/phase1-3-completion-roadmap.md).

## Guiding principle

> **Don't limit to conventional thinking.**
>
> **Don't ask what software/normal computation digitally can do — ask what new capability becomes possible when you combine unconventional innovations, existing hardware, and new software architectures. — this is crucial.**

This principle applies to the whole project, not just a “weird targets” feature list. Mycelium should look for new capabilities at the intersections of software, physical devices, media, networks, and computation. Keep experiments grounded in testable constraints: propose boldly, measure honestly, and distinguish a demonstrated capability from an attractive hypothesis.

## 1. The ambition

Mycelium is a developer tool and protocol for making apps work through compatible hosts without requiring a separate user-managed app installation for each app. Developers create their apps as they normally would, in their chosen language and framework, and integrate Mycelium support into the app/project. Once ready, they use Mycelium to produce and publish a supported realization rather than make a platform-specific store artifact such as an Android `.aab`. Mycelium is a way to make conventional app stores optional—not a mandatory replacement store or a Mycelium-only authoring environment.

The user's app is not installed/downloaded as a separate APK, `.aab`, or desktop package. The user opens it through a host: for example, a Mycelium launcher that lists developer-published apps, or a developer's own website/subdomain that embeds or invokes a Mycelium web host. The host itself may need to be installed once. For client-side execution, the app's code/resources still have to be fetched or streamed into the host runtime at launch, at least into memory/transient buffers; persistent cache is optional policy, not the default meaning of “launch without downloading/installing the app.” Strict remote execution would keep code off-device but reintroduce server compute, latency, privacy, availability, and cost tradeoffs.

“Mycelium-integrated” means the developer has added the required Mycelium ABI/SDK/adapter or build integration to the app project. It does not mean an arbitrary existing source project—or an already-compiled `.aab`—becomes portable just by wrapping it. Mycelium needs source/build inputs or a supported intermediate representation to produce its realization. The integration mechanism and exact commands remain to be designed. The developer can choose their distribution surface: their own domain, a launcher/index, or another compatible host. Each still needs a release location and a compatible runtime; a website/subdomain has ordinary hosting and browser-origin requirements.

Mycelium must support both:

- ordinary applications that use HTTPS APIs, email/password login, databases, and existing service backends; and
- applications that choose local-first, peer-to-peer, encrypted, or offline operation.

No app should be forced into blockchain execution or serverless design. Mycelium's ledger and distribution choices provide infrastructure and trust; an application uses only the capabilities it declares and needs.

## 2. Working architecture

```text
Developer builds app normally in chosen project/language/framework
  └─ adds Mycelium integration (SDK / ABI / adapter / build integration; mechanism TBD)
       └─ when app is ready, invokes Mycelium instead of platform-store packaging
            └─ Mycelium build uses source/build inputs or supported IR
                 └─ signed, content-addressed app realization (working name: Spore)
                      └─ published at developer-chosen origin/source
                           ├─ optional Mycelium launcher/index → host loads app at launch
                           ├─ developer website/subdomain → embedded/invoked web host loads app
                           └─ other compatible hosts → host-specific loading/execution

Mycelium Ledger: app identity, publisher authority, release/capability commitments, revocation
Discovery/transport: optional index + developer origins + P2P/mirrors/relays
Execution: app code/resources loaded into the selected host; no per-app OS package install
```

### Application contract and ABI

The ABI is the central technical bottleneck: it should be small, versioned, implementable from multiple languages, and expressive enough for real apps. It will cover app lifecycle, events/input, UI output, state/storage, and host-mediated effects such as network or peer communication. A raw pixel/framebuffer path is important for games; a structured UI/scene path is important for ordinary apps. These may be two explicit presentation modes rather than one abstraction forced onto both.

The ABI is not a claim that all source code compiles unchanged. Developers must use supported targets or adapters. Mycelium should provide compatibility diagnostics and a capability matrix so a target that cannot meet an app's declared needs fails clearly.

### Spore package

“Spore” is a provisional name. The format is expected to bind together a versioned ABI declaration, app identity and release metadata, capability manifest, one or more compiled modules, resources, content hashes, and publisher signature/build provenance. Authenticated chunks may support caching and transfer; a chunk size such as 64 KiB is a design choice to validate, not an execution interface.

Use a single, versioned canonical encoding and cryptographic suite for the first implementation. Do not mix hash/signature choices informally or claim that integrity proves safety or semantic correctness. The format should allow later algorithm agility without falsely suggesting an unreviewed post-quantum design is production-ready.

### Ledger and network

The blockchain is part of Mycelium's trust architecture. Its planned responsibilities are compact, independently verifiable records for application naming/authority, key rotation and revocation, authorized release roots, capability-manifest commitments, selected attestations, and optional settlement. It should not carry application binaries, private user data, or every frame/event.

For the first release, use an existing chain or suitable test network rather than inventing a new Layer 1. Define the ledger interface and state semantics early; deliver an actual chain-backed registry in the roadmap, rather than allowing a DHT or local hash-chain to silently replace consensus.

Use the peer network for discovery and transfer, not as a synonym for the ledger. PKARR/Mainline DHT is a candidate for signed, mutable discovery records. Iroh is a candidate for authenticated peer connections and content-addressed artifact transfer. Mirrors/relays may still be needed for browser access and difficult network conditions. Local signed event logs can handle frequent/offline interactions, with selected roots anchored on-chain when shared ordering or later audit is required.

### Hosts and capability checks

- **Native host:** native Rust services/rendering with an interpreted Mycelium module where applicable; Wasm execution and UI performance must be measured.
- **Browser:** WebAssembly plus the browser's permitted APIs and the required web shell/bindings. Rust application logic can remain Rust; the browser integration is still a web application.
- **PDF:** a specialized, limited host/emitter for compatible offline apps. A PDF viewer's JavaScript/form support is not a general Wasm runtime or native GPU. The emitter must reject network/GPS/etc. capabilities the selected PDF host cannot provide.
- **Conventional network apps:** `net_egress` and related capabilities mediate allowed HTTPS/API behavior. An app may keep its existing login and backend; Mycelium does not remove that service's requirements.

## 3. Security foundation and release gates

Security is a foundational architecture constraint, not a later hardening sprint. The controls below are proposed work, not working guarantees. The security model and threat assumptions are captured in [`MYCELIUM-UNDERSTANDING.md`](MYCELIUM-UNDERSTANDING.md#security-is-part-of-the-architecture-not-a-feature-toggle); this roadmap turns them into gates that can block a release.

### Minimum security gates before untrusted apps execute

- **Format and verification:** specify a canonical, versioned package envelope and signed manifest; bound the minimal parser; reject ambiguous encodings, unknown critical fields, oversized/deep structures, invalid signatures, bad hashes, unauthorized keys, and revoked releases. Authenticate before complex decoding/execution. Fuzz envelope/manifest and artifact decoders.
- **Capability boundary:** no ambient filesystem/network/device/identity authority for guest code. Default new apps to zero network/sensors and isolated app storage. Define a least-privilege manifest, host-mediated calls, visible capability diffs, trusted permission/signing UI, and explicit unsupported-capability failures. Test that denied calls and changed manifests actually fail safely.
- **Abuse cases:** assess phishing, fake login/payment UI, permitted-egress exfiltration, LAN/loopback pivoting, cross-app tracking, spam, UI lockout, malware/contraband distribution, and publisher impersonation. For egress, enforce exact scopes at the actual connection and recheck DNS answers, IPv4/IPv6, redirects, retries, and proxies; allow intranet exceptions only as explicit scoped grants. Avoid trusting a preflight hostname check alone.
- **Execution limits:** isolate guest code, bound package/module parsing and decompressed size before allocation/instantiation, set memory/table/instance/stack and instruction-fuel limits, and separately bound host-call bytes, blocking work, clocks, concurrency, background time, egress, storage, and GPU resources. Demonstrate quota exhaustion and cancellation without host failure. Fuel alone is not a wall-clock timeout; verify behavior for the pinned runtime version.
- **Host-specific formats and UI:** PDF/media emitters default to offline/static content, with no arbitrary raw script, external navigation, or privileged calls; test the actual reader and treat the PDF parser as an attack surface. A standalone HTML banner is not trusted if app content can draw over/replace it; trusted identity and consent must be host/browser chrome or a separate privileged surface. Maintain non-interceptable host stop/back/safe-mode paths where platform APIs permit.
- **Crypto protocol:** choose versioned algorithm identifiers, canonical signed bytes, key roles/lifecycle, and a reviewed suite. Evaluate PQ key-establishment and release-signature migration separately; no bespoke hybrid combiner. Verify negotiated transport behavior and fallback where applicable. A standardized primitive or crate is not evidence of a secure protocol or audited implementation.
- **Supply chain and recovery:** bind attestations/reproducible-build evidence to exact artifact digests; document key rotation, revocation, recovery, and clone/phishing mitigations. Add per-app storage isolation and state the limits of encryption and deletion.
- **Tier-specific claims:** test and publish separate security/capability matrices for native, browser, and PDF/media hosts. Never inherit native guarantees for a browser or a viewer-specific document host.

**Release gate:** before any public untrusted-app execution, threat-model and format review, negative/fuzz tests for parsers and verification, capability isolation and abuse-case tests (including egress/LAN boundaries), resource exhaustion and recovery tests, dependency review, no-auto-seeding defaults, an abuse-report/takedown process, and a documented incident/revocation path must pass for the exact host/runtime configuration. A gate pass demonstrates only the tested properties—not absence of vulnerabilities or benign app behavior. Independent crypto/protocol review is required before production security claims.

### Research basis and scope

As checked on 2026-12-18, NIST has finalized [ML-KEM (FIPS 203)](https://csrc.nist.gov/pubs/fips/203/final), [ML-DSA (FIPS 204)](https://csrc.nist.gov/pubs/fips/204/final), and [SLH-DSA (FIPS 205)](https://csrc.nist.gov/pubs/fips/205/final), and [SP 800-227](https://csrc.nist.gov/pubs/sp/800/227/final) provides KEM and hybrid guidance. TLS hybrid group X25519MLKEM768 is specified in [RFC 10024](https://www.rfc-editor.org/rfc/rfc10024.html), but a TLS feature does not imply Mycelium transport support or apply outside the specified protocol. The [rustls project](https://github.com/rustls/rustls) documents PQ key-exchange support as provider/version dependent; RustCrypto [ml-kem](https://docs.rs/ml-kem/latest/ml_kem/) and [ml-dsa](https://docs.rs/ml-dsa/latest/ml_dsa/) document that those implementations have not been independently audited. [Wasmi](https://docs.rs/wasmi/latest/wasmi/struct.Config.html) provides fuel configuration and a [resource limiter](https://docs.rs/wasmi/latest/wasmi/struct.Store.html), but neither is a wall-clock guarantee. [W3C WebAssembly security](https://webassembly.org/docs/security/), the [WASI interfaces](https://github.com/WebAssembly/WASI), and [Wasmtime's security model](https://docs.wasmtime.dev/security.html) document sandbox/import boundaries; [iroh's security/privacy notes](https://docs.iroh.computer/concepts/security-privacy) document metadata exposure. The [OWASP SSRF guidance](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html) explains why domain allowlists alone do not stop DNS rebinding and why redirects/connection-time destination checks matter; [Unicode UTS #39](https://www.unicode.org/reports/tr39/) provides identifier/confusable mechanisms; [W3C fingerprinting guidance](https://www.w3.org/TR/fingerprinting-guidance/) recommends minimizing exposed entropy. [Apple's App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/) and [Google Play's malware](https://support.google.com/googleplay/android-developer/answer/9888380) and [device/network abuse](https://support.google.com/googleplay/android-developer/answer/16559646) policies establish that third-party content/runtime execution and distribution remain platform-policy risks, not a “neutral launcher” safe harbor. The [Rust Fuzz Book](https://rust-fuzz.github.io/book/cargo-fuzz.html) documents cargo-fuzz/libFuzzer as a fuzzing tool, not exhaustive proof. These sources inform design; they are not an audit or a claim that Mycelium already implements these controls.

## Engineering candidate shortlist (research snapshot: 2026-12-18)

This is a research shortlist, not a dependency decision. Before adoption, pin versions and verify license obligations, current maintenance/releases/advisories, target-platform support, API fit, and transitive dependencies. A library's properties do not automatically become Mycelium guarantees.

| Need | Candidate | Roadmap use and caveat |
| --- | --- | --- |
| Runtime | [Wasmi](https://github.com/wasmi-labs/wasmi) vs. [Wasmtime](https://github.com/bytecodealliance/wasmtime) (including Pulley tradeoffs) | Benchmark the same constrained fixture. Prefer Wasmi as the first no-JIT spike; evaluate Wasmtime where component/WASI support or measured performance warrants it. Fuel is not a wall-clock limit, and neither runtime defines Mycelium policy. |
| ABI / component tooling | [WIT and `wit-bindgen`](https://github.com/bytecodealliance/wit-bindgen), [wasm-tools](https://github.com/bytecodealliance/wasm-tools) | Use as interface/binding and module validation/inspection candidates, not as an execution host or complete sandbox. `cargo-component` is unmaintained; use native Rust `wasm32-wasip2` for the broad-support baseline, or consider `wasm32-wasip3` only after runtime and WIT compatibility testing. |
| Language toolchains | [Emscripten](https://github.com/emscripten-core/emscripten), [wasi-sdk](https://github.com/WebAssembly/wasi-sdk), [Pyodide](https://github.com/pyodide/pyodide), [RustPython](https://github.com/RustPython/RustPython) | Emscripten suits browser-oriented C/C++ ports; wasi-sdk targets WASI; Pyodide is the CPython/browser path to test with real packages; RustPython is an experimental compatibility/packaging path. Choose one secondary-language spike; none makes arbitrary native apps portable unchanged. |
| Distribution building blocks | [Iroh](https://github.com/n0-computer/iroh), [PKARR](https://github.com/pubky/pkarr), [BLAKE3/Bao](https://github.com/BLAKE3-team/BLAKE3) | Evaluate separately for transport, discovery, and content integrity/verified streaming. They do not replace ledger authority, durable storage, identity policy, or availability design; document relay and peer metadata exposure. |
| Update metadata | [`tough` / TUF](https://github.com/awslabs/tough) | Evaluate for secure update/repository metadata if it fits release roles and recovery semantics; use a current patched release and keep it distinct from the chain-backed identity/authority design. |
| UI / graphics | [wgpu/Naga](https://github.com/gfx-rs/wgpu), [egui](https://github.com/emilk/egui), [Tauri](https://github.com/tauri-apps/tauri), [Slint](https://github.com/slint-ui/slint) | Select only after native/browser fixture needs are known. Validate shader/resource boundaries; configure webview capabilities narrowly; confirm Slint's applicable license terms and platform support. |
| Development checks | [Clippy](https://github.com/rust-lang/rust-clippy), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny), [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) | Add linting, dependency license/advisory/source checks, and fuzzing for hostile package/ABI inputs as CI permits. These are useful checks, not a security certification; cargo-fuzz has platform/toolchain requirements. |

## CI and delivery strategy (plan for ~30-minute full runs)

A 30-minute comprehensive CI run is acceptable as a safety/release gate but too slow as the only developer feedback loop. Measure actual cold/warm build and test times before tuning; keep a fast local/PR loop, parallelize independent checks, and never skip a required security/release check merely to make CI appear faster.

- **Local inner loop:** provide documented commands for formatting, checking/linting the changed crate, its unit tests, and one ABI/host smoke test. Keep each command narrow and deterministic so developers can iterate without waiting on the full matrix.
- **Fast PR feedback:** run formatting, changed-crate check/test, relevant compatibility tests, and dependency/license/advisory checks. Use workspace dependency analysis to select affected packages; docs-only edits should run documentation checks rather than rebuild all targets. Set a measured latency goal after the first baseline (initial target: a warm-cache result in single-digit minutes, not a promise).
- **Full code gate:** split compile/test, ABI conformance, package verification, runtime limits, and target builds into independent parallel jobs. Keep the full suite required before merging changes to the ABI, verifier/parser, runtime, capability enforcement, cryptography, or release/update flow. For other code, retain a protected full-suite/merge-queue policy appropriate to the measured failure risk; do not let a green partial check masquerade as full validation.
- **Build efficiency:** cache Cargo registry and compiled dependencies with keys tied to the lockfile, toolchain, target, and feature set; evaluate `sccache`/remote build cache and `cargo-nextest` test parallelism. Minimize unnecessary feature/target combinations and avoid rebuilding shared dependencies in serial jobs. Validate that cache hits do not weaken reproducibility or hide stale artifacts.
- **Scheduled/deep checks:** run longer cross-platform matrices, sustained fuzzing, benchmarks, and testnet integration on a schedule and before release. Any security issue found remains a blocker regardless of which lane detected it; fuzzing is evidence, not proof.
- **Release lane:** build reproducible release artifacts from a clean pinned environment, verify signatures and release descriptors, and stage against the exact host/runtime versions. Keep production promotion separate from ordinary merges.

### Fastest responsible path to production

1. **Vertical slice first:** one developer-integrated sample app (a fixture used to test Mycelium, not a substitute for the developer's app) built from source in the developer's repo, published to a developer-controlled origin, and launched in a browser host. Demonstrate no per-app OS install, verified runtime loading, and one ordinary HTTPS backend capability.
2. **Prove the two entry paths:** load the same signed release from both an optional Mycelium launcher and a developer website/subdomain. Add a narrow discovery descriptor; keep the launcher/catalog optional. Do not build a custom app store, broad language matrix, or P2P mesh before this flow works.
3. **Add trust in parallel, not as a rewrite:** agree on a minimal existing-chain registry record for app/publisher, release hash, capability-manifest hash, and revocation. Implement deterministic local tests first and testnet integration separately; do not make CI depend on a public RPC. Keep the developer's release origin as the artifact source.
4. **Open controlled beta:** begin with invited publishers and explicit capability grants, tested rollback/revocation, user reporting, and operational monitoring. No auto-seeding or silent persistent caching. Keep mobile-store and jurisdiction requirements explicit for any distributed launcher.
5. **Production gate:** open publishing/execution only after the exact host/runtime passes threat-model review, malformed-input/fuzz and resource-exhaustion tests, capability-boundary and network-denial tests, dependency review, key recovery/revocation drills, incident response, and independent review of security-critical protocol code. A 30-minute CI gate is cheaper than shipping an unsafe execution boundary.

The existing 14-week outline is a staged target, not a promise. Production timing depends on the integration model, target runtimes, platform policy, ledger choice, team capacity, and evidence from these gates; optimize wall-clock by parallelism and feedback tiers, not by deleting gates.

## 4. Execution plan — 14-week target

The weeks are a staged target, not a guarantee. Each phase has an exit gate. If a gate fails, narrow the feature or revise the ABI before stacking more infrastructure on top.

### Phase 0 — First 48 hours: remove the unknowns

**Bottleneck:** establish what can actually compile, execute, and travel through the intended hosts.

- Bootstrap GitHub Actions as the Rust compiler/test environment. This checkout currently has no local `rustc`/`cargo`, Cargo workspace, or CI workflow.
- Run a short runtime comparison using the same constrained Rust Wasm fixture: Wasmi as the no-JIT candidate and Wasmtime/Pulley as the alternative if component/WASI support or measured performance requires it. Record target/device, startup and steady-state cost, memory use, supported imports/features, and behavior under fuel/resource exhaustion; choose no runtime based on assumed 120 FPS or sandbox guarantees.
- Validate a Rust guest/native host path and a C++ framebuffer fixture; separately test a browser emitter/host and a PDFium-compatible script/frame experiment. A PDF viewer is not assumed to host general Wasm. Check browser loading, server/CORS, and the exact target's capabilities.
- Use `wasm-tools` for module/component inspection and validation and evaluate WIT/`wit-bindgen` only where they help define the ABI. Do not add `cargo-component` to a new workflow: its repository marks it unmaintained and recommends native `wasm32-wasip2`/`wasm32-wasip3` Cargo targets for Rust components. Verify target, WIT package, and runtime compatibility together; prefer `wasm32-wasip2` for broader runtime support unless a tested need justifies Preview 3.
- Choose one secondary language spike based on the demo: Emscripten for browser-oriented C/C++ ports; wasi-sdk for a WASI C/C++ toolchain; Pyodide for CPython and a tested package set in a browser; RustPython only as a compatibility/packaging experiment. Record native dependency, API, license, and platform gaps instead of promising universal source compatibility.
- Audit candidate Holonomy components and their actual maturity/API before reuse. Do not import security claims or code based on a brainstorm alone.
- Write the first threat model and trust-boundary diagram: attacker capabilities, assets, trusted components, out-of-scope risks, and per-host assumptions. Use the six-resource abuse review (compute, memory/storage, network, UI/attention, identity/privacy, external/legal impact) for each proposed capability; explicitly cover malicious apps, parsers, users, peers, publishers, relays, and compromised keys.
- Decide the first ABI boundary, canonical manifest encoding, versioned hash/signature suite, target matrix, and ledger fields. Specify key roles, rotation/revocation/recovery, minimal bounded envelope parsing, capability IDs, and resource ceilings. Keep decisions small and written down; crypto suite selection requires protocol-aware review.

**Exit gate:** CI can compile and report results; feasibility results identify a working first path for native, browser, and PDF, or clearly identify what must change. The threat model, trust boundaries, draft capability policy, package verification order, crypto-agility/versioning plan, and minimum resource limits are reviewed before implementation choices harden.

### Phase 1 — Weeks 1–3: build the portable core

**Bottleneck:** one verifiable app contract that works for different languages.

- Define and version the first Mycelium ABI and capability manifest.
- Define the minimum Spore package, canonical encoding, bounded envelope parser, artifact commitment, publisher signing, and verify-before-complex-parse rules. Document that minimal safe parsing is still required before verification.
- Define a capability manifest and trusted host permission flow; include per-release capability diffs and explicit denial behavior. A new app starts with zero network/sensor authority; storage is app-isolated, and user identity is not exposed absent a host-mediated consent flow.
- Define key roles, algorithm identifiers, rotation/revocation/recovery, and a cryptographic migration policy. Evaluate standardized PQ algorithms without claiming an unaudited implementation is production-ready.
- Implement the integration and post-development CLI path: `mycelium init` adds/configures Mycelium support in an existing app project (it does not generate the app itself); after the developer has built the app in their chosen language/framework, `mycelium build` produces a supported Mycelium realization, and `mycelium run` tests it in a compatible host. Exact commands remain provisional.
- Add Clippy and cargo-deny checks to CI when the Rust workspace exists; configure allowed licenses/advisories intentionally rather than suppressing findings wholesale. Add cargo-fuzz targets for package/manifest and ABI boundaries when the available CI toolchain/platform supports them.
- Implement one reference native host with the selected, benchmarked interpreter and both a structured UI path and framebuffer path as required by the fixtures. Keep the renderer/UI choice provisional until a fixture and target matrix justify wgpu/egui or another toolkit.
- Use small test programs to validate the toolchain, including a minimal Rust app and a minimal C/C++ program. These are Mycelium test fixtures, not replacements for the developer's existing projects.
- Specify ledger identity/release/capability events now, with an adapter boundary so implementation choices do not leak through the whole tool.

**Exit gate:** the same native reference host verifies and runs a Rust fixture and C/C++ framebuffer fixture; altered artifacts, malformed/oversized manifests, revoked/unauthorized keys, and missing capabilities are rejected; denied guest host calls cannot escape; CI records reproducible-build results where achievable. These tests validate their cases only, not general app safety.

### Phase 2 — Weeks 4–6: prove multiple manifestations

**Bottleneck:** make a portable realization run in genuinely different hosts.

- Add a browser host that can be embedded/invoked from a developer-controlled website or app-specific subdomain as well as tested standalone. Support non-HTML guest app logic only through a tested compiler/runtime and Mycelium UI/host ABI; validate origin isolation, HTTPS, CSP, CORS, permissions, and safe loading. Check local-file restrictions and document a `serve` path.
- Treat PDF/media as an inert receipt or explicit handoff only: no embedded guest, Python/C/C++ payload, raw JavaScript, external actions, or executable polyglot. Do not implement PDF execution in the initial product. Any future PDF-reader-specific runtime needs a separate threat model, design review, and exact-reader security test before it is considered.
- Build a target/capability compatibility report: a static release receipt can be rendered as PDF; a game or app requiring code execution, HTTPS, or GPS cannot run inside the inert PDF profile.
- Add conformance and negative security tests for native and browser hosts; test permission denial, origin boundaries, package parsing, resource exhaustion, and capability differences. For any network proxy, exercise IPv4/IPv6 loopback/private/link-local/metadata denial, DNS rebinding, redirects, retries, and proxy paths, plus explicit scoped intranet exceptions. Record host-specific controls and limitations rather than promising byte-for-byte identical behavior where impossible.
- Publish separate, tested capability/security matrices for native, browser, and PDF; a PDF/media target defaults to no privileged capabilities and inherits no native-host security claims.

**Exit gate:** a C/C++ game fixture runs in native and browser hosts. If the project emits a PDF, it is an inert receipt/handoff and never a guest execution target. Produce instructions so the developer can later try Mycelium against their own projects.

### Phase 3 — Weeks 7–10: developer publishing and app-store-optional launch

**Bottleneck:** let users launch a developer-published app through different hosts without requiring a per-app OS package or one mandatory app store/catalog.

- Define a signed release descriptor that binds app identity, publisher authority, version, capability manifest, ABI/runtime target, and content hashes to one or more publisher-controlled release origins. Let developers publish directly from their domain/storage; any Mycelium catalog/index is an optional discovery path, not the sole publishing authority.
- Add a publishing command/client that publishes or registers the descriptor and points to the developer's release location; do not require every publisher to upload app code to a centralized Mycelium server.
- Support both the user's launcher flow (search, select, open inside the installed host, optional home-screen shortcut) and the developer's website/subdomain flow (page embeds or invokes the Mycelium web host). A pin is a shortcut, not a promise that the app is installed locally.
- On user launch, retrieve/stream the selected release into the host runtime for client-side execution without creating a separate per-app OS installation. Keep transient buffering distinct from persistent downloads/caches; require explicit policy/consent for persistent pinning or caching. Test cold start, interrupted loads, stale versions, rollback, and offline behavior. If remote execution is offered as an alternative, separately assess compute hosting, latency, privacy, availability, and cost.
- Use signed discovery records (candidate: PKARR) as an optional location layer and peer transfer (candidate: Iroh) for content-addressed chunks; use BLAKE3/Bao only if selected by the reviewed content-integrity/streaming design. Verify retrieved artifacts against the authorized release commitment. Discovery, transport, digest verification, durable storage, and ledger authorization remain distinct responsibilities.
- Evaluate TUF/`tough` only if it complements the release/update metadata model; select a current patched version and test its roles, expiry, delegation, and recovery behavior. It does not replace chain-backed Mycelium identity/authority or establish that an app is safe.
- Add cache and offline behavior; define relay/mirror fallback instead of promising every peer is always online. No background download, cache, or seeding of unchosen apps on ordinary user devices; make pinning, retention, and seeding separate explicit/revocable settings. Document direct-peer IP disclosure, relay-visible metadata, relay/operator trust, and availability limits; test the selected transport's actual configuration.
- Support ordinary app networking through explicit host capabilities and test with a mock app using a normal email-login flow and HTTPS test API. No custom backend or P2P rewrite is required for this case.
- Build the minimal native host UX only to the degree needed to discover, verify, run, and pin Mycelium apps; the launcher remains a client, not the product definition.
- Start mobile-host feasibility/policy checks early in this phase. iOS JIT constraints and app distribution rules are separate problems; do not promise App Store acceptance or 120 FPS without device tests.

**Exit gate:** one app can be published at a developer-controlled origin and launched both from a Mycelium launcher and a website/subdomain host; the selected release is verified and loaded into the runtime without a separate per-app OS install or unchosen-app background caching; capability checks and the ordinary HTTPS backend path work. Record the unavoidable runtime transfer and offline/failure behavior.

**Repository baseline (2026-12-18): IN PROGRESS; Phase 3 is not complete.** The 50% milestone for the overall build is Phase 3's exit gate, not a weighted count of commits or lines of code. Track the actual exit criteria below; `partial` does not count as complete.

| Phase 3 deliverable | Repository status and evidence |
| --- | --- |
| Signed release descriptor binds app identity, publisher key, version, capabilities, ABI target, artifact size/hash, and optional publisher-controlled origins | **Implemented as an optional signed origin list.** Build config accepts canonical HTTPS directory URLs; native remote launch/publish and the browser host enforce the selected URL when the list is present. Legacy descriptors without the field remain valid. This is not ledger authority, and cross-origin/browser deployment is not yet demonstrated. |
| Developer publishing without mandatory centralized upload | **Local publishing path implemented; remote deployment remains operator-managed.** `mycelium build` creates a signed release; `mycelium publish` verifies it and stages it atomically to a new developer-controlled local web-root/mounted directory. The owner then serves/uploads that directory with their hosting provider (no Mycelium server receives the app). CLI unit tests cover signature/hash checking and atomic staging; the Chromium job now builds the CLI, invokes `mycelium publish` on a signed fixture, serves those staged files from a separate HTTPS publisher origin, and launches that release in Chromium. There is no direct SFTP/WebDAV/object-store client or discovery registration. |
| Launcher search/select/open and optional pinning | **Browser-host prototype plus protected CLI catalog.** `web-host/launcher.html` searches locally saved shortcuts and opens the selected publisher release in the same web host; a real Chromium test confirms saving a shortcut causes no release fetch and each selected launch fetches the artifact. Native `mycelium catalog add/list/remove/launch` stores user-selected app IDs/names/origins in the OS credential store and requires separately initialized OS-backed publisher trust before adding/launching. It fetches only the selected app on launch and leaves publisher trust intact when a shortcut is removed. There is no native graphical catalog UI; OS credential storage is not hardware rollback protection. |
| Developer website/subdomain browser host | **Real-browser prototype conformance demonstrated; not production-accepted.** `web-host/` has signed-release verification, a Worker, safe structured rendering, ABI checks, a 64 MiB artifact/memory cap, and an exact-origin deployment-header smoke checker (`node web-host/check-deployment.js`). Playwright Chromium tests exercise HTTPS/CORS across publisher, runtime, and mock API origins; the host fixture applies CSP `frame-ancestors` allow/deny policy, origin-keyed agent clusters, cross-origin document-access denial, no ambient cookies, and per-launch network consent. The worker bounds tables (four maximum, 4096 elements each) and host UI events (one in flight, 120 per rolling minute); Node tests run 512 deterministic malformed-module mutations against the worker, with a PR and daily scheduled workflow running four 10,000-case seeds and checking parser/compiler outcomes against the JS WebAssembly engine. This remains test-origin prototype evidence only. A new native host test applies four reproducible 512-case mutation seeds to valid Wasm modules and checks that Wasmi never accepts bytes rejected by `wasmparser`; it runs as part of workspace CI. This is a bounded regression fuzzer, not coverage-guided or cross-implementation equivalence proof, and it does not supply a browser/toolchain matrix. The new header checker has only mock-response unit coverage; it has not been run against a developer-controlled live deployment. Broader differential parser fuzzing, production-origin deployment, and independent security review remain incomplete. |
| Verified direct-origin transfer without a separate per-app OS package or persistent cache | **Direct HTTPS prototype demonstrated.** Native CLI stages the selected release transiently; browser fetch uses `cache: no-store`, verifies signed metadata and artifact digest, and keeps bytes in memory until Worker startup. Real-browser evidence records cold-start elapsed time and transferred descriptor/key/artifact bytes; no persistent artifact cache or unchosen-app prefetch is used. An explicit cancel action aborts partial transfers; signed version rollback is rejected using a mutable browser-local SemVer floor, which advances only after successful guest initialization. Failed guest startup cannot advance that floor or display buffered UI/send queued egress. Offline/no-cache, interrupted, stale-version, HTTP 503, and tampered-release paths must fail closed. Browser local storage is not rollback-resistant. |
| Optional discovery, peer transfer, mirrors/relays, cache/offline policy | **Partial: untrusted HTTPS discovery index prototype.** `mycelium discover --index ...` reads a bounded optional index, fetches only selected signed descriptors/keys, checks index metadata against publisher-signed fields, verifies signatures, and prints fingerprints without fetching Wasm. Index records are locators only; an independent key fingerprint comparison and OS trust initialization are still required. There is no hosted public index or publisher-registration flow. Peer transport (Iroh/other reviewed choice), automatic mirror/relay fallback, persistent cache, and offline policy remain unimplemented. |
| Explicit capabilities plus ordinary HTTPS-backend app flow | **Browser prototype demonstrated against a mock service.** Real Chromium runs a signed fixture through a consented cross-origin JSON email/password POST and receives a response event; denial and cookie omission are asserted. Worker tests also cover exact-origin rejection, bounds, no-grant, and failure status. This is not secure credential UI or a production authentication service; native hosts still deny network and storage capabilities, and the browser proxy is not a production security boundary. |
| Mobile-host feasibility/policy review | **Initial engineering triage recorded** in [`docs/phase3-mobile-feasibility.md`](docs/phase3-mobile-feasibility.md). It identifies browser-host and interpreter-only native-host paths and an evidence matrix; current official policies, devices, and stores have not been independently validated. No iOS or Android support is claimed. |

**Prototype exit gate: demonstrated in CI; production-release gate remains closed.** Real Chromium CI builds the CLI, runs `mycelium publish` to a developer-webroot fixture, serves that staged release from a separate HTTPS publisher origin, and launches it through both the browser launcher and a cross-origin developer-site iframe. It verifies the signed release and artifact, rejects guest-supplied HTML as markup, suppresses UI and egress from failed guest startup without advancing the version floor, exercises pre-transfer capability consent and a mock HTTPS login, checks no ambient cookies and CSP parent allow/deny, and records cold-start/transfer bytes plus interrupted, stale-version/rollback, offline, tampered-artifact, and 503 fail-closed behavior. This is reproducible test-origin evidence—not a live public-domain deployment, production security assurance, or independent review. Remote object-store/SFTP deployment remains the developer's hosting step; protected rollback, peer transport, graphical native/mobile UX, and production hardening remain open. Optional HTTPS discovery and a protected command-line native catalog now exist only as experimental client-side building blocks; no public index service or P2P network is provided. **External acceptance evidence still required:** an operator must provide a real developer-controlled HTTPS origin, exact publisher/API and embedding origins, publish the host and signed app there, run the new deployment-header checker on that live origin, and demonstrate both launcher and website/subdomain launch against it; an independent reviewer must assess the actual release/runtime configuration. None of these external steps has been performed by this workspace. The browser creates no persistent app artifact cache and does not prefetch unchosen shortcuts. Phase status is based on these observed behaviors, not checklist text alone.

### Phase 4 — Weeks 11–14: chain-backed trust and one frontier experiment

**Bottleneck:** turn Mycelium's trust claims into independently checkable history and demonstrate one unconventional hardware/media capability.

- Deploy a minimal registry on an existing chain/test network: app identity/name binding, authorized publisher/key changes, release-root and capability-manifest commitments, and revocation. Keep the contract small; do not create a token economy unless anti-spam tests establish a need.
- Have the client verify a release against the chain record before execution. Add capability-diff warnings and a basic signed attestation format for exact artifact hashes; define revocation freshness and failure behavior.
- Before any public untrusted-app execution, pass the release gate above for the exact host/runtime: threat-model review, parser fuzz/negative tests, capability isolation, fuel plus resource/host-call exhaustion tests, dependency review, and an incident/revocation runbook. Commission independent review before making production security claims.
- Define a vulnerability disclosure route, abuse-report/takedown process, blocklist update/appeal path, publisher response and revocation workflow, and user notice. Treat reputation/blocklists as imperfect signals (false positives and negatives), not as malware scanning or a substitute for isolation. Review store rules for every intended mobile distribution route; store approval is not guaranteed.
- Keep PQ transport integration and PQ publisher-signature migration as separately scoped decisions. Record actual negotiated key exchange, fallback, signature profile, and tested platforms; do not call a deployment post-quantum protected based only on available algorithms.
- Select **one** unconventional experiment for this milestone—preferably offline optical Spore ingestion for a small package, or a PNG/PDF carrier experiment—and measure transfer, error correction, content preservation, and safe explicit handoff. NFC is suited to discovery/pairing; do not assume it is the bulk-data channel.
- Write the next-stage experiments for hardware-tethered ephemeral execution and cross-device compute/state migration. Do not claim zero residue, secure deletion, or millisecond migration until hardware and OS behavior have been measured.

**Exit gate:** release identity and history are checked against a real chain; at least one unconventional hardware/media path has an end-to-end measured prototype; security checks pass for the exact release candidate and tested host matrix; unsupported or unverified cases remain visibly unsupported. Chain-backed authority is not a safety verdict, and no execution claim outruns its tests.

## 5. What the developer should be able to try

At the end of this roadmap, the deliverable is Mycelium itself: a CLI, package/ABI definition, verifier, reference hosts, network/ledger clients, build workflow, and clear limitations. The developer can then apply it to their existing C++ game and Rust app.

The project may create tiny C, C#, or other fixtures to expose a portability gap or test a new compiler path. Those fixtures exist only to test Mycelium; they are not a substitute for, or a rewrite of, the developer's programs.

A successful test should make the intended distinction clear:

- the developer's Mycelium-targeted app package is portable across compatible hosts;
- each host adapts the app to its actual platform and permissions;
- no separate OS installer is needed for each Mycelium app, though a Mycelium host may need to be installed on an OS;
- existing platform-specific apps still need a compatible realization or adapter.

## 6. Unconventional capability track

The guiding principle should continuously generate experiments, not just conventional feature work. Candidate directions from the brainstorms include:

- **Polyglot media:** signed app packages carried inside ordinary-looking images/documents, with fallback content and an explicit “open in Mycelium” action. Test whether real carriers preserve embedded data; never assume social platforms preserve custom chunks or automatically execute active content.
- **Air-gapped transfer:** animated optical codes, camera/screen transfer, or NFC-assisted pairing to load small app packages where there is no network.
- **Physical-presence execution:** hardware-backed keys that gate app materialization or access. Define the attacker and platform limits; avoid absolute “zero trace” claims.
- **Split compute and presentation:** move rendering or computation across a phone, desktop GPU, display, or nearby device over authenticated links. First prove state checkpoint compatibility and user consent; latency and connectivity remain constraints.
- **New host surfaces:** PDF, messages, games, documents, or any environment whose capabilities can be safely and honestly adapted.

Choose experiments by leverage: does combining existing hardware with Mycelium create a capability people could not practically access before? Keep the scientific claim, protocol requirements, security boundary, and demo result separate.

## 7. Non-goals and guardrails for this roadmap

- Do not build a custom compiler or custom Layer-1 consensus network for the first working path.
- Do not make the app launcher, web page, PDF, blockchain, or Wasm the definition of Mycelium.
- Do not store code, credentials, personal data, or per-frame execution on-chain.
- Do not require conventional apps to abandon HTTPS services or require decentralized apps to use a central backend.
- Do not imply that arbitrary source projects become portable with no adaptation.
- Do not infer security, correctness, or availability from a signature or hash alone.
- Do not let the unconventional principle become an excuse for an unbounded feature list: each new capability needs a measured experiment and a clear boundary.

## Current repository status

The current Rust workspace contains release metadata and signing/verification, CLI setup/build/local-publish/verification, guest-side ABI declarations, JSON Schemas, initial protocol proposals, an isolated Wasmi ABI v0 executor, and an experimental native egui/eframe host. The host loads local release files, verifies against a supplied app/key pin, caller-maintained trust-state file, or OS credential-store trust state, maintains a guest instance across event calls, and renders validated structured UI/frame output through trusted widgets. The OS credential-store backend protects state from ordinary app-data-file edits, but is not a hardware monotonic counter; same-user malware, administrator access, credential-store restore/reset, and release-version rollback remain outside its protection. The desktop host itself still consumes local files; the CLI supports an optional untrusted HTTPS discovery index, an OS-credential-store-backed native CLI catalog, and direct HTTPS-origin fetch into transient, bounded staging. It does not yet provide peer transport, a hosted public index, automatic mirrors, or persistent caching. Stronger rollback resistance, guest network and storage capabilities, revocation/recovery, and ledger/domain delegation remain open. The UI shell is an initial reference implementation, not a production host; event-rate policy and wall-clock containment remain host responsibilities. Production threat review and end-to-end integration with existing developer apps are unfinished. Passing CI is necessary, not sufficient, for a milestone or security assurance.
