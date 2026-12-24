/* SPDX-License-Identifier: Apache-2.0
 *
 * Steady-state throughput through the public C API, for comparing codec
 * backends: link it once with the C sources and once with the Rust C ABI
 * (build/rust/libvaptvupt_c_api.a). bench/compare_backends.py does both.
 *
 *   bench_backends FILE MODE [MIN_MS]
 *
 * MODE is fast, balanced or extreme. Each phase repeats calls until a batch
 * lasts MIN_MS (default 500) milliseconds and reports the best of five
 * batches. Output buffers are allocated once, outside the timing. Prints
 * one JSON object; the decoded bytes are checked against the input.
 */
#include "vaptvupt.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s FILE fast|balanced|extreme [MIN_MS]\n", argv[0]);
        return 2;
    }
    FILE *f = fopen(argv[1], "rb");
    if (!f) return 2;
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *src = malloc((size_t)n);
    if (!src || fread(src, 1, (size_t)n, f) != (size_t)n) return 2;
    fclose(f);
    vv_options_t o;
    vv_default_options(&o);
    if (!strcmp(argv[2], "fast")) o.mode = VV_MODE_ULTRA_FAST;
    else if (!strcmp(argv[2], "balanced")) o.mode = VV_MODE_BALANCED;
    else if (!strcmp(argv[2], "extreme")) o.mode = VV_MODE_EXTREME;
    else return 2;
    double min_s = (argc > 3 ? atof(argv[3]) : 500.0) / 1000.0;
    size_t cap = vv_compress_bound((size_t)n);
    uint8_t *frame = malloc(cap), *out = malloc((size_t)n + 64);
    if (!frame || !out) return 2;

    int64_t len = 0;
    double enc = 1e30, dec = 1e30;
    for (int batch = 0; batch < 5; batch++) {
        long calls = 0;
        double t0 = now(), t;
        do {
            len = vv_compress(src, (size_t)n, frame, cap, &o);
            if (len <= 0) return 3;
            calls++;
        } while ((t = now() - t0) < min_s);
        if (t / calls < enc) enc = t / calls;
    }
    for (int batch = 0; batch < 5; batch++) {
        long calls = 0;
        double t0 = now(), t;
        do {
            if (vv_decompress(frame, (size_t)len, out, (size_t)n) != n) return 4;
            calls++;
        } while ((t = now() - t0) < min_s);
        if (t / calls < dec) dec = t / calls;
    }
    if (memcmp(src, out, (size_t)n) != 0) return 5;
    const char *name = strrchr(argv[1], '/');
    printf("{\"file\": \"%s\", \"mode\": \"%s\", \"bytes\": %ld, \"compressed\": %lld, "
           "\"encode_mib_s\": %.2f, \"decode_mib_s\": %.2f}\n",
           name ? name + 1 : argv[1], argv[2], n, (long long)len,
           (double)n / enc / 1048576.0, (double)n / dec / 1048576.0);
    return 0;
}
