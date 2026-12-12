// SPDX-License-Identifier: Apache-2.0
// VaptVupt Codec, Copyright 2026 Cristian Cezar Moisés. See LICENSE and NOTICE.
use std::{env, fs, hint::black_box, time::Instant};

extern "C" {
    fn bench_decode_plain_tokens(
        src: *const u8,
        src_len: usize,
        dst: *mut u8,
        dst_cap: usize,
        written: *mut usize,
    ) -> i32;
}

fn c_decode(src: &[u8], dst: &mut [u8]) -> Result<(), i32> {
    let mut written = 0usize;
    // SAFETY: buffers are valid for the call and do not alias.
    let rc = unsafe {
        bench_decode_plain_tokens(
            src.as_ptr(),
            src.len(),
            dst.as_mut_ptr(),
            dst.len(),
            &mut written,
        )
    };
    if rc == 0 && written == dst.len() {
        Ok(())
    } else {
        Err(rc)
    }
}

fn append_literals(src: &mut Vec<u8>, out: &mut Vec<u8>, state: &mut u32, n: usize) {
    for _ in 0..n {
        *state ^= *state << 13;
        *state ^= *state >> 17;
        *state ^= *state << 5;
        let b = *state as u8;
        src.push(b);
        out.push(b);
    }
}

fn corpus(size: usize, kind: usize) -> (Vec<u8>, Vec<u8>) {
    let mut src = Vec::with_capacity(size);
    let mut out = Vec::with_capacity(size);
    let mut state = 0x9e37_79b9u32;
    if kind == 0 {
        // Literal-heavy blocks: 14 literals and a short legal match per token.
        while out.len() + 18 <= size {
            src.push(0xe0);
            append_literals(&mut src, &mut out, &mut state, 14);
            src.extend_from_slice(&14u16.to_le_bytes());
            let start = out.len() - 14;
            out.extend_from_within(start..start + 4);
        }
    } else if kind == 1 {
        // Mixed records with a long-distance non-overlapping match, then a
        // repeating short match. 1 KiB literal history gives distance 1024.
        src.push(0xfe);
        src.push(241); // 15 + 241 literal bytes = 256 bytes
        append_literals(&mut src, &mut out, &mut state, 256);
        src.extend_from_slice(&256u16.to_le_bytes());
        out.extend_from_within(0..18);
        // The next extended literal run brings the history to 1042 bytes.
        src.push(0xfe);
        src.push(255);
        src.push(255);
        src.push(243); // 15 + 753 = 768
        append_literals(&mut src, &mut out, &mut state, 768);
        src.extend_from_slice(&1024u16.to_le_bytes());
        out.extend_from_within(18..36);
        while out.len() + 18 <= size {
            src.push(0xe0);
            append_literals(&mut src, &mut out, &mut state, 14);
            src.extend_from_slice(&18u16.to_le_bytes());
            let start = out.len() - 18;
            out.extend_from_within(start..start + 4);
        }
    } else {
        let seed = [0xa1, 0xb2, 0xc3, 0xd4];
        src.push(0x40);
        src.extend_from_slice(&seed);
        src.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&seed);
        out.extend_from_slice(&seed);
        while out.len() + 4 <= size {
            src.push(0x00);
            src.extend_from_slice(&4u16.to_le_bytes());
            let start = out.len() - 4;
            out.extend_from_within(start..start + 4);
        }
    }
    if out.len() < size {
        let n = size - out.len();
        src.push((n.min(15) as u8) << 4);
        if n >= 15 {
            let mut ext = n - 15;
            while ext >= 255 {
                src.push(255);
                ext -= 255;
            }
            src.push(ext as u8);
        }
        append_literals(&mut src, &mut out, &mut state, n);
    }
    (src, out)
}

fn run_c(src: &[u8], out: &mut [u8]) {
    c_decode(black_box(src), black_box(out)).expect("C decode failed");
}
fn run_rust(src: &[u8], out: &mut [u8]) {
    vaptvupt_plain_tokens::decode_plain_tokens(black_box(src), black_box(out))
        .expect("Rust decode failed");
}
fn measure(f: fn(&[u8], &mut [u8]), src: &[u8], out: &mut [u8], calls: usize) -> u128 {
    let start = Instant::now();
    for _ in 0..calls {
        f(black_box(src), black_box(out));
        black_box(&*out);
    }
    start.elapsed().as_nanos()
}

fn run_case(pattern: &str, src: &[u8], expected: &[u8], samples: usize) {
    let size = expected.len();
    let mut c_out = vec![0u8; size];
    let mut r_out = vec![0u8; size];
    run_c(src, &mut c_out);
    run_rust(src, &mut r_out);
    assert_eq!(expected, c_out, "C output mismatch");
    assert_eq!(expected, r_out, "Rust output mismatch");
    for _ in 0..32 {
        run_c(src, &mut c_out);
        run_rust(src, &mut r_out);
    }
    let calls = (1024 * 1024 / size).max(1);
    for sample in 0..samples {
        let (a, b) = if sample % 2 == 0 {
            (
                measure(run_c, src, &mut c_out, calls),
                measure(run_rust, src, &mut r_out, calls),
            )
        } else {
            let b = measure(run_rust, src, &mut r_out, calls);
            let a = measure(run_c, src, &mut c_out, calls);
            (a, b)
        };
        for (name, elapsed) in [("c_scalar", a), ("rust", b)] {
            println!("{pattern},{size},{},{calls},{sample},{name},{elapsed},{:.2},{:.4},0,0,unmeasured,bare_tokens", src.len(), elapsed as f64 / calls as f64, elapsed as f64 / (calls * size) as f64);
        }
    }
}

fn main() {
    let samples: usize = env::var("SAMPLES")
        .unwrap_or_else(|_| "15".into())
        .parse()
        .expect("SAMPLES must be a positive integer");
    assert!(samples > 0, "SAMPLES must be a positive integer");
    println!("pattern,bytes,payload_bytes,calls,sample,implementation,elapsed_ns,ns_per_call,ns_per_byte,decoder_heap_alloc_bytes,decoder_additional_caller_scratch_bytes,stack_scratch,framing");
    let args: Vec<_> = env::args_os().skip(1).collect();
    if !args.is_empty() {
        assert_eq!(args.len(), 2, "usage: bench_plain_tokens [PAYLOAD OUTPUT]");
        let payload = fs::read(&args[0]).expect("read token payload");
        let expected = fs::read(&args[1]).expect("read expected output");
        assert!(
            !expected.is_empty() && expected.len() <= 65_536,
            "output page must be 1..=65536 bytes"
        );
        run_case("file", &payload, &expected, samples);
        return;
    }
    for size in [4096usize, 16384, 65536] {
        for (pattern, kind) in [
            ("literal_heavy", 0),
            ("mixed_long_distance", 1),
            ("short_repeat", 2),
        ] {
            let (src, expected) = corpus(size, kind);
            run_case(pattern, &src, &expected, samples);
        }
    }
}
