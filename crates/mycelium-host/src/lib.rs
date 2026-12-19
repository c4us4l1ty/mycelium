//! Isolated WebAssembly host executor for Mycelium ABI v0 releases.
//!
//! # Trust model
//!
//! [`execute_release`] verifies the signed release and its artifact
//! against a caller-supplied trusted publisher key **before** any guest
//! bytes are parsed or executed. The key must be independently trusted:
//! this crate only proves that the bytes were produced by the holder of
//! that key, not that the publisher (or the code) is benign. Callers are
//! responsible for obtaining the key out-of-band and pinning it. This
//! executor does not itself bind the release to an app-specific pin or
//! enforce key-transition sequence/rollback state. Before execution,
//! callers must separately verify the release against the app's trusted
//! pin or current trust state and apply a protected rollback policy.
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
//! table budgets). Signed releases requesting network egress or persistent
//! storage are rejected before guest execution because ABI v0 does not yet
//! provide those imports. [`ExecutionError::StartFailed`] means a nonzero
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
//!
//! [`GuestSession`] keeps one verified Wasmi instance alive across event
//! calls. Each guest entrypoint has its own fuel budget; a UI host must
//! apply a separate event-rate policy and render the returned data through
//! trusted widgets.

mod error;
mod executor;
mod limits;
mod output;
mod schema;
mod state;

pub use error::ExecutionError;
pub use executor::GuestSession;
pub use limits::ExecutionLimits;
pub use output::{ExecutionOutput, SubmittedFrame};

use mycelium_core::{
    verify_artifact, verify_pinned_release_artifact, verify_trust_state_release, CapabilityRequest,
    PublisherPublicKey, PublisherTrustPin, PublisherTrustState, SignedRelease,
};
use mycelium_trust_store::{OsTrustStore, TrustStoreError};

fn ensure_supported_capabilities(release: &SignedRelease) -> Result<(), ExecutionError> {
    if release.payload.capabilities.is_empty() {
        return Ok(());
    }
    let names = release
        .payload
        .capabilities
        .iter()
        .map(|capability| match capability {
            CapabilityRequest::NetworkEgress { .. } => "network_egress",
            CapabilityRequest::LocalStorage { .. } => "local_storage",
        })
        .collect::<Vec<_>>()
        .join(", ");
    Err(ExecutionError::UnsupportedCapabilities {
        capabilities: names,
    })
}

/// Verify the app-specific publisher pin and artifact, then start one live
/// guest instance using default execution limits.
///
/// The caller must obtain `pin` through a trusted channel. Static pins do
/// not provide key-rotation or rollback policy; use protected trust-state
/// storage when those properties are required.
pub fn start_pinned_session(
    release: &SignedRelease,
    pin: &PublisherTrustPin,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
) -> Result<GuestSession, ExecutionError> {
    start_pinned_session_with_limits(release, pin, trusted_key, wasm, ExecutionLimits::default())
}

/// Like [`start_pinned_session`] with explicit per-entrypoint limits.
pub fn start_pinned_session_with_limits(
    release: &SignedRelease,
    pin: &PublisherTrustPin,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
    limits: ExecutionLimits,
) -> Result<GuestSession, ExecutionError> {
    verify_pinned_release_artifact(release, pin, trusted_key, wasm)?;
    ensure_supported_capabilities(release)?;
    executor::start_verified_inner(wasm, limits, None)
}

/// Verify a release against caller-maintained app trust state and its active
/// publisher key, verify the exact artifact bytes, then start one guest.
///
/// `state` is not self-authenticating. Callers must store and advance it
/// atomically in a trusted location. This function does not provide
/// rollback-resistant persistence or release-version rollback policy.
pub fn start_trust_state_session(
    release: &SignedRelease,
    state: &PublisherTrustState,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
) -> Result<GuestSession, ExecutionError> {
    verify_trust_state_release(release, state, trusted_key)?;
    verify_artifact(release, wasm)?;
    ensure_supported_capabilities(release)?;
    executor::start_verified_inner(wasm, ExecutionLimits::default(), None)
}

/// Load the app's trust state from the operating-system credential store,
/// verify the release and artifact, then start a guest session.
///
/// The OS store is not a hardware monotonic counter and does not protect
/// against same-user malware, administrator access, or credential-store
/// restoration. Release-version rollback is not enforced by this API.
pub fn start_os_trust_state_session(
    release: &SignedRelease,
    trusted_key: &PublisherPublicKey,
    wasm: &[u8],
) -> Result<GuestSession, ExecutionError> {
    let store = OsTrustStore::default();
    let state = store
        .load(&release.payload.app.id)
        .map_err(|error: TrustStoreError| ExecutionError::Setup(error.to_string()))?
        .ok_or_else(|| {
            ExecutionError::Setup(format!(
                "no OS-backed trust state initialized for app `{}`",
                release.payload.app.id
            ))
        })?;
    start_trust_state_session(release, &state, trusted_key, wasm)
}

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
