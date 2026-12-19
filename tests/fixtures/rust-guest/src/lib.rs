#![cfg_attr(target_arch = "wasm32", no_std)]

//! Test-only guest proving the Rust SDK bindings run through the reference host.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr;

struct FixtureAllocator;

const HEAP_BYTES: usize = 128 * 1024;
static mut NEXT_BYTE: usize = 0;
static mut HEAP: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

// Test-only bump allocator: enough to link the SDK's event-buffer exports.
// The fixture never allocates during its start or event callbacks; no general
// app should copy this allocator as a production memory-management policy.
unsafe impl GlobalAlloc for FixtureAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let heap_start = core::ptr::addr_of_mut!(HEAP) as *mut u8 as usize;
        let heap_end = heap_start.saturating_add(HEAP_BYTES);
        let cursor = unsafe { core::ptr::addr_of!(NEXT_BYTE).read() };
        let address = heap_start.saturating_add(cursor);
        let aligned = match address.checked_add(layout.align().saturating_sub(1)) {
            Some(value) => value & !layout.align().saturating_sub(1),
            None => return ptr::null_mut(),
        };
        let end = match aligned.checked_add(layout.size()) {
            Some(value) if value <= heap_end => value,
            _ => return ptr::null_mut(),
        };
        unsafe {
            core::ptr::addr_of_mut!(NEXT_BYTE).write(end.saturating_sub(heap_start));
        }
        aligned as *mut u8
    }

    unsafe fn dealloc(&self, _pointer: *mut u8, _layout: Layout) {}
}

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOCATOR: FixtureAllocator = FixtureAllocator;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

const UI: &str = r#"{"abi":"mycelium.ui.v0","title":"Rust SDK framebuffer fixture","elements":[{"type":"text","text":"Move the pixel with a move-right event"},{"type":"button","id":"move-right","label":"Move right"}]}"#;
const MOVE_RIGHT_EVENT: &[u8] =
    br#"{"abi":"mycelium.event.v0","type":"button_activate","target_id":"move-right"}"#;
const WIDTH: u32 = 8;
const HEIGHT: u32 = 8;
const STRIDE: u32 = WIDTH * 4;
const PLAYER_Y: usize = 4;
static mut PLAYER_X: u32 = 3;

fn draw_frame(player_x: u32) -> bool {
    let mut frame = [0; (WIDTH * HEIGHT * 4) as usize];
    for pixel in frame.chunks_exact_mut(4) {
        pixel.copy_from_slice(&[0, 0, 0, 255]);
    }
    let offset = (PLAYER_Y * WIDTH as usize + player_x as usize) * 4;
    frame[offset..offset + 4].copy_from_slice(&[24, 128, 220, 255]);
    mycelium_sdk::submit_frame(&frame, WIDTH, HEIGHT, STRIDE)
}

#[no_mangle]
pub extern "C" fn mycelium_start() -> i32 {
    if !mycelium_sdk::log("Rust guest fixture started")
        || !mycelium_sdk::submit_ui(UI)
        || !draw_frame(3)
    {
        return 1;
    }
    0
}

#[no_mangle]
pub extern "C" fn mycelium_event(pointer: u32, length: u32) {
    if length as usize != MOVE_RIGHT_EVENT.len() {
        return;
    }
    let bytes = unsafe { core::slice::from_raw_parts(pointer as *const u8, length as usize) };
    if bytes != MOVE_RIGHT_EVENT {
        return;
    }
    let player_x = unsafe {
        let current = core::ptr::addr_of!(PLAYER_X).read();
        let next = if current + 1 >= WIDTH { 0 } else { current + 1 };
        core::ptr::addr_of_mut!(PLAYER_X).write(next);
        next
    };
    let _ = draw_frame(player_x);
}
