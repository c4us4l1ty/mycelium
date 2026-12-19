# Host capability and compatibility matrix v0

**Status:** reference-profile policy and CI evidence, dated 2026-12-18. This matrix makes unsupported and untested combinations explicit; it is not a production security certification, product-support commitment, or claim of equivalent behavior/performance across hosts.

## Compatibility floor and exclusions

The project has **no stable end-user browser or OS support promise**. The narrow experimental compatibility floor is exactly the CI reference profile below; versions beyond/below it and branded/mobile browser builds are not implied compatible. A change to a browser/runtime/compiler package requires rerunning the relevant tests and refreshing this record.

| Surface | Reference profile exercised in CI | Compatibility statement |
| --- | --- | --- |
| Native reference host | Rust workspace on GitHub Actions `ubuntu-latest`; declared Rust MSRV 1.88 and stable; compiled ABI fixtures | Linux CI reference only. macOS, Windows, other Linux distributions, desktop UI integration, and operating-system-specific behavior are untested. The executor is a library/CLI prototype, not a production graphical host. |
| C guest | Clang WebAssembly target, C11, `wasm32-unknown-unknown`, no libc/WASI, Mycelium C ABI adapter | This is one tested compiler path, not support for arbitrary C compilers, linkers, ABIs, or existing native projects. CI records compiler version in its job summary. |
| C++ guest | Clang++ WebAssembly target, C++17, `-fno-exceptions -fno-rtti`, no libc/WASI, Mycelium C ABI adapter | Same limits as C. Exceptions, RTTI, arbitrary C++ runtimes, and arbitrary existing C++ projects are not covered. |
| Browser reference host | Node 22, Playwright 1.66.1; Playwright-managed Chromium 161.0.8219.4, Firefox 162.0.1, WebKit 27.2 on GitHub Actions Linux | CI tested these browser builds for the signed interactive launch path. They are not minimum versions for branded Chrome/Firefox/Safari, do not certify Safari/iOS, and do not establish mobile or operating-system browser behavior. Exact build evidence is in [`browser-test-matrix-v0.md`](browser-test-matrix-v0.md). |
| Mobile browsers and native mobile hosts | None | **Unsupported / untested.** No iOS/Android device, browser, accessibility, store, lifecycle, or performance evidence exists. See [`phase3-mobile-feasibility.md`](../phase3-mobile-feasibility.md). |
| Assistive technology | None | **Untested.** Keyboard interaction has targeted browser E2E smoke coverage, but there is no screen-reader, speech-input, switch-control, magnification, or formal accessibility conformance evaluation. |
| PDF | Inert static policy only | **Not an execution host or release target.** No emitter, executable payload, launch action, or receipt is shipped. See [`pdf-compatibility-v0.md`](pdf-compatibility-v0.md). |

## Capability matrix

“Supported” means only that the experimental profile deliberately exposes the listed narrow behavior and has the referenced tests. It does not mean the capability is safe for arbitrary production guests. “Denied” means rejected or unavailable before guest execution; “untested” means no evidence and no implied fallback.

| Capability / boundary | Native Rust reference host | Browser reference host | Inert PDF |
| --- | --- | --- | --- |
| Signed release and artifact verification | Supported by Rust verifier; caller supplies the trusted key/pin and owns protected transition/rollback policy | Supported for pinned Ed25519 release and exact artifact digest before Worker creation; best-effort mutable browser-local version floor only | No verification or trust anchor |
| Guest execution | Wasmi core Wasm ABI v0; finite per-entrypoint fuel/resource limits; Linux CI fixture evidence | Core Wasm in dedicated Worker; constrained ABI scanner, 64 MiB declared memory ceiling and wall-time termination; tested in the three CI engines above | Denied / not applicable |
| UI output | Bounded plain JSON returned to caller as untrusted data; renderer is caller-owned | Safe DOM construction for defined text/button/input controls; no guest HTML | Static description only |
| Framebuffer | Bounded RGBA8 output returned as untrusted data | Bounded RGBA8 copied to canvas; tested button-driven frame changes | Static screenshot/description only |
| Host input/events | ABI event group supported by reference executor; caller must provide UI/input layer and session rate policy | Bounded host events and framebuffer fixture button flow; keyboard/modal smoke checks are not assistive-tech certification | None |
| HTTPS network egress | **Denied**; signed network/storage capability requests fail before execution | **Experimental, opt-in, per-launch consent**; exact signed HTTPS origins, GET/POST, CORS, cookies omitted, redirects rejected, request/response/time/concurrency/rate limits. No DNS-resolution pinning or rebinding defense is claimed. | Denied |
| Persistent app storage | **Denied** | **Denied** for guest; host-origin local storage holds only mutable convenience/version-floor data and is not guest storage or rollback-resistant trust state | Denied |
| Filesystem, subprocess, ambient sockets, environment, device identity | Denied / not supplied by ABI | Denied / not supplied by ABI; browser platform ambient behavior is outside the guest capability API | Denied |
| Camera, microphone, GPS, sensors, payments, USB | Denied / unsupported | Denied / unsupported; Permissions-Policy examples are deployment defense in depth, not device certification | Denied |
| Redirects and URL destinations | No outbound network path to test | Fetch uses `redirect: "error"`; capability/request parser rejects IP literals and common local suffixes (including alternate URL-normalized IPv4 forms, IPv6, `.localhost`, `.local`, `.internal`, `.lan`, `.home`, `.home.arpa`, `.corp`, `.intranet`). This is only a syntax-level defense. Browser DNS resolution, rebinding, proxy behavior, router/admin destinations behind public DNS, and enterprise network paths are **not** secured or certified by it. | None |
| CORS, origin isolation, CSP, iframe embedding | Not applicable to the native executor | Tested with isolated HTTPS fixture origins and header policies in Playwright CI; no public CDN or developer-owned deployment was reviewed | Not applicable |
| OS/mobile/AT/browser extensions/enterprise proxy | Linux CI reference only; other OS combinations untested | Mobile, screen readers, extensions, enterprise policies/proxies, and OS browser packaging are untested | Reader compatibility/safety not certified |

## Evidence and limits

- Browser E2E verifies the signed launch and interactive Rust/C/C++ fixtures on the exact Playwright builds listed above. It covers consent/cancellation, no-cookie requests, CORS, redirect prohibition at the Fetch API configuration boundary, CSP/embedding, offline and failure behavior. Node worker regression tests additionally enumerate loopback, private, IPv6, link-local/metadata IP literals, alternate IPv4 spellings, and local DNS suffixes and assert they fail before `fetch`.
- These tests do **not** establish that a browser can prevent DNS rebinding, enforce IP-range policy after resolution, override an enterprise proxy, or prevent a guest from intentionally sending user-provided data to its signed public API origin. We do not describe hostname filtering as a connection-time security boundary.
- Native capability rejection is covered by `crates/mycelium-host/tests/execute.rs`; Rust/browser framebuffer behavior vectors are exercised in native, worker, and browser paths. These are defined behavior checks, not API/performance equivalence.
- PDF release-target and media-type substitutions are rejected in Rust and browser validators. This says nothing about PDF parsing, sanitization, viewer hardening, document safety, or accessibility.
- The workflow records the active Rust and Clang compiler versions; the Rust workspace MSRV lane is 1.88. CI runner images and installed C/C++ toolchains can move, so the recorded job output is the evidence for a given run. This does not assert reproducibility of toolchains or support for untested compiler versions.

## Security and change-control decisions

The native and browser profiles are intentionally not capability-equivalent: native currently rejects network and local storage while browser exposes only the experimental, user-consented HTTPS extension. Never silently widen the native profile to match the browser. Every new capability needs an explicit matrix row, reviewed policy, denial tests for hosts that do not implement it, and positive/negative tests for hosts that do.

The browser egress implementation is not suitable as a general private-network security boundary. Exact origin authorization and `redirect: "error"` reduce scope, but DNS rebinding/private address resolution, proxy routing, and malicious public service behavior remain outside this prototype's guarantees. A production host-mediated network design requires connection-time destination enforcement and independent security review, not another hostname preflight.

No phase completion or product browser support claim follows from this matrix alone. OS/mobile/assistive-technology coverage and external security review remain explicit follow-up evidence before a broader release policy can be claimed.
