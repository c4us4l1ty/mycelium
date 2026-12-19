#include "mycelium/host.h"

namespace {

const uint8_t UI_JSON[] =
    "{\"abi\":\"mycelium.ui.v0\",\"title\":\"C++ SDK fixture\","
    "\"elements\":[{\"type\":\"text\",\"text\":"
    "\"Runs through Mycelium ABI v0\"}]}";
const uint8_t PIXEL_RGBA[4] = {24u, 128u, 220u, 255u};
uint8_t EVENT_BUFFER[MYCELIUM_MAX_EVENT_JSON_BYTES];

} // namespace

int32_t mycelium_start(void) {
    if (!mycelium_log_checked(
            reinterpret_cast<const uint8_t *>("C++ guest fixture started"), 25u)) {
        return 1;
    }
    if (!mycelium_ui_submit_checked(UI_JSON,
                                    static_cast<uint32_t>(sizeof(UI_JSON) - 1u))) {
        return 2;
    }
    if (!mycelium_frame_submit_checked(PIXEL_RGBA, 1u, 1u, 4u)) {
        return 3;
    }
    return 0;
}

void mycelium_event(uint32_t pointer, uint32_t length) {
    (void)pointer;
    (void)length;
}

uint32_t mycelium_alloc(uint32_t length) {
    if (length == 0u || length > MYCELIUM_MAX_EVENT_JSON_BYTES) {
        return 0u;
    }
    return static_cast<uint32_t>(reinterpret_cast<uintptr_t>(EVENT_BUFFER));
}

void mycelium_dealloc(uint32_t pointer, uint32_t length) {
    (void)pointer;
    (void)length;
}
