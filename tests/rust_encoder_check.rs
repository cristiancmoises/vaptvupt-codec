// SPDX-License-Identifier: Apache-2.0
//! Compress the cases of tests/rust_encoder_oracle.c with the Rust encoder
//! and print the same line format.
//!
//! Usage: rust_encoder_check < CASES

use std::io::BufRead;
use std::process::ExitCode;
use vaptvupt_encoder::{compress, Filter, Mode, Options};

fn parse(spec: &str) -> Option<Options> {
    let mut o = Options {
        mode: Mode::Fast,
        ..Options::default()
    };
    for kv in spec.split(',') {
        let (key, value) = kv.split_once('=')?;
        let n = || value.parse::<u32>().ok();
        match key {
            "m" => {
                o.mode = match n()? {
                    0 => Mode::Fast,
                    1 => Mode::Balanced,
                    _ => Mode::Extreme,
                }
            }
            "w" => o.window_log = u8::try_from(n()?).ok()?,
            "c" => o.checksum = n()? != 0,
            "d" => o.depth = n()?,
            "a" => o.accel = n()?,
            "r" => o.no_rep = n()? != 0,
            "v" => o.format_v2 = n()? != 0,
            "k" => o.compat_v246_5 = n()? != 0,
            "f" => {
                o.filter = match value {
                    "x" => Filter::X86,
                    "a" => Filter::Arm64,
                    "auto" => Filter::Auto,
                    _ => Filter::None,
                }
            }
            _ => return None,
        }
    }
    Some(o)
}

fn main() -> ExitCode {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            return ExitCode::from(2);
        };
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (&[spec, capacity, path] | &[spec, capacity, path, _]) = &fields[..] else {
            return ExitCode::from(2);
        };
        let (Some(options), Ok(capacity)) = (parse(spec), capacity.parse::<usize>()) else {
            return ExitCode::from(2);
        };
        let Ok(src) = std::fs::read(path) else {
            eprintln!("cannot read {path}");
            return ExitCode::from(2);
        };
        let mut dst = vec![0u8; capacity];
        match compress(&src, &mut dst, &options) {
            Ok(n) => println!("OK {n} {:016x}", vaptvupt_xxh64::hash(&dst[..n], 0)),
            Err(err) => println!("ERR {}", err.c_code()),
        }
    }
    ExitCode::SUCCESS
}
