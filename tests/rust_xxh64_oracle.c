/* SPDX-License-Identifier: Apache-2.0 */
/* Build-only oracle: compares Rust output with the repository C checksum. */
#include "vaptvupt.h"

#include <inttypes.h>
#include <stdio.h>

int main(void)
{
    static const uint64_t seeds[] = {
        UINT64_C(0), UINT64_C(1), UINT64_C(0x9e3779b185ebca87)
    };
    static uint8_t data[65536 + 7];
    for (size_t i = 0; i < sizeof(data); ++i)
        data[i] = (uint8_t)(i * 37u + 11u);

    static const size_t page_limits[] = {4097, 16383, 16384, 65535, 65536};
    for (size_t i = 0; i < 4097 + sizeof(page_limits) / sizeof(page_limits[0]); ++i) {
        size_t len = i < 4097 ? i : page_limits[i - 4097];
        for (size_t seed = 0; seed < sizeof(seeds) / sizeof(seeds[0]); ++seed) {
            printf("%zu %zu %016" PRIx64 "\n", len, seed,
                   vv_xxh64(data + (len % 8), len, seeds[seed]));
        }
    }
    return 0;
}
