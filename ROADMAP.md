# Mycelium Roadmap

> **Status:** Working roadmap for review. This is an execution plan, not a claim that any component is implemented. `Spore`, the ABI surface, and the exact ledger implementation remain provisional until tested.

## Guiding principle

> **Don't limit to conventional thinking.**
>
> **Don't ask what software/normal computation digitally can do — ask what new capability becomes possible when you combine unconventional innovations, existing hardware, and new software architectures. — this is crucial.**

This principle applies to the whole project, not just a “weird targets” feature list. Mycelium should look for new capabilities at the intersections of software, physical devices, media, networks, and computation. Keep experiments grounded in testable constraints: propose boldly, measure honestly, and distinguish a demonstrated capability from an attractive hypothesis.

## 1. The ambition

Mycelium is a developer tool and protocol for making applications portable across compatible execution hosts. A developer should be able to work inside an existing project with commands such as `mycelium init`, `mycelium build`, `mycelium emit`, and `mycelium push`; publish a verifiable application realization; and have that application run on different Mycelium hosts without making a separate OS installer for every application.

The intended outcome is that a Mycelium-targeted app can be built once and run, where its capabilities permit, on macOS, iOS, Android, Windows, Linux, browsers, and unconventional hosts such as PDF readers. **The host may need to be installed for each operating system; the application should not need a conventional per-app `.dmg`, `.ipa`, APK, or installer.**

“Uses Mycelium” means the app targets the Mycelium ABI or has a compatible realization/adapter. It does not mean an arbitrary existing AppKit/UIKit application becomes portable just by adding a wrapper. Mycelium should make the adaptation boundary small, explicit, and increasingly reusable—not claim that OS-specific code disappears.

Mycelium must support both:

- ordinary applications that use HTTPS APIs, email/password login, databases, and existing service backends; and
- applications that choose local-first, peer-to-peer, encrypted, or offline operation.

No app should be forced into blockchain execution or serverless design. Mycelium's ledger and distribution choices provide infrastructure and trust; an application uses only the capabilities it declares and needs.

## 2. Working architecture

```text
Existing project
  └─ mycelium CLI + language toolchain / adapter
       └─ portable app contract (Mycelium ABI)
            └─ signed, content-addressed realization package (working name: Spore)
                 ├─ native Mycelium host
                 ├─ browser host / web emitter
                 ├─ constrained PDF emitter / PDF host
                 └─ future hosts: mobile, documents, media, hardware-linked systems

Mycelium Ledger: identity, authority, release history, capability commitments, revocation
Distribution mesh: discovery + artifact transfer + caching + optional relays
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

## 3. Execution plan — 14-week target

The weeks are a staged target, not a guarantee. Each phase has an exit gate. If a gate fails, narrow the feature or revise the ABI before stacking more infrastructure on top.

### Phase 0 — First 48 hours: remove the unknowns

**Bottleneck:** establish what can actually compile, execute, and travel through the intended hosts.

- Bootstrap GitHub Actions as the Rust compiler/test environment. This checkout currently has no local `rustc`/`cargo`, Cargo workspace, or CI workflow.
- In parallel, run minimal feasibility spikes: Rust Wasm through Wasmi into a native host; C++ game-style framebuffer into that host; and a PDFium-compatible script/frame experiment. Check browser single-file loading and network/CORS constraints instead of assuming double-clicked HTML behaves like an HTTP-served page.
- Audit candidate Holonomy components and their actual maturity/API before reuse. Do not import security claims or code based on a brainstorm alone.
- Decide the first ABI boundary, canonical manifest encoding, hash/signature suite, target matrix, and ledger fields. Keep these decisions small and written down.

**Exit gate:** CI can compile and report results; feasibility results identify a working first path for native, browser, and PDF, or clearly identify what must change.

### Phase 1 — Weeks 1–3: build the portable core

**Bottleneck:** one verifiable app contract that works for different languages.

- Define and version the first Mycelium ABI and capability manifest.
- Define the minimum Spore package, canonical encoding, artifact commitment, publisher signing, and verification rules.
- Implement the developer CLI path: `mycelium init`, `build`, and `run`.
- Implement one reference native host with an interpreter and both a structured UI path and framebuffer path as required by the fixtures.
- Use small test programs to validate the toolchain, including a minimal Rust app and a minimal C/C++ program. These are Mycelium test fixtures, not replacements for the developer's existing projects.
- Specify ledger identity/release/capability events now, with an adapter boundary so implementation choices do not leak through the whole tool.

**Exit gate:** the same native reference host verifies and runs a Rust fixture and C/C++ framebuffer fixture; altered artifacts or missing capabilities are rejected; CI reproduces the builds.

### Phase 2 — Weeks 4–6: prove multiple manifestations

**Bottleneck:** make a portable realization run in genuinely different hosts.

- Add a browser emitter/host for the ABI, with feature detection and a clear `serve` path when local-file browser security prevents direct loading.
- Add a PDF emitter only for capabilities that the tested PDF reader can support. Test the actual selected PDF engine and an offline USB workflow.
- Build a target/capability compatibility report: e.g. an offline game can be emitted to PDF; an app requiring HTTPS or GPS cannot unless a specific host supplies those capabilities.
- Add conformance tests for native and browser hosts; record unavoidable host differences instead of promising byte-for-byte identical behavior where impossible.

**Exit gate:** a C/C++ game fixture runs in native and browser hosts and, if the tested PDF route is viable, as an offline PDF; the PDF target refuses unsupported capabilities. Produce instructions so the developer can later try Mycelium against their own projects.

### Phase 3 — Weeks 7–10: developer workflow and distribution

**Bottleneck:** make signed apps discoverable and retrievable without a single mandatory app store or artifact server.

- Add `mycelium push` and an initial node/client flow.
- Use signed discovery records (candidate: PKARR) as a fast location layer and peer transfer (candidate: Iroh) for content-addressed chunks; verify every retrieved artifact against the release commitment.
- Add cache and offline behavior; define relay/mirror fallback instead of promising every peer is always online.
- Support ordinary app networking through explicit host capabilities and test with a mock app using a normal email-login flow and HTTPS test API. No custom backend or P2P rewrite is required for this case.
- Build the minimal native host UX only to the degree needed to discover, verify, run, and pin Mycelium apps; the launcher remains a client, not the product definition.
- Start mobile-host feasibility/policy checks early in this phase. iOS JIT constraints and app distribution rules are separate problems; do not promise App Store acceptance or 120 FPS without device tests.

**Exit gate:** a published release can be discovered, fetched from a peer or fallback, integrity-checked, capability-checked, and run; the normal HTTPS app path still uses its ordinary backend.

### Phase 4 — Weeks 11–14: chain-backed trust and one frontier experiment

**Bottleneck:** turn Mycelium's trust claims into independently checkable history and demonstrate one unconventional hardware/media capability.

- Deploy a minimal registry on an existing chain/test network: app identity/name binding, authorized publisher/key changes, release-root and capability-manifest commitments, and revocation. Keep the contract small; do not create a token economy unless anti-spam tests establish a need.
- Have the client verify a release against the chain record before execution. Add capability-diff warnings and a basic signed attestation format for exact artifact hashes.
- Select **one** unconventional experiment for this milestone—preferably offline optical Spore ingestion for a small package, or a PNG/PDF carrier experiment—and measure transfer, error correction, content preservation, and safe explicit handoff. NFC is suited to discovery/pairing; do not assume it is the bulk-data channel.
- Write the next-stage experiments for hardware-tethered ephemeral execution and cross-device compute/state migration. Do not claim zero residue, secure deletion, or millisecond migration until hardware and OS behavior have been measured.

**Exit gate:** release identity and history are checked against a real chain; at least one unconventional hardware/media path has an end-to-end measured prototype; unsupported or unverified cases remain visibly unsupported.

## 4. What the developer should be able to try

At the end of this roadmap, the deliverable is Mycelium itself: a CLI, package/ABI definition, verifier, reference hosts, network/ledger clients, build workflow, and clear limitations. The developer can then apply it to their existing C++ game and Rust app.

The project may create tiny C, C#, or other fixtures to expose a portability gap or test a new compiler path. Those fixtures exist only to test Mycelium; they are not a substitute for, or a rewrite of, the developer's programs.

A successful test should make the intended distinction clear:

- the developer's Mycelium-targeted app package is portable across compatible hosts;
- each host adapts the app to its actual platform and permissions;
- no separate OS installer is needed for each Mycelium app, though a Mycelium host may need to be installed on an OS;
- existing platform-specific apps still need a compatible realization or adapter.

## 5. Unconventional capability track

The guiding principle should continuously generate experiments, not just conventional feature work. Candidate directions from the brainstorms include:

- **Polyglot media:** signed app packages carried inside ordinary-looking images/documents, with fallback content and an explicit “open in Mycelium” action. Test whether real carriers preserve embedded data; never assume social platforms preserve custom chunks or automatically execute active content.
- **Air-gapped transfer:** animated optical codes, camera/screen transfer, or NFC-assisted pairing to load small app packages where there is no network.
- **Physical-presence execution:** hardware-backed keys that gate app materialization or access. Define the attacker and platform limits; avoid absolute “zero trace” claims.
- **Split compute and presentation:** move rendering or computation across a phone, desktop GPU, display, or nearby device over authenticated links. First prove state checkpoint compatibility and user consent; latency and connectivity remain constraints.
- **New host surfaces:** PDF, messages, games, documents, or any environment whose capabilities can be safely and honestly adapted.

Choose experiments by leverage: does combining existing hardware with Mycelium create a capability people could not practically access before? Keep the scientific claim, protocol requirements, security boundary, and demo result separate.

## 6. Non-goals and guardrails for this roadmap

- Do not build a custom compiler or custom Layer-1 consensus network for the first working path.
- Do not make the app launcher, web page, PDF, blockchain, or Wasm the definition of Mycelium.
- Do not store code, credentials, personal data, or per-frame execution on-chain.
- Do not require conventional apps to abandon HTTPS services or require decentralized apps to use a central backend.
- Do not imply that arbitrary source projects become portable with no adaptation.
- Do not infer security, correctness, or availability from a signature or hash alone.
- Do not let the unconventional principle become an excuse for an unbounded feature list: each new capability needs a measured experiment and a clear boundary.

## Current repository status

At the time this roadmap is written, the Mycelium checkout contains concept documents, not an implementation. Rust tooling is unavailable in the current sandbox, so GitHub Actions will be used as the build/test compiler unless the environment changes. This roadmap does not imply that any milestone has been completed.
