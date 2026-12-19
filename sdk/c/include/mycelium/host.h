#ifndef MYCELIUM_HOST_H
#define MYCELIUM_HOST_H

#include <stddef.h>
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

/* ABI v0 byte ceilings. The host enforces its own limits independently. */
#define MYCELIUM_MAX_LOG_BYTES 8192u
#define MYCELIUM_MAX_UI_JSON_BYTES 32768u
#define MYCELIUM_MAX_EVENT_JSON_BYTES 16384u
#define MYCELIUM_MAX_NETWORK_REQUEST_BYTES 65536u

/* Host imports: all strings and pixel buffers are UTF-8/RGBA bytes in guest memory. */
void mycelium_log(const uint8_t *utf8, uint32_t length)
    MYCELIUM_HOST_IMPORT("log");
void mycelium_ui_submit(const uint8_t *json_utf8, uint32_t length)
    MYCELIUM_HOST_IMPORT("ui_submit");
void mycelium_frame_submit(const uint8_t *rgba, uint32_t width,
                           uint32_t height, uint32_t stride)
    MYCELIUM_HOST_IMPORT("frame_submit");
int32_t mycelium_network_request(const uint8_t *json_utf8, uint32_t length)
    MYCELIUM_HOST_IMPORT("network_request");

/*
 * Checked convenience wrappers return nonzero only when they invoke the host
 * import. That does not mean the host accepted or rendered the request.
 */
static inline int mycelium_log_checked(const uint8_t *utf8, uint32_t length) {
    if (length > MYCELIUM_MAX_LOG_BYTES || (length != 0u && utf8 == NULL)) {
        return 0;
    }
    mycelium_log(utf8, length);
    return 1;
}

static inline int mycelium_ui_submit_checked(const uint8_t *json_utf8,
                                             uint32_t length) {
    if (length > MYCELIUM_MAX_UI_JSON_BYTES ||
        (length != 0u && json_utf8 == NULL)) {
        return 0;
    }
    mycelium_ui_submit(json_utf8, length);
    return 1;
}

static inline int mycelium_frame_submit_checked(const uint8_t *rgba,
                                                uint32_t width,
                                                uint32_t height,
                                                uint32_t stride) {
    if (rgba == NULL || width == 0u || height == 0u ||
        width > UINT32_MAX / 4u) {
        return 0;
    }
    const uint32_t minimum_stride = width * 4u;
    if (stride < minimum_stride || stride > UINT32_MAX / height) {
        return 0;
    }
    mycelium_frame_submit(rgba, width, height, stride);
    return 1;
}

/* Queue a bounded mycelium.network-request.v0 JSON request. A true result only
 * means the host queued it; the response is delivered through mycelium_event. */
static inline int mycelium_network_request_checked(const uint8_t *json_utf8,
                                                   uint32_t length) {
    if (length == 0u || length > MYCELIUM_MAX_NETWORK_REQUEST_BYTES ||
        json_utf8 == NULL) {
        return 0;
    }
    return mycelium_network_request(json_utf8, length) == 0;
}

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
