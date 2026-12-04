// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::test_support::adler32;
use super::*;

fn crc32_reference(mut crc: u32, bytes: &[u8]) -> u32 {
    crc = !crc;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let low_bit_mask = 0_u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & low_bit_mask);
        }
    }
    !crc
}

fn adler32_reference(adler: u32, bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let (mut low, mut high) = (adler & 0xffff, adler >> 16);
    for batch in bytes.chunks(5_552) {
        for &byte in batch {
            low += u32::from(byte);
            high += low;
        }
        low %= MOD_ADLER;
        high %= MOD_ADLER;
    }
    (high << 16) | low
}

#[test]
fn standard_check_values() {
    assert_eq!(crc32_update(0, b"123456789"), 0xcbf4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
}

#[test]
fn batched_checksums_match_reference_at_boundaries_and_across_updates() {
    let bytes: Vec<u8> = (0..11_111)
        .map(|index| (index as u8).wrapping_mul(157).wrapping_add(19))
        .collect();
    let lengths = [
        0, 1, 2, 3, 4, 7, 8, 9, 15, 16, 17, 5_551, 5_552, 5_553, 11_104, 11_111,
    ];
    for length in lengths {
        assert_eq!(
            crc32_update(0, &bytes[..length]),
            crc32_reference(0, &bytes[..length])
        );
        assert_eq!(
            adler32_update(1, &bytes[..length]),
            adler32_reference(1, &bytes[..length])
        );

        for split in [0, length / 2, length] {
            let crc = crc32_update(crc32_update(0, &bytes[..split]), &bytes[split..length]);
            let adler = adler32_update(adler32_update(1, &bytes[..split]), &bytes[split..length]);
            assert_eq!(crc, crc32_reference(0, &bytes[..length]));
            assert_eq!(adler, adler32_reference(1, &bytes[..length]));
        }
    }
}

#[test]
fn crc32_lanes_match_reference_around_lane_boundaries() {
    let bytes: Vec<u8> = (0..200_003_u32)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let lengths = [
        CRC32_LANE_MIN_BYTES - 1,
        CRC32_LANE_MIN_BYTES,
        CRC32_LANE_MIN_BYTES + 1,
        CRC32_LANE_MIN_BYTES + 31,
        CRC32_LANE_MIN_BYTES + 32,
        CRC32_LANE_MIN_BYTES + 33,
        4_096 + 31,
        65_536,
        200_003,
    ];
    for start in [0, 0xffff_ffff, 0x1234_5678] {
        for length in lengths {
            for offset in [0, 3] {
                let bytes = &bytes[offset..offset + length.min(bytes.len() - offset)];
                let expected = crc32_reference(start, bytes);
                assert_eq!(crc32_update(start, bytes), expected, "{start:x} {length}");
                assert_eq!(crc32_update_one_lane(start, bytes), expected);
                let split = bytes.len() / 3;
                assert_eq!(
                    crc32_update(crc32_update(start, &bytes[..split]), &bytes[split..]),
                    expected
                );
            }
        }
    }
}

#[test]
fn crc32_byte_shift_appends_zero_bytes() {
    // Moving a raw CRC register past n zero bytes multiplies it by x^(8n).
    for count in [0, 1, 7, 8, 255, 4_096, 123_457] {
        let register = 0x89ab_cdef_u32;
        let mut stepped = register;
        for _ in 0..count {
            stepped = (stepped >> 8) ^ crc32_position_tables()[0][(stepped & 0xff) as usize];
        }
        assert_eq!(
            crc32_multiply(crc32_byte_shift(count), register),
            stepped,
            "{count}"
        );
    }
}

#[test]
fn adler32_lanes_match_reference_around_group_and_batch_boundaries() {
    let batch = ADLER32_LANES * ADLER32_BATCH_GROUPS;
    let bytes: Vec<u8> = (0..2 * batch as u32 + 101)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let lengths = [
        0,
        1,
        ADLER32_LANES - 1,
        ADLER32_LANES,
        ADLER32_LANES + 1,
        1_000,
        batch - 1,
        batch,
        batch + 1,
        batch + ADLER32_LANES + 3,
        2 * batch + 99,
    ];
    // 65,520 is the largest value each half can hold.
    for start in [1, 0xfff0_fff0, 0x1234_0567] {
        for length in lengths {
            for offset in [0, 2] {
                let bytes = &bytes[offset..offset + length];
                let expected = adler32_reference(start, bytes);
                assert_eq!(adler32_update(start, bytes), expected, "{start:x} {length}");
                let split = bytes.len() / 3;
                assert_eq!(
                    adler32_update(adler32_update(start, &bytes[..split]), &bytes[split..]),
                    expected
                );
            }
        }
    }
    // The largest sums a batch can reach.
    let ones = vec![0xff_u8; 2 * batch + 7];
    assert_eq!(
        adler32_update(0xfff0_fff0, &ones),
        adler32_reference(0xfff0_fff0, &ones)
    );
}

#[test]
fn combined_checksums_match_one_pass() {
    // Lengths past 65,521 exercise the Adler-32 length reduction; the 0xff
    // run takes the low half to its modulus.
    let mut bytes: Vec<u8> = (0..200_000_u32)
        .map(|value| (value.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    bytes[70_000..80_000].fill(0xff);
    for split in [0, 1, 7, 1_000, 65_521, 70_003, 131_072, 199_999, 200_000] {
        let (first, second) = bytes.split_at(split);
        assert_eq!(
            crc32_combine(
                crc32_update(0, first),
                crc32_update(0, second),
                second.len()
            ),
            crc32_update(0, &bytes),
            "CRC-32 split at {split}"
        );
        assert_eq!(
            adler32_combine(
                adler32_update(1, first),
                adler32_update(1, second),
                second.len() as u64
            ),
            adler32_update(1, &bytes),
            "Adler-32 split at {split}"
        );
    }
}
