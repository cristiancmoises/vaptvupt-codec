// SPDX-License-Identifier: Apache-2.0
use std::io::{self, BufRead};

fn main() {
    let data: Vec<u8> = (0..65543)
        .map(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
        .collect();
    let mut expected = io::stdin().lock().lines();
    let mut cases = 0;
    for len in (0..=4096).chain([4097, 16383, 16384, 65535, 65536]) {
        let start = len % 8;
        for (i, seed) in [0, 1, 0x9e37_79b1_85eb_ca87].into_iter().enumerate() {
            let hash = vaptvupt_xxh64::hash(&data[start..start + len], seed);
            let reference = expected.next().expect("missing C checksum").unwrap();
            assert_eq!(reference, format!("{len} {i} {hash:016x}"));
            cases += 1;
        }
    }
    assert!(expected.next().is_none(), "unexpected extra C checksum");
    println!("PASS: {cases} Rust/C checksum comparisons");
}
