/* SPDX-License-Identifier: Apache-2.0
 * Linux linker wrappers inject deterministic pthread startup failures.
 */
#include "vaptvupt.h"
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int __real_pthread_create(pthread_t *, const pthread_attr_t *,
                          void *(*)(void *), void *);
int __real_pthread_join(pthread_t, void **);
int __real_pthread_mutex_init(pthread_mutex_t *, const pthread_mutexattr_t *);
int __real_pthread_mutex_destroy(pthread_mutex_t *);

static int fail_after, fail_mutex;
static unsigned created, attempts, joined, invalid_join, destroys;
static pthread_t workers[3];
static int live[3];

int __wrap_pthread_create(pthread_t *thread, const pthread_attr_t *attr,
                          void *(*start)(void *), void *arg) {
    attempts++;
    if (fail_after >= 0 && created == (unsigned)fail_after) return EAGAIN;
    int rc = __real_pthread_create(thread, attr, start, arg);
    if (!rc) {
        if (created >= 3) abort();
        workers[created] = *thread;
        live[created++] = 1;
    }
    return rc;
}

int __wrap_pthread_join(pthread_t thread, void **result) {
    for (unsigned i = 0; i < created; i++) {
        if (live[i] && pthread_equal(thread, workers[i])) {
            int rc = __real_pthread_join(thread, result);
            if (!rc) { live[i] = 0; joined++; }
            return rc;
        }
    }
    invalid_join++;
    return ESRCH;
}

int __wrap_pthread_mutex_init(pthread_mutex_t *mutex,
                              const pthread_mutexattr_t *attr) {
    return fail_mutex ? EAGAIN : __real_pthread_mutex_init(mutex, attr);
}

int __wrap_pthread_mutex_destroy(pthread_mutex_t *mutex) {
    destroys++;
    return __real_pthread_mutex_destroy(mutex);
}

int main(void) {
    const size_t chunk = VV_MAX_BLOCK_SIZE, n = 2 * chunk + 1;
    const size_t cap = 3 * vv_compress_bound(chunk);
    uint8_t *src = malloc(n), *reference = malloc(cap);
    uint8_t *encoded = malloc(cap), *decoded = malloc(n);
    if (!src || !reference || !encoded || !decoded) return 2;
    for (size_t i = 0; i < n; i++) src[i] = (uint8_t)(i % 251);
    vv_options_t opts;
    vv_default_options(&opts);
    opts.mode = VV_MODE_ULTRA_FAST;
    opts.window_log = 10;
    size_t expected = 0;
    for (size_t off = 0; off < n; off += chunk) {
        size_t len = n - off < chunk ? n - off : chunk;
        int64_t z = vv_compress(src + off, len, reference + expected,
                                cap - expected, &opts);
        if (z <= 0) return 2;
        expected += (size_t)z;
    }
    unsigned failures = 0;
    /* -1: all three start; 0/1/2: fail after that many starts;
     * 3: mutex initialization fails, so no pthread operation is valid. */
    for (int scenario = -1; scenario <= 3; scenario++) {
        for (int bad_options = 0; bad_options <= 1; bad_options++) {
            fail_after = scenario;
            fail_mutex = scenario == 3;
            created = attempts = joined = invalid_join = destroys = 0;
            memset(live, 0, sizeof(live));
            opts.mode = bad_options ? (vv_mode_t)99 : VV_MODE_ULTRA_FAST;
            int64_t z = vv_compress_mt(src, n, encoded, cap, &opts, 3, chunk);
            unsigned starts = scenario < 0 ? 3u : scenario == 3 ? 0u : (unsigned)scenario;
            unsigned calls = scenario < 0 ? 3u : scenario == 3 ? 0u : starts + 1;
            int ok = created == starts && attempts == calls && joined == starts &&
                     invalid_join == 0 && destroys == (unsigned)!fail_mutex;
            if (bad_options) {
                ok &= z == VV_ERR_PARAM;
            } else {
                ok &= z == (int64_t)expected;
                if (z == (int64_t)expected) {
                    ok &= memcmp(encoded, reference, expected) == 0;
                    int64_t d = vv_decompress(encoded, (size_t)z, decoded, n);
                    ok &= d == (int64_t)n;
                    if (d == (int64_t)n) ok &= memcmp(src, decoded, n) == 0;
                }
            }
            if (!ok) {
                fprintf(stderr, "FAIL scenario=%d bad_options=%d result=%lld starts=%u joins=%u invalid=%u\n",
                        scenario, bad_options, (long long)z, created, joined, invalid_join);
                failures++;
            }
        }
    }
    free(src); free(reference); free(encoded); free(decoded);
    printf("pthread startup fallback: 10 cases, %u failures\n", failures);
    return failures != 0;
}
