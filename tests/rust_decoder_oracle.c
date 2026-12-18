/* SPDX-License-Identifier: Apache-2.0
 *
 * Decode each named file with vv_decompress_flags into a buffer of CAPACITY
 * bytes and print one line per file: "OK <length> <xxh64>" or "ERR <code>".
 * tests/rust_decoder_check.rs prints the same format for the Rust decoder.
 *
 * Usage: rust_decoder_oracle CAPACITY [--skip-checksum] FILE...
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

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    size_t capacity = strtoull(argv[1], NULL, 10);
    uint32_t flags = VV_DECOMPRESS_DEFAULT;
    int first = 2;
    if (argc > 2 && strcmp(argv[2], "--skip-checksum") == 0) {
        flags |= VV_DECOMPRESS_SKIP_CHECKSUM;
        first = 3;
    }
    uint8_t *dst = malloc(capacity ? capacity : 1);
    if (!dst) return 2;
    for (int i = first; i < argc; i++) {
        size_t len = 0;
        uint8_t *src = read_file(argv[i], &len);
        if (!src) { fprintf(stderr, "cannot read %s\n", argv[i]); return 2; }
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
