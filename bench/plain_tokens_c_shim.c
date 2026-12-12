/* SPDX-License-Identifier: Apache-2.0 */
/* Benchmark-only access to the scalar plain-token decoder. */
#define VV_DISABLE_SIMD 1
#include "../src/vv_decoder.c"

int bench_decode_plain_tokens(const uint8_t *src, size_t src_len,
                              uint8_t *dst, size_t dst_cap,
                              size_t *written) {
    return decode_block_tokens(src, src_len, dst, dst_cap, written, 2,
                               dst, 65535);
}
