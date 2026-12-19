//! Bounded results of one guest execution.

/// An RGBA8 frame captured from a guest `frame_submit` call.
///
/// The bytes are raw guest output. They are validated only for memory
/// bounds, dimensions, stride, arithmetic overflow, and byte budgets;
/// they are **untrusted** and this crate never renders, displays, or
/// otherwise interprets them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedFrame {
    /// Width in pixels as submitted by the guest.
    pub width: u32,
    /// Height in pixels as submitted by the guest.
    pub height: u32,
    /// Row stride in bytes as submitted by the guest.
    pub stride: u32,
    /// `stride * height` bytes of top-left-origin RGBA8 pixel data,
    /// copied out of guest memory while it was in bounds.
    pub rgba: Vec<u8>,
}

/// Result of a successful execution.
///
/// Every string and byte vector originates from untrusted guest code.
/// This crate never renders it and never treats it as HTML or any other
/// markup: consumers must handle it as plain data under their own
/// presentation rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionOutput {
    /// The value returned by the guest's `mycelium_start() -> i32`.
    /// Always `0` on `Ok`; a nonzero status is [`StartFailed`](crate::ExecutionError::StartFailed).
    pub status: i32,
    /// UTF-8 diagnostic text accepted by the `log` import, in call order.
    /// Bounded by `mycelium_core::MAX_LOG_BYTES` per entry and
    /// [`ExecutionLimits::max_log_entries`](crate::ExecutionLimits::max_log_entries)
    /// entries.
    pub logs: Vec<String>,
    /// The most recent payload accepted by `ui_submit`, if any.
    ///
    /// Raw UTF-8 JSON validated against
    /// `docs/protocol/schema/ui-v0.schema.json` for structure and bounds,
    /// but never parsed into rendered output by this crate. Later
    /// submissions replace earlier ones; the latest document is the one
    /// event targets are checked against.
    pub ui: Option<String>,
    /// The most recent frame accepted by `frame_submit`, if any.
    /// Raw untrusted pixel bytes; never rendered by this crate.
    pub frame: Option<SubmittedFrame>,
    /// Fuel units consumed by the guest (`initial budget - remaining`),
    /// i.e. metered Wasm instructions, not a duration.
    pub fuel_consumed: u64,
}
