# Mycelium release descriptor v0 (proposal)

> This is the first core format proposal. It is not a trust registry, update protocol, or proof that an app is safe.

## Release structure

A release is a JSON envelope with three fields:

```json
{
  "payload": {
    "format": "mycelium.release.v0",
    "app": { "id": "publisher.app-name", "name": "App name", "version": "0.1.0" },
    "abi": "mycelium.host.v0",
    "target": "wasm32-unknown-unknown",
    "artifact": {
      "path": "app.wasm",
      "media_type": "application/wasm",
      "size": 1234,
      "sha256": "lowercase-hex-digest"
    },
    "capabilities": [],
    "origins": ["https://publisher.example/apps/demo/"]
  },
  "release_hash": "SHA-256 of canonical payload bytes",
  "signature": {
    "algorithm": "Ed25519",
    "key_id": "SHA-256 of raw publisher public key",
    "value": "lowercase hex Ed25519 signature over canonical payload bytes"
  }
}
```

The displayed values are schema illustrations only. A deterministic test-only cross-language vector is maintained in `tests/vectors/release-v0/` and consumed by the Rust core and browser-host verifier tests; regenerate it with `node tools/generate-release-vector.mjs`. Its embedded signing seed is public and must never be used for a real release. Machine-readable JSON Schemas are provided in `schema/release-v0.schema.json` and `schema/publisher-key-v0.schema.json`. They describe the field structure and basic bounds; implementations must still apply the normative validation rules below, including canonical HTTPS-origin and path checks. JSON Schema alone does not establish trust or verify signatures.

## Canonicalization and verification

- Canonicalize only `payload` with RFC 8785 JSON Canonicalization Scheme (JCS).
- Compute `release_hash = SHA-256(canonical_payload)`.
- Sign the same canonical payload bytes with Ed25519.
- The host must have an independently trusted `PublisherPublicKey` for `key_id`; a public key shipped beside its own signature is not a trust anchor. The proposed local app/key binding is described in `trust-pin-v0.md`; it is not a trust-store lifecycle or root of trust.
- Before runtime instantiation, verify the publisher key identity, signature, release hash, artifact size, and artifact SHA-256. Minimal bounded parsing is still required before verification.
- Artifact paths are relative to the release origin; reject absolute, parent-traversal, encoded/ambiguous, or cross-origin paths.
- The optional signed `payload.origins` list contains 1–16 unique canonical HTTPS directory URLs. When present, a host must require the selected release directory URL to exactly match one entry before loading the artifact. When absent, v0 compatibility is preserved and the host may use its separate trust policy; origin binding is not retroactively implied.

## Publisher public-key record

The initial public-key record contains `format: mycelium.publisher-key.v0`, `algorithm: Ed25519`, `key_id`, and the raw 32-byte public key in lowercase hex. The trust relationship—launcher pinning, domain delegation, registry/ledger proof, key rotation, and revocation freshness—must be specified separately. A developer origin can host artifacts, but it does not by itself define global publisher authority.

## Boundaries

- The release descriptor commits to content and requested capabilities. It does not attest that code is benign or that source corresponds to the binary.
- A capability declaration is a request; each host must enforce or deny it.
- v0 supports one core Wasm target and one ABI version. Other language targets require compatible compiler output/adapters.
- Public-key lifecycle, ledger binding, multi-origin mirrors, protected rollback resistance, persistent cache semantics, and remote execution are not yet implemented. An optional local SemVer rollback floor is described in `release-version-state-v0.md`; it is caller-maintained and can itself be rolled back.
