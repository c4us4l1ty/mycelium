# Phase 3 mobile-host feasibility note (initial engineering review)

**Date:** 2026-12-18  
**Decision:** keep the reference launcher/host browser-first; do not claim iOS/Android native-host or store support.

## Repository facts

- The web host fetches a publisher's signed release on demand, verifies it in WebCrypto, and runs Wasm in a dedicated Web Worker. It does not ship or install a separate native package per app.
- This repository has no iOS/Android host, device test suite, mobile signing pipeline, store listing, or device-specific performance/security measurements.
- The experimental web capability uses browser CORS and per-launch consent. It is not a native networking entitlement and does not change native host policy.

## Feasible paths to investigate

| Path | Potential advantage | Required evidence before support |
| --- | --- | --- |
| Mobile browser or installed web shortcut to the existing web host | Keeps one shared host and can preserve on-demand publisher-origin loading without per-app packages | Test current supported iOS Safari and Android Chrome versions for WebAssembly, Workers, WebCrypto Ed25519, cross-origin CORS, CSP, iframe/popup behavior, storage partitioning, memory ceilings, suspend/resume, and actual login UI. Confirm the browser's current policy for downloaded executable modules and required disclosures. |
| One native Mycelium host app | Could provide a more integrated launcher and permissions UI while keeping apps as verified Wasm releases | Implement an interpreter-only execution profile first; measure compatibility, memory, startup, and UI latency on actual devices. Review platform rules for remotely retrieved executable content, user consent, updates, and distribution independently for each intended store/route. No JIT assumption. |

## Guardrails and next decision

- The web prototype's local-storage SemVer floor is mutable/clearable and must not be presented as mobile secure storage or anti-rollback hardware.
- App-store acceptance, alternate-distribution eligibility, JIT availability, and compliance are **unverified**; this note is an engineering triage, not legal advice or a platform-policy determination.
- Before choosing a native/mobile distribution route, record the specific OS/browser versions, official policy text and review date, tested device results, user-consent flow, and failure/recovery behavior. Until then, mobile hosts remain unsupported and no distribution promise is made.
