# Mycelium — current understanding

> **Review draft, not a specification.** This records my current interpretation so it can be corrected. It combines `imp.md`, our discussion, the Essentia/Mycelium ontology brainstorm, the non-final Capsule brainstorm, and your latest clarifications. Names such as **Spore**, **Capsule**, and **Mycelium ABI** are working terms from brainstorms, not decisions unless you say otherwise.

## The central idea

Mycelium is intended to be a protocol and toolchain that developers integrate into apps they create in their usual languages and frameworks. The developer must add Mycelium support to the app/project; Mycelium does not automatically port arbitrary existing code or compiled store packages. Once the app is ready, its developer uses Mycelium to build and publish a supported realization, rather than making a separate platform-store package for every app.

**A core Mycelium use case is that the app is not downloaded and installed as a separate user-managed app package.** The user installs or opens a host—such as the Mycelium launcher, or visits the developer's website—and launches the selected app there. The release remains published at a developer-controlled origin or other chosen source. At execution time, the host must still obtain the code/resources somehow: the likely client-side model is to fetch or stream the signed executable modules into the host's runtime, with transient memory/buffering and only explicitly opted-in persistent caching. That runtime transfer is not the same product experience as downloading/installing an APK, `.aab`, or desktop package. If “no download” is intended to mean no executable bytes ever reach the client, that would instead require remote execution and streaming inputs/outputs, with different server, latency, privacy, and cost tradeoffs; that is not assumed by this design.

The intended flow is:

```text
developer builds app normally in chosen language/framework
    -> integrates Mycelium support in the app/project
    -> Mycelium builds a supported realization after app development
    -> developer publishes that release at a chosen origin/source
    -> launcher, website, or another host discovers the release and verifies it
    -> on launch, host loads the app into its runtime without per-app installation
```

The Mycelium build happens on the developer's project/repository or build environment; the resulting signed release is published at the developer's chosen origin. The launcher need not compile or permanently host the app—it can resolve the release and load it into its runtime when selected. A website flow can resolve the same kind of release from the developer's domain.

The resulting Mycelium realization is not simply an `.aab` renamed or wrapped. Mycelium needs source-project/build inputs or a compatible intermediate representation so it can produce modules for a supported host ABI. The launcher is **one optional entry point**, not the definition of Mycelium. A user may discover an app through a launcher, but a developer may instead publish apps on their own website/subdomains and use a Mycelium host there. Other entry points and manifestations can be explored. Mycelium's purpose is to make conventional app stores optional—not to create one mandatory replacement store.

The paradigm ambition is to loosen the coupling between an application and its source language, package format, operating system, distribution gatekeeper, and presentation surface. Developers create apps as they want, integrate Mycelium, then choose compatible hosts and publishing/discovery routes. This does not make every source project portable automatically: the integration, compiler/runtime path, dependencies, ABI, and host capabilities must fit.

## Working primitive: program + contract + host

A useful hypothesis from the Spore brainstorm is:

> **A developer-created app, integrated with Mycelium, is built into a realization containing its application logic and explicit capability manifest, then connected to a compatible host through a small ABI.**

The package might contain a program module, resources, a manifest, version and provenance information, a capability declaration, and content-addressed chunks. “Spore” is not yet a final package name or format. A chunk size such as 64 KiB may be useful for authenticated storage or transfer, but chunking does not itself define an ABI or make each chunk executable independently.

The **Mycelium ABI** should be small enough to implement in multiple languages and hosts, but useful enough for real applications. The brainstorm’s candidate operations include input, frame or scene output, local storage, network access, and optional peer channels. Exact calls and data types are open. A versioned ABI needs explicit errors, resource limits, asynchronous behavior, compatibility rules, and capability enforcement—not just a list of host-call names.

The capability manifest is a contract with the host. A draft might declare a UI model, local storage, HTTPS destinations, GPS, payments, or peer communication. Hosts advertise what they can provide. The build/emit step should report incompatible requirements clearly rather than pretend an unsupported target works.

## “Anywhere feasible” means multiple hosts, not one universal runtime

The desired direction is broad, but each destination has its own realization and capability boundary:

| Host | Plausible route | Important boundary |
| --- | --- | --- |
| Native Mycelium launcher | Native Rust host, native rendering, and an interpreter such as `wasmi` for supported Wasm controllers | No-JIT may help with one platform constraint; it does not establish performance, security, or store approval. |
| Browser | A web bundle with Wasm plus the browser-facing host shell and bindings | Browser APIs and permissions define networking, storage, UI, and device access. A Rust application can keep its app logic in Rust without making the HTML/JS integration disappear. |
| PDF/media artifact | An inert, static release receipt or human-readable handoff only; no guest code or active script in the initial security profile | A PDF is not a Wasm runtime or a safe code container. A future reader-specific execution experiment would be a separate product and threat model, not portable PDF support. |
| Native standalone build | Ahead-of-time platform build | Full platform-specific behavior is possible, but it is no longer a single identical artifact across all systems. |

The required native/browser C++-game and browser Rust-app demonstrations are strong **host demonstrations**. An inert PDF receipt is not a game host. These demos do not, by themselves, prove the same application identity across implementations; a shared behavior contract and matching test vectors across C++ and Rust would be a deeper proof of the language-neutral layer.

## App stores are optional: multiple publishing and launch paths

A Mycelium app should not require one central launcher or catalog. At least two distinct workflows are in scope:

| Entry path | How it could work | Key constraint |
| --- | --- | --- |
| **User's launcher workflow** | The user installs the Mycelium launcher once, searches for a developer-published app, launches it inside the host, and may pin a shortcut to their home screen. The app is not separately installed as an OS package. | The launcher needs a discovery/index mechanism, but that index should not become the only way to publish or access apps. A home-screen pin is a shortcut/entry point, not proof that the app module is installed locally. |
| **Developer's own website or subdomain** | The developer publishes a Mycelium-compatible release and embeds or launches a Mycelium web host from a page or app-specific subdomain. The app can be written in Rust, C/C++, C#, Python, Java, or another language only where a tested compiler/runtime adapter supports it; its UI must target the host ABI rather than assume arbitrary native OS APIs. | The developer still needs a domain and a way to host/serve release bytes. Browser origin, TLS, CSP, CORS, storage, and permissions apply. Mycelium can remove a mandatory app-store listing, not the operational cost of a website or backend. |
| **Other host/manifestation** | A compatible game engine, document/PDF reader, desktop host, or future device can launch an app through the same identity/release model where a suitable adapter exists. | Each host has a different capability/security matrix; support is a measured target, not an automatic consequence of language neutrality. |

The “app is not downloaded” product promise means **no separate user-managed per-app package installation or persistent package download**. For client-side execution, executable bytes and resources still have to reach the host—typically streamed/fetched into memory and transient buffers at launch. Persistent cache is a separate host policy and should be explicit. A strictly remote-execution design could keep code off the client, but then it requires server-side compute and streaming interaction, with its own latency, privacy, availability, and operating-cost tradeoffs.

Discovery and hosting are also distinct: a catalog or signed record points to an authorized release location; it does not necessarily store or execute the app. A developer can use their own domain or host, while a user may find the same app through a launcher. The exact URL/name binding and origin-isolation design remain open.

## Ordinary networked applications are in scope

Mycelium should not require developers to make every application serverless, P2P, blockchain-native, or “sovereign” before it can participate. A normal food-delivery application can retain its existing backend, database, email/password login, payment provider, and operational model. Its client declares the network capabilities it needs—for example, HTTPS access to its API—and the selected host mediates those capabilities under its rules.

That support boundary matters:

- The app can use conventional TLS APIs and authenticate users against its normal service.
- Its backend remains a service the developer is responsible for; Mycelium does not remove its cost or availability requirements.
- A capability such as `net_egress = ["api.example"]` can make network intent visible and constrain destinations, but it does not make the remote service trustworthy or eliminate browser CORS and platform rules.
- Apps that do not need the network can use offline/local capabilities; apps that choose peer-to-peer features can declare those separately.

Compatibility—not ideological purity—is necessary for adoption. The protocol should allow conventional and decentralized applications to coexist while making their trust and capability differences legible.

## Blockchain / Mycelium Ledger

Your clarification makes the ledger a real part of the intended design. The brainstorm gives it three candidate jobs:

1. **Sovereign application naming and key lifecycle.** Bind a human-facing name or app identity to a publisher authority and current release commitment; support key rotation, delegation, and emergency revocation. Name registration and anti-squatting economics are possible design questions, not decisions.
2. **Release provenance and capability history.** Record authorized release commitments and capability-manifest commitments so clients can detect an unexpected change before execution. Independent reviewers or reproducible-build services could publish attestations tied to exact artifact hashes.
3. **Optional settlement and anti-spam.** Applications might request payment, subscription, or escrow-like operations through a ledger. This is an optional application capability, not a requirement that every app use tokens or that app execution happen on-chain.

The intended separation is:

- **On-chain:** compact identity/authority records, release and capability commitments, key lifecycle events, selected attestations, and optionally settlement/state commitments.
- **Off-chain mesh:** program code, resources, and package chunks, discovered and transferred by content hash over peer networks or mirrors.
- **Private application services/devices:** credentials, email login, user records, menus, orders, and private encrypted application state.

The blockchain can make a publisher’s claim and history independently verifiable; it cannot prove an application is safe, honest, semantically correct, or available. Review attestations and reputation provide evidence, not certainty. A malicious publisher can legitimately sign malicious code, and a valid hash is not a security audit.

A custom Layer 1 is not assumed. The choice between an existing chain/rollup, an application-specific chain, or Mycelium-operated consensus remains open. But a DHT record or two-party hash-chain must not be described as equivalent to consensus if global ordering and shared authority are required. Likewise, the ledger does not have to store every app byte or every interaction; a high-frequency app state log can remain off-chain with selected roots anchored on-chain.

## Discovery, distribution, and offline peers

The brainstorm’s direction is to compose mature pieces rather than build every network primitive from scratch:

- **PKARR/Mainline DHT** is a candidate for public-key-addressed, signed, mutable discovery records. It can help find a current release or peer, but it is not durable artifact storage or a substitute for the ledger’s authority/history role.
- **Iroh** is a candidate for authenticated peer connections and content-addressed, verifiable artifact transfer.
- **Holonomy-style encrypted slots/mailboxes** are a possible answer to offline peers, but require a defined protocol for retention, expiry, spam resistance, replication, retrieval authorization, and deletion. Reusing a fixed-size container format alone does not solve those network behaviors.
- **Mirrors/relays** may still be useful for reachability and browser access. Peer-to-peer design can reduce dependence on a single provider; it does not promise that content is available when nobody is hosting it.

## What existing projects may contribute

- **Holonomy:** possible reusable foundations in encrypted containers/envelopes, local caching, fixed-size authenticated storage, and persistence. I checked the public v5.1 README and workspace manifest: v5.1 is an experimental encrypted-document workspace, and several device-provisioning, UI-integration, and security-qualification items are explicitly incomplete. It is potential code to audit and reuse, not an already-built Mycelium network, universal runtime, or production security guarantee. [v5.1 README](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/README.md) · [v5.1 workspace](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/Cargo.toml)
- **Henosis:** potentially relevant process/lifecycle, capability, and realization concepts; reuse only what its implementation and maturity support. [Repository](https://github.com/c4us4l1ty/henosis)
- **Project 2501 / Eigenstate:** potentially relevant ways to express constraints and collect correctness evidence; it is not itself Mycelium’s application contract. [Repository](https://github.com/c4us4l1ty/2501)

### Engineering candidates reviewed (research snapshot: 2026-12-18)

These are candidate building blocks, not selected dependencies or implemented Mycelium features. Confirm current release status, platform support, transitive dependencies, license obligations, and required APIs against a pinned version before adoption.

| Mycelium need | Candidate(s) | Fit and boundary |
| --- | --- | --- |
| Native Wasm execution | [Wasmi](https://github.com/wasmi-labs/wasmi); compare with [Wasmtime](https://github.com/bytecodealliance/wasmtime) / Pulley | Wasmi is the first no-JIT feasibility candidate for a constrained controller; its fuel/resource controls are useful but do not imply wall-clock limits or safe host calls. Wasmtime is the comparison when broader WASI/component support or different performance tradeoffs are needed. Benchmark on actual hosts. Neither runtime supplies Mycelium's capability policy. |
| ABI and module tooling | [WIT / `wit-bindgen`](https://github.com/bytecodealliance/wit-bindgen), [wasm-tools](https://github.com/bytecodealliance/wasm-tools) | Candidate tools for interface description, guest bindings, validation, inspection, and component conversion. They do not execute guests or define Mycelium permission semantics. |
| Rust component builds | Native Rust `wasm32-wasip2`/`wasm32-wasip3` targets | The `cargo-component` repository now says it is unmaintained and recommends native Cargo targets for new Rust component builds. Do not make `cargo-component` a new dependency; align the target, WIT packages, and host runtime versions. `wasm32-wasip3` is a newer option and should be selected only if its async interfaces are needed and supported end-to-end. [Migration guidance](https://github.com/bytecodealliance/cargo-component) |
| C/C++ targets | [Emscripten](https://github.com/emscripten-core/emscripten), [wasi-sdk](https://github.com/WebAssembly/wasi-sdk) | Emscripten is relevant to browser ports and portable APIs such as SDL; wasi-sdk provides a separate WASI toolchain. These are distinct targets/environments, not a universal route for arbitrary native code. |
| Python | [Pyodide](https://github.com/pyodide/pyodide), [RustPython](https://github.com/RustPython/RustPython) | Pyodide is a CPython-to-Wasm browser/Node distribution with a selection of native-extension package ports (MPL-2.0). RustPython is a Rust interpreter with a Wasm demo/targets, but should be treated as a compatibility/packaging experiment rather than a CPython replacement. Test real app dependencies. |
| Discovery, transport, integrity | [PKARR](https://github.com/pubky/pkarr), [Iroh](https://github.com/n0-computer/iroh), [BLAKE3](https://github.com/BLAKE3-team/BLAKE3) | Keep the roles separate: discovery records, peer transport, and hashing/verified streaming. PKARR is not durable blob storage; Iroh does not erase relay/direct-peer metadata or availability concerns; BLAKE3 does not supply authorization or storage. |
| Secure update metadata | [`tough` / TUF](https://github.com/awslabs/tough) | Candidate Rust implementation/tooling for update metadata and repository workflows. Pin a current patched version, check TUF role/threshold/expiry semantics against Mycelium's release model, and do not treat TUF as a behavioral safety review. |
| Rendering and UI | [wgpu/Naga](https://github.com/gfx-rs/wgpu), [egui](https://github.com/emilk/egui), [Tauri](https://github.com/tauri-apps/tauri), [Slint](https://github.com/slint-ui/slint) | wgpu/Naga are candidates for cross-platform rendering and shader validation; egui is a Rust UI toolkit; Tauri is a webview shell with a permission model; Slint has multiple license options. Validate at the right API boundary, configure host capabilities narrowly, and review current platform support and license terms before selection. |
| Engineering checks | [Clippy](https://github.com/rust-lang/rust-clippy), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny), [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) | Add linting, dependency license/advisory/source review, and parser/ABI fuzzing as development checks. Fuzzing has toolchain/platform constraints, and none of these tools proves the system secure. |

For the first prototype, prioritize a narrow ABI plus one Rust guest and native host; compare Wasmi with Wasmtime only against that fixture. Then add one second-language path (C/C++ through Emscripten for browser work, or a real Python package through Pyodide) based on the desired demo. Avoid claiming “every language” until representative projects and dependencies have passed the target matrix. A PDF is a separate reader-specific host: browser Wasm support does not make a PDF viewer a general Wasm runtime.

## The developer-facing ambition

The intended developer workflow is: create the app normally in the developer's preferred language/framework; add the required Mycelium SDK/ABI/adapter integration to the app project; finish and test the app; then use Mycelium to build/package/publish a supported realization instead of producing a platform-store artifact such as an `.aab`. The exact SDK, integration, and command syntax are still undecided. Mycelium should use the project's source/build inputs or a supported intermediate form; wrapping an already-built `.aab` cannot make its platform-specific code portable.

Illustrative only—not a committed CLI or manifest syntax:

```sh
cd my-food-app              # app is already implemented in its usual project
# add/configure Mycelium support in the project during development
mycelium build --release    # after app development; produces a Mycelium realization
mycelium emit --target web  # only if this host's capabilities fit
mycelium emit --target pdf  # constrained, reader-specific target
mycelium push --name @freshbites
```

The workflow should not force developers to author inside Mycelium or replace their language/framework. In practice, “any program” still means the app has a viable compiler path and Mycelium-compatible integration; the CLI cannot erase incompatible OS assumptions automatically.

The 3-crate Capsule split—SDK/build tool, node, launcher—is a helpful first packaging idea, not a fixed workspace design. A shared protocol/ABI, ledger adapter, runtime hosts, and target emitters may require additional components.

## Constraints and claims to keep honest

- A Wasm interpreter avoids JIT compilation but has workload- and device-dependent performance. The proposed “120 FPS” is a benchmark target, not an architectural guarantee; rendering should be measured separately from app logic.
- iOS W^X/JIT restrictions are only one issue. App-store rules for downloaded/interpreted software, allowed mini-app models, and access to native APIs must be investigated independently. Google Play also has dynamic-code policies and interpreter-related conditions. Store approval should never be presumed.
- A PDF/media artifact is not a general execution target. The safe initial profile is inert, static/offline, with no arbitrary guest code, JavaScript, hidden payloads, external actions, or privileged calls. A future reader-specific executable-PDF experiment would be a separate runtime and threat model, not a consequence of the Wasm target; it stays out of scope until independently reviewed and tested.
- Same publisher key plus same artifact hash establishes provenance/integrity claims—not benign behavior, absence of malware, or equivalence to a prior release.
- P2P does not eliminate relays, availability work, traffic metadata, spam, DDoS, or NAT/offline problems. Those need explicit protocols and threat models.
- Security properties from Holonomy prototypes should not be inherited by name. Each primitive and composition needs code-level review, tests, and bounded claims.

## My current reading of the hackathon goal

The minimum useful demonstrations should be a C++ game fixture running in compatible native and browser hosts and a Rust application running in the browser. Each execution path must use a tested compiler/runtime and the Mycelium ABI, not an arbitrary wrapper. A PDF carried on USB may provide an inert, human-readable release receipt and an explicit handoff instruction, but must not secretly contain or execute Python/C/C++ payloads. To make these demonstrations **Mycelium**, the end-to-end flow should exercise the developer build/publish step, explicit capability manifest, signed content-addressed release, and compatible host verification. Ledger-backed identity is a later phase, not something to claim in the Phase 3 prototype.

A stretch goal is the same small behavior contract in C++ and Rust fixtures with matching conformance tests across native and browser hosts. Keep “multiple supported realizations” distinct from “one signed identity with multiple authorized builds.” PDF execution is not a required target; if proposed later, it needs a separate reviewed runtime and acceptance gate.

## Security is part of the architecture, not a feature toggle

This section records a proposed security model to validate. It describes design intent and evidence to seek; it does **not** describe implemented Mycelium guarantees. Threat models, protocol formats, host behavior, and test results must be made concrete before security claims are made.

### Trust boundaries and what verification means

The security chain should be explicit:

1. A compatible host safely reads a small, bounded package envelope and manifest sufficient to identify the signed fields and algorithm profile. “Verify before parse” cannot mean parsing zero bytes: the envelope parser itself is attack surface and needs strict size/depth/field limits, canonical encoding, fuzzing, and robust error handling.
2. The host verifies publisher authority and signatures over a canonical manifest/release commitment, then verifies artifact/chunk hashes and the chain-backed authorization/revocation state before complex decoding or execution. A content hash gives integrity only relative to the expected digest; a signature attributes bytes to a key; a ledger may establish the authorized key/history under its consensus and client-verification assumptions.
3. Only after these checks does the host invoke complex decoders, runtimes, renderers, or app code, each behind its own limits and capability boundary.

Signatures do **not** prove code is benign, that the source corresponds to the binary, or that a release is safe. Reproducible builds can let independent parties compare a build with published source/toolchain inputs, but require deterministic build environments and independent reproduction; attestations are evidence, not a guarantee. A malicious authorized publisher can sign malicious code. Ledger verification also depends on correct chain selection, finality/consensus assumptions, client implementation, and timely revocation visibility.

### Cryptographic agility and post-quantum migration

NIST has finalized ML-KEM (FIPS 203), ML-DSA (FIPS 204), and SLH-DSA (FIPS 205). That standardizes algorithms, not Mycelium's protocol composition, implementation, key custody, or validation. NIST SP 800-227 (final, September 2025) provides KEM usage and hybrid-combiner guidance; do not invent a generic “combine two keys” scheme or reuse a TLS combiner outside the exact protocol it specifies without a separate analysis. TLS 1.3 hybrid groups including X25519MLKEM768 are now specified in [RFC 10024](https://www.rfc-editor.org/rfc/rfc10024.html), and rustls documents provider-dependent support: in the current documented setup, aws-lc-rs supports PQ key exchange while ring has a more limited feature set. This is evidence that integration depends on exact versions/providers, not proof that Mycelium's transports negotiate PQ protection. [NIST FIPS 203](https://csrc.nist.gov/pubs/fips/203/final) · [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) · [FIPS 205](https://csrc.nist.gov/pubs/fips/205/final) · [NIST SP 800-227](https://csrc.nist.gov/pubs/sp/800/227/final) · [rustls](https://github.com/rustls/rustls)

Proposed protocol requirements:

- Version and domain-separate every signature, key agreement, KDF, and signed object. Use explicit suite/algorithm identifiers and negotiation rules; fail closed on unknown or downgraded profiles. Preserve a migration path, but do not let agility mean arbitrary runtime algorithm negotiation.
- Evaluate hybrid classical/PQ key establishment for network sessions using a standardized, protocol-specific construction. Test actual negotiated groups and fallback behavior end to end. Treat PQ signatures for release authorization as a separate decision from PQ key exchange; dual signatures or migration windows require a specified acceptance policy and anti-downgrade rules.
- Select symmetric encryption and authentication, KDFs, and hash functions as a coherent reviewed suite with unique nonces, key separation, and explicit parameters. BLAKE3 may be evaluated for content addressing, but avoid unqualified “quantum-safe” or bit-strength claims; hash output length and security objective (preimage, collision, or binding) matter, and BLAKE3 is not interchangeable with a standardized KDF or MAC just because it can provide related modes. [BLAKE3 project](https://github.com/BLAKE3-team/BLAKE3)
- Keep an offline recovery/continuity key separate from everyday signing keys, with documented backup, rotation, revocation, delegation, and recovery ceremony. “Cold” storage reduces exposure only under its operational assumptions; losing it or exposing it has serious consequences. Do not publish a master secret or request it through app-controlled UI.
- Evaluate exact library versions, known-answer and malformed-input vectors, interoperability, side-channel posture, maintenance, audit history, and platform support. RustCrypto's ML-KEM and ML-DSA crate documentation explicitly says those implementations have not been independently audited; repository presence, pure Rust, tests, or FIPS algorithm conformance alone is not an audit, FIPS 140 validation, or production approval. [ml-kem](https://docs.rs/ml-kem/latest/ml_kem/) · [ml-dsa](https://docs.rs/ml-dsa/latest/ml_dsa/) · [slh-dsa](https://docs.rs/slh-dsa/latest/slh_dsa/)

### Runtime, parser, and host hardening

- Aim for a small, memory-safe host core and minimize unsafe Rust/FFI, but audit boundaries and dependencies: safe Rust in one crate does not make operating-system APIs, native decoders, GPU drivers, or the whole host safe.
- Treat every package, manifest, image, font, document, shader, and network response as hostile input. Specify resource ceilings before allocation and parsing; fuzz parsers and state machines; test malformed/truncated/oversized data and decompression bombs. Authenticate data before complex decoders where possible.
- Execute untrusted application logic in a deliberately isolated guest, with no ambient filesystem, network, clock, identity, or device authority. The host grants narrow, revocable capabilities and mediates every host call. WebAssembly's core model validates code, bounds-checks guest linear memory, and gives environmental access through embedder imports; it does not prevent denial of service, guest logic bugs, timing channels, host/runtime vulnerabilities, or unsafe host imports. [W3C WebAssembly security model](https://webassembly.org/docs/security/)
- State the actual ABI boundary rather than assuming “Wasm” means no OS access: a guest cannot directly invoke arbitrary host syscalls through the core Wasm model, but runtimes may implement WASI filesystem, clocks, sockets, or HTTP interfaces when the host supplies those imports/capabilities. Mycelium must specify which interfaces are absent, present, and granted for each host/runtime. A native or AOT artifact is a separate tier and does not inherit this boundary. [WASI interfaces](https://github.com/WebAssembly/WASI) · [Wasmtime security model](https://docs.wasmtime.dev/security.html)
- Wasmi supports fuel accounting and resource limiters. Fuel is instruction accounting, not a wall-clock deadline; host functions, blocking calls, scheduling, and expensive native operations need separate quotas, deadlines/cancellation, and bounded work. Apply per-app memory/table/instance limits and process-level containment where the platform supports it. [Wasmi Config](https://docs.rs/wasmi/latest/wasmi/struct.Config.html) · [Wasmi Store](https://docs.rs/wasmi/latest/wasmi/struct.Store.html)
- Treat clocks as an information capability: offer coarse or policy-controlled time by default, with explicit justification for high-resolution timers. This reduces some timing channels but cannot establish side-channel freedom.
- For GPU work, validate shaders and resource bindings at the trusted API boundary, constrain resource/dispatch budgets, and retain platform validation. Naga/wgpu's project documentation describes Naga as processing untrusted shaders and wgpu-core as the validation boundary; wgpu-hal alone is not the safety boundary. GPU drivers and hardware remain part of the trusted computing base. [wgpu repository](https://github.com/gfx-rs/wgpu) · [Naga validator](https://docs.rs/naga/latest/naga/valid/struct.Validator.html)

### Trusted UI, capabilities, and supply chain

Permissions, identity, signing, key recovery, and account authentication should be rendered and handled by the trusted host UI, not by app-controlled pixels or app-provided web content. Clearly distinguish host chrome from app content; display publisher identity, requested capability changes, exact destinations/scopes, and relevant release history. Apps must not be able to draw a convincing system permission prompt or obtain a user's Mycelium master/recovery secret through their own UI. Conventional email/password login remains supported, but credentials should only be entered into a host-controlled or clearly delegated trusted flow; do not imply the host can verify an ordinary remote service's honesty.

Capability grants should be least-privilege and scoped (app, operation, destination, and where feasible time/data). Compare each release against the last accepted manifest and the chain-authorized policy. A new or widened capability is a visible change requiring user policy/consent, not a silent update; define downgrade, removal, emergency revoke, and recovery behavior. Permissions are not a proof that an app will use a grant safely.

For the supply chain, bind source/build metadata and attestations to exact artifact digests, retain reproducibility as an opt-in/goal with independent builders, and make attestations independently verifiable and revocable. Provide dependency inventory and vulnerability/update processes. A reproducible malicious build is still malicious; an attestation says who claims what, not that the claim is true. Key compromise, legitimate-but-phishing clones, lookalike names, malicious authorized releases, and compromised build systems need distinct mitigations: clear publisher identity, key transparency/history, anti-confusable naming, release ratchets, rapid revocation distribution, and recovery/delegation procedures.

### Storage, privacy, and execution tiers

Use per-app storage namespaces and encryption at rest where the host can protect keys. Bind stored data to app identity and user/device policy; provide explicit export, deletion, backup, and migration semantics. Encryption at rest does not protect data while the app or OS is using it, nor against a compromised host, coercive access, backups, swap, or memory dumps. A proposed ephemeral or hardware-tethered mode is research: hardware-backed keys can strengthen some custody properties, but no cross-platform mode should claim “zero trace,” guaranteed secure deletion, or impossibility of copying without device-specific evidence.

Publish guarantees by tested execution tier, not as universal labels:

| Tier | Intended posture | Do not imply |
| --- | --- | --- |
| Native Mycelium host | Strongest Mycelium-specific boundary: verified package, isolated guest, narrow host capabilities, resource quotas, trusted permission/signing UI, and OS process/device controls where available | Immunity from runtime/host/OS/driver bugs; identical isolation on every OS; safety of the signed app; store approval or safe native extensions. |
| Browser realization | Inherits browser origin, permission, and sandbox policy; limits depend on the actual web shell, origin isolation, CSP, browser version, and exposed APIs. Where feasible, isolate guest content on a dedicated/opaque origin and avoid privileged same-origin bridges. | That Wasm runs without browser policy, that the app can bypass CORS/permissions, or that a site-controlled UI is trusted Mycelium chrome. Browser apps share the origin's security context, and a same-origin script may access the host page's granted web APIs. |
| PDF/media artifact | Inert/static content only in the initial profile; no guest execution or privileged calls. Any visible handoff launches the separate compatible host after user action. | A PDF is not a Wasm runtime, a universal scripting host, or a security boundary. No Python/C/C++ payload is made safe by embedding it in a PDF. |

For P2P, encrypt content end to end where appropriate, but make the metadata and availability boundary explicit. Iroh's security/privacy documentation says relays can observe connection metadata such as endpoint/IP information, timing, and traffic volume, and direct connections can expose peer IP addresses to the other peer. A relay is an operator and availability dependency, not anonymity; document relay policy, direct/relay mode, retention, and user choice, and test the precise version/configuration before making claims. Content addressing proves retrieved bytes match a digest, not that they remain hosted. [iroh security & privacy](https://docs.iroh.computer/concepts/security-privacy)

### Abuse cases and the edges beyond the initial threat model

The following are design cases to account for—not claims that the proposed controls are already implemented. Whether a particular C#, Python, or C++ project can target a given host depends on its compiler, runtime, dependencies, and adapter; that portability question does not change the threat model once its code is accepted as a guest. Native/AOT binaries or arbitrary PDF/HTML scripts do not automatically inherit a Wasm guest's boundary. A malicious publisher can deliberately author an app that obeys every sandbox rule and still harms users through deception, abuse of granted capabilities, or denial of service. A sandbox limits authority; it does not make an app trustworthy.

| Case | What can go wrong | Design response to validate |
| --- | --- | --- |
| Malicious Python, C#, game, or other guest app | Phishing, fake login/payment prompts, stealing data the user enters, exfiltration through permitted egress, cryptomining, battery/CPU exhaustion, spam, coercive UI, or abuse of user-authorized payment/network features. A missing host import may make an OS call unavailable, but does not stop harmful behavior through available imports. | Host-owned identity, permission, login, and signing UI; least-privilege capabilities; visible destination/app identity; CPU, memory, network, notification, and background budgets; easy stop/revoke/report. Keep credentials out of app-controlled prompts. Preserve the app's provenance/release history in trusted chrome. |
| Network capability becomes LAN pivot or SSRF-like fetch | An app with broad egress can probe loopback/LAN/router/services, cloud metadata when hosted on a server, or an attacker-controlled public endpoint. Exact hostname allowlisting alone is not sufficient if DNS changes, redirects, proxies, alternate IP encodings, IPv6, retries, or a second resolver lookup bypasses checks. | Default to no network. For known service APIs, allow exact canonical host/scheme/port tuples, not wildcard domains. Enforce on the actual connection: resolve A and AAAA, classify all results, bind to a validated address while retaining correct TLS hostname checks, and re-check each redirect/retry/proxy hop. Block loopback, link-local, multicast, unspecified, metadata, and private destinations by default, with carefully scoped explicit user/admin grants for legitimate intranet use rather than a blanket permanent prohibition. Add OS/network-level egress containment as defense in depth. Apply the same boundary to browser, native, and WASI adapters; CORS is not a native-host firewall. [OWASP SSRF Prevention](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html) |
| Malicious PDF/media or standalone HTML | A crafted document may exploit its viewer/parser, use viewer-specific JavaScript/actions, or carry misleading active content. A single-file HTML banner is app-controlled if rendered in the same document and is not unspoofable trusted chrome. Active artifacts may be flagged by mail gateways/AV even when contained. | Initial PDF/media output should be static/offline by default: no arbitrary raw JavaScript, no external URL opening, no privileged calls, and no stealth embedding/polyglots; if an executable PDF experiment is ever justified, define a separate viewer-specific profile, disclose it clearly, and test the exact viewer. Use format-visible signed metadata and an explicit “open with Mycelium” handoff, not covert media payloads. Put trusted app identity/consent UI in a separate host-controlled surface; never treat app-rendered HTML as trusted chrome. Scanning and content-disarm are defense in depth, not proof of safety. PDF scripting/security settings differ by reader. [Adobe Acrobat security guide](https://www.adobe.com/devnet-docs/acrobatetk/tools/AppSec/index.html) |
| Fake publishers, homoglyphs, and clones | A lookalike app name/logo and copied UI can phish users even when packages are validly signed by the clone's own key. | Consider ASCII-only canonical registry handles (e.g. `[a-z0-9-]`) as a simplifying policy, but still defend against typosquats and suffix clones. If Unicode is allowed, implement a documented UTS #39 profile/confusable analysis and keep original names visible. Show key fingerprint/long-term identity history and a stable key-derived identicon as supplementary cues, not proof or a substitute for readable identity. DNS TXT/domain control can be a narrowly worded optional signal, not publisher legitimacy. [Unicode UTS #39](https://www.unicode.org/reports/tr39/) |
| Wasm, parser, decompression, shader, or UI denial of service | Large declared initial memory, multiple memories/tables/instances, compressed bombs, parser complexity, unbounded host-call payloads, GPU dispatch, high CPU/network usage, notification floods, fullscreen traps, or crash/relaunch loops can exhaust resources or make the host unusable. A successful Wasm validation does not imply resource safety. | Check bounded package/module metadata before allocation/instantiation; cap both initial and grown memory, total memory across instances, tables, stack, module/package sizes, decompressed bytes and ratio, parser depth/work, host-call input/output, concurrency, GPU buffers/dispatch, egress volume, and app lifetime. A 128 MiB guest-memory default is one candidate from the brainstorm, not a universal safe limit; benchmark and qualify it per host/device and account for runtime, renderer, and app memory outside guest linear memory. Use fuel plus wall-clock/watchdog/process controls; one limit is not a substitute for another. Maintain host-owned stop/back/kill controls and safe-mode startup that can disable a repeatedly crashing app. Re-check runtime-specific limiter semantics and regression-test the exact pinned release. |
| Cross-app tracking and hardware fingerprinting | Apps can correlate a person through global ledger keys, stable device identifiers, precise timers, screen/viewport, GPU, locale, battery, fonts, network IP, or behavioral signals—even without file access. | Do not expose global user keys or stable device identifiers to guests. Require explicit trusted consent to share identity; use app-scoped pseudonymous credentials from a reviewed key hierarchy, purpose-separated per-app keys, and revocation, rather than assuming a simple HKDF formula guarantees unlinkability. Minimize/coarsen sensor and hardware information and clocks; strip unneeded headers/metadata. Warn that IP addresses, user behavior, and colluding services can still correlate users. [W3C fingerprinting guidance](https://www.w3.org/TR/fingerprinting-guidance/) |
| Inadvertent contraband or malicious-artifact mule through P2P | Automatic caching/seeding can make a user's device redistribute material they never chose to run. Encrypted blobs reduce content visibility but do not erase legal obligations, guarantee untraceability, or hide all metadata. | No background auto-seeding on ordinary clients. Make app launch/loading, persistent pinning, cache retention, and seeding separate, informed, revocable choices; transient code transfer needed for execution must be transparent, persistent caching opt-in, and seeding default off. Use quotas, expiry, opt-out, takedown/report and revocation processes, jurisdiction-specific legal review, and avoid claiming that encryption is legal immunity. Dedicated relays/storage should have clear operator policies; content hashes do not establish availability or legality. |
| Ecosystem/host collateral damage and store policy | A neutral “protocol client” can still be viewed as facilitating malware or objectionable third-party apps. A store listing, user reports, policy review, or a harmful payload can lead to restrictions/removal; an empty directory does not guarantee approval. | Treat every offered app as part of the host's product risk. For store-distributed hosts, maintain a policy-compliant catalog/index, age/content restrictions, report/block mechanisms, timely abuse response, app metadata, user-initiated launch/loading with transparent runtime transfer, and auditable review/revocation. Have a distribution contingency outside app stores where lawful and practical; store acceptance is never promised. Recheck policies before each submission. Apple Guideline 4.7 makes the provider responsible for third-party software and sets additional requirements; Google policies cover malware, hostile downloading, user consent, and dynamic code. [Apple App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/) · [Google Play Malware policy](https://support.google.com/googleplay/android-developer/answer/9888380) · [Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/16559646) |

#### Find unanticipated cases systematically

Review each new ABI capability, runtime import, emitter, and background service against six resource classes before approving it:

1. **Compute:** unbounded loops, algorithmic complexity, cryptomining, JIT/compiler exposure, parallel workloads.
2. **Memory and storage:** allocation bombs, decompression, cache growth, persistence, backups, secret lifetime.
3. **Network:** destination scope, DNS/connect behavior, LAN reachability, data exfiltration, amplification, metadata, retries.
4. **UI and attention:** spoofed prompts, accessibility, forced fullscreen, exit/stop path, notification spam, flashing/coercion.
5. **Identity and privacy:** stable IDs, timing/device entropy, cross-app correlation, consent, deletion and recovery.
6. **External impact:** P2P re-seeding, third-party service abuse, copyrighted/illegal content handling, app-store/legal/policy exposure.

For every capability, record its principal/attacker, data in/out, scope, resource budget, user-visible consent, audit/log behavior, revocation/rollback path, and what remains outside the host's control. Require negative tests for denial paths and abuse simulations for high-risk cases. A checklist is a forcing function, not proof that every edge case is known.

#### Fuzzing, reports, and incident response

Fuzz parsers and boundary adapters that accept attacker-controlled bytes: package/envelope/manifest parsing, decompression, ABI serialization/lifting/lowering, Wasm validation/instantiation inputs, and shader validation. Use `cargo-fuzz`/libFuzzer where suitable, plus corpus-based regression tests, sanitizers, dependency/security review, and scheduled longer fuzz campaigns; do not promise exhaustive coverage or rely on an infinite fuzz job as a release gate. Fuzzing Wasm guest values is not equivalent to feeding arbitrary native pointers: only fuzz FFI/unsafe pointer boundaries where they actually exist. A crash from malformed input is a bug; prioritize severity by reproducibility, exploitability, host impact, and whether isolation was crossed. A confirmed sandbox escape or host memory-safety failure is a release-blocking critical incident, while not every guest trap is automatically P0. [Rust Fuzz Book](https://rust-fuzz.github.io/book/cargo-fuzz.html)

Establish a vulnerability disclosure route, triage SLA, security advisory process, artifact/key revocation and freshness behavior, emergency blocklist policy, user notification/update path, and post-incident review before public distribution. Any community blocklist should be signed/versioned, auditable, privacy-conscious, and have transparent appeal/false-positive handling. Separate mandatory protocol revocations (e.g. a compromised publisher key) from optional reputation labels; let users inspect/choose reputation feeds, and make any override explicit and attributable rather than silently suppressing an advisory. Avoid a hidden central kill switch. It is one signal, not an authoritative malware oracle. URL reputation services such as Safe Browsing are for URL risk and have false positives/negatives; they are not a complete scanner for `.spore`, PDF, Wasm, or source code. File scanners also cannot prove a file is benign; define how users report and appeal false positives. [Google Safe Browsing overview](https://developers.google.com/safe-browsing/reference)

**Verification note (2026-12-18):** Standards and project documentation above were checked for this draft. Library behavior, policy, and maturity can change; recheck pinned versions and primary sources when implementation/distribution decisions are made. These sources support design constraints, not a completed Mycelium security review.

## Questions still open

1. What is the canonical identity object: app name/key, semantic essence, interface contract, or a composition of these?
2. What is the exact Mycelium ABI, and which host calls belong in its first version?
3. What does a **Spore** contain, how are artifacts chunked, and what precisely is hashed/signed?
4. Which ledger jobs must be consensus-backed in the first release, and which chain model is acceptable?
5. How do aliases, name recovery, key rotation, delegation, revocation, and disputes work?
6. How are conventional APIs, credentials, payments, and user consent represented as capabilities across native and web hosts?
7. What is the minimum offline mailbox protocol and its abuse/retention policy?
8. Which Holonomy components are reusable now, and which need redesign for this protocol and threat model?
9. What does “runs anywhere feasible” mean as a testable host/capability matrix, rather than a promise that every binary runs unchanged everywhere?
10. Which threat actors and assets are in scope for the first release, and what evidence will qualify the package parser, guest boundary, and each host tier?
11. Which exact algorithm suites and migration rules should authorize releases and establish sessions; what offline recovery-key ceremony is acceptable?
12. Which capability changes require fresh consent, and what policy applies when ledger revocation data is stale or unreachable?

## Current repository boundary

At the time of writing, this Mycelium repository contains concept and roadmap documents (`README.md`, `imp.md`, `MYCELIUM-UNDERSTANDING.md`, and `ROADMAP.md`), not an implemented protocol or runtime. These documents are reviewable plans, not claims about shipped behavior.

## Inputs reviewed

- This repository’s [`imp.md`](imp.md).
- The Essentia/Mycelium ontology brainstorm, the non-final Capsule/Holonomy brainstorm, your security-architecture proposal, and your follow-up abuse/edge-case proposal supplied in this conversation.
- [Holonomy](https://github.com/c4us4l1ty/holonomy), especially its [v5.1 README](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/README.md) and [v5.1 workspace manifest](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/Cargo.toml).
- [Henosis](https://github.com/c4us4l1ty/henosis) and [Project 2501](https://github.com/c4us4l1ty/2501), as adjacent projects, not assumed Mycelium dependencies.
