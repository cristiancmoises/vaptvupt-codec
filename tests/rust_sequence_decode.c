/* SPDX-License-Identifier: Apache-2.0
 *
 * Differential driver for vva_decode_sequences*. Built against the C
 * sources and against the Rust C ABI; the two traces must match.
 *
 *   rust_sequence_decode gen FILE   compress seeded inputs in balanced and
 *                                   extreme modes (C build only,
 *                                   -DVV_SEQUENCE_GEN) and store each frame
 *                                   with its decoded content
 *   rust_sequence_decode run FILE   decode every S/T block of every frame
 *                                   with its real history in many variants
 */
#include "vaptvupt.h"
#include "vv_ans.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint64_t rng = 0xD1B54A32D192ED03ULL;
static uint32_t next(void) {
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
    return (uint32_t)(rng >> 32);
}

static uint32_t le32(const uint8_t *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

#ifdef VV_SEQUENCE_GEN
static void fill(uint8_t *p, size_t n, int kind) {
    static const char *const words[] = {"vapt ", "vupt ", "codec ", "the ", "frame ",
                                        "block ", "match ", "literal "};
    size_t i = 0;
    while (i < n) {
        uint32_t r = next();
        if (kind == 0) {                      /* word soup */
            const char *w = words[r % 8];
            while (*w && i < n) p[i++] = (uint8_t)*w++;
        } else if (kind == 1) {               /* short repeats with noise */
            p[i] = (uint8_t)(i >= 37 && r % 4 ? p[i - 37 + r % 3] : r);
            i++;
        } else {                              /* skewed bytes */
            p[i++] = (uint8_t)(r % 3 ? 'a' + r % 4 : r);
        }
    }
}

static void put32(FILE *f, size_t v) {
    uint8_t b[4] = {(uint8_t)v, (uint8_t)(v >> 8), (uint8_t)(v >> 16), (uint8_t)(v >> 24)};
    fwrite(b, 1, 4, f);
}

static int gen(const char *path) {
    static const size_t sizes[] = {200, 5000, 70000, 1300000};
    static const uint8_t windows[] = {16, 20};
    FILE *f = fopen(path, "wb");
    if (!f) return 2;
    size_t frames = 0;
    for (size_t s = 0; s < sizeof sizes / sizeof sizes[0]; s++)
        for (int kind = 0; kind < 3; kind++)
            for (int mode = VV_MODE_BALANCED; mode <= VV_MODE_EXTREME; mode++)
                for (int v2 = 0; v2 < 2; v2++)
                    for (size_t w = 0; w < sizeof windows; w++) {
                        size_t n = sizes[s];
                        if (mode == VV_MODE_EXTREME && n > 100000) continue;
                        uint8_t *src = malloc(n), *out = malloc(n);
                        size_t cap = vv_compress_bound(n);
                        uint8_t *frame = malloc(cap);
                        if (!src || !out || !frame) return 2;
                        fill(src, n, kind);
                        vv_options_t o;
                        vv_default_options(&o);
                        o.mode = (vv_mode_t)mode;
                        o.window_log = windows[w];
                        o.format_v2 = v2;
                        int64_t len = vv_compress(src, n, frame, cap, &o);
                        if (len <= 0 || vv_decompress(frame, (size_t)len, out, n) != (int64_t)n)
                            return 3;
                        put32(f, (size_t)len);
                        fwrite(frame, 1, (size_t)len, f);
                        put32(f, n);
                        fwrite(out, 1, n, f);
                        frames++;
                        free(src); free(out); free(frame);
                    }
    fclose(f);
    fprintf(stderr, "generated %zu frames\n", frames);
    return 0;
}
#endif

static int decode(int v2, int limited, const uint8_t *src, size_t len, uint8_t *dst,
                  size_t cap, size_t *dst_len, const uint8_t *base, uint32_t max) {
    if (limited)
        return v2 ? vva_decode_sequences_v2_limited(src, len, dst, cap, dst_len, base, max)
                  : vva_decode_sequences_limited(src, len, dst, cap, dst_len, base, max);
    return v2 ? vva_decode_sequences_v2(src, len, dst, cap, dst_len, base)
              : vva_decode_sequences(src, len, dst, cap, dst_len, base);
}

static size_t blocks;

static void cases(size_t id, int v2, uint8_t wl, const uint8_t *payload, size_t len,
                  const uint8_t *raw, size_t start, size_t size) {
    /* Output buffer: the real history followed by room for the block. */
    size_t room = size + 64;
    uint8_t *buf = malloc(start + room), *src = malloc(len + 64);
    if (!buf || !src) exit(2);
    memcpy(src, payload, len);
    memset(src + len, 0x5A, 64);
    char name[64];
    uint32_t window = 1u << wl;

#define RUN(label, tv2, lim, s, l, cap, base_off, max) do { \
        memcpy(buf, raw, start); \
        size_t got = (size_t)-1; \
        int rc = decode((tv2), (lim), (s), (l), buf + start, (cap), &got, buf + (base_off), (max)); \
        if (rc == 0) \
            printf("%zu.%zu %s OK %zu %016" PRIx64 "\n", id, blocks, (label), got, \
                   vv_xxh64(buf + start, got, 0)); \
        else \
            printf("%zu.%zu %s ERR %d\n", id, blocks, (label), rc); \
    } while (0)

    RUN("exact", v2, 1, src, len, size, 0, window);
    RUN("unlimited", v2, 0, src, len, size, 0, 0);
    RUN("room", v2, 1, src, len, room, 0, window);
    RUN("trailing", v2, 1, src, len + 64, size, 0, window);
    RUN("cap-1", v2, 1, src, len, size - 1, 0, window);
    RUN("cap0", v2, 1, src, len, 0, 0, window);
    RUN("no-history", v2, 1, src, len, size, start, window);
    RUN("short-history", v2, 1, src, len, size, start > 100 ? start - 100 : 0, window);
    RUN("max1", v2, 1, src, len, size, 0, 1);
    RUN("max64", v2, 1, src, len, size, 0, 64);
    RUN("max0", v2, 1, src, len, size, 0, 0);
    RUN("max-big", v2, 1, src, len, size, 0, (1u << 24) + 1);
    RUN("max-full", v2, 1, src, len, size, 0, 1u << 24);
    RUN("swapped", !v2, 1, src, len, size, 0, window);
    RUN("empty", v2, 1, src, 0, size, 0, window);
    for (size_t cut = 1; cut <= 4 && cut < len; cut++) {
        snprintf(name, sizeof name, "cut%zu", cut);
        RUN(name, v2, 1, src, len - cut, size, 0, window);
    }
    RUN("half", v2, 1, src, len / 2, size, 0, window);
    for (int k = 0; k < 32; k++) {
        size_t at = (size_t)next() % len;
        uint8_t bit = (uint8_t)(1u << (next() % 8));
        src[at] ^= bit;
        snprintf(name, sizeof name, "flip%zu:%u", at, bit);
        RUN(name, v2, 1, src, len, size, 0, window);
        src[at] ^= bit;
    }
    free(buf);
    free(src);
}

static int run(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return 2;
    uint8_t head[4];
    size_t id = 0;
    while (fread(head, 1, 4, f) == 4) {
        size_t len = le32(head);
        uint8_t *frame = malloc(len);
        if (!frame || fread(frame, 1, len, f) != len || fread(head, 1, 4, f) != 4) return 2;
        size_t n = le32(head);
        uint8_t *raw = malloc(n ? n : 1);
        if (!raw || fread(raw, 1, n, f) != n) return 2;
        uint8_t wl = frame[7];
        size_t pos = 16, out = 0;
        while (pos + 4 <= len) {
            uint32_t packed = le32(frame + pos);
            size_t kind = packed & 3, size = (packed >> 3) & 0x1FFFFF;
            pos += 4;
            if (kind == 0) pos += size;
            else if (kind == 2) pos += 1;
            else {
                size_t csz = frame[pos] | (size_t)frame[pos + 1] << 8 | (size_t)frame[pos + 2] << 16;
                const uint8_t *body = frame + pos + 3;
                if (kind == 3 && csz > 1 && (body[0] == 'S' || body[0] == 'T')) {
                    cases(id, body[0] == 'T', wl, body + 1, csz - 1, raw, out, size);
                    blocks++;
                }
                pos += 3 + csz;
            }
            out += size;
            if (packed & 4) break;
        }
        free(frame);
        free(raw);
        id++;
    }
    fclose(f);
    fprintf(stderr, "%zu S/T blocks\n", blocks);
    return blocks ? 0 : 1;
}

int main(int argc, char **argv) {
#ifdef VV_SEQUENCE_GEN
    if (argc == 3 && !strcmp(argv[1], "gen")) return gen(argv[2]);
#endif
    if (argc == 3 && !strcmp(argv[1], "run")) return run(argv[2]);
    fprintf(stderr, "usage: %s gen|run FILE\n", argv[0]);
    return 2;
}
