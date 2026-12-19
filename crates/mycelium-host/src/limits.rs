//! Execution budgets for one guest run.
//!
//! Every limit is a deterministic resource budget (instructions, bytes,
//! element counts). None of them is a wall-clock deadline: the executor
//! never measures elapsed time.

/// Resource limits for a single guest execution.
///
/// Defaults are chosen so that ordinary test modules run to completion
/// while runaway guests fail closed quickly.
#[derive(Debug, Clone)]
pub struct ExecutionLimits {
    /// Finite Wasm instruction budget consumed via wasmi fuel metering.
    ///
    /// This meters executed instructions; it is **not** a wall-clock
    /// deadline and never depends on elapsed time.
    pub max_fuel: u64,

    /// Budget for the guest's linear memory in bytes (store-level limit
    /// enforced while instantiating and growing memory).
    pub max_memory_bytes: usize,

    /// Maximum number of elements allowed in each individual Wasm table.
    ///
    /// This is enforced per table by the runtime resource limiter; multiple
    /// tables may therefore have a larger aggregate element count.
    pub max_table_elements: usize,

    /// Maximum accepted frame width in pixels.
    pub max_frame_width: u32,

    /// Maximum accepted frame height in pixels.
    pub max_frame_height: u32,

    /// Maximum accepted `stride * height` byte total for one frame.
    pub max_frame_bytes: usize,

    /// Maximum number of `log` entries retained for one execution.
    pub max_log_entries: usize,

    /// Maximum number of events delivered during one execution call.
    ///
    /// This is not a session-wide or rate limit; callers must enforce
    /// any longer-lived event-rate policy separately.
    pub max_events: usize,
}

impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            // Generous for short guest runs; an infinite loop still fails
            // closed on the instruction budget, not on time.
            max_fuel: 100_000_000,
            // 64 MiB of linear memory (1024 Wasm pages).
            max_memory_bytes: 64 * 1024 * 1024,
            max_table_elements: 65_536,
            max_frame_width: 4096,
            max_frame_height: 4096,
            // One RGBA8 frame is capped at 4 MiB (well under the 64 MiB
            // 4096x4096 worst case of 64 MiB).
            max_frame_bytes: 4 * 1024 * 1024,
            max_log_entries: 10_000,
            max_events: 64,
        }
    }
}
