# Browser end-to-end test matrix v0

**Purpose:** record real-engine CI evidence for the experimental browser host. This is a test matrix, not a production support promise, browser certification, or the minimum-version policy for end users.

## CI environment

The same Playwright E2E runs on GitHub Actions `ubuntu-latest`, with Node 22 and Playwright 1.66.1 from `web-host/package-lock.json`. The test prints the exact Node and engine versions to each job summary (`Browser matrix record`). The runner label is floating; do not infer an immutable Ubuntu image from `ubuntu-latest`.

| CI engine lane | Playwright browser build pinned by Playwright 1.66.1 | Outcome | Scope exercised |
| --- | --- | --- | --- |
| Chromium | Chrome for Testing 161.0.8219.4 | Passed on commit `d391e3c` (full lane rerun) | Signed launch; HTTPS secure context; dedicated Worker/Wasm; WebCrypto Ed25519 verification; CSP and origin-keyed agent cluster; cross-origin iframe isolation; CORS, consent, cancellation, and fail-closed paths; Rust/C/C++ interactive framebuffer guests. |
| Firefox | Firefox 162.0.1 | Passed on commit `d391e3c` (full lane rerun) | Same E2E path and guest probes as Chromium. |
| WebKit | Playwright WebKit 27.2 | Passed on commit `d391e3c` (full lane rerun) | Same E2E path and guest probes. This is Playwright's WebKit build, **not** a claim that branded Safari, iOS Safari, or every WebKit release is supported. |

The E2E publishes a test-only signed artifact to local HTTPS fixture servers; it does not contact a developer-controlled public deployment. Test certificates and test signing keys are not production trust material. Browser-specific DNS entries are added only on the CI runner for the isolated `.test` fixture origins.

## What this establishes

For the browser binaries above, the exercised launcher and embedded-host flows complete the signed release verification, ask for the requested network capability, run the guest in a Worker, and render/advance framebuffer pixels from a host button event. The test also covers cancellation, failure paths, CORS behavior, embedding restrictions, and the fixture's CSP/origin isolation assertions.

It does not establish support for a minimum or range of browser versions, branded Chrome/Firefox/Safari release channels, mobile browsers, operating-system browser builds, assistive technology, browser extensions, enterprise policies, proxy configurations, or production CDN/header behavior. Versions move with the pinned Playwright package; update this record and rerun the matrix when that dependency changes. Unlisted combinations remain **untested**, not implicitly supported.

## Reproduction

CI selects one browser with `MYCELIUM_BROWSER=chromium|firefox|webkit`, installs that Playwright engine, and runs `npm run test:e2e` with the compiled fixtures and CLI. To reproduce locally, install the corresponding browser through Playwright and provide the same fixture environment variables used in `.github/workflows/rust.yml`. Firefox and WebKit also need `runtime.test`, `publisher.test`, and `api.test` mapped to loopback for this self-signed local HTTPS fixture setup.
