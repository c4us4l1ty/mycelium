# Mycelium Core Wasm ABI v0 (proposal)

> Status: initial implementation target, not a claim of compatibility with existing apps or a production security boundary. Version it before external adoption.

This ABI connects a compiler-produced WebAssembly core module to a Mycelium host. It does not prescribe the app's source language or generate the app. A developer integrates an SDK/adapter into their existing project and configures Mycelium to run that project's compiler.

## Target and module shape

- Initial target: `wasm32-unknown-unknown`, core WebAssembly module.
- Module exports `memory` and `mycelium_start() -> i32`.
- Optional exports: the event-delivery group `mycelium_event(ptr: i32, len: i32)`, `mycelium_alloc(len: i32) -> i32`, and `mycelium_dealloc(ptr: i32, len: i32)` (all three or none), plus `mycelium_stop()`.
- Guest pointers are 32-bit byte offsets into the exported linear memory. The host validates every range, length, and multiplication before reading or writing.
- The module may import only named Mycelium host functions for this ABI version. Ambient filesystem, sockets, clocks, environment variables, and arbitrary system calls are not supplied by this initial interface.
- ABI v0 has no implicit Wasm start section. Startup happens only when the host calls `mycelium_start`; additional function exports are rejected. For Rust toolchain compatibility, the initial native host also permits only the compiler metadata globals `__data_end` and `__heap_base` (global exports, never callable imports); no other extra exports are accepted.

## Guest exports

| Export | Signature | Status |
| --- | --- | --- |
| `memory` | WebAssembly memory | Required, one memory |
| `mycelium_start` | `() -> i32` | Required; zero means success, nonzero means startup failure |
| `mycelium_event` | `(i32, i32) -> ()` | Optional; only valid with both allocator exports |
| `mycelium_alloc` | `(i32) -> i32` | Optional; part of the all-or-none event-delivery group |
| `mycelium_dealloc` | `(i32, i32) -> ()` | Optional; part of the all-or-none event-delivery group |
| `mycelium_stop` | `() -> ()` | Optional |

All guest function signatures are checked exactly. A nonzero `mycelium_start` result is failure: the host must discard submitted UI/frame output and must not dispatch events. Event delivery is unavailable unless the guest exports all three event/allocation functions and the host supports that profile.

## Host imports

Import module name: `mycelium_host_v0`. Imports must match the listed function signatures exactly; non-function imports and unknown names are rejected.

| Import | Signature | Meaning |
| --- | --- | --- |
| `log` | `(ptr: i32, len: i32) -> ()` | Send bounded UTF-8 diagnostic text to host logs. No secrets should be logged. |
| `ui_submit` | `(ptr: i32, len: i32) -> ()` | Submit a bounded UTF-8 JSON view description. The experimental browser host parses and renders it through safe DOM APIs, treating all guest text as plain text. The current `mycelium-host` Rust executor validates and returns the JSON as untrusted data; it does not render UI. |
| `frame_submit` | `(ptr: i32, width: i32, height: i32, stride: i32) -> ()` | Submit a top-left-origin RGBA8 frame. The executor validates dimensions, stride, guest-memory range, and byte budgets, then returns raw untrusted pixels; presentation hosts must apply their own safe display policy. |
| `network_request` | `(ptr: i32, len: i32) -> i32` | Experimental browser-profile extension: queue bounded `mycelium.network-request.v0` JSON and return `0` when queued. A later `network_response` event carries status and bounded UTF-8 body. Available only for signed `network_egress` origins explicitly approved by the user; the native reference host rejects this capability and import. |

A host may implement only a subset and must reject modules that import unavailable functions. UI and frame output are alternative presentation modes; a guest must not assume both are available unless the target profile declares them. The browser network extension requires a `network_egress` capability in the verified release, user consent to its exact origins on each launch, and the complete guest event-export group. The native reference host rejects the capability and this import.

## Structured UI JSON

The initial view envelope is:

```json
{
  "abi": "mycelium.ui.v0",
  "title": "App title",
  "elements": [
    { "type": "text", "text": "Plain text" },
    { "type": "button", "id": "submit", "label": "Continue" },
    { "type": "input", "id": "email", "label": "Email", "value": "" }
  ]
}
```

The schema is `schema/ui-v0.schema.json`. Omitted `input_type`, `disabled`, and `required` fields mean `text`, `false`, and `false`, respectively. The host treats all values as data, constructs controls through safe APIs, and keeps publisher identity, capability prompts, and recovery UI outside guest control. It rejects duplicate element IDs and treats all text as untrusted plain text, never HTML. A secure password/credential-entry widget, arbitrary URLs, and guest-controlled styling are not part of this initial UI profile; hosts must not present ordinary guest-defined input controls as secure secret-entry UI. The v0 host limits message size, element count, string length, and nesting; unsupported element types fail closed.

## Host-to-guest events

The proposed event schema is `schema/event-v0.schema.json`. Every event has `abi: mycelium.event.v0` and one of the versioned types in that schema: button activation, input change, pointer, key, text input, or lifecycle. Button/input target IDs must refer to the current UI and the expected enabled control type; hosts reject stale or mismatched targets. Pointer coordinates are unsigned 16-bit normalized viewport coordinates (0 is left/top; 65535 is right/bottom); pointer IDs are host-local. `button` and `buttons` use the DOM PointerEvent convention (`button`: -1 none, 0 primary, 1 auxiliary, 2 secondary, 3 back, 4 forward; `buttons` is the corresponding bitmask). `key.code` follows the `KeyboardEvent.code` naming convention, and modifiers are explicit booleans. Host-specific inputs must be normalized into these forms, bounded by size/rate limits, and delivered only through the complete event-delivery export group. The host serializes an event as UTF-8 JSON, asks `mycelium_alloc` for guest memory, writes the bounded bytes, calls `mycelium_event(ptr, len)`, then calls `mycelium_dealloc(ptr, len)`. These schemas are proposals; conformance tests are required before ABI v0 is stable.

## Browser-profile HTTPS request extension

`network_request` accepts UTF-8 JSON conforming to `schema/network-request-v0.schema.json`. `url` must use HTTPS and match an exact origin in the signed `network_egress` capability; only GET and POST are supported, with POST bodies treated as JSON text and an optional explicitly app-supplied Bearer header. A return value of zero means only that the request was queued. The host later delivers a `network_response` event conforming to `schema/event-v0.schema.json`; status zero means the browser could not complete the request, while HTTP status codes and bounded response text are returned otherwise. Requests omit cookies and other ambient credentials, require CORS, reject redirects, and are capped at 64 KiB request body / 2 KiB response text, four in-flight requests, 30 requests per minute, and five seconds per request. The browser profile rejects local/IP-literal hostname forms and request URLs whose origin is not exactly authorized; browser DNS resolution and PNA behavior are not a reliable private-network boundary. This extension is browser-only and remains experimental; native hosts may reject it.

## Framebuffer rules

- Pixel format: RGBA8, top-left origin, rows in increasing y order.
- `stride >= width * 4`; `stride * height` must fit the guest memory range and host budget.
- Initial host policy should cap dimensions and total pixels; actual limits are host/device-specific and must be reported.
- Frame submission is a presentation capability, not permission to access the GPU, native window, or display device directly.

## Capabilities and network

A release may declare capabilities, but declaration is only a request. The host must deny unsupported or ungranted requests. The native Rust reference host rejects both `network_egress` and `local_storage` before guest execution. The experimental browser profile supports a narrow network extension: it prompts on every launch, accepts only the exact signed HTTPS origins with non-local hostname syntax, omits cookies/ambient credentials, uses browser CORS, rejects redirects, restricts methods to GET/POST and content type to JSON, caps request/response sizes, timeout, concurrency, and request rate, and delivers responses through `network_response` events. These are prototype controls, not a production security boundary; browser DNS resolution, CORS policy, and publisher-supplied request bodies remain relevant risks. Persistent storage, device/sensor access, and payment APIs remain unsupported. The machine-readable request schema is `schema/network-request-v0.schema.json`.

## Resource and failure behavior

Hosts must impose limits on module size, memory, UI/frame sizes, event rates, execution fuel/time, and logs. The core proposes initial payload ceilings of 32 KiB for UI JSON, 16 KiB for event JSON, 8 KiB per log message, and 48 UI elements; hosts may set lower profile-specific limits. These values are policy constants, not yet proven runtime guarantees. Invalid pointers, malformed JSON, unsupported imports, or exhausted limits should produce a guest failure state without corrupting the host. Fuel alone is not a wall-clock deadline. These are design requirements; they become security claims only after the implementation and tests establish their actual behavior.

## Initial Rust executor implementation boundary

The current `mycelium-host` crate provides a Wasmi executor for this ABI profile. It verifies the release signature and artifact against a caller-supplied publisher key, checks module shape and host imports/guest exports, applies execution limits, and validates bounded guest output. It returns UI JSON and frame bytes as **untrusted data**; it is not a renderer or complete user-facing host. The caller must independently bind the release to the app's trusted pin and enforce protected key-transition and rollback state before invoking the executor. The default event count is per execution call, not a session-wide rate limit; callers must enforce any longer-lived rate policy themselves. Table element limits apply per table, not as one aggregate cap across all tables.

This implementation is an initial reference slice, not a production-security claim. A separate `web-host/` browser prototype performs pinned release checks, validates the current ABI v0 function signatures and a 64 MiB declared memory maximum, renders structured UI, and supports the narrow HTTPS capability described above. It remains experimental. A bounded native regression test differentially checks Wasmi acceptance against `wasmparser`, but that is not coverage-guided fuzzing, broad parser equivalence, or browser/toolchain conformance. The host also lacks production acceptance and protected rollback guarantees; its resource and network limits are prototype controls, not security assurance. Discovery and general transport remain separate work. The native executor's output remains untrusted data for its callers.