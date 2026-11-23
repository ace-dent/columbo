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

/// Sum and weighted sum (weights 4, 3, 2, 1) of four bytes.
#[inline(always)]
fn adler_quartet(a: u8, b: u8, c: u8, d: u8) -> (u32, u32) {
    let first = u32::from(a);
    let second = first + u32::from(b);
    let third = second + u32::from(c);
    let total = third + u32::from(d);
    (total, first + second + third + total)
}

/// Extend a zlib Adler-32 value with `bytes`; start from 1.
pub(crate) fn adler32_update(adler: u32, bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let (mut low, mut high) = (adler & 0xffff, adler >> 16);

    // Batches of 5,552 bytes (zlib's NMAX) keep both sums within `u32`
    // between modulo reductions. Each 16-byte group is summed as four
    // independent quartets to shorten the dependency chain; the 12, 8, 4 and
    // 0 multiples of their sums restore the exact byte-by-byte recurrence.
    for batch in bytes.chunks(5_552) {
        let mut groups = batch.chunks_exact(16);
        for group in &mut groups {
            let (sum_0, moment_0) = adler_quartet(group[0], group[1], group[2], group[3]);
            let (sum_1, moment_1) = adler_quartet(group[4], group[5], group[6], group[7]);
            let (sum_2, moment_2) = adler_quartet(group[8], group[9], group[10], group[11]);
            let (sum_3, moment_3) = adler_quartet(group[12], group[13], group[14], group[15]);
            high += 16 * low
                + moment_0
                + 12 * sum_0
                + moment_1
                + 8 * sum_1
                + moment_2
                + 4 * sum_2
                + moment_3;
            low += sum_0 + sum_1 + sum_2 + sum_3;
        }
        for &byte in groups.remainder() {
            low += u32::from(byte);
            high += low;
        }
        low %= MOD_ADLER;
        high %= MOD_ADLER;
    }
    (high << 16) | low
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
