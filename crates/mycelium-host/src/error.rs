//! Error type for the isolated Wasm host executor.

use mycelium_core::ReleaseError;
use thiserror::Error;

/// Everything that can go wrong while verifying and executing a release.
///
/// The executor fails closed: any unverified, unsupported, or out-of-budget
/// condition surfaces as an error rather than partial execution results.
/// A nonzero `mycelium_start` status is an error ([`StartFailed`](Self::StartFailed)):
/// all UI and frame output submitted before the failure is discarded and no
/// events are dispatched.
#[derive(Debug, Error)]
pub enum ExecutionError {
    /// The signed release or the supplied artifact bytes failed verification.
    #[error("release verification failed: {0}")]
    Release(#[from] ReleaseError),

    /// The artifact bytes are not a valid, supported WebAssembly module.
    #[error("wasm module validation failed: {0}")]
    InvalidModule(String),

    /// A signed release requests capabilities that this host does not provide.
    /// ABI v0 currently has no network or storage imports, so requests fail closed.
    #[error("host does not support requested release capabilities: {capabilities}")]
    UnsupportedCapabilities { capabilities: String },

    /// The module contains a Wasm start section. The host never lets a
    /// module-level start section run; the guest exports `mycelium_start`
    /// and the host invokes it explicitly.
    #[error("module-level start section is not permitted")]
    UnexpectedStartSection,

    /// The module does not define exactly one linear memory.
    #[error("module must define exactly one memory, found {0}")]
    InvalidMemoryCount(usize),

    /// The module imports something outside the three ABI v0 host functions
    /// (WASI, `env`, extra `mycelium_host_v0` functions, and imports from
    /// other modules all land here). The host provides no ambient
    /// capabilities beyond the three imports.
    #[error("unsupported import `{module}::{name}`")]
    UnknownImport { module: String, name: String },

    /// An allowed import name is present but its signature is not the exact
    /// ABI v0 signature.
    #[error("import `{name}` has an unexpected signature")]
    ImportSignatureMismatch { name: String },

    /// A required export (`memory` or `mycelium_start`) is missing.
    #[error("missing required export `{name}`")]
    MissingExport { name: &'static str },

    /// An export exists under a required or optional name but has the wrong
    /// signature (for example `mycelium_start` that is not `() -> i32`).
    #[error("export `{name}` has an unexpected signature")]
    ExportSignatureMismatch { name: &'static str },

    /// The module exports a name outside the ABI v0 export set.
    #[error("unknown export `{name}`")]
    UnknownExport { name: String },

    /// The event-delivery group is present but incomplete. `mycelium_event`,
    /// `mycelium_alloc`, and `mycelium_dealloc` are all-or-none.
    #[error(
        "event-delivery exports must be all of mycelium_event, mycelium_alloc, mycelium_dealloc"
    )]
    IncompleteEventExports,

    /// Events were requested for a module without the complete
    /// event-delivery export group.
    #[error("events requested but the module lacks the event-delivery export group")]
    EventDeliveryUnavailable,

    /// An event failed host-side validation before delivery: oversized,
    /// schema-invalid, or targeting a stale/mismatched UI control.
    #[error("event rejected: {0}")]
    EventRejected(String),

    /// `mycelium_start` returned a nonzero status. All UI and frame output
    /// submitted before the failure is discarded and no events are dispatched.
    #[error("mycelium_start returned nonzero status {status}")]
    StartFailed { status: i32 },

    /// Linking, import type-checking, instantiation, or the store resource
    /// limiter rejected the module (for example a memory larger than the
    /// configured store budget).
    #[error("module instantiation failed: {0}")]
    Instantiation(String),

    /// The guest trapped (`unreachable`, out-of-bounds access, and so on).
    /// The message is diagnostic text from the runtime, never guest-controlled
    /// rendering data.
    #[error("guest trapped: {0}")]
    Trap(String),

    /// Execution stopped because the finite fuel budget was consumed.
    ///
    /// Fuel meters Wasm instructions; it is not a wall-clock deadline (see
    /// [`crate::ExecutionLimits::max_fuel`]).
    #[error("execution exhausted its fuel budget")]
    FuelExhausted,

    /// A host import rejected guest input: out-of-bounds pointer, invalid
    /// UTF-8, an output budget exceeded, or UI that does not validate
    /// against `docs/protocol/schema/ui-v0.schema.json`. The guest failed
    /// closed.
    #[error("host import rejected guest input: {0}")]
    ImportViolation(String),

    /// Host setup failed (engine, linker, or store configuration).
    #[error("host setup failed: {0}")]
    Setup(String),
}
