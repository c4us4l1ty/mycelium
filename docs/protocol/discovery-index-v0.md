# Optional public discovery index v0 (experimental)

This is an optional, replaceable location index. It is not a Mycelium-operated service, identity registry, trust anchor, app store, or guarantee that an app is safe. Publishers may omit it and publish directly from their own origin.

## JSON shape

```json
{
  "format": "mycelium.discovery-index.v0",
  "entries": [
    {
      "app_id": "studio.demo",
      "name": "Demo",
      "origin": "https://publisher.example/apps/demo/"
    }
  ]
}
```

The current native CLI fetches this document over HTTPS without following redirects. It bounds the document to 1 MiB and 1,000 entries, rejects duplicate `(app_id, origin)` pairs, and accepts only canonical HTTPS directory origins. Discovery records reject literal-IP origins and common local-network DNS suffixes; this is only a basic guard, **not** protection against DNS rebinding or an SSRF boundary. Do not treat an untrusted index as safe input on sensitive networks. A search can be bounded to at most 100 results (20 by default).

For a selected result, the client fetches only `release.json` and `publisher.public.json` from that publisher origin. It checks the signed release descriptor, verifies its signature against the included key, checks that the app ID/name match the index hint, and enforces the signed origin allowlist when one is present. It prints the publisher key fingerprint and release hash. **No Wasm artifact is fetched by discovery.**

## Trust and security properties

- The index and every record are untrusted hints. HTTPS protects only the connection to the chosen index; it does not establish who operates the index or authorize a publisher key.
- A valid descriptor signature proves that the corresponding key signed the release metadata. It does not prove the publisher is trustworthy or that the app is safe.
- The included public key is not an independent trust source. Before adding a result to the native launcher catalog, users must compare its fingerprint through an independent channel and initialize that app's OS-backed trust state.
- `catalog add` stores only the user's app ID, display name, and HTTPS location in an OS credential store. The catalog entry cannot override the separately stored publisher trust. At launch, the CLI refetches and verifies the selected release and artifact before starting the native host.
- Discovery is on-demand: no Wasm artifact is downloaded, cached, or prefetched for unselected records. The host still needs the normal selected-release transfer to launch.

This format currently has a read-only CLI client and no hosted index implementation, publisher registration flow, signed index authority, revocation feed, or peer-to-peer transport. Records should be refreshed by querying publisher origins; stale or unavailable index entries fail as ordinary lookup errors. The index should not be treated as authoritative update metadata.
