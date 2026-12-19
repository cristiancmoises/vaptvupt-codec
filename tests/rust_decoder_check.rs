// SPDX-License-Identifier: Apache-2.0
//! Decode each named file with the Rust decoder and print the line format of
//! tests/rust_decoder_oracle.c, including its --stream mode.
//!
//! Usage: rust_decoder_check CAPACITY [--skip-checksum | --stream SPEC] FILE...

use std::process::ExitCode;
use vaptvupt_decoder::{decompress_with, Options, StreamDecoder};

fn mix(h: u64, rc: i64, written: usize) -> u64 {
    const PRIME: u64 = 1_099_511_628_211;
    let h = (h ^ (rc + 16) as u64).wrapping_mul(PRIME);
    (h ^ written as u64).wrapping_mul(PRIME)
}

/// The C return code and cumulative output of one streaming call.
fn call(d: &mut StreamDecoder, src: &[u8], dst: &mut [u8]) -> (i64, usize) {
    match d.decompress_chunk(src, dst) {
        Ok(p) => (i64::from(p.finished), p.written),
        Err(err) => (i64::from(err.c_code()), 0),
    }
}

fn stream(src: &[u8], dst: &mut [u8], sizes: &[usize]) {
    let mut d = StreamDecoder::new();
    let mut log = 14_695_981_039_346_656_037u64;
    let (mut rc, mut written, mut pos) = (0, 0, 0);
    for &size in sizes.iter().cycle() {
        if rc != 0 || pos >= src.len() {
            break;
        }
        let n = size.min(src.len() - pos);
        (rc, written) = call(&mut d, &src[pos..pos + n], dst);
        log = mix(log, rc, written);
        pos += n;
    }
    match rc {
        1 => print!(
            "OK {written} {:016x}",
            vaptvupt_xxh64::hash(&dst[..written], 0)
        ),
        0 => print!("MORE {written}"),
        _ => print!("ERR {rc}"),
    }
    let (rc2, again) = call(&mut d, &[], dst);
    println!(" log={log:016x} then={rc2}/{again}");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(capacity) = args.first().and_then(|c| c.parse::<usize>().ok()) else {
        return ExitCode::from(2);
    };
    let mode = args.get(1).map(String::as_str);
    let skip_checksum = mode == Some("--skip-checksum");
    let mut sizes = Vec::new();
    let mut first = if skip_checksum { 2 } else { 1 };
    if mode == Some("--stream") {
        let Some(spec) = args.get(2) else {
            return ExitCode::from(2);
        };
        for part in spec.split(',') {
            match part.parse::<usize>() {
                Ok(n) if n > 0 => sizes.push(n),
                _ => return ExitCode::from(2),
            }
        }
        first = 3;
    }
    let options = Options { skip_checksum };
    let mut dst = vec![0u8; capacity];
    for path in &args[first..] {
        let src = match std::fs::read(path) {
            Ok(src) => src,
            Err(err) => {
                eprintln!("cannot read {path}: {err}");
                return ExitCode::from(2);
            }
        };
        if !sizes.is_empty() {
            stream(&src, &mut dst, &sizes);
            continue;
        }
        match decompress_with(&src, &mut dst, options) {
            Ok(n) => println!("OK {n} {:016x}", vaptvupt_xxh64::hash(&dst[..n], 0)),
            Err(err) => println!("ERR {}", err.c_code()),
        }
    }
    ExitCode::SUCCESS
}
