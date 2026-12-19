#include <assert.h>
#include <stddef.h>
#include <stdint.h>

#include "mycelium/host.h"

static unsigned log_calls;
static unsigned ui_calls;
static unsigned frame_calls;
static unsigned network_calls;

void mycelium_log(const uint8_t *utf8, uint32_t length) {
    (void)utf8;
    (void)length;
    ++log_calls;
}

void mycelium_ui_submit(const uint8_t *json_utf8, uint32_t length) {
    (void)json_utf8;
    (void)length;
    ++ui_calls;
}

void mycelium_frame_submit(const uint8_t *rgba, uint32_t width,
                           uint32_t height, uint32_t stride) {
    (void)rgba;
    (void)width;
    (void)height;
    (void)stride;
    ++frame_calls;
}

int32_t mycelium_network_request(const uint8_t *json_utf8, uint32_t length) {
    (void)json_utf8;
    (void)length;
    ++network_calls;
    return 0;
}

int main(void) {
    const uint8_t byte = 0;

    assert(mycelium_log_checked(&byte, MYCELIUM_MAX_LOG_BYTES));
    assert(log_calls == 1u);
    assert(!mycelium_log_checked(&byte, MYCELIUM_MAX_LOG_BYTES + 1u));
    assert(!mycelium_log_checked(NULL, 1u));
    assert(log_calls == 1u);

    assert(mycelium_ui_submit_checked(&byte, MYCELIUM_MAX_UI_JSON_BYTES));
    assert(ui_calls == 1u);
    assert(!mycelium_ui_submit_checked(&byte, MYCELIUM_MAX_UI_JSON_BYTES + 1u));
    assert(!mycelium_ui_submit_checked(NULL, 1u));
    assert(ui_calls == 1u);

    assert(mycelium_frame_submit_checked(&byte, 2u, 2u, 8u));
    assert(frame_calls == 1u);
    assert(!mycelium_frame_submit_checked(&byte, 2u, 2u, 7u));
    assert(!mycelium_frame_submit_checked(&byte, UINT32_MAX / 4u + 1u,
                                          1u, UINT32_MAX));
    assert(!mycelium_frame_submit_checked(&byte, 1u, 2u, UINT32_MAX));
    assert(!mycelium_frame_submit_checked(NULL, 1u, 1u, 4u));
    assert(frame_calls == 1u);

    assert(mycelium_network_request_checked(&byte, 1u));
    assert(network_calls == 1u);
    assert(!mycelium_network_request_checked(&byte, MYCELIUM_MAX_NETWORK_REQUEST_BYTES + 1u));
    assert(!mycelium_network_request_checked(NULL, 1u));
    assert(!mycelium_network_request_checked(&byte, 0u));
    assert(network_calls == 1u);

    return 0;
}
