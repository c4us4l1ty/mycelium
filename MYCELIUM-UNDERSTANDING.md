# Mycelium — current understanding

> **Review draft, not a specification.** This records my current interpretation so it can be corrected. It combines `imp.md`, our discussion, the Essentia/Mycelium ontology brainstorm, the non-final Capsule brainstorm, and your latest clarifications. Names such as **Spore**, **Capsule**, and **Mycelium ABI** are working terms from brainstorms, not decisions unless you say otherwise.

## The central idea

Mycelium is intended to be installed and used like a developer tool such as Git: a developer enters `mycelium ...` in an existing project, describes or adapts that program to Mycelium, builds a portable realization, and can publish it to a verifiable network. The user-facing launcher is only one possible client and host. Mycelium itself is the protocol, tooling, packaging, trust, and execution architecture behind multiple ways software can be found and run.

The paradigm ambition is to loosen the coupling between an application and its source language, package format, operating system, distribution gatekeeper, and presentation surface. The developer should be able to make the application in the way that suits it, while Mycelium makes supported realizations portable to other hosts where feasible. This is not a claim that every existing program runs everywhere unchanged: a program must target or be adapted to Mycelium’s application interface, and every host has limits.

## Working primitive: program + contract + host

A useful hypothesis from the Spore brainstorm is:

> **A Mycelium realization is application logic plus an explicit capability manifest, delivered as a verifiable package and connected to a host through a small ABI.**

The rough flow is:

```text
existing developer project
    -> mycelium init / build
    -> source-language toolchain + Mycelium target/adapter
    -> realization package (working name: Spore)
    -> hash, sign, publish, and register its release
    -> a compatible Mycelium host verifies and runs it
```

The package might contain a program module, resources, a manifest, version and provenance information, a capability declaration, and content-addressed chunks. “Spore” is not yet a final package name or format. A chunk size such as 64 KiB may be useful for authenticated storage or transfer, but chunking does not itself define an ABI or make each chunk executable independently.

The **Mycelium ABI** should be small enough to implement in multiple languages and hosts, but useful enough for real applications. The brainstorm’s candidate operations include input, frame or scene output, local storage, network access, and optional peer channels. Exact calls and data types are open. A versioned ABI needs explicit errors, resource limits, asynchronous behavior, compatibility rules, and capability enforcement—not just a list of host-call names.

The capability manifest is a contract with the host. A draft might declare a UI model, local storage, HTTPS destinations, GPS, payments, or peer communication. Hosts advertise what they can provide. The build/emit step should report incompatible requirements clearly rather than pretend an unsupported target works.

## “Anywhere feasible” means multiple hosts, not one universal runtime

The desired direction is broad, but each destination has its own realization and capability boundary:

| Host | Plausible route | Important boundary |
| --- | --- | --- |
| Native Mycelium launcher | Native Rust host, native rendering, and an interpreter such as `wasmi` for supported Wasm controllers | No-JIT may help with one platform constraint; it does not establish performance, security, or store approval. |
| Browser | A web bundle with Wasm plus the browser-facing host shell and bindings | Browser APIs and permissions define networking, storage, UI, and device access. A Rust application can keep its app logic in Rust without making the HTML/JS integration disappear. |
| PDF | A specialized PDF emitter/adapter using the PDF reader’s supported scripting and form features; asm.js/JavaScript-style execution is a demonstrated route | Treat as a constrained, reader-specific target—especially suitable for offline tools/games—not as a GPU, unrestricted network, or universal native runtime. A PDF needs an embedded Wasm engine if it is to execute Wasm; PDF JavaScript does not imply one exists. |
| Native standalone build | Ahead-of-time platform build | Full platform-specific behavior is possible, but it is no longer a single identical artifact across all systems. |

The required C++-game-in-a-PDF and Rust-app-in-a-browser goals are therefore strong **host demonstrations**. They do not, by themselves, prove the same application identity across implementations. If feasible, a shared behavior contract and matching test vectors across C++ and Rust would be a deeper proof of the language-neutral layer.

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

## The developer-facing ambition

A Git-like workflow is central to the product vision. The following is illustrative, not a committed CLI or manifest syntax:

```sh
cd my-food-app
mycelium init
mycelium build --release
mycelium emit --target web
mycelium emit --target pdf   # succeed only if declared capabilities fit
mycelium push --name @freshbites
```

The tool should integrate with existing source projects rather than demand that developers author in a Mycelium-only language. In practice, “any program” still means a program with a viable compiler path and a Mycelium-compatible interface or adapter; the CLI cannot erase incompatible OS assumptions automatically.

The 3-crate Capsule split—SDK/build tool, node, launcher—is a helpful first packaging idea, not a fixed workspace design. A shared protocol/ABI, ledger adapter, runtime hosts, and target emitters may require additional components.

## Constraints and claims to keep honest

- A Wasm interpreter avoids JIT compilation but has workload- and device-dependent performance. The proposed “120 FPS” is a benchmark target, not an architectural guarantee; rendering should be measured separately from app logic.
- iOS W^X/JIT restrictions are only one issue. App-store rules for downloaded/interpreted software, allowed mini-app models, and access to native APIs must be investigated independently. Google Play also has dynamic-code policies and interpreter-related conditions. Store approval should never be presumed.
- A PDF target must declare its actual viewer support and capabilities. For PDF experiments, an offline game is a plausible showcase; a normal live food-delivery client requiring HTTPS/GPS should fail the PDF compatibility check unless a specific host provides those capabilities.
- Same publisher key plus same artifact hash establishes provenance/integrity claims—not benign behavior, absence of malware, or equivalence to a prior release.
- P2P does not eliminate relays, availability work, traffic metadata, spam, DDoS, or NAT/offline problems. Those need explicit protocols and threat models.
- Security properties from Holonomy prototypes should not be inherited by name. Each primitive and composition needs code-level review, tests, and bounded claims.

## My current reading of the hackathon goal

The minimum demonstrations are the C++ game genuinely running from a PDF carried on USB and a Rust application running in a browser. To make these demonstrations **Mycelium**, not just clever ports, the end-to-end flow should also exercise the protocol’s distinctive layer: a developer-facing build/package step, an explicit capability manifest, a signed and content-addressed release, ledger-backed identity/provenance, and a compatible host that verifies and runs it.

A stronger stretch goal is to show that the same small behavioral contract can have C++ and Rust realizations with matching conformance tests, while the PDF and browser hosts present them differently. The two required demos may remain different apps; that is fine, but the distinction between “two supported targets” and “one identity across realizations” should be stated clearly.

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

## Current repository boundary

At the time of writing, this Mycelium repository contains concept notes (`README.md` and `imp.md`) and this understanding draft, not an implemented protocol or runtime. This document is a reviewable interpretation, not a claim about shipped behavior.

## Inputs reviewed

- This repository’s [`imp.md`](imp.md).
- The Essentia/Mycelium ontology brainstorm, the non-final Capsule/Holonomy brainstorm, and your latest clarification supplied in this conversation.
- [Holonomy](https://github.com/c4us4l1ty/holonomy), especially its [v5.1 README](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/README.md) and [v5.1 workspace manifest](https://github.com/c4us4l1ty/holonomy/blob/main/holonomy-v5-1-0/Cargo.toml).
- [Henosis](https://github.com/c4us4l1ty/henosis) and [Project 2501](https://github.com/c4us4l1ty/2501), as adjacent projects, not assumed Mycelium dependencies.
