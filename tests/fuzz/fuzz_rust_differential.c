/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * libFuzzer harness comparing the Rust C ABI with the C reference codec.
 * The C sources are compiled with every Rust-exported symbol renamed to
 * c_<name> (see tests/rust_fuzz.py), so one binary links both codecs.
 *
 * Byte 0 selects the operation:
 *   even: the rest is a frame; vv_decompress_flags from both codecs must
 *         return the same code, and the same bytes on success.
 *   odd:  the rest is plain data; vv_compress from both codecs, with
 *         options taken from byte 1, must return identical frames, and
 *         the Rust frame must decode back to the input.
 *
 * Guard bytes after every Rust output buffer catch writes past the
 * capacity, which ASan cannot see inside uninstrumented Rust code.
 */
#include "vaptvupt.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

int64_t c_vv_decompress_flags(const uint8_t *, size_t, uint8_t *, size_t, uint32_t);
int64_t c_vv_compress(const uint8_t *, size_t, uint8_t *, size_t, const vv_options_t *);

#define GUARD 64
#define GUARD_BYTE 0xA7
#define MAX_OUT (1u << 20)

static void check_guard(const uint8_t *p) {
    for (size_t i = 0; i < GUARD; i++)
        if (p[i] != GUARD_BYTE) abort();
}

static void decode(const uint8_t *data, size_t size, uint32_t flags) {
    /* Bound the capacity from the input so short buffers are covered. */
    size_t cap = size ? ((size_t)data[0] << 12 | (size_t)data[size - 1]) % MAX_OUT : 0;
    uint8_t *c = malloc(cap + 1), *r = malloc(cap + GUARD);
    if (!c || !r) abort();
    memset(r, GUARD_BYTE, cap + GUARD);
    int64_t rc = c_vv_decompress_flags(data, size, c, cap, flags);
    int64_t rr = vv_decompress_flags(data, size, r, cap, flags);
    check_guard(r + cap);
    if (rc != rr) abort();
    if (rc > 0 && memcmp(c, r, (size_t)rc) != 0) abort();
    free(c);
    free(r);
}

static void encode(const uint8_t *data, size_t size, uint8_t knobs) {
    vv_options_t o;
    vv_default_options(&o);
    o.mode = (vv_mode_t)(knobs % 3);
    o.checksum = (knobs >> 2) & 1;
    o.format_v2 = (knobs >> 3) & 1;
    static const uint8_t windows[] = {0, 10, 16, 20};
    o.window_log = windows[(knobs >> 4) & 3];
    o.filter_x86 = (knobs >> 6) == 1;
    o.filter_arm64 = (knobs >> 6) == 2;
    o.filter_auto = (knobs >> 6) == 3;
    size_t cap = vv_compress_bound(size);
    if (!cap) return;
    uint8_t *c = malloc(cap), *r = malloc(cap + GUARD), *back = malloc(size + GUARD);
    if (!c || !r || !back) abort();
    memset(r, GUARD_BYTE, cap + GUARD);
    int64_t lc = c_vv_compress(data, size, c, cap, &o);
    int64_t lr = vv_compress(data, size, r, cap, &o);
    check_guard(r + cap);
    if (lc != lr) abort();
    if (lr > 0) {
        if (memcmp(c, r, (size_t)lr) != 0) abort();
        memset(back, GUARD_BYTE, size + GUARD);
        if (vv_decompress(r, (size_t)lr, back, size) != (int64_t)size) abort();
        check_guard(back + size);
        if (size && memcmp(back, data, size) != 0) abort();
    }
    free(c);
    free(r);
    free(back);
}

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    if (size < 2) return 0;
    if (data[0] & 1) encode(data + 2, size - 2, data[1]);
    else decode(data + 1, size - 1, data[0] & 2 ? 1 : 0);
    return 0;
}
