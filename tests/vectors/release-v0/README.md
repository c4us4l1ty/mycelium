# Shared release v0 conformance vector

`release.json`, `publisher.public.json`, `trust-pin.json`, and `app.wasm` are a deterministic test-only fixture consumed by Rust core tests and browser-host tests. The vector exercises RFC 8785 canonical payload bytes, SHA-256 release hash, Ed25519 signature/key ID, app/key pin matching, and artifact size/digest verification across both implementations.

Regenerate with `node tools/generate-release-vector.mjs`. The generator's fixed private seed is public and test-only; it must never be used to sign a real release. Mutated payload, artifact, and pin cases are constructed in each test rather than stored as separate fixtures.
