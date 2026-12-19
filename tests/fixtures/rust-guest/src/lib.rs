#![cfg_attr(target_arch = "wasm32", no_std)]

//! Test-only guest proving the Rust SDK bindings run through the reference host.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr;

struct FixtureAllocator;

const HEAP_BYTES: usize = 128 * 1024;
static mut NEXT_BYTE: usize = 0;
static mut HEAP: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

// Test-only bump allocator: enough to link the SDK's event-buffer exports.
// The fixture never allocates during its start callback; no general app should
// copy this allocator as a production memory-management policy.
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

const UI: &str = r#"{"abi":"mycelium.ui.v0","title":"Rust SDK fixture","elements":[{"type":"text","text":"Runs through Mycelium ABI v0"}]}"#;

#[no_mangle]
pub extern "C" fn mycelium_start() -> i32 {
    if mycelium_sdk::log("Rust guest fixture started") && mycelium_sdk::submit_ui(UI) {
        0
    } else {
        1
    }
}

#[no_mangle]
pub extern "C" fn mycelium_event(_pointer: u32, _length: u32) {}
