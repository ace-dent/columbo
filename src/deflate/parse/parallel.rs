// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! The validated parse of a stream Columbo emitted, in contiguous runs of
//! blocks on worker threads.
//!
//! Columbo emits a stream from its plans, so each plan's first bit and decoded
//! offset, and the history before it, are known before parsing. Each worker
//! parses a run of plans from its first bit, with the history the plans'
//! decoded bytes give and no model limit. The runs stand only when each ends
//! exactly where the next begins, decodes to its plans' bytes, and only the
//! stream's last block is final: every run then read the bits and history the
//! in-order parse would, and parsed them as it would. The decoded limit holds
//! exactly, as each run knows its decoded offset. The model limit is replayed
//! in order: a block passes when the payload through its end fits the limit at
//! its start, the lowest the in-order parse applies to it. Anything else falls
//! back to the in-order parse, which then reports exactly what it always did.

use std::ops::Range;

use super::{ModelLimits, Parser, MAX_SOURCE_BLOCKS, WINDOW_MASK, WINDOW_SIZE};
use crate::checksum::{adler32_combine, crc32_combine};
use crate::deflate::bitstream::BitReader;
use crate::deflate::model::{ParsedBlock, ParsedStream, PlannedBlock};
use crate::deflate::workers;

/// Plan tokens below which a run is not worth a worker: starting one costs
/// about 24 µs of CPU, and parsing 9–27 ns per token.
const MIN_RUN_TOKENS: usize = 1 << 14;

/// The outcome of a parallel parse.
pub(crate) enum Parallel {
    /// Too little work for two runs.
    Small,
    /// A run failed or disagreed with the plans; parse in order instead.
    Failed,
    Parsed(ParsedStream),
}

struct RunBlock {
    block: ParsedBlock,
    start: u64,
    /// The run's model payload through this block.
    model_bytes: usize,
}

struct Run {
    blocks: Vec<RunBlock>,
    max_distance: u16,
    /// The run's decoded bytes and their checksums, from 0 and 1.
    decoded: usize,
    crc32: u32,
    adler32: u32,
}

/// Parse `input`, emitted from `plans`, as `parse_stream_sharing` would.
pub(crate) fn parse_stream_sharing_parallel(
    input: &[u8],
    decoded_limit: u64,
    plans: &[PlannedBlock],
) -> Parallel {
    let Some(runs) = limited_runs(plans, workers::least_work(MIN_RUN_TOKENS)) else {
        return Parallel::Small;
    };
    match parse_runs(input, decoded_limit, plans, &runs) {
        Some(stream) => Parallel::Parsed(stream),
        None => Parallel::Failed,
    }
}

/// Runs as [`split_runs`] makes them, a worker for each after the first,
/// which the caller takes, and no more runs than the cores that container
/// workers leave allow.
pub(crate) fn limited_runs(plans: &[PlannedBlock], min_tokens: usize) -> Option<Vec<Range<usize>>> {
    let wanted = split_runs(plans, min_tokens, usize::MAX)?;
    let granted = workers::workers(wanted.len() - 1);
    if granted + 1 >= wanted.len() {
        return Some(wanted);
    }
    split_runs(plans, min_tokens, granted + 1)
}

/// Contiguous runs of plans with about equal tokens, one per worker, at most
/// `most_runs`, each with at least `min_tokens`; `None` for fewer than two.
pub(crate) fn split_runs(
    plans: &[PlannedBlock],
    min_tokens: usize,
    most_runs: usize,
) -> Option<Vec<Range<usize>>> {
    let tokens = plans.iter().map(|plan| plan.tokens.len()).sum::<usize>();
    let count = (tokens / min_tokens.max(1))
        .min(workers::cores())
        .min(8)
        .min(plans.len())
        .min(most_runs);
    if count < 2 {
        return None;
    }
    let target = tokens.div_ceil(count);
    let mut runs = Vec::new();
    runs.try_reserve_exact(count).ok()?;
    let mut start = 0;
    let mut gathered = 0;
    for (index, plan) in plans.iter().enumerate() {
        gathered += plan.tokens.len();
        if gathered >= target && runs.len() + 1 < count && index + 1 < plans.len() {
            runs.push(start..index + 1);
            start = index + 1;
            gathered = 0;
        }
    }
    runs.push(start..plans.len());
    (runs.len() >= 2).then_some(runs)
}

fn parse_runs(
    input: &[u8],
    decoded_limit: u64,
    plans: &[PlannedBlock],
    runs: &[Range<usize>],
) -> Option<ParsedStream> {
    // Each plan's first bit and decoded offset, and the stream's ends.
    let mut starts = Vec::new();
    starts.try_reserve_exact(plans.len() + 1).ok()?;
    let (mut bit, mut decoded) = (0_u64, 0_u64);
    for plan in plans {
        starts.push((bit, decoded));
        bit = bit.checked_add(plan.bits)?;
        decoded = decoded.checked_add(plan.plain.len() as u64)?;
    }
    starts.push((bit, decoded));
    if bit > (input.len() as u64).checked_mul(8)? {
        return None;
    }

    let (first, rest) = runs.split_first()?;
    let parsed = std::thread::scope(|scope| {
        let workers = rest
            .iter()
            .map(|range| {
                let range = range.clone();
                let starts = &starts;
                scope.spawn(move || {
                    let _core = workers::core();
                    parse_run(input, decoded_limit, plans, starts, range)
                })
            })
            .collect::<Vec<_>>();
        let mut parsed = vec![parse_run(
            input,
            decoded_limit,
            plans,
            &starts,
            first.clone(),
        )];
        let _lent = workers::lend();
        parsed.extend(
            workers
                .into_iter()
                .map(|worker| worker.join().ok().flatten()),
        );
        parsed
    });
    let mut complete = Vec::new();
    complete.try_reserve_exact(parsed.len()).ok()?;
    for run in parsed {
        complete.push(run?);
    }
    merge(complete, bit, decoded)
}

/// Parse the blocks of `plans[range]` from the run's first bit and history.
fn parse_run(
    input: &[u8],
    decoded_limit: u64,
    plans: &[PlannedBlock],
    starts: &[(u64, u64)],
    range: Range<usize>,
) -> Option<Run> {
    let (first_bit, first_decoded) = *starts.get(range.start)?;
    let (end_bit, end_decoded) = *starts.get(range.end)?;
    let last_run = range.end == plans.len();
    let mut parser = Parser {
        reader: BitReader::at(input, first_bit).ok()?,
        expected_plans: plans,
        expected_index: range.start,
        expected_start: first_decoded,
        window: history(plans.get(..range.start)?, first_decoded),
        decoded_position: first_decoded,
        decoded_limit,
        model_limits: ModelLimits::UNLIMITED,
        model_payload_bytes: 0,
        current_model_payload_limit: None,
        retained_blocks: 0,
        crc32: 0,
        adler32: 1,
        max_distance: 0,
    };
    let mut blocks = Vec::new();
    let mut final_seen = false;
    while parser.reader.bit_position() < end_bit {
        let start = parser.reader.bit_position();
        let (block, final_block) = parser.parse_block().ok()?;
        blocks.try_reserve(1).ok()?;
        blocks.push(RunBlock {
            block,
            start,
            model_bytes: parser.model_payload_bytes,
        });
        if final_block {
            final_seen = true;
            break;
        }
    }
    // Only the stream's last block is final, and the run ends where the next
    // plan starts, having decoded its own plans' bytes.
    if final_seen != last_run
        || parser.reader.bit_position() != end_bit
        || parser.decoded_position != end_decoded
        || !decodes_plans(&blocks, plans.get(range)?)
    {
        return None;
    }
    Some(Run {
        blocks,
        max_distance: parser.max_distance,
        decoded: usize::try_from(end_decoded - first_decoded).ok()?,
        crc32: parser.crc32,
        adler32: parser.adler32,
    })
}

/// The window an in-order parse holds after decoding `before`, `decoded` bytes
/// in all.
fn history(before: &[PlannedBlock], decoded: u64) -> [u8; WINDOW_SIZE] {
    let mut window = [0_u8; WINDOW_SIZE];
    let mut end = decoded;
    let mut needed = decoded.min(WINDOW_SIZE as u64);
    for plan in before.iter().rev() {
        if needed == 0 {
            break;
        }
        let take = (plan.plain.len() as u64).min(needed) as usize;
        let bytes = &plan.plain[plan.plain.len() - take..];
        let start = end - take as u64;
        for (offset, &byte) in bytes.iter().enumerate() {
            window[((start + offset as u64) & WINDOW_MASK) as usize] = byte;
        }
        end = start;
        needed -= take as u64;
    }
    window
}

/// Whether the run's blocks decoded exactly the bytes of its plans.
fn decodes_plans(blocks: &[RunBlock], plans: &[PlannedBlock]) -> bool {
    let mut decoded = blocks
        .iter()
        .map(|block| block.block.plain.as_slice())
        .filter(|bytes| !bytes.is_empty());
    let mut planned = plans
        .iter()
        .map(|plan| plan.plain.as_slice())
        .filter(|bytes| !bytes.is_empty());
    let (mut left, mut right): (&[u8], &[u8]) = (&[], &[]);
    loop {
        if left.is_empty() {
            left = decoded.next().unwrap_or_default();
        }
        if right.is_empty() {
            right = planned.next().unwrap_or_default();
        }
        if left.is_empty() || right.is_empty() {
            return left.is_empty() && right.is_empty();
        }
        let common = left.len().min(right.len());
        if left[..common] != right[..common] {
            return false;
        }
        left = &left[common..];
        right = &right[common..];
    }
}

/// Assemble the stream as the in-order parse does, replaying its block
/// count, empty-block and model limits, and combining the runs' checksums.
fn merge(runs: Vec<Run>, meaningful_bits: u64, decoded_size: u64) -> Option<ParsedStream> {
    let mut blocks: Vec<ParsedBlock> = Vec::new();
    let mut source_blocks = 0;
    let mut empty_blocks = 0;
    #[cfg(test)]
    let mut trailing_empty_blocks = 0;
    let mut saw_content = false;
    let mut model_bytes = 0_usize;
    let (mut crc32, mut adler32) = (0, 1);
    let mut max_distance = 0;
    for run in runs {
        max_distance = max_distance.max(run.max_distance);
        // Each run's parser checksummed its own bytes.
        crc32 = crc32_combine(crc32, run.crc32, run.decoded);
        adler32 = adler32_combine(adler32, run.adler32, run.decoded as u64);
        let mut run_model_bytes = 0;
        for RunBlock {
            block,
            start,
            model_bytes: through,
        } in run.blocks
        {
            if source_blocks >= MAX_SOURCE_BLOCKS {
                return None;
            }
            model_bytes = model_bytes.checked_add(through.checked_sub(run_model_bytes)?)?;
            run_model_bytes = through;
            let limit = ModelLimits::STREAM.payload_limit(blocks.len() + 1, start / 8)?;
            if model_bytes > limit {
                return None;
            }
            source_blocks += 1;
            if block.plain.is_empty() {
                empty_blocks += 1;
                #[cfg(test)]
                {
                    trailing_empty_blocks += 1;
                }
                if !saw_content && blocks.is_empty() {
                    blocks.try_reserve(1).ok()?;
                    blocks.push(block);
                }
            } else {
                #[cfg(test)]
                {
                    trailing_empty_blocks = 0;
                }
                if !saw_content {
                    blocks.clear();
                    saw_content = true;
                }
                blocks.try_reserve(1).ok()?;
                blocks.push(block);
            }
        }
    }
    let consumed = usize::try_from(meaningful_bits.div_ceil(8)).ok()?;
    Some(ParsedStream {
        source_block_count: source_blocks,
        source_empty_block_count: empty_blocks,
        #[cfg(test)]
        source_trailing_empty_block_count: trailing_empty_blocks,
        blocks,
        consumed,
        meaningful_bits,
        crc32,
        adler32,
        decoded_size,
        max_distance,
    })
}

/// Whether two parses agree in every field the optimizer reads, when
/// verifying.
pub(crate) fn same_parsed_stream(left: &ParsedStream, right: &ParsedStream) -> bool {
    left.consumed == right.consumed
        && left.meaningful_bits == right.meaningful_bits
        && left.crc32 == right.crc32
        && left.adler32 == right.adler32
        && left.decoded_size == right.decoded_size
        && left.max_distance == right.max_distance
        && left.source_block_count == right.source_block_count
        && left.source_empty_block_count == right.source_empty_block_count
        && left.blocks.len() == right.blocks.len()
        && left.blocks.iter().zip(&right.blocks).all(|(a, b)| {
            a.tokens == b.tokens
                && a.plain == b.plain
                && a.literal_frequencies == b.literal_frequencies
                && a.distance_frequencies == b.distance_frequencies
                && a.original_literal_lengths == b.original_literal_lengths
                && a.original_distance_lengths == b.original_distance_lengths
                && a.original_dynamic == b.original_dynamic
                && a.original == b.original
                && a.source_splits == b.source_splits
                && a.source_type == b.source_type
        })
}
