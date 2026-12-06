// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Merge adjacent blocks after the terminal finish (R16).
//!
//! The main search merges blocks only in bounded forms: pairs that decode to
//! at most 512 bytes together, long runs, short source-aligned ranges and
//! boundary-graph edges. The boundary slide (R1c) moves a boundary but never
//! removes one. Once the finish has settled, two neighbors may cost more apart
//! than as one block, which saves a header and its end-of-block code. One
//! left-to-right pass prices each pair merged, at its real bit alignment, and
//! keeps the merged block, which may absorb its next neighbor too, only when
//! it is strictly smaller than the pair as encoded.
//!
//! Workers merge and plan every pair of neighbors ahead of the pass. A merged
//! block's plan reads only its tokens, and alignment chooses between it and a
//! stored block in order, so the pass keeps each pair's plan from a worker
//! while the pair's left block is unmerged, and plans a merged block's pairs
//! itself.

use super::super::block::{
    pack_block_plan, plan_reusable_block, plan_reusable_block_unstored, store_packed_block_plan,
    stored_block_bits, PackedBlockPlan, ReusableBlockPlan,
};
use super::*;
use crate::deflate::model::alignment_after;

/// Merged tokens per worker for the pairs planned ahead. On the Default
/// inputs, merging and planning pairs cost at least 5.8 ns per merged token in
/// every pass large enough for two workers, and starting a worker costs about
/// 24 µs, so 16,384 tokens give a worker about four times its start-up cost.
const MERGE_TOKENS_PER_WORKER: usize = 1 << 14;

/// A block of the pass and, once merged, its plan at the bit alignment where
/// it starts, which no later merge changes.
struct Pending {
    block: ParsedBlock,
    plan: Option<(Representation, u64)>,
}

/// An unchanged block's own encoding at `alignment`: its original bits, or a
/// stored block's padding. `None` when a non-stored block cannot keep them.
fn encoded_price(
    block: &ParsedBlock,
    alignment: u8,
    strict: bool,
) -> Option<(Representation, u64)> {
    match reusable_original_bits(block, alignment, strict) {
        Some(original) => Some((Representation::Original(original), original.len)),
        None if block.source_type == SourceBlockType::Stored => {
            super::super::block::note_alignment_dependent();
            Some((
                Representation::Stored,
                stored_block_bits(alignment, block.plain.len()),
            ))
        }
        None => None,
    }
}

fn pending_bits(pending: &Pending, alignment: u8, strict: bool) -> Option<u64> {
    match &pending.plan {
        Some((_, bits)) => Some(*bits),
        None => Some(encoded_price(&pending.block, alignment, strict)?.1),
    }
}

/// The two blocks as one, or `None` when they cannot be modeled together.
fn merge(left: &ParsedBlock, right: &ParsedBlock) -> Option<ParsedBlock> {
    let pair = [left.try_clone_shared()?, right.try_clone_shared()?];
    let composite = Composite::new(&pair)?;
    let end = Cut {
        token: composite.tokens.len(),
        plain: composite.plain.len(),
    };
    make_range(&composite, Cut { token: 0, plain: 0 }, end)
}

/// Whether `left` and `right` may merge: neither is stored.
fn mergeable(left: &ParsedBlock, right: &ParsedBlock) -> bool {
    left.source_type != SourceBlockType::Stored && right.source_type != SourceBlockType::Stored
}

/// A pair of neighbors merged and planned on a worker, with the plan packed
/// for the pass's own plan store.
struct PlannedPair {
    reusable: ReusableBlockPlan,
    packed: Option<PackedBlockPlan>,
}

/// Each pair of neighbors that may merge, merged and planned on workers, by
/// its left block's index. Empty for fewer than two such pairs or too little
/// work, or when the stop cannot be shared; a pair the stop reached is left
/// to the pass.
fn plan_pairs_ahead(
    blocks: &[ParsedBlock],
    bounded: &Options,
    stop: &SearchStop<'_>,
) -> Vec<Option<PlannedPair>> {
    let pairs = || {
        blocks
            .windows(2)
            .filter(|pair| mergeable(&pair[0], &pair[1]))
    };
    let tokens = pairs()
        .map(|pair| pair[0].tokens.len() + pair[1].tokens.len())
        .sum::<usize>();
    let most_workers = workers::most_workers(tokens, MERGE_TOKENS_PER_WORKER);
    if pairs().nth(1).is_none() || most_workers < 2 {
        return Vec::new();
    }
    workers::on_workers(blocks.len() - 1, most_workers, stop, |index, stop| {
        let (left, right) = (blocks.get(index)?, blocks.get(index + 1)?);
        if !mergeable(left, right) || stop.reached() {
            return None;
        }
        let block = merge(left, right)?;
        let reusable = plan_reusable_block(&block, bounded, stop);
        // Stops only move forward: one not reached now left the plan whole.
        if stop.reached() {
            return None;
        }
        let packed = pack_block_plan(&block, bounded, &reusable);
        Some(PlannedPair { reusable, packed })
    })
}

fn finish(pending: Pending, alignment: u8, strict: bool) -> Option<PlannedBlock> {
    let (representation, bits) = match pending.plan {
        Some(plan) => plan,
        None => encoded_price(&pending.block, alignment, strict)?,
    };
    Some(PlannedBlock {
        tokens: pending.block.tokens,
        plain: pending.block.plain,
        representation,
        bits,
        source_type: pending.block.source_type,
    })
}

/// The bounded options and remaining work budget of a merge pass.
struct MergePass {
    bounded: Options,
    work_left: usize,
}

impl MergePass {
    /// Merged blocks are priced with the bounded table search in both modes,
    /// like R6 and R15.
    fn new(options: &Options, work: usize) -> Self {
        Self {
            bounded: options.without_exhaustive(),
            work_left: work,
        }
    }

    /// Price `left` and `right` as one block at `alignment`, where `left`
    /// starts, when neither is stored and their planned volume fits the work
    /// left, which pays for it, using `planned` when a worker planned them.
    /// Gives the merged block and its plan when that is strictly smaller than
    /// `left_bits` and `right_bits` at the right block's alignment. The outer
    /// `None` is an arithmetic overflow.
    #[allow(clippy::too_many_arguments)]
    fn merge_if_smaller(
        &mut self,
        left: &Pending,
        right: &Pending,
        alignment: u8,
        left_bits: u64,
        right_bits: fn(&Pending, u8, bool) -> Option<u64>,
        planned: Option<PlannedPair>,
        stop: &mut SearchStop<'_>,
    ) -> Option<Option<(ParsedBlock, (Representation, u64))>> {
        let strict = self.bounded.strict;
        let pair_work = left
            .block
            .tokens
            .len()
            .checked_add(right.block.tokens.len())?
            .checked_mul(TOKEN_CHARGE_BYTES)?
            .checked_add(left.block.plain.len())?
            .checked_add(right.block.plain.len())?;
        if left.block.source_type == SourceBlockType::Stored
            || right.block.source_type == SourceBlockType::Stored
            || pair_work > self.work_left
            || stop.reached()
        {
            return Some(None);
        }
        self.work_left -= pair_work;
        let right_alignment = alignment_after(alignment, left_bits);
        let right_bits = right_bits(right, right_alignment, strict)?;
        if let Some(planned) = planned {
            return self.keep_planned_pair(left, right, alignment, left_bits, right_bits, planned);
        }
        let Some(block) = merge(&left.block, &right.block) else {
            return Some(None);
        };
        let plan = plan_reusable_block(&block, &self.bounded, stop).at_alignment(
            block.plain.len(),
            alignment,
            reusable_original_bits(&block, alignment, strict),
        );
        let smaller = plan.1 < left_bits.checked_add(right_bits)?;
        Some(smaller.then_some((block, plan)))
    }

    /// [`Self::merge_if_smaller`] with the pair's plan from a worker. A merged
    /// block has no original bits to reuse, so its plan at `alignment` needs
    /// only its length, and the pair is merged again only when kept. The plan
    /// goes to this thread's store, as planning it here would have put it.
    fn keep_planned_pair(
        &self,
        left: &Pending,
        right: &Pending,
        alignment: u8,
        left_bits: u64,
        right_bits: u64,
        planned: PlannedPair,
    ) -> Option<Option<(ParsedBlock, (Representation, u64))>> {
        let plain_len = left
            .block
            .plain
            .len()
            .checked_add(right.block.plain.len())?;
        if workers::VERIFY {
            let expected = merge(&left.block, &right.block)
                .filter(|block| block.plain.len() == plain_len && block.original.is_none())
                .map(|block| plan_reusable_block_unstored(&block, &self.bounded));
            if expected.is_some_and(|expected| expected.same_as(&planned.reusable)) {
                workers::note(format_args!("kept merged pair"));
            } else {
                workers::mismatch(format_args!("merged pair of {plain_len} bytes"));
            }
        }
        let plan = planned.reusable.at_alignment(plain_len, alignment, None);
        if let Some(packed) = planned.packed {
            store_packed_block_plan(packed);
        }
        if plan.1 >= left_bits.checked_add(right_bits)? {
            return Some(None);
        }
        Some(merge(&left.block, &right.block).map(|block| (block, plan)))
    }
}

/// R16: merge adjacent non-stored blocks left to right while each merge is
/// strictly smaller than the pair as encoded. Returns the plans of every
/// block when at least one merge was kept; when the stop or the work budget
/// ([`terminal_layout_work`] units of planned token and decoded-byte volume)
/// ends the pass, completed merges are kept and later blocks keep their
/// encoding.
pub(crate) fn plan_terminal_merges(
    blocks: &[ParsedBlock],
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    // Consecutive merges re-plan a growing block.
    let work = terminal_layout_work(blocks);
    plan_terminal_merges_with_work(blocks, options, work, stop)
}

fn plan_terminal_merges_with_work(
    blocks: &[ParsedBlock],
    options: &Options,
    work: usize,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let mut pass = MergePass::new(options, work);
    let mut ahead = plan_pairs_ahead(blocks, &pass.bounded, stop);
    let strict = options.strict;
    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    let mut bits = 0_u64;
    let mut changed = false;
    let mut current: Option<Pending> = None;
    for (index, block) in blocks.iter().enumerate() {
        let next = Pending {
            block: block.try_clone_shared()?,
            plan: None,
        };
        let Some(left) = current.take() else {
            current = Some(next);
            continue;
        };
        // A worker planned this pair only while its left block is unmerged.
        let planned = match left.plan {
            None => ahead.get_mut(index - 1).and_then(Option::take),
            Some(_) => None,
        };
        let alignment = (bits % 8) as u8;
        let left_bits = pending_bits(&left, alignment, strict)?;
        if let Some((block, plan)) = pass.merge_if_smaller(
            &left,
            &next,
            alignment,
            left_bits,
            pending_bits,
            planned,
            stop,
        )? {
            changed = true;
            current = Some(Pending {
                block,
                plan: Some(plan),
            });
            continue;
        }
        bits = bits.checked_add(left_bits)?;
        plans.push(finish(left, alignment, strict)?);
        current = Some(next);
    }
    if let Some(last) = current {
        plans.push(finish(last, (bits % 8) as u8, strict)?);
    }
    changed.then_some(plans)
}

/// A block's bits at `alignment`: a merged stored plan's padding follows its
/// alignment, which earlier merges in a later round can change.
fn group_bits(group: &Pending, alignment: u8, strict: bool) -> Option<u64> {
    match &group.plan {
        Some((Representation::Stored, _)) => {
            super::super::block::note_alignment_dependent();
            Some(stored_block_bits(alignment, group.block.plain.len()))
        }
        _ => pending_bits(group, alignment, strict),
    }
}

/// R16 limited to the boundaries in front of the blocks at `boundaries`
/// (ascending indices), such as where joined streams meet, since each
/// stream's own R16 priced every other pair. A left-to-right chain re-plans
/// its growing block at every step, which is quadratic over many short
/// streams, so merges run in balanced rounds instead: each round prices
/// neighbors across the remaining listed boundaries once, left to right at
/// their real bit alignment, and keeps a merge only when it is strictly
/// smaller than the pair as encoded. A round costs at most one pass over the
/// blocks, so a run of n similar streams merges in about log2(n) rounds.
/// Rounds stop when one keeps no merge or R16's work budget runs out.
pub(crate) fn plan_boundary_merges(
    blocks: &[ParsedBlock],
    boundaries: &[usize],
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let mut pass = MergePass::new(options, terminal_layout_work(blocks));
    let strict = options.strict;
    // Each group with whether the boundary in front of it may be removed.
    let mut groups = Vec::new();
    groups.try_reserve_exact(blocks.len()).ok()?;
    for (index, block) in blocks.iter().enumerate() {
        let pending = Pending {
            block: block.try_clone_shared()?,
            plan: None,
        };
        groups.push((
            pending,
            index != 0 && boundaries.binary_search(&index).is_ok(),
        ));
    }

    let mut changed = false;
    loop {
        let mut merged = false;
        let mut next_groups = Vec::new();
        next_groups.try_reserve_exact(groups.len()).ok()?;
        let mut bits = 0_u64;
        let mut groups_left = groups.into_iter();
        let mut current = groups_left.next();
        while let Some((left, left_removable)) = current.take() {
            let alignment = (bits % 8) as u8;
            let left_bits = group_bits(&left, alignment, strict)?;
            let next = groups_left.next();
            if let Some((right, true)) = &next {
                if let Some((block, plan)) = pass
                    .merge_if_smaller(&left, right, alignment, left_bits, group_bits, None, stop)?
                {
                    bits = bits.checked_add(plan.1)?;
                    let group = Pending {
                        block,
                        plan: Some(plan),
                    };
                    next_groups.push((group, left_removable));
                    merged = true;
                    current = groups_left.next();
                    continue;
                }
            }
            bits = bits.checked_add(left_bits)?;
            next_groups.push((left, left_removable));
            current = next;
        }
        groups = next_groups;
        changed |= merged;
        if !merged {
            break;
        }
    }
    if !changed {
        return None;
    }

    let mut plans = Vec::new();
    plans.try_reserve_exact(groups.len()).ok()?;
    let mut bits = 0_u64;
    for (mut group, _) in groups {
        let alignment = (bits % 8) as u8;
        if let Some((Representation::Stored, stored_bits)) = &mut group.plan {
            super::super::block::note_alignment_dependent();
            *stored_bits = stored_block_bits(alignment, group.block.plain.len());
        }
        let plan = finish(group, alignment, strict)?;
        bits = bits.checked_add(plan.bits)?;
        plans.push(plan);
    }
    Some(plans)
}

#[cfg(test)]
mod tests;
