/* SPDX-License-Identifier: Apache-2.0
 *
 * Rewrite the literal section of every SEQ ('S') and SEQ_V2 ('T') block
 * in a frame stream to literal format FMT (0 raw, 1 tANS4, 2 tANS, 3 Huffman,
 * 4 Huffman4) with the C library's own literal coders. The decoded content
 * is unchanged, so frame checksums stay valid. A block whose literals the
 * chosen coder cannot represent keeps its original section. Prints the
 * number of rewritten blocks; exits 1 on malformed input.
 *
 * Usage: rust_decoder_relit FMT IN OUT
 */
#include "vaptvupt.h"
#include "vv_ans.h"
#include "vv_huffman.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static size_t le(const uint8_t *p, int n) {
    size_t v = 0;
    for (int i = n - 1; i >= 0; i--) v = v << 8 | p[i];
    return v;
}

static void put_le(uint8_t *p, size_t v, int n) {
    for (int i = 0; i < n; i++) p[i] = (uint8_t)(v >> (8 * i));
}

static int decode_literals(int fmt, const uint8_t *src, size_t len, uint8_t *out, size_t n) {
    size_t used = 0;
    switch (fmt) {
    case 0: if (len < n) return -1; memcpy(out, src, n); return 0;
    case 1: return vva_decode4(src, len, out, n, n, &used) == VVA_OK ? 0 : -1;
    case 2: return vva_decode(src, len, out, n, n, &used) == VVA_OK ? 0 : -1;
    case 3: return vvh_decode(src, len, out, n, n, &used) == VVH_OK ? 0 : -1;
    case 4: return vvh_decode4(src, len, out, n, n, &used) == VVH_OK ? 0 : -1;
    }
    return -1;
}

static int encode_literals(int fmt, const uint8_t *lits, size_t n, uint8_t *dst, size_t cap, size_t *len) {
    switch (fmt) {
    case 0: if (cap < n) return -1; memcpy(dst, lits, n); *len = n; return 0;
    case 1: return vva_encode4(lits, n, dst, cap, len) == VVA_OK ? 0 : -1;
    case 2: return vva_encode(lits, n, dst, cap, len) == VVA_OK ? 0 : -1;
    case 3: return vvh_encode(lits, n, dst, cap, len) == VVH_OK ? 0 : -1;
    case 4: return vvh_encode4(lits, n, dst, cap, len) == VVH_OK ? 0 : -1;
    }
    return -1;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    int target = atoi(argv[1]);
    FILE *f = fopen(argv[2], "rb");
    if (!f) return 2;
    fseek(f, 0, SEEK_END);
    size_t n = (size_t)ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *in = malloc(n ? n : 1);
    if (!in || fread(in, 1, n, f) != n) return 2;
    fclose(f);
    size_t cap = 2 * n + (1u << 22);
    uint8_t *out = malloc(cap), *lits = malloc(1u << 21), *enc = malloc(1u << 22);
    if (!out || !lits || !enc) return 2;

    size_t ip = 0, op = 0;
    int rewritten = 0;
#define NEED(k) do { if (n - ip < (size_t)(k)) return 1; } while (0)
    while (ip < n) {
        NEED(16);
        int checksum = in[ip + 5] & 1;
        memcpy(out + op, in + ip, 16); ip += 16; op += 16;
        for (;;) {
            NEED(4);
            uint32_t packed = (uint32_t)le(in + ip, 4);
            int type = packed & 3;
            size_t size = (packed >> 3) & 0x1FFFFF, body = 0;
            if (type == 0) body = size;
            else if (type == 2) body = 1;
            else { NEED(7); body = 3 + le(in + ip + 4, 3); }
            NEED(4 + body);
            const uint8_t *b = in + ip + 7;
            size_t csz = body >= 3 ? body - 3 : 0;
            int seq = type == 3 && csz >= 10 && (b[0] == 'S' || b[0] == 'T');
            size_t total = seq ? le(b + 1, 4) : 0, elen = seq ? le(b + 6, 4) : 0;
            size_t written = 0;
            if (seq && total > 0 && total <= (1u << 21) && 10 + elen <= csz &&
                decode_literals(b[5], b + 10, elen, lits, total) == 0 &&
                encode_literals(target, lits, total, enc, 1u << 22, &written) == 0) {
                size_t new_csz = csz - elen + written;
                memcpy(out + op, in + ip, 4);
                put_le(out + op + 4, new_csz, 3);
                memcpy(out + op + 7, b, 5);
                out[op + 7 + 5] = (uint8_t)target;
                put_le(out + op + 7 + 6, written, 4);
                memcpy(out + op + 7 + 10, enc, written);
                memcpy(out + op + 7 + 10 + written, b + 10 + elen, csz - 10 - elen);
                op += 7 + new_csz;
                rewritten++;
            } else {
                memcpy(out + op, in + ip, 4 + body);
                op += 4 + body;
            }
            ip += 4 + body;
            if (packed & 4) break;
        }
        if (checksum) { NEED(12); memcpy(out + op, in + ip, 12); ip += 12; op += 12; }
    }
    f = fopen(argv[3], "wb");
    if (!f || fwrite(out, 1, op, f) != op || fclose(f) != 0) return 2;
    printf("%d\n", rewritten);
    return 0;
}
