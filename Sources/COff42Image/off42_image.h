#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// The receiver copies the encoded bytes before returning. All pointers are borrowed for this call.
bool off42_encode_webp(const uint8_t *png, size_t length, const uint8_t *profile,
                       size_t profile_length, void *context,
                       void (*receive)(void *, const uint8_t *, size_t));
