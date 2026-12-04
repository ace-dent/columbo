// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Least-significant-bit-first bit reader and writer for Deflate streams.

use crate::{Error, Result};

/// Bits of `buffer` above `buffered_bits` are zero or the input's next bits in
/// place, so loading a byte or word over them never changes a bit. The bits
/// read so far are the loaded bytes' bits less those still buffered.
pub(crate) struct BitReader<'a> {
    input: &'a [u8],
    byte_pos: usize,
    buffer: u64,
    buffered_bits: u8,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            byte_pos: 0,
            buffer: 0,
            buffered_bits: 0,
        }
    }

    /// A reader positioned at bit `bit`, for a run of a parse on workers.
    pub(crate) fn at(input: &'a [u8], bit: u64) -> Result<Self> {
        let byte_pos = usize::try_from(bit / 8)
            .ok()
            .filter(|&byte| byte <= input.len())
            .ok_or_else(|| Error::new("bit offset is beyond the stream"))?;
        let mut reader = Self {
            input,
            byte_pos,
            buffer: 0,
            buffered_bits: 0,
        };
        let skip = (bit % 8) as u8;
        if skip != 0 {
            reader.read(skip)?;
        }
        Ok(reader)
    }

    #[inline]
    fn fill(&mut self, bits: u8) -> Result<()> {
        if bits > 32 {
            return Err(Error::new("cannot read more than 32 bits at once"));
        }
        if self.buffered_bits >= bits || self.load_word() {
            return Ok(());
        }
        self.fill_bytes(bits)
    }

    /// With eight bytes left, load them at once and keep the whole bytes that
    /// fit: at least four, as `buffered_bits` is below 32 when called.
    #[inline]
    fn load_word(&mut self) -> bool {
        let Some(word) = self
            .input
            .get(self.byte_pos..self.byte_pos + 8)
            .and_then(|bytes| <[u8; 8]>::try_from(bytes).ok())
        else {
            return false;
        };
        self.buffer |= u64::from_le_bytes(word) << self.buffered_bits;
        let bytes = (64 - self.buffered_bits) / 8;
        self.byte_pos += usize::from(bytes);
        self.buffered_bits += bytes * 8;
        true
    }

    /// The next 32 bits, when they are buffered or eight more input bytes
    /// remain; near the end of input, `None`, and nothing is loaded.
    #[inline]
    pub(crate) fn peek_word(&mut self) -> Option<u32> {
        (self.buffered_bits >= 32 || self.load_word()).then_some(self.buffer as u32)
    }

    /// Near the end of input, load one byte at a time.
    #[cold]
    fn fill_bytes(&mut self, bits: u8) -> Result<()> {
        while self.buffered_bits < bits {
            let byte = *self
                .input
                .get(self.byte_pos)
                .ok_or_else(|| Error::new("truncated Deflate stream"))?;
            self.buffer |= u64::from(byte) << self.buffered_bits;
            self.byte_pos += 1;
            self.buffered_bits += 8;
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn peek(&mut self, bits: u8) -> Result<u32> {
        self.fill(bits)?;
        let mask = if bits == 32 {
            u64::from(u32::MAX)
        } else {
            (1_u64 << bits) - 1
        };
        Ok((self.buffer & mask) as u32)
    }

    /// Drop bits of a word [`Self::peek_word`] returned: it buffered at least
    /// 32, so no check is needed.
    #[inline]
    pub(crate) fn drop_peeked_bits(&mut self, bits: u8) {
        debug_assert!(bits <= 32 && bits <= self.buffered_bits);
        self.buffer >>= bits;
        self.buffered_bits -= bits;
    }

    #[inline]
    pub(crate) fn drop_bits(&mut self, bits: u8) -> Result<()> {
        if bits > self.buffered_bits {
            return Err(Error::new("cannot drop unavailable Deflate bits"));
        }
        self.buffer >>= bits;
        self.buffered_bits -= bits;
        Ok(())
    }

    pub(crate) fn read(&mut self, bits: u8) -> Result<u32> {
        let value = self.peek(bits)?;
        self.drop_bits(bits)?;
        Ok(value)
    }

    pub(crate) fn align_to_byte(&mut self) -> Result<()> {
        let padding = self.buffered_bits & 7;
        if padding != 0 {
            self.read(padding)?;
        }
        Ok(())
    }

    pub(crate) fn read_aligned_bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.buffered_bits % 8 != 0 {
            return Err(Error::new("Deflate byte read is not aligned"));
        }
        // Return whole buffered bytes to the input; they are its next bytes.
        self.byte_pos -= usize::from(self.buffered_bits / 8);
        self.buffer = 0;
        self.buffered_bits = 0;
        let end = self
            .byte_pos
            .checked_add(count)
            .filter(|&end| end <= self.input.len())
            .ok_or_else(|| Error::new("truncated Deflate stream"))?;
        let bytes = &self.input[self.byte_pos..end];
        self.byte_pos = end;
        Ok(bytes)
    }

    pub(crate) fn bit_position(&self) -> u64 {
        // A slice holds at most `isize::MAX` bytes, so its bits fit `u64`.
        self.byte_pos as u64 * 8 - u64::from(self.buffered_bits)
    }
}

/// Unwritten bits in the final partial byte are zero.
#[derive(Default)]
pub(crate) struct BitWriter {
    bytes: Vec<u8>,
    buffer: u64,
    buffered_bits: u8,
    bit_pos: u64,
    bit_limit: Option<u64>,
}

impl BitWriter {
    pub(crate) fn with_capacity_bits(bits: u64) -> Result<Self> {
        let byte_len = usize::try_from(bits.div_ceil(8))
            .map_err(|_| Error::new("Deflate output is too large"))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(byte_len)
            .map_err(|_| Error::allocation("Deflate output"))?;
        Ok(Self {
            bytes,
            buffer: 0,
            buffered_bits: 0,
            bit_pos: 0,
            bit_limit: Some(bits),
        })
    }

    /// A writer for `bits` bits that start `offset` bits into their first
    /// byte, whose lower bits are zero, for a run of an emit on workers.
    pub(crate) fn at_offset(offset: u8, bits: u64) -> Result<Self> {
        if offset > 7 {
            return Err(Error::internal(
                "internal Deflate bit offset exceeds a byte",
            ));
        }
        let mut writer = Self::with_capacity_bits(
            bits.checked_add(u64::from(offset))
                .ok_or_else(|| Error::new("Deflate output is too large"))?,
        )?;
        writer.buffered_bits = offset;
        writer.bit_pos = u64::from(offset);
        Ok(writer)
    }

    pub(crate) fn write(&mut self, value: u32, bits: u8) -> Result<()> {
        if bits > 32 {
            return Err(Error::new("cannot write more than 32 bits at once"));
        }
        let end = self
            .bit_pos
            .checked_add(u64::from(bits))
            .ok_or_else(|| Error::new("Deflate output is too large"))?;
        let pending_bits = self.buffered_bits + bits;
        if let Some(bit_limit) = self.bit_limit {
            if end > bit_limit {
                return Err(Error::internal(
                    "internal Deflate emission exceeded its planned size",
                ));
            }
        } else {
            let pending_bytes = usize::from(pending_bits.div_ceil(8));
            self.bytes
                .try_reserve(pending_bytes)
                .map_err(|_| Error::allocation("Deflate output"))?;
        }
        let mask = if bits == 32 {
            u64::from(u32::MAX)
        } else {
            (1_u64 << bits) - 1
        };
        self.buffer |= (u64::from(value) & mask) << self.buffered_bits;
        self.buffered_bits = pending_bits;
        // Drain whole 32-bit words so the next write of up to 32 bits fits in
        // the 64-bit buffer.
        if self.buffered_bits >= 32 {
            self.bytes
                .extend_from_slice(&(self.buffer as u32).to_le_bytes());
            self.buffer >>= 32;
            self.buffered_bits -= 32;
        }
        self.bit_pos = end;
        Ok(())
    }

    pub(crate) fn write_bits_from(
        &mut self,
        input: &[u8],
        start: u64,
        bit_count: u64,
    ) -> Result<()> {
        let input_bits = u64::try_from(input.len())
            .ok()
            .and_then(|length| length.checked_mul(8))
            .ok_or_else(|| Error::new("Deflate stream is too large"))?;
        let end = start
            .checked_add(bit_count)
            .filter(|&end| end <= input_bits)
            .ok_or_else(|| Error::new("original Deflate bit range is out of bounds"))?;
        let mut position = start;

        // Copied source blocks usually keep their bit offset within a byte, so
        // whole bytes copy directly between a partial head and tail. Other
        // ranges copy up to 32 bits at a time.
        if (self.bit_pos & 7) == (position & 7) {
            let leading_bits = ((8 - (position & 7)) & 7).min(end - position);
            if leading_bits != 0 {
                let byte_index = usize::try_from(position / 8)
                    .map_err(|_| Error::new("original Deflate bit range is out of bounds"))?;
                let byte_offset = (position & 7) as u8;
                self.write(
                    u32::from(input[byte_index] >> byte_offset),
                    leading_bits as u8,
                )?;
                position += leading_bits;
            }

            let aligned_bytes = usize::try_from((end - position) / 8)
                .map_err(|_| Error::new("original Deflate bit range is out of bounds"))?;
            if aligned_bytes != 0 {
                let byte_index = usize::try_from(position / 8)
                    .map_err(|_| Error::new("original Deflate bit range is out of bounds"))?;
                self.write_aligned_bytes(&input[byte_index..byte_index + aligned_bytes])?;
                position += (aligned_bytes as u64) * 8;
            }

            let trailing_bits = (end - position) as u8;
            if trailing_bits != 0 {
                let byte_index = usize::try_from(position / 8)
                    .map_err(|_| Error::new("original Deflate bit range is out of bounds"))?;
                self.write(u32::from(input[byte_index]), trailing_bits)?;
            }
            return Ok(());
        }

        while position < end {
            let bits = u8::try_from((end - position).min(32)).expect("bit chunk fits in u8");
            let byte_index = usize::try_from(position / 8)
                .map_err(|_| Error::new("original Deflate bit range is out of bounds"))?;
            let byte_offset = (position & 7) as u8;
            let bytes_needed = usize::from((byte_offset + bits).div_ceil(8));
            let mut word = 0_u64;
            for (shift, &byte) in input[byte_index..byte_index + bytes_needed]
                .iter()
                .enumerate()
            {
                word |= u64::from(byte) << (shift * 8);
            }
            self.write((word >> byte_offset) as u32, bits)?;
            position += u64::from(bits);
        }
        Ok(())
    }

    pub(crate) fn align_to_byte(&mut self) -> Result<()> {
        let padding = (8 - (self.bit_pos & 7)) & 7;
        self.write(0, padding as u8)
    }

    pub(crate) fn write_aligned_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        if self.bit_pos & 7 != 0 {
            return Err(Error::new("Deflate byte write is not aligned"));
        }
        debug_assert_eq!(self.buffered_bits & 7, 0);
        let added_bits = u64::try_from(bytes.len())
            .ok()
            .and_then(|length| length.checked_mul(8))
            .ok_or_else(|| Error::new("Deflate output is too large"))?;
        let bit_position = self
            .bit_pos
            .checked_add(added_bits)
            .ok_or_else(|| Error::new("Deflate output is too large"))?;
        if let Some(bit_limit) = self.bit_limit {
            if bit_position > bit_limit {
                return Err(Error::internal(
                    "internal Deflate emission exceeded its planned size",
                ));
            }
        } else {
            let buffered_bytes = usize::from(self.buffered_bits / 8);
            self.bytes
                .try_reserve(buffered_bytes.saturating_add(bytes.len()))
                .map_err(|_| Error::allocation("Deflate output"))?;
        }
        self.flush_complete_bytes();
        self.bytes.extend_from_slice(bytes);
        self.bit_pos = bit_position;
        Ok(())
    }

    pub(crate) fn bit_position(&self) -> u64 {
        self.bit_pos
    }

    fn flush_complete_bytes(&mut self) {
        while self.buffered_bits >= 8 {
            self.bytes.push(self.buffer as u8);
            self.buffer >>= 8;
            self.buffered_bits -= 8;
        }
    }

    pub(crate) fn into_bytes(mut self) -> Vec<u8> {
        self.flush_complete_bytes();
        if self.buffered_bits != 0 {
            // Every write reserved room for this byte, so the push does not
            // reallocate.
            self.bytes.push(self.buffer as u8);
        }
        self.bytes
    }
}

#[cfg(test)]
mod tests;
