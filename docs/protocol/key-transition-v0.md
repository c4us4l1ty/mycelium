# Publisher key transition v0 (proposal)

A key transition lets the **currently trusted** publisher key authorize one successor key for one app. It is a signed statement, not a registry, revocation service, recovery mechanism, or proof that either key or release is safe.

The machine-readable schema is `schema/key-transition-v0.schema.json`. The Rust core exposes `sign_key_transition` and `verify_key_transition`.

## Signed payload

```json
{
  "payload": {
    "format": "mycelium.key-transition.v0",
    "app_id": "studio.delivery-client",
    "sequence": 1,
    "previous_key_id": "lowercase SHA-256 fingerprint of current raw Ed25519 key",
    "next_key_id": "lowercase SHA-256 fingerprint of successor raw Ed25519 key"
  },
  "signature": {
    "algorithm": "Ed25519",
    "key_id": "same as previous_key_id",
    "value": "lowercase hex Ed25519 signature"
  }
}
```

Only the payload is canonicalized with RFC 8785 JCS. The signature input is the exact byte prefix `mycelium.key-transition.v0` followed by one NUL byte, followed by the canonical payload bytes. This domain separation prevents the transition signature from being reused as a release signature. The successor public-key record is distributed separately; the verifier checks that its computed key ID equals `next_key_id`.

## Required verifier state and checks

A host must already have an independent trust anchor for the app's current key. For the first transition after manual pinning, the verifier's next expected sequence is 1. For each transition it must check all of the following before changing trust state:

1. The app ID matches the pinned app.
2. `previous_key_id` and the signature's `key_id` equal the currently trusted key ID.
3. The supplied successor public key is valid and its computed fingerprint equals `next_key_id`.
4. The sequence exactly equals the locally stored next expected sequence. It starts at 1 and is bounded by 9,007,199,254,740,991 for interoperable canonical JSON integers.
5. The Ed25519 signature verifies over the domain-separated canonical payload bytes.
6. Trust state is updated atomically to the successor key and incremented sequence; an old, skipped, duplicate, or unexpected sequence is rejected.

The expected sequence must come from protected local monotonic state, not the transition document, app, or remote release directory. A host that cannot protect rollback-sensitive state must disclose that limitation and must not claim rollback prevention. The separate `mycelium.trust-state.v0` representation and CLI preparation commands are specified in [`trust-state-v0.md`](trust-state-v0.md); compatible hosts still need to store and install the returned state atomically in protected storage.

## CLI tooling

A publisher with both keys can create a transition proof:

```sh
mycelium transition \
  --app-id studio.delivery-client \
  --sequence 1 \
  --from-key .mycelium/publisher.key \
  --to-key successor.public.json \
  --out dist/key-transition.json
```

An operator can inspect the proof against the previous and proposed successor public keys:

```sh
mycelium verify-transition \
  --transition dist/key-transition.json \
  --app-id studio.delivery-client \
  --expected-sequence 1 \
  --previous-key current.public.json \
  --next-key successor.public.json
```

`--expected-sequence` must come from independently protected host state, never from the transition file itself. These CLI commands produce and verify the proof only; they do not change trust pins or persist monotonic state. A successful CLI verification is not host authorization by itself.

## Limits

This mechanism cannot recover from a compromised or unavailable current signing key: an attacker holding that key can authorize a successor. Emergency revocation, recovery authorities, key transparency, expiry, multi-signature policy, concurrent transitions, trust-state backup/migration, and ledger or domain delegation remain unspecified. Hosts must not silently trust a key merely because it appears in a transition file. No host currently claims to apply this proposal; the core signing/verifying functions are primitives that require a correctly protected host trust store and conformance tests.
