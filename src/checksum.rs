// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::sync::OnceLock;

/// Slicing-by-8 CRC-32 tables: entry `[k][b]` is the CRC contribution of byte
/// `b` followed by `k` zero bytes. They are built once, on first use, rather
/// than stored in the executable, where they would take 8 KiB; checksums run
/// as fast either way.
fn crc32_position_tables() -> &'static [[u32; 256]; 8] {
    static TABLES: OnceLock<[[u32; 256]; 8]> = OnceLock::new();
    TABLES.get_or_init(make_crc32_position_tables)
}

const fn make_crc32_position_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0_u32; 256]; 8];
    let mut value = 0;
    while value < 256 {
        let mut remainder = value as u32;
        let mut round = 0;
        while round < 8 {
            let polynomial = CRC32_POLYNOMIAL & 0_u32.wrapping_sub(remainder & 1);
            remainder = (remainder >> 1) ^ polynomial;
            round += 1;
        }
        tables[0][value] = remainder;
        value += 1;
    }

    let mut position = 1;
    while position < 8 {
        value = 0;
        while value < 256 {
            let previous = tables[position - 1][value];
            tables[position][value] = (previous >> 8) ^ tables[0][(previous & 0xff) as usize];
            value += 1;
        }
        position += 1;
    }
    tables
}

/// The CRC-32 polynomial, bit-reversed as the tables use it.
const CRC32_POLYNOMIAL: u32 = 0xedb8_8320;

/// `a * b` modulo the CRC-32 polynomial, both bit-reversed: bit 31 holds the
/// coefficient of `x^0`.
const fn crc32_multiply(a: u32, mut b: u32) -> u32 {
    let mut product = 0;
    let mut bit = 0;
    while bit < 32 {
        product ^= b & 0_u32.wrapping_sub((a >> (31 - bit)) & 1);
        b = (b >> 1) ^ (CRC32_POLYNOMIAL & 0_u32.wrapping_sub(b & 1));
        bit += 1;
    }
    product
}

/// Entry `k` is `x^(2^k)` modulo the CRC-32 polynomial, bit-reversed.
const CRC32_SQUARED_POWERS: [u32; 64] = make_crc32_squared_powers();

const fn make_crc32_squared_powers() -> [u32; 64] {
    let mut powers = [0_u32; 64];
    let mut power = 1 << 30; // x^1
    let mut k = 0;
    while k < 64 {
        powers[k] = power;
        power = crc32_multiply(power, power);
        k += 1;
    }
    powers
}

/// `x^(8 * byte_count)` modulo the CRC-32 polynomial, bit-reversed: the factor
/// that moves a CRC past `byte_count` more bytes.
fn crc32_byte_shift(byte_count: usize) -> u32 {
    let mut shift = 1 << 31; // x^0
    let mut remaining = byte_count as u64;
    // Bit `k` of the count contributes x^(8 * 2^k) = x^(2^(k + 3)). A count
    // below 2^61 bytes, as any lane's is, keeps `k + 3` within the table.
    let mut k = 3;
    while remaining != 0 {
        if remaining & 1 != 0 {
            shift = crc32_multiply(CRC32_SQUARED_POWERS[k], shift);
        }
        remaining >>= 1;
        k += 1;
    }
    shift
}

/// Bytes from which [`crc32_update`] runs four lanes. Below about 512 bytes the
/// lanes' three combines cost more than they save.
const CRC32_LANE_MIN_BYTES: usize = 1024;

/// One CRC-32 step over eight bytes, from the internal (inverted) value.
#[inline(always)]
fn crc32_word(tables: &[[u32; 256]; 8], crc: u32, word: &[u8]) -> u32 {
    let input_word = u64::from_le_bytes(word.try_into().expect("a word holds eight bytes"));
    let mixed = input_word ^ u64::from(crc);
    tables[7][(mixed & 0xff) as usize]
        ^ tables[6][((mixed >> 8) & 0xff) as usize]
        ^ tables[5][((mixed >> 16) & 0xff) as usize]
        ^ tables[4][((mixed >> 24) & 0xff) as usize]
        ^ tables[3][((mixed >> 32) & 0xff) as usize]
        ^ tables[2][((mixed >> 40) & 0xff) as usize]
        ^ tables[1][((mixed >> 48) & 0xff) as usize]
        ^ tables[0][(mixed >> 56) as usize]
}

/// Extend a CRC-32 value (PNG, gzip, ZIP) with `bytes`; start from 0.
// Out of line: each call checksums a whole buffer.
#[inline(never)]
pub(crate) fn crc32_update(crc: u32, bytes: &[u8]) -> u32 {
    if bytes.len() < CRC32_LANE_MIN_BYTES {
        return crc32_update_one_lane(crc, bytes);
    }
    // Four equal lanes of whole words run as independent chains, the first
    // continuing `crc` and the others starting from 0, so the table loads
    // overlap. Each later lane's CRC is then appended to the running one:
    // CRC(A || B) is CRC(A) times x^(8 * |B|), plus CRC(B), modulo the
    // polynomial. The few bytes after the lanes continue the result.
    let lane = bytes.len() / 32 * 8;
    let (lanes, tail) = bytes.split_at(4 * lane);
    let (first, rest) = lanes.split_at(lane);
    let (second, rest) = rest.split_at(lane);
    let (third, fourth) = rest.split_at(lane);
    let tables = crc32_position_tables();
    let mut crcs = [!crc, !0, !0, !0];
    for (((first, second), third), fourth) in first
        .chunks_exact(8)
        .zip(second.chunks_exact(8))
        .zip(third.chunks_exact(8))
        .zip(fourth.chunks_exact(8))
    {
        crcs = [
            crc32_word(tables, crcs[0], first),
            crc32_word(tables, crcs[1], second),
            crc32_word(tables, crcs[2], third),
            crc32_word(tables, crcs[3], fourth),
        ];
    }
    let shift = crc32_byte_shift(lane);
    let mut combined = !crcs[0];
    for lane_crc in &crcs[1..] {
        combined = crc32_multiply(shift, combined) ^ !lane_crc;
    }
    crc32_update_one_lane(combined, tail)
}

/// The CRC-32 of `A || B` from the CRC-32s of `A` and `B`, each started from
/// 0, and `B`'s length.
pub(crate) fn crc32_combine(first: u32, second: u32, second_len: usize) -> u32 {
    crc32_multiply(crc32_byte_shift(second_len), first) ^ second
}

/// [`crc32_update`] as one chain, for short buffers.
// Out of line: one copy serves short buffers and the lanes' tail.
#[inline(never)]
fn crc32_update_one_lane(mut crc: u32, bytes: &[u8]) -> u32 {
    let tables = crc32_position_tables();
    crc = !crc;
    let mut words = bytes.chunks_exact(8);
    for word in &mut words {
        crc = crc32_word(tables, crc, word);
    }
    for &byte in words.remainder() {
        let index = usize::from((crc as u8) ^ byte);
        crc = (crc >> 8) ^ tables[0][index];
    }
    !crc
}

/// Bytes per group of [`adler32_update`]'s lanes: one lane per byte position.
const ADLER32_LANES: usize = 16;

/// Groups per batch of [`adler32_update`]. A lane's byte sum is then at most
/// 255 * 4,096 and its weighted sum at most 255 * 4,096 * 4,097 / 2, just under
/// 2^31, so neither can wrap in `u32`.
const ADLER32_BATCH_GROUPS: usize = 4_096;

/// Extend a zlib Adler-32 value with `bytes`; start from 1.
// Out of line: each call checksums a whole buffer.
#[inline(never)]
pub(crate) fn adler32_update(adler: u32, bytes: &[u8]) -> u32 {
    const MOD_ADLER: u64 = 65_521;
    let (mut low, mut high) = (u64::from(adler & 0xffff), u64::from(adler >> 16));

    // Over n bytes, `low` gains their sum and `high` gains n * low plus each
    // byte times its distance from the end, n - p. With byte p in lane
    // p % 16 of group p / 16, that distance is 16 * (groups - group) -
    // lane, so each lane keeps its byte sum and a running sum of those sums,
    // which weights a group by the groups from it to the end. Both are plain
    // vector adds; the batch folds them in once.
    for batch in bytes.chunks(ADLER32_LANES * ADLER32_BATCH_GROUPS) {
        let mut groups = batch.chunks_exact(ADLER32_LANES);
        if groups.len() != 0 {
            let group_bytes = (groups.len() * ADLER32_LANES) as u64;
            let mut sums = [0_u32; ADLER32_LANES];
            let mut weighted = [0_u32; ADLER32_LANES];
            for group in &mut groups {
                // Wrapping adds, which vectorize, cannot wrap here: see
                // `ADLER32_BATCH_GROUPS`.
                for ((sum, weighted), &byte) in sums.iter_mut().zip(&mut weighted).zip(group) {
                    *sum = sum.wrapping_add(u32::from(byte));
                    *weighted = weighted.wrapping_add(*sum);
                }
            }
            let (mut total, mut lane_moment, mut weighted_total) = (0_u64, 0_u64, 0_u64);
            for lane in 0..ADLER32_LANES {
                total += u64::from(sums[lane]);
                lane_moment += lane as u64 * u64::from(sums[lane]);
                weighted_total += u64::from(weighted[lane]);
            }
            high += group_bytes * low + ADLER32_LANES as u64 * weighted_total - lane_moment;
            low += total;
        }
        for &byte in groups.remainder() {
            low += u64::from(byte);
            high += low;
        }
        low %= MOD_ADLER;
        high %= MOD_ADLER;
    }
    ((high as u32) << 16) | low as u32
}

/// The Adler-32 of `A || B` from the Adler-32s of `A` and `B`, each started
/// from 1, and `B`'s length. `B`'s bytes add their sum, its Adler-32's low
/// half less 1, to the low half, and its high half plus its length times `A`'s
/// low half less 1 to the high half.
pub(crate) fn adler32_combine(first: u32, second: u32, second_len: u64) -> u32 {
    const MOD_ADLER: u64 = 65_521;
    let (first_low, first_high) = (u64::from(first & 0xffff), u64::from(first >> 16));
    let (second_low, second_high) = (u64::from(second & 0xffff), u64::from(second >> 16));
    let length = second_len % MOD_ADLER;
    let low = (first_low + second_low + MOD_ADLER - 1) % MOD_ADLER;
    let high =
        (first_high + second_high + length * ((first_low + MOD_ADLER - 1) % MOD_ADLER)) % MOD_ADLER;
    ((high as u32) << 16) | low as u32
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
