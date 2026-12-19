#ifndef MYCELIUM_HOST_H
#define MYCELIUM_HOST_H

#include <stdint.h>

#if defined(__wasm__)
#  define MYCELIUM_HOST_IMPORT(name) \
     __attribute__((import_module("mycelium_host_v0"), import_name(name)))
#  define MYCELIUM_GUEST_EXPORT(name) __attribute__((export_name(name)))
#else
#  define MYCELIUM_HOST_IMPORT(name)
#  define MYCELIUM_GUEST_EXPORT(name)
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Host imports: all strings and pixel buffers are UTF-8/RGBA bytes in guest memory. */
void mycelium_log(const uint8_t *utf8, uint32_t length)
    MYCELIUM_HOST_IMPORT("log");
void mycelium_ui_submit(const uint8_t *json_utf8, uint32_t length)
    MYCELIUM_HOST_IMPORT("ui_submit");
void mycelium_frame_submit(const uint8_t *rgba, uint32_t width,
                           uint32_t height, uint32_t stride)
    MYCELIUM_HOST_IMPORT("frame_submit");

/* Guest exports required/optional by ABI v0. Definitions may include this header. */
int32_t mycelium_start(void) MYCELIUM_GUEST_EXPORT("mycelium_start");
void mycelium_event(uint32_t ptr, uint32_t length)
    MYCELIUM_GUEST_EXPORT("mycelium_event");
uint32_t mycelium_alloc(uint32_t length)
    MYCELIUM_GUEST_EXPORT("mycelium_alloc");
void mycelium_dealloc(uint32_t ptr, uint32_t length)
    MYCELIUM_GUEST_EXPORT("mycelium_dealloc");
void mycelium_stop(void) MYCELIUM_GUEST_EXPORT("mycelium_stop");

#ifdef __cplusplus
}
#endif
#endif
