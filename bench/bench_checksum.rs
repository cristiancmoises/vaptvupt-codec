// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Cristian Cezar Moisés
use std::hint::black_box;
use std::time::Instant;

extern "C" {
    fn vv_xxh64(data: *const u8, len: usize, seed: u64) -> u64;
}

fn c_hash(input: &[u8], seed: u64) -> u64 {
    // SAFETY: the C function reads the slice for this call and retains no pointer.
    unsafe { vv_xxh64(input.as_ptr(), input.len(), seed) }
}

type Hash = fn(&[u8], u64) -> u64;

fn measure(hash: Hash, input: &[u8], calls: usize) -> u128 {
    let hash = black_box(hash);
    let start = Instant::now();
    for _ in 0..calls {
        black_box(hash(black_box(input), 0));
    }
    start.elapsed().as_nanos()
}

fn main() {
    let mut state = 0xd391_27a5u32;
    let data: Vec<u8> = (0..65537)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect();
    let methods: [(&str, Hash); 2] = [("c", c_hash), ("rust", vaptvupt_xxh64::hash)];
    println!("bytes,batch,implementation,calls,elapsed_ns");
    for size in [32, 256, 4096, 16384, 65536] {
        let input = &data[1..=size];
        assert_eq!(c_hash(input, 0), vaptvupt_xxh64::hash(input, 0));
        let calls = 1024 * 1024 / size;
        for (_, hash) in methods {
            measure(hash, input, calls);
        }
        for batch in 0..32 {
            for step in 0..2 {
                let (name, hash) = methods[(batch + step) % 2];
                let elapsed = measure(hash, input, calls);
                println!("{size},{batch},{name},{calls},{elapsed}");
            }
        }
    }
}
