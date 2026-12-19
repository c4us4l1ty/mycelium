# PDF compatibility policy v0

**Decision:** PDF is not a Mycelium execution target. Mycelium does not ship a PDF receipt generator, PDF app package, PDF-to-Wasm bridge, or active launch action. The supported compatibility deliverable is this static report; a publisher may link to it from a website, but that link is not a Mycelium handoff protocol.

This is a deliberate inert-only policy, not a claim that every PDF reader or PDF document is safe. A PDF may describe an app and its requirements as ordinary document content. It must not be treated as a signed release, executable container, capability grant, or source of publisher trust.

## What an inert PDF can and cannot do

| App requirement | Inert PDF result | Runtime consequence |
| --- | --- | --- |
| Display explanatory text or a screenshot | Descriptive only | No app code runs; the document can become stale and is not release-authenticated by Mycelium. |
| Execute Wasm, native code, scripts, forms, embedded files, or actions | Unsupported | No execution, embedded package, or active launch action is provided. |
| Make HTTPS requests or authenticate to a service | Unsupported | No network capability, credential collection, or consent prompt is provided. |
| Use GPS, camera, microphone, sensors, local storage, or device identity | Unsupported | No device access or persistence is available through this policy. |
| Establish publisher identity, release integrity, freshness, or rollback state | Unsupported | A PDF reader, attachment, QR code, or hyperlink is not a trust anchor or verification result. |
| Direct a user to a web page for a separately verified launch | External user choice only | The user leaves the document and uses the normal Mycelium host, independently pins the publisher, and reviews the actual release/capabilities there. This policy does not promise or generate such a link. |

An app requiring executable behavior, network access, GPS, or any other runtime capability **cannot run in the inert PDF profile**. A document cannot upgrade itself into an app by embedding Wasm or by asking the reader to enable PDF JavaScript, forms, launch actions, or attachments.

## Release-format enforcement

Release v0 accepts only target `wasm32-unknown-unknown` with artifact media type `application/wasm`. Native and browser release validators reject other targets and media types. They do not infer execution support from a filename, file extension, MIME supplied by a server, PDF metadata, or a document link. These checks reject a PDF as a release artifact; they do not parse, sanitize, or certify arbitrary PDF documents.

The CI regression tests for both release validators deliberately substitute a PDF target and `application/pdf` media type and require rejection. This is format-boundary evidence only. It is not a PDF parser test, viewer hardening, document malware scan, or assurance about third-party PDF software.

## Future change control

Do not add an emitter or claim PDF support without a separately reviewed proposal. Any future receipt must remain inert and must specify its exact contents, signature/trust semantics, expiry/staleness indication, accessibility, privacy, and external-link behavior. It must have tests showing it contains no executable guest bytes, script, automatic action, embedded app package, or ambiguous/polyglot payload. A successful document-generation test would not make PDF an execution target or establish publisher trust.
