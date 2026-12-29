#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Callbacks run on the worker. Copy frame text before returning. read fills
// at most capacity bytes, returning the count, 0 if absent, or -1 on error.
// Keep context alive through nova_close. Never close from a callback.
void *nova_open(const char *folder, const char *relayOrNull, void *context,
                void (*frame)(void *, const char *),
                int32_t (*read)(void *, uint8_t *, size_t),
                bool (*replace)(void *, const uint8_t *, size_t));
bool nova_press(void *phone, uint64_t serial, const char *message);
void nova_drawn(void *phone);
void nova_close(void *phone);
