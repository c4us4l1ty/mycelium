//! Version 0 guest/host ABI names and limits.

pub const ABI_ID: &str = "mycelium.host.v0";
pub const HOST_IMPORT_MODULE: &str = "mycelium_host_v0";
pub const IMPORT_LOG: &str = "log";
pub const IMPORT_UI_SUBMIT: &str = "ui_submit";
pub const IMPORT_FRAME_SUBMIT: &str = "frame_submit";
pub const EXPORT_MEMORY: &str = "memory";
pub const EXPORT_START: &str = "mycelium_start";
pub const EXPORT_EVENT: &str = "mycelium_event";
pub const EXPORT_ALLOC: &str = "mycelium_alloc";
pub const EXPORT_DEALLOC: &str = "mycelium_dealloc";
pub const EXPORT_STOP: &str = "mycelium_stop";
pub const MAX_UI_JSON_BYTES: usize = 32 * 1024;
pub const MAX_EVENT_JSON_BYTES: usize = 16 * 1024;
pub const MAX_LOG_BYTES: usize = 8 * 1024;
pub const MAX_UI_ELEMENTS: usize = 48;
