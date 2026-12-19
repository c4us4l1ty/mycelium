# Completion roadmap: Phases 1–3

**Status snapshot: 2026-12-18.** This is a sequenced completion plan, not a claim that any phase is complete. The detailed scope and security gates remain in [`ROADMAP.md`](../ROADMAP.md); this document turns them into ordered work packages and observable exit evidence. A green CI run proves only the cases exercised by that run.

## Current baseline

- **Phase 1 — portable core: substantial prototype, exit gate not yet established.** The repository has ABI v0, signed release verification, trust pins/transitions and optional rollback state, a Wasmi host with fuel/resource limits, Rust/C/C++ fixtures, and browser/native tests. A deterministic Rust/browser release-signature and artifact vector is now shared in CI; broader ABI conformance vectors across C/C++ and both hosts remain. Compiled C and C++ framebuffer fixtures now handle host input in the native host. Reproducibility evidence, deeper hostile-input fuzzing, and a reviewed capability/rollback/recovery policy remain open. Native network and persistent storage are deliberately unsupported today.
- **Phase 2 — multiple manifestations: substantial preview evidence, exit gate still partial.** Interactive Rust, C, and C++ framebuffer fixtures run through native-host tests, the browser-worker harness, and CI E2E in Playwright Chromium, Firefox, and WebKit. [`browser-test-matrix-v0.md`](protocol/browser-test-matrix-v0.md) records tested browser builds; [`host-capability-matrix-v0.md`](protocol/host-capability-matrix-v0.md) now defines the native/browser/PDF capability differences, exact experimental reference scope, unsupported/untested OS/mobile/assistive-technology combinations, and version-policy limits. These records do not establish a stable product browser-support commitment or branded Safari certification. PDF remains explicitly inert-only, with no receipt emitter; see [`pdf-compatibility-v0.md`](protocol/pdf-compatibility-v0.md). The product support policy and independent evidence for OS/mobile/assistive-technology coverage remain open.
- **Phase 3 — publishing and app-store-optional launch: prototype demonstrated in CI, not production-accepted.** The CLI stages local publishing output; direct HTTPS launch, the browser launcher/embed path, optional HTTPS discovery, and an OS-credential-store-backed native CLI catalog exist. There is no hosted public index, peer transport, mirror/relay failover, persistent/offline policy, or live developer-controlled deployment evidence. The catalog is a shortcut, not publisher trust or hardware rollback protection.

## Ordered work packages

### WP0 — Freeze the first release contract

Before expanding features, record decisions in the protocol docs:

1. **Supported v1 scope:** native and browser hosts; Rust plus one real C/C++ toolchain path; the exact ABI/runtime versions. Do not claim arbitrary source portability.
2. **PDF policy — decided:** no receipt emitter is shipped. PDF is not a release or execution target; [`pdf-compatibility-v0.md`](protocol/pdf-compatibility-v0.md) is the static compatibility report. Rust and browser release-validator tests reject PDF target/media-type substitutions. Any future emitter requires a separate reviewed proposal and inert-content tests.
3. **Trust and release semantics:** canonical signed fields, key roles and recovery, version/rollback behavior, capability-diff behavior, and which source is authoritative. Keep chain authority for its later phase; do not let discovery, a DHT, or a peer become a trust anchor.
4. **Test scope:** enumerate supported OS/browser/compiler/runtime versions and their CI owners. Unknown combinations must be labeled untested, not implicitly supported.

**Gate:** protocol decisions are reviewed and represented by tests/vectors before dependent transports or host UX expand.

### WP1 — Close Phase 1: one portable, verifiable core

1. Extend the initial shared Rust/browser release vector (`tests/vectors/release-v0/`) into release/ABI conformance vectors consumed by Rust, C/C++, native, and browser implementations. Include valid, malformed, unknown-critical-field, oversized, duplicate-field, signature, digest, and capability-diff cases.
2. Interactive Rust, C, and C++ framebuffer/input fixtures now run through native-host tests, the browser-worker harness, and real Chromium, Firefox, and WebKit E2E; these compare startup pixels and button-driven movement. Extend conformance beyond these probes, and document compiler flags and host ABI adapter requirements for the supported C/C++ paths.
3. Test trust behavior end-to-end: wrong app/key, unauthorized transition, revoked key/release, downgrade, corrupt or restored state, recovery, and failure before guest startup. Clarify that OS credential-store state is not a hardware monotonic counter.
4. Verify the guest boundary: no undeclared/ambient imports; unsupported network, storage, sensors, and identity fail closed; bounded memory/table/fuel/host-call/output behavior is tested under exhaustion.
5. Add sustained coverage-guided fuzzing for package/manifest and native Wasm parser/host boundaries, retaining the current deterministic regression seeds. Add minimized regression cases for every discovered issue.
6. Establish reproducibility evidence for the same pinned build inputs (or state precisely why a target cannot be reproducible), plus dependency/advisory/license review.

**Phase 1 exit evidence:** CI builds and runs the same Rust and C/C++ fixtures; tampering, malformed/oversized inputs, trust failures, missing capabilities, and resource exhaustion fail closed; reproducibility results and limitations are recorded.

### WP2 — Close Phase 2: demonstrate distinct hosts honestly

1. Minimal interactive Rust, C, and C++ framebuffer fixtures exercise initial frame output and button-driven pixel movement through native-host tests, the browser-worker harness, and real Chromium, Firefox, and WebKit CI E2E using the declared ABI. These are defined behavior probes, not API/performance equivalence.
2. CI runs the signed E2E in Playwright Chromium, Firefox, and WebKit, covering secure context, Worker/Wasm, CSP/embedding, CORS, origin isolation, consent, cancellation, and fail-closed behavior. [`browser-test-matrix-v0.md`](protocol/browser-test-matrix-v0.md) records exact tested browser builds and limitations. The project has no stable product browser-support promise; [`host-capability-matrix-v0.md`](protocol/host-capability-matrix-v0.md) bounds the experimental reference baseline and labels other OS/browser/mobile/assistive-technology combinations unsupported or untested. Do not treat Playwright WebKit as Safari certification.
3. For the browser-mediated network path, added denial tests cover IPv4 alternate forms, IPv6, loopback/private/link-local/metadata IP literals, local DNS suffixes, and a real cross-origin redirect attempt. `redirect: "error"` prevents the test redirect target from receiving a follow-up request. These are host-specific defense-in-depth tests, not connection-time DNS/IP enforcement: DNS rebinding, destination changes after resolution, public-DNS-to-private routing, and enterprise proxy behavior remain unmitigated/untested. Native has no egress path and rejects network capability; its host-specific denial is covered by native tests.
4. **Recorded:** [`host-capability-matrix-v0.md`](protocol/host-capability-matrix-v0.md) publishes native/browser/PDF capability states, limits, known differences, tested runtime/toolchain scope, and unsupported/untested combinations. CI records the active Rust/Clang versions. Keyboard dismissal and focus restoration of the browser consent dialog have cross-engine smoke assertions; screen readers and other assistive technologies remain untested.
5. **Recorded:** [`pdf-compatibility-v0.md`](protocol/pdf-compatibility-v0.md) says apps requiring execution/network/GPS cannot run in the inert PDF profile; no emitter or receipt/handoff output is shipped. Any future emitter requires a separate reviewed proposal and inert-content tests.

**Phase 2 exit evidence:** interactive Rust/C/C++ framebuffer behavior now runs through the native host, browser-worker harness, and Playwright Chromium/Firefox/WebKit; browser capability denial and redirect behavior have host-specific tests; and the native/browser/PDF compatibility matrix is recorded. The remaining gate is not fixture work: no product support range has been declared, and there is no OS/mobile/assistive-technology evidence or independent review of browser-mediated network destination enforcement. Those limits prevent a broader product compatibility/security claim. PDF is inert-only, never an execution target.

### WP3 — Close the Phase 3 vertical slice on developer-controlled HTTPS

1. Use a developer-owned sample origin and API, not only loopback test certificates. Publish the signed release to the developer's hosting, serve the web host, configure exact CSP/CORS/permissions headers, and run the deployment checker against the live URLs.
2. Demonstrate one release from both user entry points: optional launcher/catalog and developer website/subdomain. Verify publisher identity through an independent pin, validate signed release metadata and artifact digest before execution, and confirm no per-app OS package installation.
3. Record transferred bytes, cold-start time, cancellation/interruption, stale version, tamper, offline, and service outage behavior. Keep transient launch buffering separate from persistent cache. Do not fetch, cache, or seed unchosen apps.
4. Keep publisher authority, discovery locators, transport sources, and artifact integrity separate. Index or peer responses may locate bytes; only the authorized signed release commitment determines which bytes may run.
5. Obtain independent review of the exact deployment/runtime configuration and address findings before production claims. The repository cannot supply live-domain evidence or an independent review by itself; an operator/reviewer must provide these.

**Phase 3 core exit evidence:** a developer-controlled HTTPS release launches via both entry paths in the declared hosts, with verified bytes, tested ordinary HTTPS capability behavior, and measured transfer/failure behavior. CI fixture evidence is necessary but does not substitute for this live acceptance.

### WP4 — Complete Phase 3 distribution extensions without weakening trust

Do this only after WP3's HTTPS path is stable:

1. Select and review one peer transport and one optional discovery mechanism (Iroh and PKARR/Mainline remain candidates, not decisions). Specify identity, ticket/record expiry, relay behavior, privacy/IP disclosure, availability, abuse/rate limits, and revocation freshness first.
2. Implement a peer artifact source as a byte transport only. Fetch publisher-signed metadata through an independently trusted path; require every downloaded artifact/chunk to match the signed size/hash/root before staging or running. Test unavailable, malicious, stale, partial, reordered, duplicated, and wrong-content peers.
3. Add signed-origin mirror fallback with bounded retries/timeouts and no redirect-based origin escape. Never allow a failed mirror to weaken signature, pin, or content-integrity checks.
4. Define explicit cache/offline policy: bounded storage, integrity revalidation, expiry/revocation handling, user-visible pin/retention controls, deletion semantics and limits, and no background download/seeding of unchosen apps. Test offline launch only for already verified, policy-eligible releases.
5. Add publisher/index registration or document that discovery remains a user-supplied locator. A hosted public index is optional infrastructure, never the sole publishing path or trust root.

**Phase 3 distribution exit evidence:** peer/mirror/cache behavior is separately tested and documented; exact bytes remain bound to publisher authority; privacy and failure modes are visible; consent and no-auto-seeding policy hold.

## Release sequence and decision gates

1. **First:** WP0, then WP1. Do not grow discovery or peer work while the shared app contract and trust/error behavior are ambiguous.
2. **Second:** WP2, with native/browser fixtures and target matrix. Keep PDF inert.
3. **Third:** WP3 live vertical slice. This is the product-defining Phase 3 gate; defer network novelty until it works.
4. **Fourth:** WP4 distribution extensions. Select protocols only after privacy, trust, threat-model, and operational review.
5. **Before public release:** independent protocol/runtime review, dependency and supply-chain review, vulnerability disclosure/takedown and revocation/recovery runbooks, and incident drills for the exact release candidate. Preserve explicit unsupported cases.

A phase is not marked complete by feature count, a passing unit test, or a prototype CI run. Update `ROADMAP.md` only when the phase's evidence gate is met; otherwise retain `partial`/`in progress` and list the remaining blockers.
