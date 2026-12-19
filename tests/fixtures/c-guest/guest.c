#include "mycelium/host.h"

static const uint8_t UI_JSON[] =
    "{\"abi\":\"mycelium.ui.v0\",\"title\":\"C SDK fixture\","
    "\"elements\":[{\"type\":\"text\",\"text\":"
    "\"Runs through Mycelium ABI v0\"}]}";
static uint8_t EVENT_BUFFER[MYCELIUM_MAX_EVENT_JSON_BYTES];

int32_t mycelium_start(void) {
    static const uint8_t message[] = "C guest fixture started";
    if (!mycelium_log_checked(message, (uint32_t)(sizeof(message) - 1u))) {
        return 1;
    }
    if (!mycelium_ui_submit_checked(UI_JSON,
                                    (uint32_t)(sizeof(UI_JSON) - 1u))) {
        return 2;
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
    return (uint32_t)(uintptr_t)EVENT_BUFFER;
}

void mycelium_dealloc(uint32_t pointer, uint32_t length) {
    (void)pointer;
    (void)length;
}
