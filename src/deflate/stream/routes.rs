// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Whole-stream routes built from the planner's floors and walks.
//!
//! Each route returns a complete candidate that the optimizer keeps as its own
//! lineage. The no-split source routes (M2, M2c) keep source boundaries apart
//! from source-order merges and give each block a narrow search. The
//! proven-submatch and integrated-proven routes (D1, D2) keep resegmentation
//! from displacing a lineage whose replay ends better. The terminal merge route
//! merges a selected seed's neighbors with deterministic floors, and the
//! fragmented collection and replay (M11) serve highly fragmented streams.
//!
//! Workers plan the proven-submatch route's blocks ahead of its walk, and the
//! walk keeps a worker's plan under the alignment rule.

use crate::deflate::block::{
    alignment_sensitive, clear_alignment_sensitive, note_alignment_dependent, plan_block,
    plan_block_cached, same_plans, CanonicalPlanCache,
};
use crate::deflate::model::{alignment_after, ParsedBlock, PlannedBlock, SourceBlockType};
use crate::deflate::search::{
    improve_plan_with_integrated_proven_floor, improve_plan_with_proven_submatches,
    improve_plan_with_short_family_floor, plan_block_with_complete_integrated_proven_search,
    proven_submatch_route_eligible,
};
use crate::deflate::stop::SearchStop;
use crate::deflate::workers;
use crate::Options;

use super::boundary_graph::source_aligned_huffman_floor_with_limit;
use super::compact_split::plan_compact_source_split_floor_cached;
use super::grouping::collect_huffman_runs_with_limits;
use super::sequential_walk::sequential_plan_with_source_search;
use super::{
    append_output_plan, direct_structural_plan, encoded_source_bytes, finish_plan,
    mandatory_token_floor_plan, prepare_blocks, total_bits, AdjacentMergeSearch, SourceBlockSearch,
    COLLECTED_RUN_MAX_PLAIN, DEFAULT_LONG_MERGE_MAX, DEFAULT_LONG_MERGE_MIN,
    FRAGMENTED_COLLECT_MAX_TOKENS, FRAGMENTED_COLLECT_MIN_SOURCE_BLOCKS,
    MAX_FRAGMENTED_REPLAY_BLOCKS, MAX_GREEDY_SOURCE_BLOCKS, MAX_REGROUP_SOURCE_BLOCKS,
};

/// Run the no-split source route (M2) with cumulative pruning.
pub(crate) fn plan_source_no_split_route(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    plan_source_no_split_route_with_pruning(blocks, start_alignment, options, false, stop)
}

/// Run [`plan_source_no_split_route`] with individual pruning, which changes
/// alignments and adjacent-merge prices, so the two are separate routes.
pub(crate) fn plan_source_individual_no_split_route(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    plan_source_no_split_route_with_pruning(blocks, start_alignment, options, true, stop)
}

fn plan_source_no_split_route_with_pruning(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    individual_prune: bool,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let prepared = prepare_blocks(blocks);
    let blocks = prepared.as_deref().unwrap_or(blocks);
    let mut plan_cache = CanonicalPlanCache::new();
    let fallback = direct_structural_plan(blocks, start_alignment, options, &mut plan_cache)?;
    if stop.reached() {
        return Some(finish_plan(fallback, options));
    }

    let searched = sequential_plan_with_source_search(
        blocks,
        start_alignment,
        options,
        AdjacentMergeSearch::LongRun,
        SourceBlockSearch::Narrow { individual_prune },
        &mut plan_cache,
        stop,
        None,
    );
    match searched {
        Some(candidate) if total_bits(&candidate) < total_bits(&fallback) => {
            Some(finish_plan(candidate, options))
        }
        _ => Some(finish_plan(fallback, options)),
    }
}

/// Build the proven-submatch candidate as a separate lineage, so a locally
/// smaller resegmentation cannot displace a route whose replay ends better.
/// Returns `None` when no block improves.
pub(crate) fn plan_proven_submatch_route(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    if !blocks.iter().any(|block| {
        proven_submatch_route_eligible(&block.tokens, block.plain.len(), options.exhaustive)
    }) {
        return None;
    }

    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    let mut output_bits = 0_u64;
    let mut changed = false;
    let floor_options = options.without_exhaustive();
    let mut ahead =
        plan_proven_submatch_blocks_ahead(blocks, start_alignment, options, &floor_options, stop);
    // Once the stop cuts a block's search short in the walk, every later block
    // is cut short too, as in order, so the walk keeps no later worker plan.
    let mut keep_ahead = true;

    for (index, block) in blocks.iter().enumerate() {
        let alignment = alignment_after(start_alignment, output_bits);
        // A worker's plan is kept when its alignment is unchanged or its
        // planning met no choice that alignment could change.
        let planned = ahead
            .get_mut(index)
            .and_then(Option::take)
            .filter(|planned| keep_ahead && (planned.alignment == alignment || !planned.sensitive));
        let (plan, block_changed) = match planned {
            Some(planned) => {
                if workers::VERIFY {
                    verify_proven_submatch_block(
                        block,
                        alignment,
                        options,
                        &floor_options,
                        &planned,
                    );
                }
                // Note on this thread what planning the block here would have.
                if planned.sensitive {
                    note_alignment_dependent();
                }
                (planned.plan, planned.changed)
            }
            None => {
                let planned =
                    plan_proven_submatch_block(block, alignment, options, &floor_options, stop);
                keep_ahead &= !stop.reached();
                planned
            }
        };
        changed |= block_changed;
        append_output_plan(&mut plans, &mut output_bits, plan, true)?;
    }

    changed.then(|| finish_plan(plans, options))
}

/// The proven-submatch route's plan of one block at `alignment`, and whether
/// the proven search made it smaller than the block's plain plan.
fn plan_proven_submatch_block(
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    floor_options: &Options,
    stop: &mut SearchStop<'_>,
) -> (PlannedBlock, bool) {
    // The caller reparses the completed ordinary route first, so this cheap
    // plan branches from the selected table without repeating the ordinary
    // floor.
    let base = plan_block(block, alignment, floor_options, &mut *stop);
    if !proven_submatch_route_eligible(&base.tokens, block.plain.len(), options.exhaustive) {
        return (base, false);
    }
    let base_bits = base.bits;
    let plan = improve_plan_with_proven_submatches(block, alignment, options, stop, base);
    if plan.bits < base_bits {
        (
            improve_plan_with_short_family_floor(block, floor_options, plan),
            true,
        )
    } else {
        (plan, false)
    }
}

/// A block of the proven-submatch route planned on a worker.
struct ProvenSubmatchBlock {
    plan: PlannedBlock,
    /// Whether the proven search made the block smaller.
    changed: bool,
    /// The alignment it was planned at.
    alignment: u8,
    /// Whether its planning met a choice that another alignment could change.
    sensitive: bool,
}

/// Blocks per worker for the proven-submatch route. In Default, the route
/// cost at least 87 µs a block in any call of four blocks or more, the fewest
/// that get two workers, and a median 551 µs; starting a worker costs about
/// 24 µs, so two blocks give a worker at least about seven times its start-up
/// cost in work.
const PROVEN_SUBMATCH_BLOCKS_PER_WORKER: usize = 2;

/// Every block's route plan made on workers at the alignment the blocks'
/// original bits give it. Empty for too few blocks or when the stop cannot be
/// shared; a block the stop reached first is left to the walk.
fn plan_proven_submatch_blocks_ahead(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    floor_options: &Options,
    stop: &SearchStop<'_>,
) -> Vec<Option<ProvenSubmatchBlock>> {
    let most_workers = workers::most_workers(blocks.len(), PROVEN_SUBMATCH_BLOCKS_PER_WORKER);
    if most_workers < 2 {
        return Vec::new();
    }
    let mut alignments = Vec::new();
    if alignments.try_reserve_exact(blocks.len()).is_err() {
        return Vec::new();
    }
    let mut bits = 0_u64;
    for block in blocks {
        alignments.push(alignment_after(start_alignment, bits));
        bits = bits.wrapping_add(block.original.map_or(0, |original| original.len));
    }
    workers::on_workers(blocks.len(), most_workers, stop, |index, stop| {
        let (block, &alignment) = (blocks.get(index)?, alignments.get(index)?);
        if stop.reached() {
            return None;
        }
        clear_alignment_sensitive();
        let (plan, changed) =
            plan_proven_submatch_block(block, alignment, options, floor_options, stop);
        // Stops only move forward: one not reached now left the search whole.
        if stop.reached() {
            return None;
        }
        Some(ProvenSubmatchBlock {
            plan,
            changed,
            alignment,
            sensitive: alignment_sensitive(),
        })
    })
}

/// Plan a block kept from a worker again in order, without a stop, and report
/// whether the plans differ.
fn verify_proven_submatch_block(
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    floor_options: &Options,
    planned: &ProvenSubmatchBlock,
) {
    let moved = alignment != planned.alignment;
    let (expected, changed) = plan_proven_submatch_block(
        block,
        alignment,
        options,
        floor_options,
        &mut SearchStop::never(),
    );
    if changed == planned.changed
        && same_plans(
            std::slice::from_ref(&expected),
            std::slice::from_ref(&planned.plan),
        )
    {
        workers::note(format_args!("kept proven-submatch block, moved {moved}"));
    } else {
        workers::mismatch(format_args!(
            "proven-submatch block at alignment {alignment}, moved {moved}"
        ));
    }
}

/// Build the proven-before-feedback floor as a separate route, so its locally
/// smaller spelling cannot hide the ordinary replay's fixed point.
pub(crate) fn plan_integrated_proven_source_route(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    let mut output_bits = 0_u64;
    let floor_options = options.without_exhaustive();
    let mut plan_cache = CanonicalPlanCache::new();

    for block in blocks {
        if stop.reached() {
            return None;
        }
        let alignment = alignment_after(start_alignment, output_bits);
        let base = plan_block_cached(block, alignment, &floor_options, &mut plan_cache);
        let base =
            improve_plan_with_integrated_proven_floor(block, alignment, &floor_options, true, base);
        let base = improve_plan_with_short_family_floor(block, &floor_options, base);
        let plan = plan_block_with_complete_integrated_proven_search(
            block,
            alignment,
            &floor_options,
            base,
            &mut *stop,
        );
        append_output_plan(&mut plans, &mut output_bits, plan, true)?;
    }

    Some(finish_plan(plans, options))
}

/// Greedily merge adjacent blocks of a selected Huffman seed using
/// deterministic floors. The work is linear in the block count, so it may
/// finish after the main deadline.
pub(crate) fn plan_terminal_merge_route(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    if blocks.len() < 2 || blocks.len() > MAX_GREEDY_SOURCE_BLOCKS || stop.reached() {
        return None;
    }
    let mut plan_cache = CanonicalPlanCache::new();
    let fallback = direct_structural_plan(blocks, start_alignment, options, &mut plan_cache)?;
    let candidate = sequential_plan_with_source_search(
        blocks,
        start_alignment,
        options,
        AdjacentMergeSearch::LongRun,
        SourceBlockSearch::Floor,
        &mut plan_cache,
        stop,
        None,
    )?;
    (total_bits(&candidate) < total_bits(&fallback)).then(|| finish_plan(candidate, options))
}

/// Bounded replay planner for the fragmented collection (M11): recode each
/// block, price source-boundary merges and test decoded-eighth splits. Repeated
/// replays reach nested cuts.
pub(crate) fn plan_fragmented_replay(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
) -> Option<Vec<PlannedBlock>> {
    if blocks.is_empty()
        || blocks.len() > MAX_FRAGMENTED_REPLAY_BLOCKS
        || blocks
            .iter()
            .any(|block| block.source_type == SourceBlockType::Stored)
    {
        return None;
    }

    let mut plan_cache = CanonicalPlanCache::new();
    let mut best = mandatory_token_floor_plan(blocks, start_alignment, options, &mut plan_cache)?;
    if let Some(grouped) = source_aligned_huffman_floor_with_limit(
        blocks,
        start_alignment,
        options,
        MAX_FRAGMENTED_REPLAY_BLOCKS,
        &mut plan_cache,
    ) {
        if total_bits(&grouped) < total_bits(&best) {
            best = grouped;
        }
    }
    if let Some(split) = plan_compact_source_split_floor_cached(
        blocks,
        start_alignment,
        options,
        &mut plan_cache,
        false,
        &mut SearchStop::never(),
    ) {
        if split.len() <= MAX_FRAGMENTED_REPLAY_BLOCKS && total_bits(&split) < total_bits(&best) {
            best = split;
        }
    }
    Some(best)
}

/// Build the 4,096-token collected candidate (M11). It is replayed as its own
/// lineage because on highly fragmented streams it can overtake the 8,192-token
/// floor after several replays. `stream_bytes` is the encoded length of the
/// stream `blocks` came from.
pub(crate) fn fragmented_collect_seed(
    blocks: &[ParsedBlock],
    stream_bytes: usize,
    start_alignment: u8,
    options: &Options,
) -> Option<Vec<PlannedBlock>> {
    if !options.exhaustive
        || blocks.len() < FRAGMENTED_COLLECT_MIN_SOURCE_BLOCKS
        || !(DEFAULT_LONG_MERGE_MIN..=DEFAULT_LONG_MERGE_MAX)
            .contains(&encoded_source_bytes(blocks, stream_bytes))
        || blocks
            .iter()
            .any(|block| block.source_type == SourceBlockType::Stored)
    {
        return None;
    }

    let collected = collect_huffman_runs_with_limits(
        blocks,
        FRAGMENTED_COLLECT_MAX_TOKENS,
        COLLECTED_RUN_MAX_PLAIN,
    )?;
    if collected.len() >= blocks.len()
        || !(2..=MAX_REGROUP_SOURCE_BLOCKS).contains(&collected.len())
    {
        return None;
    }
    let mut plan_cache = CanonicalPlanCache::new();
    direct_structural_plan(&collected, start_alignment, options, &mut plan_cache)
}

#[cfg(test)]
mod tests;
