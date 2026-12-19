//! Isolated WebAssembly host executor for Mycelium ABI v0 releases.
//!
//! # Trust model
//!
//! [`execute_release`] verifies the signed release and its artifact
//! against a caller-supplied trusted publisher key **before** any guest
//! bytes are parsed or executed. The key must be independently trusted:
//! this crate only proves that the bytes were produced by the holder of
//! that key, not that the publisher (or the code) is benign. Callers are
//! responsible for obtaining the key out-of-band and pinning it. The
//! execution functions verify the supplied key's signature and artifact,
//! but do not themselves check an app-specific
//! [`mycelium_core::PublisherTrustPin`] or key-transition sequence. Callers
//! that require app/key binding must use
//! [`mycelium_core::verify_pinned_release_artifact`] before execution and
//! enforce their rollback-sensitive trust state separately.
//!
//! # Isolation
//!
//! The guest gets exactly three host imports — `log`, `ui_submit`, and
//! `frame_submit` — and nothing else: no WASI, no filesystem, no
//! network, no ambient capabilities of any kind. The module must export
//! exactly one `memory`, a `mycelium_start() -> i32`, and may export the
//! all-or-none event-delivery group (`mycelium_event`, `mycelium_alloc`,
//! `mycelium_dealloc`) plus optional `mycelium_stop`. Any other import
//! or export name, any signature mismatch, any module-level start
//! section, and any memory count other than one are rejected.
//!
//! Execution runs under a finite fuel budget (metered Wasm instructions
//! — not a wall-clock deadline) and store resource limits (memory and
//! table budgets). [`ExecutionError::StartFailed`] means a nonzero
//! `mycelium_start` status: all UI and frame output submitted before the
//! failure is discarded and no events are dispatched.
//!
//! # Untrusted guest data
//!
//! Everything the guest produces — log text, UI JSON, frame bytes — is
//! untrusted data. This crate validates it against
//! `docs/protocol/schema/ui-v0.schema.json` (and the event schema for
//! event payloads), enforces byte budgets from `mycelium_core`, and
//! returns it as plain data. It never renders output and never treats
//! guest data as HTML or any other markup.

mod error;
mod executor;
mod limits;
mod output;
mod schema;
mod state;

pub use error::ExecutionError;
pub use limits::ExecutionLimits;
pub use output::{ExecutionOutput, SubmittedFrame};

use mycelium_core::{PublisherPublicKey, SignedRelease};

/// Verify `release` against `trusted_key` and its artifact bytes, then
/// execute the guest with default [`ExecutionLimits`] and no events.
///
/// The publisher key must be independently trusted by the caller; see
/// the [crate documentation](self).
pub fn execute_release(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
) -> Result<ExecutionOutput, ExecutionError> {
    execute_release_with_limits(release, trusted_key, wasm, ExecutionLimits::default())
}

/// Like [`execute_release`] but with explicit [`ExecutionLimits`].
///
/// `limits.max_fuel` is a finite instruction budget metered by the
/// runtime; it is never interpreted as elapsed time.
pub fn execute_release_with_limits(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
    limits: ExecutionLimits,
) -> Result<ExecutionOutput, ExecutionError> {
    executor::execute_inner(release, trusted_key, wasm, limits, &[])
}

/// Like [`execute_release_with_limits`] but delivers `events` to the
/// guest after a successful `mycelium_start`.
///
/// Each event is UTF-8 JSON validated against
/// `docs/protocol/schema/event-v0.schema.json` (size, schema, and target
/// id against the guest's current UI) before the host allocates guest
/// memory for it. Delivery requires the complete event-delivery export
/// group; a partial group is rejected as a module-shape error. Events
/// are rejected individually when they exceed
/// [`ExecutionLimits::max_events`] or fail validation.
pub fn execute_release_with_events<S: AsRef<str>>(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
    limits: ExecutionLimits,
    events: &[S],
) -> Result<ExecutionOutput, ExecutionError> {
    let events: Vec<&str> = events.iter().map(AsRef::as_ref).collect();
    executor::execute_inner(release, trusted_key, wasm, limits, &events)
}
