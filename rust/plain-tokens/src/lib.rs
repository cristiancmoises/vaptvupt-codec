// SPDX-License-Identifier: Apache-2.0
// VaptVupt Codec, Copyright 2026 Cristian Cezar Moisés. See LICENSE and NOTICE.
#![no_std]
#![forbid(unsafe_code)]

//! Decode a VaptVupt v1 plain-token block from a single-block, window-log-16 page.
//! The caller parses the frame, checks the block type and supplies its declared
//! compressed payload and decompressed output size.

/// Maximum decompressed size of an independent page.
pub const MAX_PAGE_SIZE: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// A literal, explicit distance or length extension ended prematurely.
    TruncatedInput,
    /// A match has zero distance or refers to bytes preceding this page.
    InvalidDistance,
    /// The page exceeds the limit, or its tokens do not fill the declared size exactly.
    OutputSize,
}

fn token_length(
    input: &mut &[u8],
    code: u8,
    bias: usize,
    remaining: usize,
) -> Result<usize, DecodeError> {
    let mut length = bias + usize::from(code);
    if code == 15 {
        loop {
            let (&extra, rest) = input.split_first().ok_or(DecodeError::TruncatedInput)?;
            *input = rest;
            // Each previous sum was bounded by the page size.
            length += usize::from(extra);
            if length > remaining {
                return Err(DecodeError::OutputSize);
            }
            if extra < 255 {
                break;
            }
        }
    }
    if length > remaining {
        return Err(DecodeError::OutputSize);
    }
    Ok(length)
}

/// Decode the entire payload into an exactly sized output slice. Only bytes
/// written by this call may supply match history. On error, discard the output,
/// which may contain a partially decoded page.
pub fn decode_plain_tokens(mut payload: &[u8], output: &mut [u8]) -> Result<(), DecodeError> {
    if output.len() > MAX_PAGE_SIZE {
        return Err(DecodeError::OutputSize);
    }
    let mut written = 0;
    while let Some((&token, rest)) = payload.split_first() {
        payload = rest;
        let literals = token_length(&mut payload, token >> 4, 0, output.len() - written)?;
        let (bytes, rest) = payload
            .split_at_checked(literals)
            .ok_or(DecodeError::TruncatedInput)?;
        output[written..written + literals].copy_from_slice(bytes);
        written += literals;
        payload = rest;
        if payload.is_empty() {
            // The final literal run may omit its match regardless of its low nibble.
            break;
        }
        let (offset, rest) = payload
            .split_first_chunk::<2>()
            .ok_or(DecodeError::TruncatedInput)?;
        payload = rest;
        let distance = usize::from(u16::from_le_bytes(*offset));
        if distance == 0 || distance > written {
            return Err(DecodeError::InvalidDistance);
        }
        let count = token_length(&mut payload, token & 15, 4, output.len() - written)?;
        let start = written - distance;
        let (history, remaining) = output.split_at_mut(written);
        let target = &mut remaining[..count];
        let seed = count.min(distance);
        target[..seed].copy_from_slice(&history[start..start + seed]);
        // The seed spans a whole period for overlapping matches. Double the
        // initialized prefix until the match is complete.
        let mut copied = seed;
        while copied < count {
            let chunk = copied.min(count - copied);
            target.copy_within(..chunk, copied);
            copied += chunk;
        }
        written += count;
    }
    if written != output.len() {
        return Err(DecodeError::OutputSize);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    // The length nibble saturates at 15. Each full group of 255 additional
    // bytes has a continuation; even an exact multiple needs its terminator.
    fn append_extension(payload: &mut Vec<u8>, len: usize) {
        if let Some(extra) = len.checked_sub(15) {
            payload.resize(payload.len() + extra / 255, 255);
            payload.push((extra % 255) as u8);
        }
    }

    fn check_match(distance: usize, count: usize) {
        let code = count - 4;
        let token = ((distance.min(15) as u8) << 4) | code.min(15) as u8;
        let mut payload = std::vec![token];
        append_extension(&mut payload, distance);
        let mut expected: Vec<u8> = (0..distance).map(|i| (i % 251) as u8).collect();
        payload.extend_from_slice(&expected);
        payload.extend_from_slice(&(distance as u16).to_le_bytes());
        append_extension(&mut payload, code);
        for _ in 0..count {
            expected.push(expected[expected.len() - distance]);
        }

        let mut decoded = std::vec![0; expected.len()];
        decode_plain_tokens(&payload, &mut decoded).unwrap();
        assert_eq!(
            decoded, expected,
            "distance {distance}, match length {count}"
        );
    }

    #[test]
    fn matches_agree_with_bytewise_copy() {
        for distance in 1..=257 {
            for count in [4, 18, 19, 20, 273, 274, 529] {
                check_match(distance, count);
            }
        }
        check_match(MAX_PAGE_SIZE - 4, 4);
    }

    #[test]
    fn explicit_distances_and_final_literals() {
        let mut output = [0; 15];
        // Four initial literals, a match at distance 4, a match at distance 3,
        // then a literal whose unused match nibble is 15.
        decode_plain_tokens(b"\x40abcd\x04\x00\x02\x03\x00\x1f!", &mut output).unwrap();
        assert_eq!(&output, b"abcdabcdbcdbcd!");
    }

    #[test]
    fn literal_extension_and_wide_distance() {
        let mut payload = [0; 3 + 512 + 2];
        payload[..3].copy_from_slice(&[0xf0, 255, 242]);
        for (i, byte) in payload[3..515].iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        payload[515..].copy_from_slice(&512u16.to_le_bytes());
        let mut output = [0; 516];
        decode_plain_tokens(&payload, &mut output).unwrap();
        assert_eq!(&output[..512], &payload[3..515]);
        assert_eq!(&output[512..], &[0, 1, 2, 3]);
    }

    #[test]
    fn zero_and_multiple_extension_bytes() {
        let mut output = [0; 34];
        decode_plain_tokens(b"\xff\x000123456789abcde\x0f\x00\x00", &mut output).unwrap();
        assert_eq!(&output, b"0123456789abcde0123456789abcde0123");

        // One literal, then a match of 19 + 256 * 255 + 236 bytes.
        let mut payload = [255; 4 + 256 + 1];
        payload[..4].copy_from_slice(b"\x1fZ\x01\x00");
        payload[260] = 236;
        let mut full_page = [0; MAX_PAGE_SIZE];
        decode_plain_tokens(&payload, &mut full_page).unwrap();
        assert!(full_page.iter().all(|&b| b == b'Z'));
    }

    #[test]
    fn declared_output_and_payload_boundaries() {
        use DecodeError::*;
        let mut output = [42; 64];
        for (payload, size, expected) in [
            (&b"\xf0"[..], 16, TruncatedInput),
            (b"\x30ab", 3, TruncatedInput),
            (b"\x10x\x01", 5, TruncatedInput),
            (b"\x1fx\x01\x00", 20, TruncatedInput),
            (b"\x10x\x00\x00", 5, InvalidDistance),
            (b"\x00\x01\x00", 4, InvalidDistance),
            (b"\x10x", 2, OutputSize),
            (b"\x10x\x01\x00", 4, OutputSize),
            (b"\x20xy", 1, OutputSize),
            (b"\x10x\x01\x00\x10!", 5, OutputSize),
        ] {
            assert_eq!(
                decode_plain_tokens(payload, &mut output[..size]),
                Err(expected)
            );
        }
        assert_eq!(decode_plain_tokens(&[], &mut []), Ok(()));
        assert_eq!(
            decode_plain_tokens(&[], &mut [0; MAX_PAGE_SIZE + 1]),
            Err(OutputSize)
        );
    }

    fn overlapping_page(size: usize) -> (Vec<u8>, Vec<u8>) {
        let mut payload = std::vec![0x3f, b'a', b'b', b'c', 3, 0];
        // Three initial literals, a match, and one final literal.
        let match_code = size - 8;
        append_extension(&mut payload, match_code);
        payload.extend_from_slice(b"\x10!");
        let mut expected: Vec<u8> = (0..size - 1).map(|i| b"abc"[i % 3]).collect();
        expected.push(b'!');
        (payload, expected)
    }

    #[test]
    fn truncated_pages_and_capacity_errors_allow_retry() {
        for size in [23, 24, 278, 279, 4096, 16384, MAX_PAGE_SIZE] {
            let (payload, expected) = overlapping_page(size);
            let mut guarded = std::vec![0xa5; size + 3];
            for end in 0..payload.len() {
                // Each input ends at its allocation boundary.
                let truncated = payload[..end].to_vec();
                assert!(decode_plain_tokens(&truncated, &mut guarded[1..size + 1]).is_err());
                decode_plain_tokens(&payload, &mut guarded[1..size + 1]).unwrap();
                assert_eq!(&guarded[1..size + 1], expected);
                assert_eq!(guarded[0], 0xa5);
                assert_eq!(&guarded[size + 1..], &[0xa5, 0xa5]);
            }
            for capacity in [0, 1, 2, 3, size - 1, size + 1] {
                guarded.fill(0xa5);
                assert!(decode_plain_tokens(&payload, &mut guarded[1..capacity + 1]).is_err());
                assert_eq!(guarded[0], 0xa5);
                assert!(guarded[capacity + 1..].iter().all(|&b| b == 0xa5));
                decode_plain_tokens(&payload, &mut guarded[1..size + 1]).unwrap();
                assert_eq!(&guarded[1..size + 1], expected);
            }
        }
    }

    #[test]
    fn independent_input_and_output_alignment() {
        for size in [4096, 16384, MAX_PAGE_SIZE] {
            let (payload, expected) = overlapping_page(size);
            for input_offset in 0..8 {
                let mut input = std::vec![0xa5; input_offset];
                input.extend_from_slice(&payload);
                for output_offset in 0..8 {
                    let mut output = std::vec![0xa5; output_offset + size + 8];
                    decode_plain_tokens(
                        &input[input_offset..],
                        &mut output[output_offset..output_offset + size],
                    )
                    .unwrap();
                    assert_eq!(&output[output_offset..output_offset + size], expected);
                    assert!(output[..output_offset].iter().all(|&b| b == 0xa5));
                    assert!(output[output_offset + size..].iter().all(|&b| b == 0xa5));
                }
            }
        }
    }

    #[test]
    fn excessive_extensions_exhaust_the_page_budget() {
        let mut literals = std::vec![255; MAX_PAGE_SIZE];
        literals[0] = 0xf0;
        let mut matches = std::vec![255; MAX_PAGE_SIZE];
        matches[..4].copy_from_slice(b"\x1fx\x01\x00");
        let mut output = std::vec![0xa5; MAX_PAGE_SIZE];
        for payload in [&literals, &matches] {
            assert_eq!(
                decode_plain_tokens(payload, &mut output),
                Err(DecodeError::OutputSize)
            );
        }
    }
}
