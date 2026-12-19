// SPDX-License-Identifier: Apache-2.0
//! Encode the cases of tests/rust_entropy_oracle.c with the Rust entropy
//! coders and print the same line format.
//!
//! Usage: rust_entropy_check < CASES

use std::io::BufRead;
use std::process::ExitCode;
use vaptvupt_encoder::entropy;

fn main() -> ExitCode {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            return ExitCode::from(2);
        };
        let fields: Vec<&str> = line.split_whitespace().collect();
        let &[kind, cap, path] = &fields[..] else {
            return ExitCode::from(2);
        };
        let (Ok(cap), Ok(src)) = (cap.parse::<usize>(), std::fs::read(path)) else {
            return ExitCode::from(2);
        };
        let mut dst = vec![0u8; cap];
        let result = match kind {
            "A" => entropy::ans(&src, &mut dst),
            "I" => entropy::ans4(&src, &mut dst),
            "H" => entropy::huffman(&src, &mut dst),
            "H4" => entropy::huffman4(&src, &mut dst),
            _ => {
                let parts: Vec<&str> = kind.split(':').collect();
                let &[tag @ ("S" | "T"), off, compat] = &parts[..] else {
                    return ExitCode::from(2);
                };
                let Ok(off) = off.parse() else {
                    return ExitCode::from(2);
                };
                entropy::sequences(&src, &mut dst, off, tag == "T", compat == "1")
            }
        };
        match result {
            Ok(n) => println!("OK {n} {:016x}", vaptvupt_xxh64::hash(&dst[..n], 0)),
            Err(_) => println!("ERR"),
        }
    }
    ExitCode::SUCCESS
}
