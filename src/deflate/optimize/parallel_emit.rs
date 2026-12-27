// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! The emit of a stream's plans in contiguous runs of blocks on worker
//! threads.
//!
//! A block's bits depend on where it starts only through its offset within a
//! byte: stored blocks pad to a byte, and copied source bits move by whole
//! bytes when their offsets agree. Each plan's first bit is known from the
//! bits of the plans before it, so each worker emits a run from its first
//! bit's offset, and the runs join by sharing the byte where one ends and the
//! next begins. The runs stand only when each emits exactly its plans' bits;
//! anything else is emitted in order.

use std::ops::Range;

use crate::Result;

use super::super::bitstream::BitWriter;
use super::super::block::emit_block;
use super::super::model::PlannedBlock;
use super::super::parse::limited_runs;
use super::super::workers::{core, least_work, lend};

/// Plan tokens below which a run is not worth a worker: starting one costs
/// about 24 µs of CPU, and emitting 2.5–4 ns per token, so 65,536 tokens give
/// a worker about six times its start-up cost in work.
const MIN_RUN_TOKENS: usize = 1 << 16;

/// The outcome of an emit in runs.
pub(super) enum Emitted {
    /// Too little work for two runs.
    Small,
    /// A run did not emit exactly its plans' bits; emit in order instead.
    Failed,
    Done(Vec<u8>, u64),
}

/// Emit `plans` as the in-order emit would, the last block final.
pub(super) fn emit_plans_in_runs(input: &[u8], plans: &[PlannedBlock]) -> Emitted {
    let Some(runs) = limited_runs(plans, least_work(MIN_RUN_TOKENS)) else {
        return Emitted::Small;
    };
    match emit_runs(input, plans, &runs) {
        Some((bytes, bits)) => Emitted::Done(bytes, bits),
        None => Emitted::Failed,
    }
}

fn emit_runs(
    input: &[u8],
    plans: &[PlannedBlock],
    runs: &[Range<usize>],
) -> Option<(Vec<u8>, u64)> {
    // Each run's first bit, and the stream's end.
    let mut starts = Vec::new();
    starts.try_reserve_exact(runs.len() + 1).ok()?;
    let mut bit = 0_u64;
    for range in runs {
        starts.push(bit);
        bit = plans
            .get(range.clone())?
            .iter()
            .try_fold(bit, |total, plan| total.checked_add(plan.bits))?;
    }
    starts.push(bit);
    let total_bits = bit;
    let last = plans.len();

    let (first, rest) = runs.split_first()?;
    let emitted = std::thread::scope(|scope| {
        let workers = rest
            .iter()
            .zip(&starts[1..])
            .zip(&starts[2..])
            .map(|((range, &start), &end)| {
                let range = range.clone();
                scope.spawn(move || {
                    let _core = core();
                    emit_run(input, plans, range, start, end, last)
                        .ok()
                        .flatten()
                })
            })
            .collect::<Vec<_>>();
        let mut emitted = vec![
            emit_run(input, plans, first.clone(), starts[0], starts[1], last)
                .ok()
                .flatten(),
        ];
        let _lent = lend();
        emitted.extend(
            workers
                .into_iter()
                .map(|worker| worker.join().ok().flatten()),
        );
        emitted
    });

    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(usize::try_from(total_bits.div_ceil(8)).ok()?)
        .ok()?;
    for (run, &start) in emitted.into_iter().zip(&starts) {
        let run = run?;
        let (head, tail) = run.split_first()?;
        if start % 8 == 0 {
            bytes.push(*head);
        } else {
            // The run's first byte holds the end of the run before it in its
            // lower bits, which the run left zero.
            *bytes.last_mut()? |= *head;
        }
        bytes.extend_from_slice(tail);
    }
    (bytes.len() as u64 == total_bits.div_ceil(8)).then_some((bytes, total_bits))
}

/// The bytes of `plans[range]` emitted from bit `start`'s offset within its
/// byte, or `None` unless they take exactly the bits up to `end`.
fn emit_run(
    input: &[u8],
    plans: &[PlannedBlock],
    range: Range<usize>,
    start: u64,
    end: u64,
    last: usize,
) -> Result<Option<Vec<u8>>> {
    let offset = (start % 8) as u8;
    let mut writer = BitWriter::at_offset(offset, end - start)?;
    for index in range {
        let Some(plan) = plans.get(index) else {
            return Ok(None);
        };
        emit_block(&mut writer, input, plan, index + 1 == last)?;
    }
    if writer.bit_position() != u64::from(offset) + (end - start) {
        return Ok(None);
    }
    Ok(Some(writer.into_bytes()))
}

#[cfg(test)]
mod tests;
