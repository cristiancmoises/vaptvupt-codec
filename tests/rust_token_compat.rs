// SPDX-License-Identifier: Apache-2.0
// Compare the token payload of a known C-generated fixture to its original bytes.
use std::{env, fs};
use vaptvupt_plain_tokens::decode_plain_tokens;

fn main() {
    let mut paths = env::args_os().skip(1);
    let frame = fs::read(paths.next().expect("C frame path")).unwrap();
    let expected = fs::read(paths.next().expect("original input path")).unwrap();
    assert!(paths.next().is_none());
    assert!((1..=65536).contains(&expected.len()));
    assert!(frame.len() >= 23);
    assert_eq!(&frame[..5], &[0, 1, 0x56, 0x56, 1]);
    assert!(frame[5] <= 1);
    assert_eq!(&frame[6..8], &[0, 16]);
    assert_eq!(&frame[8..16], &(expected.len() as u64).to_le_bytes());
    let block = u32::from_le_bytes(frame[16..20].try_into().unwrap());
    assert_eq!(block, ((expected.len() as u32) << 3) | 5);
    let size = u32::from_le_bytes([frame[20], frame[21], frame[22], 0]) as usize;
    assert_eq!(frame.len(), 23 + size + 12 * usize::from(frame[5]));
    let mut output = vec![0xa5; expected.len()];
    decode_plain_tokens(&frame[23..23 + size], &mut output).unwrap();
    assert_eq!(output, expected);
}
