/* SPDX-License-Identifier: Apache-2.0
 *
 * Read cases "KIND CAPACITY FILE" from stdin, encode FILE with one C
 * entropy coder into a buffer of CAPACITY bytes and print "OK <length>
 * <xxh64 of the output>" or "ERR". tests/rust_entropy_check.rs prints the
 * same format for the Rust coders.
 *
 * KIND is A (vva_encode), I (vva_encode4), H (vvh_encode), H4
 * (vvh_encode4), or S:OFF:COMPAT / T:OFF:COMPAT for
 * vva_encode_sequences_compat / vva_encode_sequences_v2_compat with
 * OFF-byte offsets on a plain token stream.
 *
 * Usage: rust_entropy_oracle < CASES
 */
#include "vaptvupt.h"
#include "vv_ans.h"
#include "vv_huffman.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint8_t *read_file(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *buf = malloc(n > 0 ? (size_t)n : 1);
    if (buf && n > 0 && fread(buf, 1, (size_t)n, f) != (size_t)n) { free(buf); buf = NULL; }
    fclose(f);
    *len = n > 0 ? (size_t)n : 0;
    return buf;
}

int main(void) {
    char line[8192], kind[64], path[4096];
    size_t cap;
    while (fgets(line, sizeof line, stdin)) {
        if (sscanf(line, "%63s %zu %4095s", kind, &cap, path) != 3) return 2;
        size_t len = 0, out = 0;
        uint8_t *src = read_file(path, &len);
        uint8_t *dst = malloc(cap ? cap : 1);
        if (!src || !dst) { fprintf(stderr, "cannot read %s\n", path); return 2; }
        int ok;
        int off = 0, compat = 0;
        if (!strcmp(kind, "A")) ok = vva_encode(src, len, dst, cap, &out) == VVA_OK;
        else if (!strcmp(kind, "I")) ok = vva_encode4(src, len, dst, cap, &out) == VVA_OK;
        else if (!strcmp(kind, "H")) ok = vvh_encode(src, len, dst, cap, &out) == VVH_OK;
        else if (!strcmp(kind, "H4")) ok = vvh_encode4(src, len, dst, cap, &out) == VVH_OK;
        else if (sscanf(kind + 1, ":%d:%d", &off, &compat) == 2 && kind[0] == 'S')
            ok = vva_encode_sequences_compat(src, len, dst, cap, &out, off, compat) == VVA_OK;
        else if (sscanf(kind + 1, ":%d:%d", &off, &compat) == 2 && kind[0] == 'T')
            ok = vva_encode_sequences_v2_compat(src, len, dst, cap, &out, off, compat) == VVA_OK;
        else return 2;
        if (ok) printf("OK %zu %016" PRIx64 "\n", out, vv_xxh64(dst, out, 0));
        else printf("ERR\n");
        free(src);
        free(dst);
    }
    return 0;
}
