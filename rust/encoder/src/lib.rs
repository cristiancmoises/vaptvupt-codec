// SPDX-License-Identifier: Apache-2.0
// VaptVupt Codec, Copyright 2026 Cristian Cezar Moisés. See LICENSE and NOTICE.
#![no_std]
#![forbid(unsafe_code)]

//! Compress VaptVupt frames into a caller-owned buffer, following
//! `vv_compress` in `src/vv_encoder.c` byte for byte.
//!
//! This stage of the Rust port implements FAST mode: plain-token
//! COMPRESSED blocks, RAW fallback, every window size, the XXH64 footer,
//! the chain-depth, acceleration and rep-match options, and the x86 and
//! ARM64 BCJ filters including automatic detection. Balanced and extreme
//! modes return [`Error::Unsupported`] until their entropy stages are
//! ported.
//!
//! The encoder allocates a 1 MiB hash table, a chain of up to
//! `4 << window_log` bytes, a token buffer of about one block and, with a
//! BCJ filter, a copy of the input. Allocation failure returns
//! [`Error::OutOfMemory`]. Buffers that held input-derived bytes are
//! cleared before they are freed, on a best-effort basis.
//!
//! ```
//! use vaptvupt_encoder::{compress, compress_bound, Mode, Options};
//! let src = b"In Code We Trust. In Code We Trust. In Code We Trust.";
//! let mut dst = vec![0u8; compress_bound(src.len()).unwrap()];
//! let options = Options { mode: Mode::Fast, ..Options::default() };
//! let n = compress(src, &mut dst, &options).unwrap();
//! let mut out = [0u8; 64];
//! assert_eq!(vaptvupt_decoder::decompress(&dst[..n], &mut out), Ok(src.len()));
//! assert_eq!(&out[..src.len()], src);
//! ```

extern crate alloc;

pub mod entropy;
mod fast;

use alloc::vec::Vec;
use vaptvupt_decoder::{bcj, FOOTER_MAGIC, MAGIC, MAX_BLOCK_SIZE};
use vaptvupt_xxh64 as xxh64;

/// Largest input of one `compress` call (`VV_MAX_ONESHOT_SIZE`).
pub const MAX_INPUT: usize = i32::MAX as usize - 4;
const HEADER_LEN: usize = 16;
const FOOTER_LEN: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Invalid options (`VV_ERR_PARAM`).
    Param,
    /// The output does not fit `dst`, or the input exceeds [`MAX_INPUT`]
    /// (`VV_ERR_OVERFLOW`).
    Overflow,
    /// A working buffer could not be allocated (`VV_ERR_NOMEM`).
    OutOfMemory,
    /// The mode is not ported to Rust yet. It has no C equivalent and is
    /// reported as `VV_ERR_PARAM`.
    Unsupported,
}

impl Error {
    /// The C library's error code for this error.
    pub fn c_code(self) -> i32 {
        match self {
            Error::OutOfMemory => -3,
            Error::Overflow => -4,
            Error::Param | Error::Unsupported => -6,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Greedy parse, plain tokens, no entropy stage (`VV_MODE_ULTRA_FAST`).
    Fast,
    /// Lazy parse and entropy coding (`VV_MODE_BALANCED`), the C default.
    #[default]
    Balanced,
    /// Optimal parse and entropy coding (`VV_MODE_EXTREME`).
    Extreme,
}

/// Reversible branch filter applied before compression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    None,
    /// x86 / x86-64 (`filter_x86`, header flag bit 2).
    X86,
    /// AArch64 BL and ADRP (`filter_arm64`, header flag bit 3).
    Arm64,
    /// Pick X86, Arm64 or none from an ELF, PE or Mach-O header
    /// (`filter_auto`).
    Auto,
}

/// Compression options; the defaults match `vv_default_options`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub mode: Mode,
    /// 0 picks the mode's default; otherwise 10..=24.
    pub window_log: u8,
    /// Append the XXH64 footer.
    pub checksum: bool,
    pub filter: Filter,
    /// Match-finder chain depth; 0 is the mode default, larger values are
    /// clamped to 4096.
    pub depth: u32,
    /// Skip acceleration over unmatchable input; 0 is the mode default,
    /// larger values are clamped to 64.
    pub accel: u32,
    /// Disable rep-match probing.
    pub no_rep: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::Balanced,
            window_log: 0,
            checksum: true,
            filter: Filter::None,
            depth: 0,
            accel: 0,
            no_rep: false,
        }
    }
}

/// Worst-case frame size for `len` input bytes (`vv_compress_bound`), or
/// `None` if it overflows `usize`.
pub fn compress_bound(len: usize) -> Option<usize> {
    let overhead = len / 255 + 256 + HEADER_LEN + FOOTER_LEN;
    len.checked_add(overhead)
}

pub(crate) fn zeroed<T: Clone>(len: usize, value: T) -> Result<Vec<T>, Error> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| Error::OutOfMemory)?;
    v.resize(len, value);
    Ok(v)
}

/// Clear a buffer that held input-derived bytes before it is freed.
fn scrub(buf: &mut [u8]) {
    buf.fill(0);
    core::hint::black_box(buf);
}

/// `vv_bcj_detect`: the filter for an ELF, PE or Mach-O executable header.
pub fn detect_filter(data: &[u8]) -> Filter {
    let le32 = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    if data.len() >= 20 && data[..4] == *b"\x7FELF" {
        let machine = if data[5] == 2 {
            u16::from_be_bytes([data[18], data[19]])
        } else {
            u16::from_le_bytes([data[18], data[19]])
        };
        return match machine {
            62 | 3 => Filter::X86,
            183 => Filter::Arm64,
            _ => Filter::None,
        };
    }
    if data.len() >= 0x40 && data[..2] == *b"MZ" {
        let pe = le32(0x3C) as usize;
        if pe.checked_add(6).is_some_and(|e| e <= data.len()) && data[pe..pe + 4] == *b"PE\0\0" {
            return match u16::from_le_bytes([data[pe + 4], data[pe + 5]]) {
                0x8664 | 0x014C => Filter::X86,
                0xAA64 => Filter::Arm64,
                _ => Filter::None,
            };
        }
        return Filter::None;
    }
    if data.len() >= 8 && matches!(le32(0), 0xFEED_FACE | 0xFEED_FACF) {
        return match le32(4) {
            0x0100_0007 | 7 => Filter::X86,
            0x0100_000C => Filter::Arm64,
            _ => Filter::None,
        };
    }
    Filter::None
}

/// Compress `src` into one frame in `dst` and return the frame length.
/// `dst` of [`compress_bound`] bytes always suffices. On error, `dst`
/// may hold partial output.
pub fn compress(src: &[u8], dst: &mut [u8], options: &Options) -> Result<usize, Error> {
    if options.window_log != 0 && !(10..=24).contains(&options.window_log) {
        return Err(Error::Param);
    }
    if src.len() > MAX_INPUT {
        return Err(Error::Overflow);
    }
    if options.mode != Mode::Fast {
        return Err(Error::Unsupported);
    }
    // An explicit filter is recorded even for empty input, as in C.
    let filter = match options.filter {
        Filter::Auto if !src.is_empty() => detect_filter(src),
        Filter::Auto => Filter::None,
        f => f,
    };
    if filter == Filter::None || src.is_empty() {
        return compress_frame(src, dst, options, filter);
    }
    let mut copy = Vec::new();
    copy.try_reserve_exact(src.len())
        .map_err(|_| Error::OutOfMemory)?;
    copy.extend_from_slice(src);
    if filter == Filter::X86 {
        bcj::x86(&mut copy, 0, true);
    } else {
        bcj::arm64(&mut copy, 0, true);
    }
    let result = compress_frame(&copy, dst, options, filter);
    scrub(&mut copy);
    result
}

/// `vv_compress_inner` for FAST mode.
fn compress_frame(
    src: &[u8],
    dst: &mut [u8],
    options: &Options,
    filter: Filter,
) -> Result<usize, Error> {
    if dst.len() < HEADER_LEN + FOOTER_LEN + 16 {
        return Err(Error::Overflow);
    }
    let window_log = if options.window_log == 0 {
        16
    } else {
        options.window_log
    };
    let depth = match options.depth {
        0 => 4,
        d => d.min(4096),
    };
    let accel = match options.accel {
        0 => 2,
        a => a.min(64),
    };

    let flags = u8::from(options.checksum)
        | if filter == Filter::X86 { 4 } else { 0 }
        | if filter == Filter::Arm64 { 8 } else { 0 };
    dst[..4].copy_from_slice(&MAGIC.to_le_bytes());
    dst[4..8].copy_from_slice(&[1, flags, 0, window_log]);
    dst[8..16].copy_from_slice(&(src.len() as u64).to_le_bytes());
    let mut op = HEADER_LEN;

    let mut matcher = fast::Matcher::new(window_log, src.len(), depth, accel, options.no_rep)?;
    let block_bound = src.len().min(MAX_BLOCK_SIZE);
    let mut tmp = zeroed(block_bound + block_bound / 255 + 1024, 0u8)?;

    if src.is_empty() {
        dst[op..op + 4].copy_from_slice(&4u32.to_le_bytes());
        op += 4;
    }
    let mut result = Ok(());
    let mut start = 0;
    while start < src.len() {
        let len = (src.len() - start).min(MAX_BLOCK_SIZE);
        let last = start + len == src.len();
        match emit_block(
            src,
            start,
            len,
            last,
            &mut matcher,
            &mut tmp,
            &mut dst[op..],
        ) {
            Some(n) => op += n,
            None => {
                result = Err(Error::Overflow);
                break;
            }
        }
        start += len;
    }
    scrub(&mut tmp);
    result?;

    if options.checksum {
        if FOOTER_LEN > dst.len() - op {
            return Err(Error::Overflow);
        }
        dst[op..op + 8].copy_from_slice(&xxh64::hash(src, 0).to_le_bytes());
        dst[op + 8..op + 12].copy_from_slice(&FOOTER_MAGIC.to_le_bytes());
        op += FOOTER_LEN;
    }
    Ok(op)
}

/// `emit_block` for FAST mode: a COMPRESSED block, or RAW when tokens do
/// not save space. `None` when `dst` is too small.
fn emit_block(
    src: &[u8],
    start: usize,
    len: usize,
    last: bool,
    matcher: &mut fast::Matcher,
    tmp: &mut [u8],
    dst: &mut [u8],
) -> Option<usize> {
    let header = |kind: u32| (kind | u32::from(last) << 2 | (len as u32) << 3).to_le_bytes();
    match fast::compress_block(src, start, len, tmp, matcher) {
        Some(csz) if csz < len => {
            if 7 + csz > dst.len() {
                return None;
            }
            dst[..4].copy_from_slice(&header(1));
            dst[4..7].copy_from_slice(&(csz as u32).to_le_bytes()[..3]);
            dst[7..7 + csz].copy_from_slice(&tmp[..csz]);
            Some(7 + csz)
        }
        _ => {
            if 4 + len > dst.len() {
                return None;
            }
            dst[..4].copy_from_slice(&header(0));
            dst[4..4 + len].copy_from_slice(&src[start..start + len]);
            Some(4 + len)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn fast() -> Options {
        Options {
            mode: Mode::Fast,
            ..Options::default()
        }
    }

    fn roundtrip(src: &[u8], options: &Options) -> Vec<u8> {
        let mut dst = vec![0u8; compress_bound(src.len()).unwrap()];
        let n = compress(src, &mut dst, options).unwrap();
        let mut out = vec![0u8; src.len() + 1];
        assert_eq!(
            vaptvupt_decoder::decompress(&dst[..n], &mut out),
            Ok(src.len())
        );
        assert_eq!(&out[..src.len()], src);
        dst.truncate(n);
        dst
    }

    #[test]
    fn round_trips_matches_raw_and_multi_block_input() {
        let text: Vec<u8> = b"abcdefgh lorem ipsum 0123456789 "
            .iter()
            .cycle()
            .take(3 << 20)
            .copied()
            .collect();
        for len in [0, 1, 4, 5, 16, 100, 4096, 70_000, 3 << 20] {
            let frame = roundtrip(&text[..len], &fast());
            if len >= 4096 {
                assert!(frame.len() < len / 2, "{len} -> {}", frame.len());
            }
        }
        let mut noise = vec![0u8; 300_000];
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        for b in &mut noise {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        let frame = roundtrip(&noise, &fast());
        assert_eq!(frame.len(), 16 + 4 + noise.len() + 12);
        for wl in [10, 17, 24] {
            let o = Options {
                window_log: wl,
                checksum: false,
                no_rep: true,
                depth: 9,
                accel: 70,
                ..fast()
            };
            roundtrip(&text[..200_000], &o);
        }
    }

    #[test]
    fn writes_header_flags_and_footer() {
        let o = Options {
            filter: Filter::X86,
            ..fast()
        };
        let empty = roundtrip(b"", &o);
        assert_eq!(empty[..8], [0x00, 0x01, 0x56, 0x56, 1, 5, 0, 16]);
        assert_eq!(empty[16..20], 4u32.to_le_bytes());
        assert_eq!(empty.len(), 16 + 4 + 12);
        let auto = Options {
            filter: Filter::Auto,
            ..fast()
        };
        assert_eq!(roundtrip(b"", &auto)[5], 1);
        let mut elf = vec![0u8; 4000];
        elf[..4].copy_from_slice(b"\x7FELF");
        elf[18] = 183;
        for i in (64..4000).step_by(16) {
            elf[i..i + 4].copy_from_slice(&(0x9400_0000u32 | i as u32).to_le_bytes());
        }
        assert_eq!(roundtrip(&elf, &auto)[5], 1 | 8);
    }

    #[test]
    fn rejects_bad_options_and_small_buffers() {
        let mut dst = [0u8; 64];
        let bad = Options {
            window_log: 9,
            ..fast()
        };
        assert_eq!(compress(b"x", &mut dst, &bad), Err(Error::Param));
        assert_eq!(
            compress(b"x", &mut dst, &Options::default()),
            Err(Error::Unsupported)
        );
        assert_eq!(
            compress(b"x", &mut dst[..43], &fast()),
            Err(Error::Overflow)
        );
        // A RAW block that fits, followed by a footer that does not.
        let distinct: Vec<u8> = (0..40).collect();
        assert_eq!(
            compress(&distinct, &mut dst[..60], &fast()),
            Err(Error::Overflow)
        );
        assert_eq!(compress(b"", &mut dst[..44], &fast()), Ok(32));
    }

    #[test]
    fn detects_executable_headers() {
        let mut pe = [0u8; 0x48];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x40;
        pe[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
        assert_eq!(detect_filter(&pe), Filter::X86);
        pe[0x44] = 0x64;
        pe[0x45] = 0xAA;
        assert_eq!(detect_filter(&pe), Filter::Arm64);
        let mut macho = [0u8; 8];
        macho[..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        macho[4..].copy_from_slice(&0x0100_0007u32.to_le_bytes());
        assert_eq!(detect_filter(&macho), Filter::X86);
        assert_eq!(detect_filter(b"plain text here"), Filter::None);
    }
}
