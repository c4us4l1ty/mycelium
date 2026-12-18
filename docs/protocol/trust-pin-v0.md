# Local publisher trust pin v0 (proposal)

A trust pin binds one exact app ID to one exact publisher public-key ID:

```json
{
  "format": "mycelium.trust-pin.v0",
  "app_id": "studio.delivery-client",
  "key_id": "lowercase SHA-256 fingerprint of the raw Ed25519 public key"
}
```

The machine-readable schema is `schema/trust-pin-v0.schema.json`. The core API `verify_pinned_release_artifact` checks that a release claims the pinned app ID, that both the release and supplied public key use the pinned key ID, that the signature is valid, and that artifact size and digest match.

**This pin format is not self-authenticating.** Loading a pin from the release directory, or trusting it merely because it validates against the schema, establishes no authority. A host must obtain the initial pin through an independent trust action (for example, a user-confirmed fingerprint or a host operator's curated configuration) and protect its local trust store. No automatic first-use trust is implied.

This proposal supports only a fixed app/key binding. The CLI can display the key record's fingerprint:

```sh
mycelium fingerprint --key publisher.public.json
```

Compare that output with the publisher fingerprint obtained through an independent channel; merely printing a fingerprint from a downloaded key does not establish trust. After the independent comparison, a user can record the binding with:

```sh
mycelium pin \
  --app-id studio.delivery-client \
  --key publisher.public.json \
  --confirm-key-id "$VERIFIED_KEY_ID" \
  --out "$HOME/.config/mycelium/pins/studio.delivery-client.json"
```

Set `VERIFIED_KEY_ID` only after obtaining and comparing the fingerprint through that independent channel. The command checks that the supplied fingerprint matches the key file, validates the app ID, writes with restrictive permissions, and refuses to overwrite a pin. It cannot verify that the operator's comparison was honest; it is not an automatic trust bootstrap.

A local verification command can then use the separately stored pin with a publisher key record shipped beside a release, because that record's key ID must match the pinned fingerprint: `mycelium verify --release dist/mycelium/release.json --key dist/mycelium/publisher.public.json --pin ~/.config/mycelium/pins/studio.delivery-client.json`.

A first key-transition proof is proposed in [`key-transition-v0.md`](key-transition-v0.md), with core signing/verification primitives and CLI commands. It does not itself update a pin or provide rollback protection: a host must persist the current key and expected sequence in protected monotonic trust state. Recovery, revocation, expiry, trust-store migration, and ledger/domain delegation remain undefined. Hosts must not silently replace a pin when a release presents a new key. The publisher-key ID is an identity fingerprint, not a judgment that the publisher or code is safe.
