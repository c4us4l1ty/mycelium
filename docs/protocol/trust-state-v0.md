# Local publisher trust state v0

This record keeps an app's active publisher key and last accepted key-transition sequence. It is a local state format, **not a self-authenticating trust anchor**. The initial key must already have been independently trusted (for example, through the fingerprint-confirmed `mycelium pin` flow).

The machine-readable schema is `schema/trust-state-v0.schema.json`. The Rust core exposes `PublisherTrustState`, `advance_trust_state`, and `verify_trust_state_release`.

```json
{
  "format": "mycelium.trust-state.v0",
  "app_id": "studio.delivery-client",
  "key_id": "lowercase SHA-256 fingerprint of active raw Ed25519 key",
  "sequence": 0
}
```

`sequence` is the last accepted transition sequence. It begins at zero after pin bootstrap; the next acceptable transition has sequence one. The value is bounded by the interoperable canonical JSON integer limit. The state must always be checked against the active app, publisher key, and exact next transition before it advances.

## CLI preparation workflow

Initialize a separate state file from an already trusted pin:

```sh
mycelium trust-state-init \
  --pin "$HOME/.config/mycelium/pins/studio.delivery-client.json" \
  --out "$HOME/.config/mycelium/state/studio.delivery-client.v0.json"
```

After validating a transition proof, create a **new** state file:

```sh
mycelium trust-state-advance \
  --state "$HOME/.config/mycelium/state/studio.delivery-client.v0.json" \
  --transition key-transition.json \
  --previous-key current.public.json \
  --next-key successor.public.json \
  --out "$HOME/.config/mycelium/state/studio.delivery-client.v1.json"
```

The CLI creates files exclusively with owner-only Unix permissions, refuses to overwrite the old file, checks that the transition is exactly the next sequence, and leaves installation of the new state to the operator. `mycelium verify --state <path>` checks release app identity, active key binding, signature, release hash, and artifact bytes. It does not enforce release-version rollback policy.

## Host requirements and limits

A compatible host must persist the accepted state atomically and protect it against app-controlled writes, tampering, and rollback to an older copy. Atomic file replacement alone does not prevent restoring a backup or filesystem snapshot; hardware-backed counters, a trusted OS service, or an external transparency/ledger mechanism may be needed for stronger rollback resistance. If the host cannot provide rollback-resistant state, it must not claim rollback prevention.

The CLI's separate output-file workflow is an operator aid, not a complete trust-store lifecycle or a host runtime security boundary. The state does not define expiry, key compromise recovery, emergency revocation, multi-device synchronization, backup/restore policy, or ledger anchoring. A state file from the release origin is untrusted input until independently authenticated.
