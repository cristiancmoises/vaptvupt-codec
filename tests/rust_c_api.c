/* SPDX-License-Identifier: Apache-2.0 */
#include "vaptvupt.h"
#include "vaptvupt_api.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "line %d: %s\n", __LINE__, #test); return 1; \
} } while (0)

int main(void) {
    const size_t size = VV_MAX_BLOCK_SIZE + 17;
    const size_t cap = vv_compress_bound(size) + 65536;
    uint8_t *src = malloc(size), *dst = malloc(cap), *out = malloc(size + 1);
    CHECK(src && dst && out);
    for (size_t i = 0; i < size; ++i) src[i] = (uint8_t)((i + i / 103) % 53);

    CHECK(vv_compress_bound(0) == vvz_compress_bound(0));
    CHECK(vv_compress_bound(SIZE_MAX) == 0);
    CHECK(vv_compress(NULL, 1, dst, cap, NULL) == VV_ERR_PARAM);
    CHECK(vv_compress(src, 1, NULL, 0, NULL) == VV_ERR_PARAM);
    CHECK(vv_decompress(NULL, 0, out, size) == VV_ERR_PARAM);
    CHECK(vv_decompress(src, 0, out, size) == VV_ERR_CORRUPT);
    CHECK(vv_get_frame_info(src, size, NULL) == VV_ERR_PARAM);
    CHECK(vv_get_frame_info(src, 15, &(vv_frame_info_t){0}) == VV_ERR_CORRUPT);
    CHECK(vv_get_frame_info(src, size, &(vv_frame_info_t){0}) == VV_ERR_BAD_MAGIC);

    int64_t n = vv_compress(NULL, 0, dst, cap, NULL);
    CHECK(n > 0 && vv_decompress(dst, (size_t)n, out, 0) == 0);
    CHECK(fwrite(dst, 1, (size_t)n, stdout) == (size_t)n);

    vv_options_t opts;
    vv_default_options(&opts);
    opts.mode = (vv_mode_t)-1;
    CHECK(vv_compress(src, size, dst, cap, &opts) == VV_ERR_PARAM);
    opts.mode = VV_MODE_ULTRA_FAST;
    opts.window_log = 9;
    CHECK(vv_compress(src, size, dst, cap, &opts) == VV_ERR_PARAM);
    opts.window_log = 0;
    opts.filter_x86 = opts.filter_arm64 = 1;
    CHECK(vv_compress(src, size, dst, cap, &opts) == VV_ERR_PARAM);
    CHECK(vv_compress_mt(src, size, dst, cap, &opts, 2, 1) == VV_ERR_PARAM);

    const vv_mode_t modes[] = {VV_MODE_ULTRA_FAST, VV_MODE_BALANCED, VV_MODE_EXTREME};
    for (size_t i = 0; i < sizeof(modes) / sizeof(modes[0]); ++i) {
        vv_default_options(&opts);
        opts.mode = modes[i];
        opts.depth_override = 11;
        opts.window_log = 17;
        opts.format_v2 = 1;
        opts.compat_v246_5_decoder = 1;
        opts.accel = 3;
        opts.no_rep = 1;
        opts.filter_x86 = i == 1;
        opts.filter_arm64 = i == 2;
        size_t len = 12917;
        /* malloc supplies an initially uninitialized destination. */
        n = vv_compress(src, len, dst, cap, &opts);
        CHECK(n > 12);
        vv_frame_info_t info;
        CHECK(vv_get_frame_info(dst, (size_t)n, &info) == VV_OK);
        CHECK(info.version == 1 && info.has_checksum == 1 &&
              info.mode_hint == i && info.content_size == len);
        out[len] = 0xA5;
        CHECK(vv_decompress(dst, (size_t)n, out, len) == (int64_t)len);
        CHECK(out[len] == 0xA5 && memcmp(src, out, len) == 0);
        CHECK(vv_decompress(dst, (size_t)n, out, len - 1) == VV_ERR_OVERFLOW);
        CHECK(fwrite(dst, 1, (size_t)n, stdout) == (size_t)n);
        dst[n - 12] ^= 1;
        CHECK(vv_decompress(dst, (size_t)n, out, len) == VV_ERR_CORRUPT);
        CHECK(vv_decompress_flags(dst, (size_t)n, out, len,
                                  VV_DECOMPRESS_SKIP_CHECKSUM) == (int64_t)len);
        CHECK(memcmp(src, out, len) == 0);
    }

    vv_default_options(&opts);
    opts.mode = VV_MODE_ULTRA_FAST;
    n = vv_compress_mt(src, size, dst, cap, &opts, 0, 1);
    CHECK(n > 0 && vv_decompress(dst, (size_t)n, out, size) == (int64_t)size);
    CHECK(memcmp(src, out, size) == 0);
    CHECK(fwrite(dst, 1, (size_t)n, stdout) == (size_t)n);

    const int levels[] = {1, 5, 9};
    for (size_t i = 0; i < sizeof(levels) / sizeof(levels[0]); ++i) {
        n = vvz_compress(src, 4096, dst, cap, levels[i]);
        CHECK(n > 0);
        CHECK(vvz_decompress(dst, (size_t)n, out, 4096) == 4096);
        CHECK(memcmp(src, out, 4096) == 0);
        CHECK(fwrite(dst, 1, (size_t)n, stdout) == (size_t)n);
    }

    free(out);
    free(dst);
    free(src);
    return fflush(stdout) != 0;
}
