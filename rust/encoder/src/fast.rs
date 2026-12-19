// SPDX-License-Identifier: Apache-2.0
// VaptVupt Codec, Copyright 2026 Cristian Cezar Moisés. See LICENSE and NOTICE.

//! FAST-mode match finder and greedy parser, following `matcher_t`,
//! `single_probe_match`, `try_rep_match`, `compress_block` and `emit_seq`
//! in `src/vv_encoder.c`. Every choice must match C exactly, because the
//! encoder's output is compared byte for byte.

use alloc::vec::Vec;

use crate::{zeroed, Error};

const HASH_BITS: u32 = 18;
const MIN_MATCH: usize = 4;
const MAX_MATCH: usize = 65535;
/// Without a match for this many bytes, a block is stored raw.
const RAW_BAIL: u32 = 1 << 17;

fn read32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// Multiply-shift hash of 5 bytes, or of 4 when only 4 remain.
fn hash(data: &[u8], pos: usize, end: usize) -> usize {
    let lo = read32(data, pos);
    if end - pos >= 5 {
        let v = u64::from(lo) | u64::from(data[pos + 4]) << 32;
        (v.wrapping_mul(889_523_592_379) >> (64 - HASH_BITS)) as usize
    } else {
        (lo.wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize
    }
}

/// Number of equal leading bytes of `data[a..]` and `data[b..]`, at most
/// `max`.
fn extend(data: &[u8], a: usize, b: usize, max: usize) -> usize {
    let mut len = 0;
    while len + 8 <= max {
        let x = u64::from_le_bytes(data[a + len..a + len + 8].try_into().unwrap_or([0; 8]))
            ^ u64::from_le_bytes(data[b + len..b + len + 8].try_into().unwrap_or([0; 8]));
        if x != 0 {
            return len + (x.trailing_zeros() / 8) as usize;
        }
        len += 8;
    }
    while len < max && data[a + len] == data[b + len] {
        len += 1;
    }
    len
}

pub(crate) struct Matcher {
    /// Latest position for each hash, or -1.
    table: Vec<i32>,
    /// Previous position with the same hash, indexed by `pos & mask`.
    chain: Vec<i32>,
    mask: usize,
    depth: u32,
    rep: [u32; 3],
    window_log: u8,
    accel: u32,
    no_rep: bool,
}

impl Matcher {
    /// `len` is the input length; as in C, the chain needs no more slots
    /// than the input can address. Chain links are only reached through
    /// the table, so stale slots are never read.
    pub(crate) fn new(
        window_log: u8,
        len: usize,
        depth: u32,
        accel: u32,
        no_rep: bool,
    ) -> Result<Self, Error> {
        let mut slots = 1usize << window_log;
        while slots > 1 && slots / 2 >= len {
            slots /= 2;
        }
        Ok(Self {
            table: zeroed(1 << HASH_BITS, -1)?,
            chain: zeroed(slots, -1)?,
            mask: slots - 1,
            depth,
            rep: [0; 3],
            window_log,
            accel,
            no_rep,
        })
    }

    fn insert(&mut self, data: &[u8], pos: usize, end: usize) {
        if pos + 4 > end {
            return;
        }
        let h = hash(data, pos, end);
        self.chain[pos & self.mask] = self.table[h];
        self.table[h] = pos as i32;
    }

    /// `try_rep_match`: the first recent offset whose next 4 bytes match.
    fn rep_match(&self, data: &[u8], pos: usize, end: usize) -> Option<(usize, u32)> {
        let here = read32(data, pos);
        for &d in &self.rep {
            let d_usize = d as usize;
            if d == 0 || pos < d_usize {
                continue;
            }
            let back = pos - d_usize;
            if read32(data, back) == here {
                let max = (end - pos).min(MAX_MATCH);
                return Some((4 + extend(data, pos + 4, back + 4, max - 4), d));
            }
        }
        None
    }

    /// `single_probe_match`: the first strictly longest match within
    /// `depth` chain steps, stopping early at 256 bytes.
    fn chain_match(&self, data: &[u8], pos: usize, end: usize) -> (usize, u32) {
        if pos + 4 > end {
            return (0, 0);
        }
        let max_dist = (1i64 << self.window_log) - 1;
        let limit = (pos as i64 - max_dist).max(0);
        let here = read32(data, pos);
        let mut candidate = i64::from(self.table[hash(data, pos, end)]);
        let (mut best, mut offset) = (0, 0);
        let mut depth = self.depth;
        while candidate >= limit && candidate < pos as i64 && depth > 0 {
            depth -= 1;
            let c = candidate as usize;
            let next = self.chain[c & self.mask];
            if read32(data, c) == here {
                let max = (end - pos).min(MAX_MATCH);
                let len = 4 + extend(data, pos + 4, c + 4, max - 4);
                if len > best {
                    best = len;
                    offset = (pos - c) as u32;
                    if len >= 256 {
                        break;
                    }
                }
            }
            candidate = i64::from(next);
        }
        (best, offset)
    }

    fn update_rep(&mut self, offset: u32) {
        if offset != self.rep[0] {
            self.rep = [offset, self.rep[0], self.rep[1]];
        }
    }
}

fn write_ext(out: &mut [u8], mut op: usize, mut value: usize) -> usize {
    while value >= 255 {
        out[op] = 255;
        op += 1;
        value -= 255;
    }
    out[op] = value as u8;
    op + 1
}

/// `emit_seq`: token, literal run and, when `ml > 0`, offset and length.
fn emit_seq(
    out: &mut [u8],
    mut op: usize,
    lits: &[u8],
    ml: usize,
    offset: u32,
    offset_bytes: usize,
) -> usize {
    let ll = lits.len();
    let ml_code = if ml == 0 {
        0
    } else {
        (ml - MIN_MATCH).min(15) as u8
    };
    out[op] = (ll.min(15) as u8) << 4 | ml_code;
    op += 1;
    if ll >= 15 {
        op = write_ext(out, op, ll - 15);
    }
    out[op..op + ll].copy_from_slice(lits);
    op += ll;
    if ml > 0 {
        out[op..op + offset_bytes].copy_from_slice(&offset.to_le_bytes()[..offset_bytes]);
        op += offset_bytes;
        if ml - MIN_MATCH >= 15 {
            op = write_ext(out, op, ml - MIN_MATCH - 15);
        }
    }
    op
}

/// `compress_block` in FAST mode: tokens for `data[start..start + len]`
/// in `out`, or `None` when the block should be stored raw (no match, or
/// `out` too small by C's conservative size estimate).
pub(crate) fn compress_block(
    data: &[u8],
    start: usize,
    len: usize,
    out: &mut [u8],
    m: &mut Matcher,
) -> Option<usize> {
    let end = start + len;
    let offset_bytes = if m.window_log > 16 { 3 } else { 2 };
    let (mut pos, mut lit) = (start, start);
    let mut op = 0;
    let (mut failures, mut matches) = (0u32, 0u32);

    while pos + MIN_MATCH < end {
        let (mut ml, mut offset) = (0, 0);
        if !m.no_rep {
            if let Some((rl, ro)) = m.rep_match(data, pos, end) {
                (ml, offset) = (rl, ro);
            }
        }
        if ml < 8 {
            let (cl, co) = m.chain_match(data, pos, end);
            if cl > ml {
                (ml, offset) = (cl, co);
            }
        }

        if ml >= MIN_MATCH {
            let ll = pos - lit;
            let needed = 1 + if ll >= 15 { ll / 255 + 2 } else { 0 } + ll + 2 + (ml / 255 + 2);
            if op + needed > out.len() {
                return None;
            }
            op = emit_seq(out, op, &data[lit..pos], ml, offset, offset_bytes);
            // Index the match's positions; long matches only at both ends.
            let last = end - 5;
            let mut index = |range: core::ops::Range<usize>| {
                for j in range {
                    if j > last {
                        break;
                    }
                    let h = hash(data, j, j + 5);
                    m.chain[j & m.mask] = m.table[h];
                    m.table[h] = j as i32;
                }
            };
            if ml >= 16 {
                index(pos..pos + 3);
                index(pos + ml - 3..pos + ml);
            } else {
                index(pos..pos + ml);
            }
            m.update_rep(offset);
            pos += ml;
            lit = pos;
            failures = 0;
            matches += 1;
        } else {
            m.insert(data, pos, end);
            // lz4-style acceleration over unmatchable input.
            let step = 1 + (failures.wrapping_mul(m.accel) >> 6);
            let next = (pos as u32).wrapping_add(step);
            failures = failures.wrapping_add(1);
            if matches == 0 && next.wrapping_sub(start as u32) >= RAW_BAIL {
                return None;
            }
            if next >= end as u32 {
                break;
            }
            pos = next as usize;
        }
    }

    // A literal-only token stream is always larger than the block.
    if matches == 0 {
        return None;
    }
    let ll = end - lit;
    let needed = 1 + if ll >= 15 { ll / 255 + 2 } else { 0 } + ll;
    if op + needed > out.len() {
        return None;
    }
    Some(emit_seq(out, op, &data[lit..end], 0, 0, offset_bytes))
}
