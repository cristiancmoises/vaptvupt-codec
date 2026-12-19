// SPDX-License-Identifier: Apache-2.0
//! Compress the cases of tests/rust_encoder_oracle.c with the Rust encoder
//! and print the same line format.
//!
//! Usage: rust_encoder_check < CASES

use std::io::BufRead;
use std::process::ExitCode;
use vaptvupt_encoder::{compress, compress_chunked, Error, Filter, Mode, Options, StreamEncoder};

#[derive(Default)]
struct Extra {
    stream: usize,
    mt: usize,
    again: bool,
    mode: Option<Mode>,
    v2: Option<bool>,
}

fn mode(n: u32) -> Mode {
    match n {
        0 => Mode::Fast,
        1 => Mode::Balanced,
        _ => Mode::Extreme,
    }
}

fn stream(src: &[u8], dst: &mut [u8], o: &Options, x: &Extra) -> Result<usize, Error> {
    let mut enc = StreamEncoder::new(o)?;
    let mut next = *o;
    next.mode = x.mode.unwrap_or(o.mode);
    next.format_v2 = x.v2.unwrap_or(o.format_v2);
    let changed = x.mode.is_some() || x.v2.is_some();
    let mut pos = 0;
    for pass in 0..=usize::from(x.again) {
        if pass > 0 {
            enc.reset(changed.then_some(&next))?;
        }
        let mut p = 0;
        loop {
            let n = (src.len() - p).min(x.stream);
            pos += enc.compress_chunk(&src[p..p + n], &mut dst[pos..], p + n >= src.len())?;
            p += n;
            if p >= src.len() {
                break;
            }
        }
    }
    Ok(pos)
}

fn parse(spec: &str, x: &mut Extra) -> Option<Options> {
    let mut o = Options {
        mode: Mode::Fast,
        ..Options::default()
    };
    for kv in spec.split(',') {
        let (key, value) = kv.split_once('=')?;
        let n = || value.parse::<u32>().ok();
        match key {
            "m" => o.mode = mode(n()?),
            "s" => x.stream = n()? as usize,
            "t" => x.mt = n()? as usize,
            "n" => x.again = n()? != 0,
            "z" => x.mode = Some(mode(n()?)),
            "y" => x.v2 = Some(n()? != 0),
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
        let mut x = Extra::default();
        let (Some(options), Ok(capacity)) = (parse(spec, &mut x), capacity.parse::<usize>()) else {
            return ExitCode::from(2);
        };
        let Ok(src) = std::fs::read(path) else {
            eprintln!("cannot read {path}");
            return ExitCode::from(2);
        };
        let mut dst = vec![0u8; capacity];
        let result = if x.stream > 0 {
            stream(&src, &mut dst, &options, &x)
        } else if x.mt > 0 {
            compress_chunked(&src, &mut dst, &options, x.mt)
        } else {
            compress(&src, &mut dst, &options)
        };
        match result {
            Ok(n) => println!("OK {n} {:016x}", vaptvupt_xxh64::hash(&dst[..n], 0)),
            Err(err) => println!("ERR {}", err.c_code()),
        }
    }
    ExitCode::SUCCESS
}
