# Guest SDK bindings

This directory contains bindings for existing developer projects; it does not contain demo applications.

- `c/include/mycelium/host.h` declares the v0 C ABI imports and expected guest exports. On Wasm builds it annotates host imports and guest exports, and provides checked wrappers for payload bounds/frame arithmetic; it can also be included from C++. CI runs the wrappers against stub host imports in both C and C++.
- `rust/` is a no-std Rust crate for the same host calls and event buffer helpers. It drops payloads above the ABI v0 byte ceilings, validates frame buffer shape, and returns whether a host call was issued. Existing Rust projects must export their ABI entry points (for example with `#[no_mangle] pub extern "C" fn mycelium_start() -> i32`).

Both are initial bindings for the ABI proposal in `docs/protocol/ABI-v0.md`. The Rust and C bindings expose a bounded `network_request` import for the experimental browser profile; requests require signed `network_egress` origins and user consent, and responses arrive through `mycelium_event`. The native Rust host does not implement this import/capability and rejects it. No persistent storage API is available. CI builds the Rust library for `wasm32-unknown-unknown` and runs native C/C++ wrapper tests. The host crate has ABI contract tests, including test-only Rust, C, and C++ WebAssembly guest fixtures executed through the native reference host. The C fixture exercises logging and structured UI; the C++ fixture also exercises RGBA frame submission. Broader cross-host conformance remains pending.
