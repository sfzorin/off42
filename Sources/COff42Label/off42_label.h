#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// LBL42 label documents (Rust label42::api). One call per JSON request; the receiver copies the bytes before
// returning and all pointers are borrowed for the call.
typedef void (*off42_label_receive)(void *, const uint8_t *, size_t);

// Runs request `name` with JSON `request`: receives the response JSON and returns true, or receives the message
// for the person and returns false.
bool off42_label_call(const uint8_t *name, size_t name_length, const uint8_t *request, size_t request_length,
                      void *context, off42_label_receive receive);
