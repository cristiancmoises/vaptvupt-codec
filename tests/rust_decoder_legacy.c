/* SPDX-License-Identifier: Apache-2.0
 *
 * Convert COMPRESSED blocks of a frame stream into legacy ENTROPY blocks
 * with tag TAG ('H' Huffman, 'A' tANS, 'I' 4-way tANS, 'C' order-1 context
 * tANS), coding the literals with the C library's own coders and keeping
 * the token stream without literal bytes. Current encoders no longer emit
 * these tags; the decoded content is unchanged, so frame checksums stay
 * valid. Blocks whose literals exceed the 16-bit fields, or that a coder
 * cannot shrink, are copied unchanged. Prints the number of converted
 * blocks; exits 1 on malformed input.
 *
 * Usage: rust_decoder_legacy TAG IN OUT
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

/* Split a token stream into literal bytes and stripped tokens. */
static int strip(const uint8_t *ip, size_t len, int off_bytes,
                 uint8_t *lits, size_t *nlits, uint8_t *tok, size_t *ntok) {
    size_t i = 0, l = 0, t = 0;
    while (i < len) {
        uint8_t token = ip[i];
        tok[t++] = ip[i++];
        size_t ll = token >> 4;
        if (ll == 15) {
            for (;;) {
                if (i >= len) return -1;
                uint8_t b = ip[i];
                tok[t++] = ip[i++];
                ll += b;
                if (b < 255) break;
            }
        }
        if (ll > len - i) return -1;
        memcpy(lits + l, ip + i, ll);
        l += ll;
        i += ll;
        if (i >= len) break;
        if ((size_t)off_bytes > len - i) return -1;
        memcpy(tok + t, ip + i, (size_t)off_bytes);
        t += (size_t)off_bytes;
        i += (size_t)off_bytes;
        if ((token & 15) == 15) {
            for (;;) {
                if (i >= len) return -1;
                uint8_t b = ip[i];
                tok[t++] = ip[i++];
                if (b < 255) break;
            }
        }
    }
    *nlits = l;
    *ntok = t;
    return 0;
}

static int encode(int tag, const uint8_t *lits, size_t n, uint8_t *dst, size_t cap, size_t *len) {
    switch (tag) {
    case 'H': return vvh_encode(lits, n, dst, cap, len) == VVH_OK ? 0 : -1;
    case 'A': return vva_encode(lits, n, dst, cap, len) == VVA_OK ? 0 : -1;
    case 'I': return vva_encode4(lits, n, dst, cap, len) == VVA_OK ? 0 : -1;
    case 'C': return vva_encode_ctx(lits, n, dst, cap, len) == VVA_OK ? 0 : -1;
    }
    return -1;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    int tag = argv[1][0];
    FILE *f = fopen(argv[2], "rb");
    if (!f) return 2;
    fseek(f, 0, SEEK_END);
    size_t n = (size_t)ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *in = malloc(n ? n : 1);
    if (!in || fread(in, 1, n, f) != n) return 2;
    fclose(f);
    size_t big = 1u << 24;
    uint8_t *out = malloc(2 * n + big), *lits = malloc(big), *tok = malloc(big), *enc = malloc(big);
    if (!out || !lits || !tok || !enc) return 2;

    size_t ip = 0, op = 0;
    int converted = 0;
#define NEED(k) do { if (n - ip < (size_t)(k)) return 1; } while (0)
    while (ip < n) {
        NEED(16);
        int checksum = in[ip + 5] & 1;
        int off_bytes = in[ip + 7] > 16 ? 3 : 2;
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
            size_t nlits = 0, ntok = 0, elen = 0;
            if (type == 1 && strip(in + ip + 7, body - 3, off_bytes, lits, &nlits, tok, &ntok) == 0 &&
                nlits > 0 && nlits <= 0xFFFF &&
                encode(tag, lits, nlits, enc, 0xFFFF, &elen) == 0 && elen <= 0xFFFF) {
                size_t csz = 1 + 4 + elen + ntok;
                put_le(out + op, (packed & ~3u) | 3u, 4);
                put_le(out + op + 4, csz, 3);
                out[op + 7] = (uint8_t)tag;
                put_le(out + op + 8, nlits, 2);
                put_le(out + op + 10, elen, 2);
                memcpy(out + op + 12, enc, elen);
                memcpy(out + op + 12 + elen, tok, ntok);
                op += 7 + csz;
                converted++;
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
    printf("%d\n", converted);
    return 0;
}
