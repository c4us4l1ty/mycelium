//! Minimal guest-side bindings for Mycelium host ABI v0.
//!
//! This crate only describes host imports and the event-buffer helpers. It does not
//! generate or contain an application. App code supplies `mycelium_start` and may
//! supply `mycelium_event` / `mycelium_stop` exports.

#![no_std]

#[cfg(target_arch = "wasm32")]
extern crate alloc;

#[cfg(target_arch = "wasm32")]
use alloc::{boxed::Box, vec};

pub const MAX_LOG_BYTES: usize = 8 * 1024;
pub const MAX_UI_JSON_BYTES: usize = 32 * 1024;
pub const MAX_EVENT_JSON_BYTES: usize = 16 * 1024;
pub const MAX_NETWORK_REQUEST_BYTES: usize = 64 * 1024;

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "mycelium_host_v0")]
extern "C" {
    #[link_name = "log"]
    fn host_log(ptr: u32, len: u32);
    #[link_name = "ui_submit"]
    fn host_ui_submit(ptr: u32, len: u32);
    #[link_name = "frame_submit"]
    fn host_frame_submit(ptr: u32, width: u32, height: u32, stride: u32);
    #[link_name = "network_request"]
    fn host_network_request(ptr: u32, len: u32) -> i32;
}

/// Send bounded UTF-8 diagnostics. Returns true only when the host import is invoked.
/// Do not log credentials or secrets.
pub fn log(message: &str) -> bool {
    if !payload_within_limit(message.len(), MAX_LOG_BYTES) {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_log(message.as_ptr() as u32, message.len() as u32);
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = message;
        false
    }
}

/// Submit the documented `mycelium.ui.v0` JSON view description.
/// Returns true only if the Wasm host import is invoked, not if the host accepts or renders it.
pub fn submit_ui(json_utf8: &str) -> bool {
    if !payload_within_limit(json_utf8.len(), MAX_UI_JSON_BYTES) {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_ui_submit(json_utf8.as_ptr() as u32, json_utf8.len() as u32);
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = json_utf8;
        false
    }
}

/// Submit an RGBA8 frame. The host independently validates memory range,
/// dimensions, stride, pixel budget, and frame rate. A true return means only
/// that the Wasm host import was invoked, not that the frame was accepted.
pub fn submit_frame(rgba: &[u8], width: u32, height: u32, stride: u32) -> bool {
    if !frame_buffer_shape_valid(rgba.len(), width, height, stride) {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_frame_submit(rgba.as_ptr() as u32, width, height, stride);
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (rgba, width, height, stride);
        false
    }
}

/// Queue a browser-host HTTPS request encoded as `mycelium.network-request.v0` JSON.
/// The host returns the result later through `mycelium_event` as a
/// `network_response` event. This is available only when the signed release
/// requests `network_egress` and the user grants its declared origins.
pub fn network_request(request_json: &str) -> bool {
    if !payload_within_limit(request_json.len(), MAX_NETWORK_REQUEST_BYTES) {
        return false;
    }
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_network_request(request_json.as_ptr() as u32, request_json.len() as u32) == 0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = request_json;
        false
    }
}

fn payload_within_limit(byte_len: usize, max_bytes: usize) -> bool {
    byte_len <= max_bytes
}

fn frame_buffer_shape_valid(byte_len: usize, width: u32, height: u32, stride: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    let Some(minimum_stride) = (width as usize).checked_mul(4) else {
        return false;
    };
    let Some(required_bytes) = (stride as usize).checked_mul(height as usize) else {
        return false;
    };
    stride as usize >= minimum_stride && byte_len == required_bytes
}

#[cfg(any(target_arch = "wasm32", test))]
fn event_allocation_allowed(length: u32) -> bool {
    length > 0 && length as usize <= MAX_EVENT_JSON_BYTES
}

/// Allocate guest memory for a host-to-guest event buffer.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn mycelium_alloc(length: u32) -> u32 {
    if !event_allocation_allowed(length) {
        return 0;
    }
    let buffer = vec![0u8; length as usize].into_boxed_slice();
    Box::into_raw(buffer) as *mut u8 as u32
}

/// Release a buffer returned by [`mycelium_alloc`].
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub unsafe extern "C" fn mycelium_dealloc(ptr: u32, length: u32) {
    if ptr != 0 && length != 0 {
        let slice = core::ptr::slice_from_raw_parts_mut(ptr as *mut u8, length as usize);
        drop(Box::from_raw(slice));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_and_ui_payloads_respect_their_byte_ceilings() {
        assert!(payload_within_limit(MAX_LOG_BYTES, MAX_LOG_BYTES));
        assert!(!payload_within_limit(MAX_LOG_BYTES + 1, MAX_LOG_BYTES));
        assert!(payload_within_limit(MAX_UI_JSON_BYTES, MAX_UI_JSON_BYTES));
        assert!(!payload_within_limit(
            MAX_UI_JSON_BYTES + 1,
            MAX_UI_JSON_BYTES
        ));
    }

    #[test]
    fn network_request_payloads_respect_the_byte_ceiling() {
        assert!(payload_within_limit(
            MAX_NETWORK_REQUEST_BYTES,
            MAX_NETWORK_REQUEST_BYTES
        ));
        assert!(!payload_within_limit(
            MAX_NETWORK_REQUEST_BYTES + 1,
            MAX_NETWORK_REQUEST_BYTES
        ));
    }

    #[test]
    fn event_allocator_rejects_zero_and_oversized_requests() {
        assert!(!event_allocation_allowed(0));
        assert!(event_allocation_allowed(1));
        assert!(event_allocation_allowed(MAX_EVENT_JSON_BYTES as u32));
        assert!(!event_allocation_allowed(MAX_EVENT_JSON_BYTES as u32 + 1));
    }

    #[test]
    fn frame_buffer_validation_checks_dimensions_stride_overflow_and_length() {
        assert!(frame_buffer_shape_valid(16, 2, 2, 8));
        assert!(frame_buffer_shape_valid(24, 2, 2, 12));
        assert!(!frame_buffer_shape_valid(15, 2, 2, 8));
        assert!(!frame_buffer_shape_valid(16, 2, 2, 7));
        assert!(!frame_buffer_shape_valid(0, 0, 1, 0));
        assert!(!frame_buffer_shape_valid(0, 1, 0, 4));
        assert!(!frame_buffer_shape_valid(0, u32::MAX, 1, u32::MAX));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn host_calls_report_unavailable_on_non_wasm_targets() {
        assert!(!log("local test"));
        assert!(!submit_ui("{}"));
        assert!(!submit_frame(&[0; 4], 1, 1, 4));
        assert!(!network_request("{}"));
    }
}
