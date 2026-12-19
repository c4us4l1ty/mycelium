# Experimental browser host (ABI v0)

This is an early website/subdomain launch path for releases built by Mycelium. It is static HTML/JavaScript with no third-party runtime dependencies. It is a testable prototype, not a production host or security certification.

## Serve and launch

Serve this directory over HTTPS (or `http://localhost` during local development). Open `launcher.html` to search and save user-chosen shortcuts to developer origins; opening a shortcut goes to `index.html` and still requires an independently trusted key fingerprint before launch. The shortcut list is local browser convenience data, not trusted publisher state or an app catalog. A release origin must expose `release.json`, `publisher.public.json`, and the signed artifact path. It may be on another origin only if that server allows CORS GET requests from the host page's origin; redirects are rejected. The release origin is never treated as a trust anchor.

Open `index.html` and supply:

- the release directory URL;
- the app ID; and
- the publisher key ID obtained independently, for example by comparing `mycelium fingerprint --key publisher.public.json` through a trusted channel.

A developer page can link to a compatible host, or embed it in an iframe, with the same values in query parameters:

```html
<iframe
  title="Demo app"
  src="https://host.example/web-host/?origin=https%3A%2F%2Fpublisher.example%2Fapps%2Fdemo%2F&amp;appId=studio.demo&amp;keyId=TRUSTED_64_CHARACTER_KEY_ID"
  sandbox="allow-scripts allow-same-origin"
  referrerpolicy="no-referrer"></iframe>
```

The iframe example assumes the host is served from an origin different from its embedding page (for example, `runtime.example.com` embedded by `publisher.example.com`). The `allow-same-origin` sandbox token is needed by some browsers for the host's dedicated Worker; do not use this combination when the host and parent are same-origin, because the parent could undo the sandbox. For a self-hosted experience, put these static host files on a separate developer-controlled host/subdomain and set a restrictive response-header CSP. Adapt `connect-src` to the exact release/API origins and `frame-ancestors` to the exact embedding site; do not use a broad wildcard. The app must still be fetched at launch. The browser host has no persistent app cache.

### Self-host deployment headers

Set headers at the **host origin** (not in guest HTML). Replace the example origins with exact values; if a CDN or reverse proxy serves this host, configure and verify the headers there too:

```http
Content-Security-Policy: default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; worker-src 'self'; connect-src 'self' https://publisher.example https://api.example; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors https://www.publisher.example; form-action 'self'
Origin-Agent-Cluster: ?1
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
Permissions-Policy: camera=(), microphone=(), geolocation=(), usb=(), payment=()
```

`'wasm-unsafe-eval'` is needed by browsers that enforce CSP on WebAssembly compilation; omit unused origins, never use `*`, and keep the host/runtime on a distinct origin from the publisher's page. `Origin-Agent-Cluster: ?1` requests an origin-keyed agent cluster in supporting browsers; it is defense-in-depth, not a process-isolation or sandbox guarantee. The publisher page should separately allow only the host origin in its `frame-src` policy. The supplied iframe's sandbox deliberately has no top-navigation or popup permissions. Test the exact headers, browser versions, and CDN behavior before deployment; CI exercises the fixture in Playwright Chromium, Firefox, and WebKit, but this is not branded Safari or production CDN coverage. See [`../docs/protocol/browser-test-matrix-v0.md`](../docs/protocol/browser-test-matrix-v0.md) for the tested Playwright builds and [`../docs/protocol/host-capability-matrix-v0.md`](../docs/protocol/host-capability-matrix-v0.md) for native/browser/PDF capabilities and unsupported combinations. A visible **Cancel transfer** action aborts an in-progress release fetch; the worker is not created until descriptor, key, and complete artifact verification succeed. Offline starts and interrupted transfers fail closed.

Before a deployment review, run the header smoke checker against the actual public host URL, naming the exact embedding site and only the external release/API origins that the host needs:

```sh
node web-host/check-deployment.js https://runtime.example.com/web-host/ \
  --frame-ancestor https://www.publisher.example \
  --connect-origin https://releases.publisher.example \
  --connect-origin https://api.example
```

The checker fetches the six static host files without following redirects, checks HTTPS/status/MIME, and requires the narrow CSP and response-header policy shown above. It fails if the frame-ancestor or connect-src allowlists differ from the supplied exact origins. This is a deployment configuration smoke check—not proof of domain ownership, an audit, a browser matrix, or evidence that the selected app release and production backend work; those still need separate live end-to-end verification.

## What it checks and runs

- Caps release descriptors at 1 MiB, publisher keys at 16 KiB, and Wasm artifacts at 64 MiB; refuses redirects and non-HTTPS release origins.
- Rejects duplicate JSON object keys, unknown release fields, unsafe artifact paths, and unsupported targets. It supports only the browser-profile `network_egress` capability; local storage and unknown capabilities are denied.
- Checks an independently supplied `(app_id, key_id)` pin, hashes the public key and artifact, and verifies the canonical release payload with WebCrypto Ed25519 before guest compilation.
- Rejects Wasm start sections and unknown imports/exports. Runs the guest in a dedicated Web Worker; buffers startup output and requested egress until the host persists its best-effort version floor and activates a successful startup. Applies a 5-second per-call termination timer and bounded log/UI/frame output.
- Renders only validated text/buttons/inputs via DOM APIs (never guest HTML) and displays copied RGBA frames.

## Explicit limitations

The worker applies a constrained core-Wasm binary check for exact ABI v0 import/export signatures and requires one non-shared 32-bit memory with a declared maximum no greater than 64 MiB. It rejects unsupported type declarations, memory64/shared or unbounded memories, tables without an explicit maximum, more than four tables, and tables whose maximum exceeds 4096 elements. The parser has a seeded malformed-module fuzzer that compares the browser-profile shape scanner with the local WebAssembly engine and verifies the worker fails closed when the engine rejects a module. It never executes fuzz-generated guest code. The normal Node suite runs 512 cases; GitHub Actions runs four 10,000-case seeds on PRs and daily. This is useful regression coverage, not broad sustained differential assurance: it does not yet compare the browser profile against the native `wasmparser`/Wasmi host or a supported browser/toolchain matrix. The host permits only one queued guest event call at a time and caps host-originated UI events at 120 per rolling minute; these controls do not provide an instruction-fuel budget. The Web Worker is a responsiveness boundary, not a substitute for browser/process isolation. The host also lacks hardware rollback state, publisher key transitions, and revocation freshness. Calls that exceed the wall-time timer cause worker termination, but browser scheduling can affect the observed time. WebCrypto Ed25519 support is browser-dependent and unsupported browsers fail closed.

The browser host stores a best-effort SemVer high-water mark in the host origin's local browser storage and rejects lower signed versions after a newer release was verified. This is not rollback-resistant trust storage: the user, same-origin scripts, developer tools, browser profile restore/reset, or another host origin can edit, clear, or bypass it. It is not a hardware counter, and it is not proof that a release is safe. The browser host supports a narrowly scoped experimental HTTPS request capability; the native Rust host still denies it. Each launch asks for consent to the signed origin list. The Worker permits only GET/POST, JSON POST bodies, no cookies or ambient credentials, CORS fetches, no redirects, a 5-second timeout, 64 KiB request bodies, 2 KiB response bodies, four concurrent requests, and 30 requests per minute. Responses are delivered as `network_response` guest events. This does not prevent a publisher from intentionally transmitting data in request bodies or app-supplied Bearer headers, guarantee DNS answers stay public, or make arbitrary credentials safe to enter. The current UI does not provide a secure password widget. Local storage, discovery, peer transfer, relay, persistent pinning, native launcher integration, and mobile support remain unsupported. A valid publisher signature proves the signed bytes came from the corresponding key; it does not establish that the app is safe. Do not use this prototype to run untrusted production apps or enter credentials.

## Tests

```sh
npm test --prefix web-host
npm run test:parser-fuzz --prefix web-host
cd web-host
npm ci
npx playwright install chromium firefox webkit
MYCELIUM_BROWSER=chromium npm run test:e2e
MYCELIUM_BROWSER=firefox npm run test:e2e
MYCELIUM_BROWSER=webkit npm run test:e2e
```

The Node tests cover canonicalization, Ed25519 signatures, guest Worker execution, ABI imports/exports, memory/table limits, a deterministic malformed-module mutation corpus, the rolling UI-event budget, failed-startup output/egress suppression, UI validation, scoped network failure/denial behavior, and fail-closed URL checks for alternate IPv4 forms, IPv6, private/link-local/metadata addresses, and common local DNS suffixes. The Playwright test builds a signed test release, invokes the Mycelium CLI `publish` command to stage it into a developer-webroot fixture, and launches the full E2E in Playwright Chromium, Firefox, and WebKit against self-signed test-only HTTPS origins. It verifies the published release through launcher and cross-origin website iframe flows, checks origin-keyed clustering and parent/child document isolation, exercises CORS-backed JSON login and capability denial before artifact transfer, verifies keyboard Escape dismissal and focus restoration for the named consent dialog, proves a real cross-origin HTTPS redirect does not reach its target, checks CSP frame-ancestor allow/deny behavior and omission of ambient cookies, ensures guest HTML is rendered only as text, measures cold-start and transferred bytes, rejects a tampered artifact before worker startup, verifies failed guest startup neither displays buffered UI nor sends queued egress nor advances the version floor, and checks interrupted transfer, stale-version rollback, offline launch, and HTTP 503 failures stop before guest execution. It also confirms that merely saving a shortcut causes no publisher fetch, and launches interactive Rust, C, and C++ framebuffer guests in each engine. CI records exact engine, Playwright, and Node versions in the job summary; the matrix is evidence about those Playwright builds only—not a minimum-version policy, branded Safari certification, production domain deployment, secure rollback state, or security review. See [`../docs/protocol/browser-test-matrix-v0.md`](../docs/protocol/browser-test-matrix-v0.md).
