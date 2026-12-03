#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Markdown and HTML documents edited as their own text (Rust doc42-core). The receiver copies the bytes before
// returning; all pointers are borrowed for the call. Positions in commands and results are UTF-16 code units.
typedef void (*off42_markup_receive)(void *, const uint8_t *, size_t);

// kind: 0 Markdown, 1 HTML. Returns NULL for invalid UTF-8.
void *off42_markup_open(const uint8_t *text, size_t length, uint32_t kind);
void off42_markup_free(void *handle);
bool off42_markup_blocks(void *handle, void *context, off42_markup_receive receive);
bool off42_markup_source(void *handle, void *context, off42_markup_receive receive);
// Receives the change JSON (true) or an error message (false).
bool off42_markup_apply(void *handle, const uint8_t *json, size_t length, void *context, off42_markup_receive receive);
