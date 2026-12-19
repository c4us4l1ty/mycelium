#include "mycelium/host.h"

static const uint8_t UI_JSON[] =
    "{\"abi\":\"mycelium.ui.v0\",\"title\":\"C framebuffer fixture\","
    "\"elements\":[{\"type\":\"text\",\"text\":"
    "\"Move the pixel with a move-right event\"},"
    "{\"type\":\"button\",\"id\":\"move-right\",\"label\":\"Move right\"}]}";
static const uint8_t MOVE_RIGHT_EVENT[] =
    "{\"abi\":\"mycelium.event.v0\",\"type\":\"button_activate\","
    "\"target_id\":\"move-right\"}";
#define WIDTH 8u
#define HEIGHT 8u
#define STRIDE (WIDTH * 4u)
static uint8_t FRAME[HEIGHT * STRIDE];
static uint8_t EVENT_BUFFER[MYCELIUM_MAX_EVENT_JSON_BYTES];
static uint32_t player_x = 3u;
static uint32_t player_y = 4u;

static void draw_frame(void) {
    for (uint32_t pixel = 0u; pixel < WIDTH * HEIGHT; ++pixel) {
        const uint32_t offset = pixel * 4u;
        FRAME[offset] = 0u;
        FRAME[offset + 1u] = 0u;
        FRAME[offset + 2u] = 0u;
        FRAME[offset + 3u] = 255u;
    }
    const uint32_t player = player_y * STRIDE + player_x * 4u;
    FRAME[player] = 24u;
    FRAME[player + 1u] = 128u;
    FRAME[player + 2u] = 220u;
    FRAME[player + 3u] = 255u;
    (void)mycelium_frame_submit_checked(FRAME, WIDTH, HEIGHT, STRIDE);
}

int32_t mycelium_start(void) {
    static const uint8_t message[] = "C framebuffer fixture started";
    if (!mycelium_log_checked(message, (uint32_t)(sizeof(message) - 1u))) {
        return 1;
    }
    if (!mycelium_ui_submit_checked(UI_JSON,
                                    (uint32_t)(sizeof(UI_JSON) - 1u))) {
        return 2;
    }
    draw_frame();
    return 0;
}

void mycelium_event(uint32_t pointer, uint32_t length) {
    if (length != (uint32_t)(sizeof(MOVE_RIGHT_EVENT) - 1u)) {
        return;
    }
    const uint8_t *bytes = (const uint8_t *)(uintptr_t)pointer;
    for (uint32_t index = 0u; index < length; ++index) {
        if (bytes[index] != MOVE_RIGHT_EVENT[index]) {
            return;
        }
    }
    player_x += 1u;
    if (player_x >= WIDTH) {
        player_x = 0u;
    }
    draw_frame();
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
