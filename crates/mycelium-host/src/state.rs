//! Host-side state and the three ABI v0 import implementations.
//!
//! The imports provide no ambient authority: they can only observe bytes
//! the guest explicitly passes as (pointer, length) ranges inside its own
//! exported linear memory, and every range, encoding, budget, and schema
//! constraint is checked before anything is retained.
//!
//! UI payloads are validated against `docs/protocol/schema/ui-v0.schema.json`
//! inside `ui_submit`; a payload that fails validation aborts the execution
//! with [`ImportViolation`](crate::ExecutionError::ImportViolation). Captured
//! UI, frame, and log data remain untrusted guest output: this crate never
//! renders it and never treats it as HTML or any other markup.

use std::collections::HashMap;
use std::fmt;

use wasmi::{core::HostError, Caller, Extern, StoreLimits, StoreLimitsBuilder};
use wasmi::AsContext;

use crate::limits::ExecutionLimits;
use crate::output::SubmittedFrame;
use crate::schema::{self, Control};

/// A guest-supplied value rejected by a host import.
///
/// Carried as a wasmi host error so the executor can distinguish
/// "the guest violated a host rule" from runtime traps.
#[derive(Debug, Clone)]
pub struct GuestViolation(pub String);

impl fmt::Display for GuestViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for GuestViolation {}

impl HostError for GuestViolation {}

pub(crate) fn violation(message: impl Into<String>) -> wasmi::Error {
    wasmi::Error::host(GuestViolation(message.into()))
}

/// Mutable state of one execution, shared with the store limiter.
pub struct HostState {
    /// Copy of the budgets this execution runs under.
    pub limits: ExecutionLimits,
    /// Store resource limiter (memory/table/instance caps).
    pub store_limits: StoreLimits,
    /// Bounded `log` output.
    pub logs: Vec<String>,
    /// Latest accepted UI document (raw JSON, untrusted).
    pub ui: Option<String>,
    /// Controls of the latest accepted UI document, used to resolve and
    /// vet event targets.
    pub controls: HashMap<String, Control>,
    /// Latest accepted frame (raw untrusted bytes).
    pub frame: Option<SubmittedFrame>,
}

impl HostState {
    pub(crate) fn new(limits: ExecutionLimits) -> Self {
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .table_elements(limits.max_table_elements)
            // One module instance per execution; a handful of slots keeps
            // instantiation failures deterministic if a module somehow
            // creates more.
            .instances(4)
            .tables(4)
            .memories(4)
            .build();
        Self {
            limits,
            store_limits,
            logs: Vec::new(),
            ui: None,
            controls: HashMap::new(),
            frame: None,
        }
    }
}

/// Resolve `(ptr, len)` against the guest's exported memory with full
/// bounds checking: negative values, addition overflow, and ranges past
/// the end of linear memory are all rejected.
fn guest_range<'a>(
    caller: &'a Caller<'_, HostState>,
    ptr: i32,
    len: i32,
) -> Result<&'a [u8], wasmi::Error> {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return Err(violation("guest did not export a usable `memory`"));
    };
    let data = memory.data(caller.as_context());
    if ptr < 0 {
        return Err(violation(format!(
            "negative memory pointer {ptr} rejected"
        )));
    }
    if len < 0 {
        return Err(violation(format!("negative length {len} rejected")));
    }
    let start = ptr as usize;
    let end = start
        .checked_add(len as usize)
        .ok_or_else(|| violation(format!("pointer {ptr} + length {len} overflows")))?;
    data.get(start..end).ok_or_else(|| {
        violation(format!(
            "memory range {start}..{end} is outside linear memory of {} bytes",
            data.len()
        ))
    })
}

/// ABI v0 `log(ptr, len)`: bounded UTF-8 diagnostic text.
pub(crate) fn host_log(
    mut caller: Caller<'_, HostState>,
    ptr: i32,
    len: i32,
) -> Result<(), wasmi::Error> {
    let message = {
        let bytes = guest_range(&caller, ptr, len)?;
        let state = caller.data();
        if bytes.len() > mycelium_core::MAX_LOG_BYTES {
            return Err(violation(format!(
                "log message of {} bytes exceeds the {} byte limit",
                bytes.len(),
                mycelium_core::MAX_LOG_BYTES
            )));
        }
        if state.logs.len() >= state.limits.max_log_entries {
            return Err(violation(format!(
                "log entry budget of {} messages exceeded",
                state.limits.max_log_entries
            )));
        }
        std::str::from_utf8(bytes)
            .map_err(|error| violation(format!("log message is not valid UTF-8: {error}")))?
            .to_string()
    };
    caller.data_mut().logs.push(message);
    Ok(())
}

/// ABI v0 `ui_submit(ptr, len)`: bounded UTF-8 payload, validated
/// against `ui-v0.schema.json`.
///
/// The payload must be within `MAX_UI_JSON_BYTES`, valid UTF-8, and a
/// valid UI envelope (ABI tag, title/element bounds, unique control ids,
/// `additionalProperties: false`). The validated raw JSON and its control
/// map replace any previous submission; event targets are resolved
/// against this latest document. Rejected payloads abort execution.
pub(crate) fn host_ui_submit(
    mut caller: Caller<'_, HostState>,
    ptr: i32,
    len: i32,
) -> Result<(), wasmi::Error> {
    let payload = {
        let bytes = guest_range(&caller, ptr, len)?;
        if bytes.len() > mycelium_core::MAX_UI_JSON_BYTES {
            return Err(violation(format!(
                "ui payload of {} bytes exceeds the {} byte limit",
                bytes.len(),
                mycelium_core::MAX_UI_JSON_BYTES
            )));
        }
        std::str::from_utf8(bytes)
            .map_err(|error| violation(format!("ui payload is not valid UTF-8: {error}")))?
            .to_string()
    };
    let (document, controls) =
        schema::parse_and_validate_ui(&payload).map_err(violation)?;
    let state = caller.data_mut();
    state.ui = Some(document);
    state.controls = controls;
    Ok(())
}

/// ABI v0 `frame_submit(ptr, width, height, stride)`: bounded RGBA8 frame.
///
/// Validates signed arguments, dimensions, `stride >= width * 4`,
/// `stride * height` overflow, and per-frame byte budgets before copying
/// anything out of linear memory. The latest accepted frame wins. The
/// captured pixels remain untrusted data and are never rendered here.
pub(crate) fn host_frame_submit(
    mut caller: Caller<'_, HostState>,
    ptr: i32,
    width: i32,
    height: i32,
    stride: i32,
) -> Result<(), wasmi::Error> {
    let limits = caller.data().limits.clone();
    if width <= 0 || height <= 0 {
        return Err(violation(format!(
            "frame dimensions must be positive, got {width}x{height}"
        )));
    }
    if stride <= 0 {
        return Err(violation(format!(
            "frame stride must be positive, got {stride}"
        )));
    }
    let width_u64 = u64::from(width as u32);
    let height_u64 = u64::from(height as u32);
    let stride_u64 = u64::from(stride as u32);
    if width_u64 > u64::from(limits.max_frame_width) {
        return Err(violation(format!(
            "frame width {width} exceeds the {} pixel limit",
            limits.max_frame_width
        )));
    }
    if height_u64 > u64::from(limits.max_frame_height) {
        return Err(violation(format!(
            "frame height {height} exceeds the {} pixel limit",
            limits.max_frame_height
        )));
    }
    let min_stride = width_u64
        .checked_mul(4)
        .ok_or_else(|| violation("frame width overflows stride calculation"))?;
    if stride_u64 < min_stride {
        return Err(violation(format!(
            "frame stride {stride} is smaller than width * 4 ({min_stride})"
        )));
    }
    let total_bytes = stride_u64
        .checked_mul(height_u64)
        .ok_or_else(|| violation("frame stride * height overflows"))?;
    if total_bytes > limits.max_frame_bytes as u64 {
        return Err(violation(format!(
            "frame of {total_bytes} bytes exceeds the {} byte limit",
            limits.max_frame_bytes
        )));
    }
    let total_usize = usize::try_from(total_bytes)
        .map_err(|_| violation("frame size does not fit this host"))?;
    let len = i32::try_from(total_usize)
        .map_err(|_| violation("frame size exceeds the addressable range"))?;
    let rgba = guest_range(&caller, ptr, len)?.to_vec();
    caller.data_mut().frame = Some(SubmittedFrame {
        width: width as u32,
        height: height as u32,
        stride: stride as u32,
        rgba,
    });
    Ok(())
}
