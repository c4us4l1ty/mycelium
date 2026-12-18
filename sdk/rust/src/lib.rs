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

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "mycelium_host_v0")]
extern "C" {
    #[link_name = "log"]
    fn host_log(ptr: u32, len: u32);
    #[link_name = "ui_submit"]
    fn host_ui_submit(ptr: u32, len: u32);
    #[link_name = "frame_submit"]
    fn host_frame_submit(ptr: u32, width: u32, height: u32, stride: u32);
}

/// Send bounded UTF-8 diagnostic text to the host. Do not log credentials or secrets.
pub fn log(message: &str) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_log(message.as_ptr() as u32, message.len() as u32);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = message;
}

/// Submit the documented `mycelium.ui.v0` JSON view description.
pub fn submit_ui(json_utf8: &str) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_ui_submit(json_utf8.as_ptr() as u32, json_utf8.len() as u32);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = json_utf8;
}

/// Submit an RGBA8 frame. The host validates memory range, dimensions, and stride.
pub fn submit_frame(rgba: &[u8], width: u32, height: u32, stride: u32) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        let Some(required_bytes) = (stride as usize).checked_mul(height as usize) else {
            return;
        };
        let Some(minimum_stride) = (width as usize).checked_mul(4) else {
            return;
        };
        if (stride as usize) < minimum_stride || rgba.len() != required_bytes {
            return;
        }
        host_frame_submit(rgba.as_ptr() as u32, width, height, stride);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (rgba, width, height, stride);
}

/// Allocate guest memory for a host-to-guest event buffer.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn mycelium_alloc(length: u32) -> u32 {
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
