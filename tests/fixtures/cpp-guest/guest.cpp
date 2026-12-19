#include "mycelium/host.h"

namespace {

const uint8_t UI_JSON[] =
    "{\"abi\":\"mycelium.ui.v0\",\"title\":\"C++ framebuffer fixture\","
    "\"elements\":[{\"type\":\"text\",\"text\":"
    "\"Move the pixel with a move-right event\"},"
    "{\"type\":\"button\",\"id\":\"move-right\",\"label\":\"Move right\"}]}";
constexpr char MOVE_RIGHT_EVENT[] =
    "{\"abi\":\"mycelium.event.v0\",\"type\":\"button_activate\","
    "\"target_id\":\"move-right\"}";
constexpr uint32_t WIDTH = 8u;
constexpr uint32_t HEIGHT = 8u;
constexpr uint32_t STRIDE = WIDTH * 4u;
uint8_t FRAME[HEIGHT * STRIDE];
uint8_t EVENT_BUFFER[MYCELIUM_MAX_EVENT_JSON_BYTES];
uint32_t player_x = 3u;
uint32_t player_y = 4u;

void draw_frame(void) {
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

bool is_move_right_event(const uint8_t *bytes, uint32_t length) {
    if (length != sizeof(MOVE_RIGHT_EVENT) - 1u) {
        return false;
    }
    for (uint32_t index = 0u; index < length; ++index) {
        if (bytes[index] != static_cast<uint8_t>(MOVE_RIGHT_EVENT[index])) {
            return false;
        }
    }
    return true;
}

} // namespace

int32_t mycelium_start(void) {
    constexpr char STARTED[] = "C++ framebuffer fixture started";
    if (!mycelium_log_checked(reinterpret_cast<const uint8_t *>(STARTED),
                              static_cast<uint32_t>(sizeof(STARTED) - 1u))) {
        return 1;
    }
    if (!mycelium_ui_submit_checked(UI_JSON,
                                    static_cast<uint32_t>(sizeof(UI_JSON) - 1u))) {
        return 2;
    }
    draw_frame();
    return 0;
}

void mycelium_event(uint32_t pointer, uint32_t length) {
    const uint8_t *bytes = reinterpret_cast<const uint8_t *>(static_cast<uintptr_t>(pointer));
    if (!is_move_right_event(bytes, length)) {
        return;
    }
    player_x = (player_x + 1u) % WIDTH;
    draw_frame();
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
