// SPDX-License-Identifier: Apache-2.0
//! Decode each named file with the Rust decoder and print the line format of
//! tests/rust_decoder_oracle.c, or "UNSUPPORTED <tag>" for an entropy block
//! this decoder stage does not handle yet.
//!
//! Usage: rust_decoder_check CAPACITY [--skip-checksum] FILE...

use std::process::ExitCode;
use vaptvupt_decoder::{decompress_with, Error, Options};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(capacity) = args.first().and_then(|c| c.parse::<usize>().ok()) else {
        return ExitCode::from(2);
    };
    let skip_checksum = args.get(1).is_some_and(|a| a == "--skip-checksum");
    let files = &args[if skip_checksum { 2 } else { 1 }..];
    let options = Options { skip_checksum };
    let mut dst = vec![0u8; capacity];
    for path in files {
        let src = match std::fs::read(path) {
            Ok(src) => src,
            Err(err) => {
                eprintln!("cannot read {path}: {err}");
                return ExitCode::from(2);
            }
        };
        match decompress_with(&src, &mut dst, options) {
            Ok(n) => println!("OK {n} {:016x}", vaptvupt_xxh64::hash(&dst[..n], 0)),
            Err(Error::Unsupported(tag)) => println!("UNSUPPORTED {}", char::from(tag)),
            Err(err) => println!("ERR {}", err.c_code().unwrap_or(0)),
        }
    }
    ExitCode::SUCCESS
}
