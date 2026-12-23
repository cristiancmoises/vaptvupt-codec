/* SPDX-License-Identifier: Apache-2.0 */
#include "vaptvupt.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "line %d: %s\n", __LINE__, #test); exit(1); \
} } while (0)

static unsigned long long fingerprint(const uint8_t *bytes, size_t size)
{
    unsigned long long hash = 1469598103934665603ULL;
    for (size_t i = 0; i < size; ++i)
        hash = (hash ^ bytes[i]) * 1099511628211ULL;
    return hash;
}

static int decode_call(vv_dstream_t *stream, const uint8_t *src, size_t len,
                       uint8_t *dst, size_t cap)
{
    size_t consumed = 999, written = 999;
    int result = vv_dstream_decompress_chunk(stream, src, len, dst, cap,
                                             &consumed, &written);
    printf("%d %zu %zu", result, consumed, written);
    if (result >= 0)
        printf(" %016llx", written <= cap ? fingerprint(dst, written) : 0);
    putchar('\n');
    return result;
}

static void decode_cases(const uint8_t *frame, size_t size,
                         const uint8_t *plain, size_t length)
{
    uint8_t *out = malloc(length + 1), *other = malloc(length + 1);
    CHECK(out && other);
    const size_t steps[] = {1, 5, 4093, 65536};
    vv_dstream_t *ds = vv_dstream_create();
    CHECK(ds);
    for (size_t i = 0; i < sizeof(steps) / sizeof(steps[0]); ++i) {
        CHECK(vv_dstream_reset(ds) == 0);
        memset(out, 0xA5, length + 1);
        int result = 0;
        for (size_t pos = 0; pos < size;) {
            size_t chunk = steps[i] < size - pos ? steps[i] : size - pos;
            result = decode_call(ds, frame + pos, chunk, out, length);
            CHECK(result >= 0);
            pos += chunk;
        }
        CHECK(result == 1 && memcmp(out, plain, length) == 0 && out[length] == 0xA5);
        CHECK(decode_call(ds, frame, size, out, length) == 1);
        CHECK(decode_call(ds, NULL, 0, other, 0) == 1);
    }

    /* BCJ inversion may arrive after all output was already published. */
    CHECK(vv_dstream_reset(ds) == 0);
    CHECK(decode_call(ds, frame, size - 12, out, length) == 0);
    CHECK(decode_call(ds, frame + size - 12, 12, out, length) == 1);
    CHECK(memcmp(out, plain, length) == 0);

    CHECK(vv_dstream_reset(ds) == 0);
    CHECK(decode_call(ds, frame, 1, out, length) == 0);
    CHECK(decode_call(ds, frame + 1, 1, other, length) == VV_ERR_PARAM);
    CHECK(decode_call(ds, frame + 1, size - 1, out, length) == 1);

    CHECK(vv_dstream_reset(ds) == 0);
    CHECK(decode_call(ds, frame, size, out, length - 1) == VV_ERR_OVERFLOW);
    CHECK(decode_call(ds, NULL, 0, out, length) == VV_ERR_CORRUPT);

    uint8_t *bad = malloc(size);
    CHECK(bad);
    memcpy(bad, frame, size);
    bad[0] ^= 0xFF;
    CHECK(vv_dstream_reset(ds) == 0);
    CHECK(decode_call(ds, bad, size, out, length) == VV_ERR_BAD_MAGIC);
    CHECK(decode_call(ds, frame, size, out, length) == VV_ERR_CORRUPT);
    if (frame[5] & 1) {
        CHECK(vv_dstream_reset(ds) == 0);
        memcpy(bad, frame, size);
        bad[size - 12] ^= 1;
        CHECK(decode_call(ds, bad, size, out, length) == VV_ERR_CORRUPT);
        CHECK(decode_call(ds, NULL, 0, out, length) == VV_ERR_CORRUPT);
    }
    vv_dstream_destroy(ds);
    free(bad);
    free(other);
    free(out);
}

int main(void)
{
    enum { SIZE = 12000 };
    uint8_t plain[SIZE];
    for (size_t i = 0; i < SIZE; ++i)
        plain[i] = (uint8_t)((i + i / 53) % 91);
    for (size_t i = 0; i + 5 < SIZE; i += 19) {
        plain[i] = 0xE8;
        plain[i + 4] = 0;
    }
    size_t cap = vv_compress_bound(SIZE) + 65536;
    uint8_t *encoded = malloc(cap), *output = malloc(SIZE);
    CHECK(encoded && output);
    CHECK(vv_cstream_reset(NULL, NULL) == VV_ERR_PARAM);
    CHECK(vv_dstream_reset(NULL) == VV_ERR_PARAM);
    vv_cstream_destroy(NULL);
    vv_dstream_destroy(NULL);

    for (int mode = 0; mode < 3; ++mode) {
        vv_options_t opts;
        vv_default_options(&opts);
        opts.mode = (vv_mode_t)mode;
        vv_cstream_t *cs = vv_cstream_create(&opts);
        CHECK(cs);
        for (int pass = 0; pass < 3; ++pass) {
            opts.mode = (vv_mode_t)((mode + pass) % 3);
            opts.format_v2 = pass == 1;
            opts.checksum = pass != 2;
            CHECK(vv_cstream_reset(cs, &opts) == 0);
            vv_options_t invalid = opts;
            invalid.window_log = 17;
            CHECK(vv_cstream_reset(cs, &invalid) == VV_ERR_PARAM);
            invalid = opts;
            invalid.filter_auto = 1;
            CHECK(vv_cstream_reset(cs, &invalid) == VV_ERR_PARAM);
            CHECK(vv_cstream_create(&invalid) == NULL);
            CHECK(vv_cstream_reset(cs, NULL) == 0);
            size_t total = 0;
            for (size_t pos = 0; pos < SIZE;) {
                size_t chunk = 997 < SIZE - pos ? 997 : SIZE - pos;
                size_t written = 999;
                int rc = vv_cstream_compress_chunk(cs, plain + pos, chunk,
                                encoded + total, cap - total, &written, 0);
                CHECK(rc == 0);
                printf("encode %d %zu\n", rc, written);
                total += written;
                pos += chunk;
            }
            size_t written = 999;
            CHECK(vv_cstream_compress_chunk(cs, NULL, 0, encoded + total,
                    cap - total, &written, 1) == 0);
            total += written;
            CHECK(vv_decompress(encoded, total, output, SIZE) == SIZE);
            CHECK(memcmp(output, plain, SIZE) == 0);
            CHECK(fwrite(encoded, 1, total, stdout) == total);
            putchar('\n');
            decode_cases(encoded, total, plain, SIZE);
        }
        CHECK(vv_cstream_reset(cs, NULL) == 0);
        size_t written = 123;
        CHECK(vv_cstream_compress_chunk(cs, NULL, 0, encoded, 0, &written, 1) == VV_ERR_OVERFLOW);
        CHECK(written == 0);
        CHECK(vv_cstream_compress_chunk(cs, NULL, 0, encoded, cap, &written, 1) == 0);
        printf("empty %zu %016llx\n", written, fingerprint(encoded, written));
        vv_cstream_destroy(cs);
    }
    vv_options_t opts;
    vv_default_options(&opts);
    opts.filter_x86 = 1;
    int64_t size = vv_compress(plain, SIZE, encoded, cap, &opts);
    CHECK(size > 12);
    decode_cases(encoded, (size_t)size, plain, SIZE);
    free(encoded);
    free(output);
    return fflush(stdout) != 0;
}
