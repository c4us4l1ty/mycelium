# Guest SDK bindings

This directory contains bindings for existing developer projects; it does not contain demo applications.

- `c/include/mycelium/host.h` declares the v0 C ABI imports and expected guest exports. It can also be included from C++.
- `rust/` is a no-std Rust crate for the same host calls and event buffer helpers.

Both are initial bindings for the ABI proposal in `docs/protocol/ABI-v0.md`. They do not yet provide a complete application framework or any network/storage capability. Build and integration conformance tests are pending because this environment has no Rust/C Wasm toolchain installed.
