/* SPDX-License-Identifier: Apache-2.0
 *
 * Decode each named file with vv_decompress_flags into a buffer of CAPACITY
 * bytes and print one line per file: "OK <length> <xxh64>" or "ERR <code>".
 * tests/rust_decoder_check.rs prints the same format for the Rust decoder.
 *
 * With --stream SPEC, each file is fed to vv_dstream_decompress_chunk in
 * chunks whose sizes cycle through the comma-separated SPEC, until a call
 * returns non-zero or the input runs out, and then once more with no input.
 * The line is "OK <written> <xxh64>", "MORE <written>" or "ERR <code>" for
 * the last fed call, then "log=<hash of every call's rc and written>" and
 * "then=<rc>/<written>" for the extra call.
 *
 * Usage: rust_decoder_oracle CAPACITY [--skip-checksum | --stream SPEC] FILE...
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

static uint64_t mix(uint64_t h, int64_t rc, size_t written) {
    h = (h ^ (uint64_t)(rc + 16)) * 1099511628211u;
    return (h ^ (uint64_t)written) * 1099511628211u;
}

static void stream(const uint8_t *src, size_t len, uint8_t *dst, size_t capacity,
                   const size_t *sizes, int nsizes) {
    vv_dstream_t *ds = vv_dstream_create();
    if (!ds) exit(2);
    uint64_t log = 14695981039346656037u;
    int rc = 0;
    size_t pos = 0, consumed = 0, written = 0;
    for (int i = 0; rc == 0 && pos < len; i++) {
        size_t n = sizes[i % nsizes];
        if (n > len - pos) n = len - pos;
        rc = vv_dstream_decompress_chunk(ds, src + pos, n, dst, capacity, &consumed, &written);
        log = mix(log, rc, written);
        pos += n;
    }
    if (rc == 1)
        printf("OK %zu %016" PRIx64, written, vv_xxh64(dst, written, 0));
    else if (rc == 0)
        printf("MORE %zu", written);
    else
        printf("ERR %d", rc);
    size_t again = 0;
    int rc2 = vv_dstream_decompress_chunk(ds, NULL, 0, dst, capacity, &consumed, &again);
    printf(" log=%016" PRIx64 " then=%d/%zu\n", log, rc2, again);
    vv_dstream_destroy(ds);
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    size_t capacity = strtoull(argv[1], NULL, 10);
    uint32_t flags = VV_DECOMPRESS_DEFAULT;
    int first = 2, nsizes = 0;
    size_t sizes[64];
    if (argc > 2 && strcmp(argv[2], "--skip-checksum") == 0) {
        flags |= VV_DECOMPRESS_SKIP_CHECKSUM;
        first = 3;
    } else if (argc > 3 && strcmp(argv[2], "--stream") == 0) {
        for (char *p = argv[3]; *p && nsizes < 64; p += *p == ',') {
            sizes[nsizes] = strtoull(p, &p, 10);
            if (sizes[nsizes++] == 0) return 2;
        }
        first = 4;
    }
    uint8_t *dst = malloc(capacity ? capacity : 1);
    if (!dst) return 2;
    for (int i = first; i < argc; i++) {
        size_t len = 0;
        uint8_t *src = read_file(argv[i], &len);
        if (!src) { fprintf(stderr, "cannot read %s\n", argv[i]); return 2; }
        if (nsizes) {
            stream(src, len, dst, capacity, sizes, nsizes);
            free(src);
            continue;
        }
        int64_t got = vv_decompress_flags(src, len, dst, capacity, flags);
        if (got >= 0)
            printf("OK %" PRId64 " %016" PRIx64 "\n", got, vv_xxh64(dst, (size_t)got, 0));
        else
            printf("ERR %" PRId64 "\n", got);
        free(src);
    }
    free(dst);
    return 0;
}
