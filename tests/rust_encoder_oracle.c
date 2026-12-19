/* SPDX-License-Identifier: Apache-2.0
 *
 * Read cases "OPTIONS CAPACITY FILE [OUT]" from stdin, compress FILE with
 * vv_compress into a buffer of CAPACITY bytes and print one line per case:
 * "OK <length> <xxh64 of the frame>" or "ERR <code>", and write the frame
 * to OUT when given. tests/rust_encoder_check.rs prints the same format
 * for the Rust encoder.
 *
 * OPTIONS is a comma-separated list of m=MODE (0 fast, 1 balanced,
 * 2 extreme), w=WINDOW_LOG, c=CHECKSUM, f=FILTER (n, x, a or auto),
 * d=DEPTH, a=ACCEL, r=NO_REP, v=FORMAT_V2 and k=COMPAT_V246_5; omitted keys
 * keep vv_default_options except the mode, which defaults to fast.
 * s=SIZE compresses with vv_cstream_* in SIZE-byte chunks instead; n=1
 * then resets the stream and compresses FILE again into the same output,
 * with z=MODE and y=FORMAT_V2 replacing those options at the reset.
 * t=SIZE compresses with vv_compress_mt in SIZE-byte frames.
 *
 * Usage: rust_encoder_oracle < CASES
 */
#include "vaptvupt.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint8_t *read_file(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    size_t cap = 1 << 16, n = 0;
    uint8_t *buf = malloc(cap);
    while (buf) {
        n += fread(buf + n, 1, cap - n, f);
        if (n < cap) break;
        uint8_t *grown = realloc(buf, cap * 2);
        if (!grown) { free(buf); buf = NULL; break; }
        buf = grown;
        cap *= 2;
    }
    if (ferror(f)) { free(buf); buf = NULL; }
    fclose(f);
    *len = n;
    return buf;
}

typedef struct { size_t stream, mt; int again, mode, v2; } extra_t;

static int parse(char *spec, vv_options_t *o, extra_t *x) {
    vv_default_options(o);
    o->mode = VV_MODE_ULTRA_FAST;
    *x = (extra_t){0, 0, 0, -1, -1};
    for (char *kv = strtok(spec, ","); kv; kv = strtok(NULL, ",")) {
        char *v = strchr(kv, '=');
        if (!v) return -1;
        *v++ = 0;
        unsigned long n = strtoul(v, NULL, 10);
        if (!strcmp(kv, "m")) o->mode = (vv_mode_t)n;
        else if (!strcmp(kv, "w")) o->window_log = (uint8_t)n;
        else if (!strcmp(kv, "c")) o->checksum = (int)n;
        else if (!strcmp(kv, "d")) o->depth_override = (uint32_t)n;
        else if (!strcmp(kv, "a")) o->accel = (uint32_t)n;
        else if (!strcmp(kv, "r")) o->no_rep = (int)n;
        else if (!strcmp(kv, "v")) o->format_v2 = (int)n;
        else if (!strcmp(kv, "k")) o->compat_v246_5_decoder = (int)n;
        else if (!strcmp(kv, "s")) x->stream = n;
        else if (!strcmp(kv, "t")) x->mt = n;
        else if (!strcmp(kv, "n")) x->again = (int)n;
        else if (!strcmp(kv, "z")) x->mode = (int)n;
        else if (!strcmp(kv, "y")) x->v2 = (int)n;
        else if (!strcmp(kv, "f")) {
            o->filter_x86 = !strcmp(v, "x");
            o->filter_arm64 = !strcmp(v, "a");
            o->filter_auto = !strcmp(v, "auto");
        } else return -1;
    }
    return 0;
}

/* Compress src with a stream; returns the output length or an error. */
static int64_t stream(const uint8_t *src, size_t len, uint8_t *dst, size_t cap,
                      const vv_options_t *o, const extra_t *x) {
    vv_cstream_t *cs = vv_cstream_create(o);
    if (!cs) return VV_ERR_PARAM;
    vv_options_t next = *o;
    if (x->mode >= 0) next.mode = (vv_mode_t)x->mode;
    if (x->v2 >= 0) next.format_v2 = x->v2;
    int changed = x->mode >= 0 || x->v2 >= 0;
    size_t pos = 0;
    int64_t rc = 0;
    for (int pass = 0; pass <= x->again && rc == 0; pass++) {
        if (pass) rc = vv_cstream_reset(cs, changed ? &next : NULL);
        size_t p = 0;
        do {
            size_t n = len - p < x->stream ? len - p : x->stream, w = 0;
            if (rc == 0)
                rc = vv_cstream_compress_chunk(cs, src + p, n, dst + pos, cap - pos, &w,
                                               p + n >= len);
            pos += w;
            p += n;
        } while (rc == 0 && p < len);
    }
    vv_cstream_destroy(cs);
    return rc ? rc : (int64_t)pos;
}

int main(void) {
    char line[8192], spec[256], path[4096], out[4096];
    size_t capacity;
    while (fgets(line, sizeof line, stdin)) {
        vv_options_t o;
        extra_t x;
        int fields = sscanf(line, "%255s %zu %4095s %4095s", spec, &capacity, path, out);
        if (fields < 3 || parse(spec, &o, &x)) return 2;
        size_t len = 0;
        uint8_t *src = read_file(path, &len);
        uint8_t *dst = malloc(capacity ? capacity : 1);
        if (!src || !dst) { fprintf(stderr, "cannot read %s\n", path); return 2; }
        int64_t got = x.stream ? stream(src, len, dst, capacity, &o, &x)
                    : x.mt ? vv_compress_mt(src, len, dst, capacity, &o, 1, x.mt)
                    : vv_compress(src, len, dst, capacity, &o);
        if (got >= 0 && fields == 4) {
            FILE *f = fopen(out, "wb");
            if (!f || fwrite(dst, 1, (size_t)got, f) != (size_t)got || fclose(f)) return 2;
        }
        if (got >= 0)
            printf("OK %" PRId64 " %016" PRIx64 "\n", got, vv_xxh64(dst, (size_t)got, 0));
        else
            printf("ERR %" PRId64 "\n", got);
        free(src);
        free(dst);
    }
    return 0;
}
