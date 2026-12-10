// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! zlib validation and window normalization for standalone or embedded streams.

use std::time::Duration;

use crate::deflate::{
    optimize_raw_prefix_with_floor_and_grace, parse_stream_reaching, timeout_grace, DefaultFloor,
    RawInfo,
};
use crate::{Error, ErrorKind, Optimization, Options, Result};

use super::{try_append_bytes, try_copy_bytes, try_vec_with_capacity};

const OUTPUT_ALLOCATION: &str = "zlib output";

/// Result of optimizing a zlib stream embedded in a container.
#[derive(Debug)]
pub(super) struct StreamOptimization {
    pub(super) data: Vec<u8>,
    /// Present whenever the stream was optimized. Lenient handling returns a
    /// damaged stream, or data that only resembles zlib, without it.
    pub(super) info: Option<RawInfo>,
    pub(super) timed_out: bool,
    pub(super) removed_data_bytes: usize,
    /// Bytes decoded from a stream that lenient handling returned unchanged,
    /// which the caller charges to its decoded budget.
    pub(super) lenient_decoded_bytes: u64,
}

pub(super) fn optimize(input: &[u8], options: &Options) -> Result<Optimization> {
    // A non-lenient embedded call reports every wrapper error.
    let optimized = optimize_embedded(
        input,
        options,
        options.max_decoded_bytes,
        false,
        DefaultFloor::Complete,
        timeout_grace(options.timeout),
    )?;
    let info = optimized
        .info
        .as_ref()
        .expect("a validated top-level zlib stream has raw information");
    Ok(Optimization::from_metrics(
        input.len(),
        optimized.data,
        info.source_deflate_bits,
        info.deflate_bits,
        optimized.timed_out,
    )
    .with_removed_data(optimized.removed_data_bytes))
}

/// Optimize a zlib stream embedded in another container, with `grace` after
/// its timeout.
///
/// PNG metadata may contain data that only resembles a zlib stream, or a
/// damaged stream, which decoders skip. With `lenient_header`, the stream is
/// checked before it is searched, and such data is returned unchanged; the
/// top-level zlib handler rejects it. Limit and internal errors, and every
/// error from the search, fail in both modes.
pub(super) fn optimize_embedded(
    input: &[u8],
    options: &Options,
    decoded_limit: u64,
    lenient_header: bool,
    default_floor: DefaultFloor,
    grace: Duration,
) -> Result<StreamOptimization> {
    if !is_supported_stream(input) {
        if lenient_header {
            return lenient_source(input, 0);
        }
        return Err(if input.len() < 6 {
            Error::new("zlib stream too small")
        } else if has_rfc1950_header(input) {
            Error::unsupported_feature("preset zlib dictionaries are not supported")
        } else {
            Error::new("invalid zlib header")
        });
    }

    let raw_input = &input[2..];
    if lenient_header {
        // The search parses the same bytes with the same limit, so a stream
        // that passes here passes the checks after it.
        let damaged_decoded_bytes =
            match parse_stream_reaching(raw_input, decoded_limit.min(options.max_decoded_bytes)) {
                // Data after the Adler-32 also marks a lookalike.
                Ok(parsed) => (checked_stream_end(
                    input,
                    parsed.consumed,
                    parsed.max_distance,
                    parsed.adler32,
                )
                .ok()
                    != Some(input.len()))
                .then_some(parsed.decoded_size),
                Err((error, decoded)) if error.kind() == ErrorKind::InvalidInput => Some(decoded),
                Err((error, _)) => return Err(error),
            };
        if let Some(decoded) = damaged_decoded_bytes {
            return lenient_source(input, decoded);
        }
    }

    let mut raw = optimize_raw_prefix_with_floor_and_grace(
        raw_input,
        options,
        decoded_limit,
        default_floor,
        grace,
    )?;
    let checksum_start = 2 + raw.consumed;
    let stream_end =
        checked_stream_end(input, raw.consumed, raw.info.max_distance, raw.info.adler32)?;

    // An unchanged stream keeps its source Deflate data and FLEVEL hint. Strict
    // output can grow, since it may need a larger Huffman alphabet; without
    // strict mode or --strip, a larger result also falls back to the source
    // stream.
    let keep_source = raw.data[..] == raw_input[..raw.consumed]
        || (raw.data.len() > raw.consumed && !options.strict && !options.strip_metadata);
    let mut data = if keep_source {
        raw.info.deflate_bits = raw.info.source_deflate_bits;
        let mut data = try_copy_bytes(&input[..stream_end], OUTPUT_ALLOCATION)?;
        data[..2].copy_from_slice(&zlib_header(raw.info.max_distance, input[1]));
        data
    } else {
        let output_size = raw
            .data
            .len()
            .checked_add(6)
            .ok_or_else(|| Error::new("zlib output is too large"))?;
        let mut data = try_vec_with_capacity(output_size, OUTPUT_ALLOCATION)?;
        data.extend_from_slice(&zlib_header(raw.output_max_distance, FLEVEL_MAXIMUM));
        data.extend_from_slice(&raw.data);
        data.extend_from_slice(&input[checksum_start..stream_end]);
        data
    };

    if !options.strip_metadata {
        try_append_bytes(&mut data, &input[stream_end..], OUTPUT_ALLOCATION)?;
    }

    Ok(StreamOptimization {
        data,
        info: Some(raw.info),
        timed_out: raw.timed_out,
        removed_data_bytes: if options.strip_metadata {
            input.len() - stream_end
        } else {
            0
        },
        lenient_decoded_bytes: 0,
    })
}

/// The end of zlib stream `input`, whose Deflate data takes `consumed` bytes
/// after the header, once its Adler-32 is present and matches `adler32` and
/// `max_distance` fits the advertised window.
fn checked_stream_end(
    input: &[u8],
    consumed: usize,
    max_distance: u16,
    adler32: u32,
) -> Result<usize> {
    let checksum_start = 2 + consumed;
    let stream_end = checksum_start
        .checked_add(4)
        .filter(|&end| end <= input.len())
        .ok_or_else(|| Error::new("missing zlib Adler-32"))?;
    if u32::from(max_distance) > 1 << ((input[0] >> 4) + 8) {
        return Err(Error::new(
            "zlib Deflate distance exceeds advertised window",
        ));
    }
    if input[checksum_start..stream_end] != adler32.to_be_bytes() {
        return Err(Error::integrity_mismatch("zlib Adler-32 mismatch"));
    }
    Ok(stream_end)
}

/// Return PNG metadata unchanged: data that only resembles zlib, or a damaged
/// stream, whose parse decoded `decoded_bytes`.
fn lenient_source(input: &[u8], decoded_bytes: u64) -> Result<StreamOptimization> {
    Ok(StreamOptimization {
        data: try_copy_bytes(input, OUTPUT_ALLOCATION)?,
        info: None,
        timed_out: false,
        removed_data_bytes: 0,
        lenient_decoded_bytes: decoded_bytes,
    })
}

/// Whether `input` starts a zlib stream Columbo can optimize: at least 6 bytes
/// with a valid RFC 1950 header and no preset dictionary.
pub(super) fn is_supported_stream(input: &[u8]) -> bool {
    input.len() >= 6 && has_rfc1950_header(input) && input[1] & 0x20 == 0
}

/// FLG with FLEVEL 3, maximum compression: the hint for a stream Columbo
/// changed.
const FLEVEL_MAXIMUM: u8 = 0b11 << 6;

/// Build a zlib header with the smallest sufficient RFC 1950 window for
/// `max_distance` and the FLEVEL hint from the top two bits of `flg`.
///
/// FCHECK, the low five bits of FLG, makes the 16-bit header a multiple of 31.
/// FDICT is clear because preset-dictionary streams are rejected earlier.
fn zlib_header(max_distance: u16, flg: u8) -> [u8; 2] {
    let flevel = flg & 0b11 << 6;
    let required = u32::from(max_distance).max(1).next_power_of_two();
    let window_bits = required.ilog2().max(8);
    let cmf = (((window_bits - 8) as u8) << 4) | 8;
    let unchecked = (u16::from(cmf) << 8) | u16::from(flevel);
    let fcheck = (31 - unchecked % 31) % 31;
    [cmf, flevel | fcheck as u8]
}

/// Recognize a valid two-byte RFC 1950 header (CM 8, CINFO at most 7, FCHECK).
///
/// FDICT is accepted, so a preset-dictionary stream is detected as zlib and
/// reported as unsupported.
pub(super) fn has_rfc1950_header(input: &[u8]) -> bool {
    if input.len() < 2 {
        return false;
    }
    let cmf = input[0];
    let flg = input[1];
    (cmf & 0x0f) == 8 && (cmf >> 4) <= 7 && ((u16::from(cmf) << 8) | u16::from(flg)) % 31 == 0
}

#[cfg(test)]
mod tests;
