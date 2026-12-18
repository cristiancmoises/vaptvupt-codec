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
            let input = &data[start..start + len];
            let hash = vaptvupt_xxh64::hash(input, seed);
            let reference = expected.next().expect("missing C checksum").unwrap();
            assert_eq!(reference, format!("{len} {i} {hash:016x}"));
            let mut stream = vaptvupt_xxh64::Xxh64::new(seed);
            let split = (len % 65).min(len);
            stream.update(&input[..split]);
            let prefix = stream.digest();
            stream.update(&[]);
            assert_eq!(prefix, stream.digest());
            assert_eq!(prefix, vaptvupt_xxh64::hash(&input[..split], seed));
            for chunk in input[split..].chunks([31, 32, 33][i]) {
                stream.update(chunk);
            }
            assert_eq!(stream.digest(), hash, "stream length={len}, seed={seed}");
            cases += 1;
        }
    }
    assert!(expected.next().is_none(), "unexpected extra C checksum");
    println!("PASS: {cases} one-shot and incremental Rust checksums matched C");
}
