/* SPDX-License-Identifier: Apache-2.0
 *
 * Differential driver for the literal decoders of vv_huffman.h and
 * vv_ans.h. Built against the C sources and against the Rust C ABI; the
 * two decode traces must match byte for byte.
 *
 *   rust_literal_decode gen FILE    encode seeded inputs with the C coders
 *   rust_literal_decode run FILE    decode every blob in many variants and
 *                                   print "rc consumed hash" per case
 *
 * Only the C build (-DVV_LITERAL_GEN) has "gen", so the Rust decoders are checked against
 * C-encoded input, including the order-1 context coder.
 */
#include "vaptvupt.h"
#include "vv_ans.h"
#include "vv_huffman.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { ANS, ANS4, HUF, HUF4, CTX, CODERS };
static const char *const names[CODERS] = {"A", "I", "H", "H4", "C"};

static uint64_t rng = 0x9E3779B97F4A7C15ULL;
static uint32_t next(void) {
    rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
    return (uint32_t)(rng >> 32);
}

static int decode(int coder, const uint8_t *src, size_t len, uint8_t *dst, size_t cap,
                  size_t n, size_t *consumed) {
    switch (coder) {
    case ANS: return vva_decode(src, len, dst, cap, n, consumed);
    case ANS4: return vva_decode4(src, len, dst, cap, n, consumed);
    case HUF: return vvh_decode(src, len, dst, cap, n, consumed);
    case HUF4: return vvh_decode4(src, len, dst, cap, n, consumed);
    default: return vva_decode_ctx(src, len, dst, cap, n, consumed);
    }
}

static int with_workspace(int coder, const uint8_t *src, size_t len, uint8_t *dst,
                          size_t cap, size_t n, size_t *consumed, void *ws, size_t ws_cap) {
    switch (coder) {
    case ANS: return vva_decode_with_workspace(src, len, dst, cap, n, consumed, ws, ws_cap);
    case ANS4: return vva_decode4_with_workspace(src, len, dst, cap, n, consumed, ws, ws_cap);
    case HUF: return vvh_decode_with_workspace(src, len, dst, cap, n, consumed, ws, ws_cap);
    default: return vvh_decode4_with_workspace(src, len, dst, cap, n, consumed, ws, ws_cap);
    }
}

#ifdef VV_LITERAL_GEN
static void fill(uint8_t *p, size_t n, int kind) {
    for (size_t i = 0; i < n; i++) {
        uint32_t r = next();
        switch (kind) {
        case 0: p[i] = (uint8_t)"etaoin shrdlu"[r % 13]; break;      /* text-like */
        case 1: p[i] = (uint8_t)(r % 5 ? 'a' : 'a' + r % 7); break;  /* skewed */
        case 2: p[i] = (uint8_t)r; break;                            /* uniform */
        case 3: p[i] = 'z'; break;                                   /* one symbol */
        case 4: p[i] = (uint8_t)(r & 1 ? 'x' : 'y'); break;         /* two symbols */
        default: p[i] = (uint8_t)(i ? (p[i - 1] * 7 + r % 3) : 0);  /* context-heavy */
        }
    }
}

static int encode(int coder, const uint8_t *src, size_t n, uint8_t *dst, size_t cap,
                  size_t *len) {
    switch (coder) {
    case ANS: return vva_encode(src, n, dst, cap, len);
    case ANS4: return vva_encode4(src, n, dst, cap, len);
    case HUF: return vvh_encode(src, n, dst, cap, len);
    case HUF4: return vvh_encode4(src, n, dst, cap, len);
    default: return vva_encode_ctx(src, n, dst, cap, len);
    }
}

static int gen(const char *path) {
    static const size_t sizes[] = {1, 2, 3, 4, 5, 7, 8, 9, 31, 64, 255, 1000, 4096, 70001};
    FILE *f = fopen(path, "wb");
    if (!f) return 2;
    size_t records = 0;
    for (size_t s = 0; s < sizeof sizes / sizeof sizes[0]; s++) {
        for (int kind = 0; kind < 6; kind++) {
            size_t n = sizes[s];
            uint8_t *src = malloc(n);
            size_t cap = vva_bound(n) + vvh_bound(n);
            uint8_t *dst = malloc(cap);
            if (!src || !dst) return 2;
            fill(src, n, kind);
            for (int c = 0; c < CODERS; c++) {
                size_t len = 0;
                if (encode(c, src, n, dst, cap, &len) != 0 || len == 0) continue;
                uint8_t head[9] = {(uint8_t)c};
                for (int b = 0; b < 4; b++) {
                    head[1 + b] = (uint8_t)(n >> (8 * b));
                    head[5 + b] = (uint8_t)(len >> (8 * b));
                }
                fwrite(head, 1, 9, f);
                fwrite(dst, 1, len, f);
                records++;
            }
            free(src);
            free(dst);
        }
    }
    fclose(f);
    fprintf(stderr, "generated %zu encoded literal sections\n", records);
    return records ? 0 : 1;
}
#endif

static void report(const char *coder, size_t rec, const char *variant, int rc,
                   size_t consumed, const uint8_t *dst, size_t n) {
    if (rc == 0)
        printf("%s %zu %s OK %zu %016" PRIx64 "\n", coder, rec, variant, consumed,
               vv_xxh64(dst, n, 0));
    else
        printf("%s %zu %s ERR %d\n", coder, rec, variant, rc);
}

static void cases(int c, size_t rec, const uint8_t *blob, size_t len, size_t n) {
    size_t big = len + 64, consumed;
    uint8_t *src = malloc(big), *dst = malloc(n + 2);
    if (!src || !dst) exit(2);
    char variant[64];
    int rc;

#define RUN(name, s, l, cap, count) do { \
        consumed = (size_t)-1; \
        rc = decode(c, (s), (l), dst, (cap), (count), &consumed); \
        report(names[c], rec, (name), rc, consumed, dst, (count)); \
    } while (0)

    memcpy(src, blob, len);
    RUN("exact", src, len, n, n);
    memset(src + len, 0xA5, 64);
    RUN("trailing", src, big, n, n);
    RUN("cap-1", src, len, n - 1, n);
    if (n > 1) RUN("count-1", src, len, n, n - 1);
    RUN("count+1", src, big, n + 1, n + 1);
    RUN("zero", src, len, 0, 0);
    for (size_t cut = 1; cut <= 3 && cut <= len; cut++) {
        snprintf(variant, sizeof variant, "cut%zu", cut);
        RUN(variant, src, len - cut, n, n);
    }
    RUN("half", src, len / 2, n, n);
    for (int k = 0; k < 24; k++) {
        size_t at = (size_t)next() % len;
        uint8_t bit = (uint8_t)(1u << (next() % 8));
        memcpy(src, blob, len);
        src[at] ^= bit;
        snprintf(variant, sizeof variant, "flip%zu:%u", at, bit);
        RUN(variant, src, len, n, n);
    }
    memcpy(src, blob, len);

    if (c != CTX) {
        size_t size = c >= HUF ? vvh_decode_workspace_size() : vva_decode_workspace_size();
        size_t align = c >= HUF ? vvh_decode_workspace_alignment() : vva_decode_workspace_alignment();
        uint8_t *ws = malloc(size + 16);
        if (!ws) exit(2);
        printf("%s workspace %zu %zu\n", names[c], size, align);
#define WS(name, s, l, d, cap, count, w, wcap) do { \
            consumed = (size_t)-1; \
            rc = with_workspace(c, (s), (l), (d), (cap), (count), &consumed, (w), (wcap)); \
            report(names[c], rec, (name), rc, consumed, dst, (count)); \
        } while (0)
        WS("ws", src, len, dst, n, n, ws, size);
        WS("ws-trailing", src, big, dst, n, n, ws, size);
        WS("ws-null", src, len, dst, n, n, NULL, size);
        if (align > 1) WS("ws-misaligned", src, len, dst, n, n, ws + 1, size);
        WS("ws-short", src, len, dst, n, n, ws, size - 1);
        WS("ws-cap-1", src, len, dst, n - 1, n, ws, size);
        WS("ws-null-src", NULL, len, dst, n, n, ws, size);
        WS("ws-null-dst", src, len, NULL, n, n, ws, size);
        WS("ws-null-src-empty", NULL, 0, dst, n, n, ws, size);
        WS("ws-zero-null", NULL, 0, NULL, 0, 0, NULL, 0);
        consumed = 7;
        rc = with_workspace(c, src, len, dst, n, n, NULL, ws, size);
        printf("%s %zu ws-null-consumed %d %zu\n", names[c], rec, rc, consumed);
        free(ws);
    }
    free(src);
    free(dst);
}

static int run(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return 2;
    uint8_t head[9];
    size_t rec = 0;
    while (fread(head, 1, 9, f) == 9) {
        size_t n = 0, len = 0;
        for (int b = 0; b < 4; b++) {
            n |= (size_t)head[1 + b] << (8 * b);
            len |= (size_t)head[5 + b] << (8 * b);
        }
        uint8_t *blob = malloc(len);
        if (!blob || head[0] >= CODERS || fread(blob, 1, len, f) != len) return 2;
        cases(head[0], rec++, blob, len, n);
        free(blob);
    }
    fclose(f);
    return rec ? 0 : 1;
}

int main(int argc, char **argv) {
#ifdef VV_LITERAL_GEN
    if (argc == 3 && !strcmp(argv[1], "gen")) return gen(argv[2]);
#endif
    if (argc == 3 && !strcmp(argv[1], "run")) return run(argv[2]);
    fprintf(stderr, "usage: %s gen|run FILE\n", argv[0]);
    return 2;
}
