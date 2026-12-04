// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Whole-stream route builders on the source and on rewritten lineages: the
//! deft4j source route (M1), the no-split route and its continuation (M2,
//! M2c), D4's source-layout candidate and original-source Max (source max),
//! with the Default, Max and terminal-merge replans that continue a lineage.

use crate::progress::{Progress, RouteProgress};
use crate::{Options, Result};

use super::gates::{deft4j_source_route_eligible, narrow_source_route_eligible};
use super::{
    build_candidate, build_candidate_from_established_floor, build_candidate_from_plans,
    build_candidate_from_plans_with_progress, candidate_progress, parse_validated_rewrite,
    rewritten_input, source_candidate, Candidate, CandidateInput, ReplayPlanner, StreamIdentity,
    CUMULATIVE_NO_SPLIT_MIN_SOURCE_BLOCKS, DEFAULT_RAW_REPLAY_LIMIT, MAX_RAW_REPLAY_LIMIT,
};
use crate::deflate::block::plan_block;
use crate::deflate::model::{alignment_after, same_tokens, ParsedBlock, PlannedBlock};
use crate::deflate::search::{
    plan_block_with_seeded_narrow_search, plan_length_family_chain, plan_respell_from_literals,
};
use crate::deflate::source_recode::plan_source_blocks;
use crate::deflate::stop::{Deadline, SearchStop};
use crate::deflate::stream::{
    plan_source_individual_no_split_route, plan_source_no_split_route, plan_stream_with_progress,
    plan_terminal_merge_route,
};
use crate::deflate::workers;

/// Run one original-source Max search, with progress heartbeats only when
/// reports are enabled.
pub(super) fn build_source_max_candidate(
    source: CandidateInput<'_>,
    options: &Options,
    progress: Progress,
    deadline: &Deadline,
    integrated_compact_proven: bool,
    expired: &mut SearchStop<'_>,
) -> Result<Candidate> {
    if !progress.enabled() {
        let candidate = build_candidate_from_established_floor(
            source,
            options,
            MAX_RAW_REPLAY_LIMIT,
            integrated_compact_proven,
            true,
            expired,
        )?;
        return Ok(if candidate.route == "Original source" {
            candidate
        } else {
            candidate.named("Columbo source max route")
        });
    }

    build_source_max_candidate_verbose(
        source,
        options,
        progress,
        deadline,
        integrated_compact_proven,
        expired,
    )
}

fn build_source_max_candidate_verbose(
    source: CandidateInput<'_>,
    options: &Options,
    progress: Progress,
    deadline: &Deadline,
    integrated_compact_proven: bool,
    expired: &mut SearchStop<'_>,
) -> Result<Candidate> {
    let (step, details) = progress.start_detailed(
        "Columbo source max route",
        source.meaningful_bits,
        deadline.remaining(),
    );
    // Workers check the stop itself; this thread also reports progress.
    let shared = expired.share();
    let mut monitored_expired = || {
        details.heartbeat();
        if deadline.soft_expired() {
            details.finalizing_after_soft_deadline(deadline.grace);
        }
        let should_stop = expired.reached();
        if should_stop && deadline.was_triggered() {
            details.deadline_reached();
        }
        should_stop
    };
    let mut monitored_stop = SearchStop::monitored(&mut monitored_expired, shared);
    match build_candidate_with_progress(
        source,
        options,
        MAX_RAW_REPLAY_LIMIT,
        integrated_compact_proven,
        &mut monitored_stop,
        &details,
    ) {
        Ok(candidate) if candidate.route == "Original source" => {
            details.stopped("No complete source-max plan was available");
            step.finish(None);
            Ok(candidate)
        }
        Ok(candidate) => {
            let candidate = candidate.named("Columbo source max route");
            step.finish(Some(candidate_progress(
                &candidate,
                source.meaningful_bits,
                candidate.is_strictly_smaller_than_source(source),
            )));
            Ok(candidate)
        }
        Err(error) => {
            step.fail();
            Err(error)
        }
    }
}

/// Build the direct deft4j-derived source candidate (M1) without replay.
pub(super) fn build_deft4j_source_candidate(
    source: CandidateInput<'_>,
    options: &Options,
    expired: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let Some(plans) = plan_source_blocks(source.blocks, 0, options, &mut *expired) else {
        return Ok(None);
    };
    build_candidate_from_plans(source, plans, options, 0, ReplayPlanner::Full, expired)
        .map(|candidate| Some(candidate.named("deft4j-derived source")))
}

/// Build D4's candidate in the source's own block layout. Each nonempty block
/// is seeded with the smallest of its ordinary plan, its length-family chain
/// and its re-spell from literals, then searched from that seed with the
/// no-split route's narrow whole-block search, which adds the large-source
/// length bands. A stop reached before a block starts leaves no candidate; a
/// block whose search the stop cuts short keeps its best plan so far.
pub(super) fn build_source_family_candidate(
    source: CandidateInput<'_>,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let mut plans = Vec::new();
    if plans.try_reserve_exact(source.blocks.len()).is_err() {
        return Ok(None);
    }
    let mut speculated = speculate_source_family(source.blocks, options, stop);
    let mut alignment = 0_u8;
    for (index, block) in source.blocks.iter().enumerate() {
        if block.plain.is_empty() {
            continue;
        }
        if stop.reached() {
            return Ok(None);
        }
        // A block planned on a worker is kept when its alignment is unchanged or its planning met no choice that alignment could
        // change.
        let plan = match speculated.get_mut(index).and_then(Option::take) {
            Some((plan, planned_at, sensitive)) if alignment == planned_at || !sensitive => {
                if workers::VERIFY {
                    let moved = alignment != planned_at;
                    let expected = plan_source_family_block(block, alignment, options, stop);
                    if crate::deflate::block::same_plans(
                        std::slice::from_ref(&expected),
                        std::slice::from_ref(&plan),
                    ) {
                        workers::note(format_args!("kept D4 block, moved {moved}"));
                    } else {
                        workers::mismatch(format_args!(
                            "D4 block {index}, alignment {alignment}, moved {moved}"
                        ));
                    }
                }
                plan
            }
            _ => plan_source_family_block(block, alignment, options, stop),
        };
        alignment = alignment_after(alignment, plan.bits);
        plans.push(plan);
    }
    build_candidate_from_plans(source, plans, options, 0, ReplayPlanner::Full, stop)
        .map(|candidate| Some(candidate.named("source layout")))
}

/// D4's plan of one nonempty block at `alignment`.
fn plan_source_family_block(
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> PlannedBlock {
    let ordinary = plan_block(block, alignment, options, &mut *stop);
    let mut seed = plan_length_family_chain(block, alignment, options, ordinary.bits, stop)
        .unwrap_or(ordinary);
    if let Some(respelled) = plan_respell_from_literals(block, alignment, options, seed.bits, stop)
    {
        seed = respelled;
    }
    plan_block_with_seeded_narrow_search(block, alignment, options, false, seed, stop)
}

/// D4's source tokens per worker. On the Default inputs, D4 cost
/// at least about 215 ns per token in order, and starting a worker costs about
/// 24 µs, so 1,024 tokens give a worker at least eight times its start-up cost
/// in work.
const SOURCE_FAMILY_TOKENS_PER_WORKER: usize = 1 << 10;

/// Every nonempty block's D4 plan made on workers at the alignment the
/// blocks' original bits give it, with that alignment and whether another
/// could change the plan. Empty for fewer than two nonempty blocks or too
/// little work, or when the stop cannot be shared; a block the stop reached
/// first is left to the walk.
#[allow(clippy::type_complexity)]
fn speculate_source_family(
    blocks: &[ParsedBlock],
    options: &Options,
    stop: &SearchStop<'_>,
) -> Vec<Option<(PlannedBlock, u8, bool)>> {
    let nonempty = blocks
        .iter()
        .filter(|block| !block.plain.is_empty())
        .count();
    if nonempty < 2 {
        return Vec::new();
    }
    let tokens = blocks.iter().map(|block| block.tokens.len()).sum::<usize>();
    let most_workers = workers::most_workers(tokens, SOURCE_FAMILY_TOKENS_PER_WORKER);
    if most_workers < 2 {
        return Vec::new();
    }
    let mut alignments = Vec::new();
    if alignments.try_reserve_exact(blocks.len()).is_err() {
        return Vec::new();
    }
    let mut bits = 0_u64;
    for block in blocks {
        alignments.push((bits % 8) as u8);
        bits = bits.wrapping_add(block.original.map_or(0, |original| original.len));
    }
    plan_source_family_on_workers(blocks, &alignments, most_workers, options, stop)
}

/// Each nonempty block's D4 plan at its alignment in `alignments`,
/// made on up to `most_workers` workers, with that alignment and whether
/// another could change the plan.
#[allow(clippy::type_complexity)]
fn plan_source_family_on_workers(
    blocks: &[ParsedBlock],
    alignments: &[u8],
    most_workers: usize,
    options: &Options,
    stop: &SearchStop<'_>,
) -> Vec<Option<(PlannedBlock, u8, bool)>> {
    workers::on_workers(blocks.len(), most_workers, stop, |index, stop| {
        let (block, &alignment) = (blocks.get(index)?, alignments.get(index)?);
        if block.plain.is_empty() || stop.reached() {
            return None;
        }
        crate::deflate::block::clear_alignment_sensitive();
        let plan = plan_source_family_block(block, alignment, options, stop);
        Some((
            plan,
            alignment,
            crate::deflate::block::alignment_sensitive(),
        ))
    })
}

/// Build the no-split source candidate (M2) with the pruning policy chosen by
/// block count.
pub(super) fn build_narrow_source_candidate(
    source: CandidateInput<'_>,
    options: &Options,
    expired: &mut SearchStop<'_>,
    refinement_stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let individual_prune = !cumulative_no_split_has_priority(source.blocks);
    build_narrow_source_candidate_with_policy(
        source,
        options,
        individual_prune,
        expired,
        refinement_stop,
    )
}

pub(super) fn build_complementary_narrow_source_candidate(
    source: CandidateInput<'_>,
    options: &Options,
    expired: &mut SearchStop<'_>,
    refinement_stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let individual_prune = cumulative_no_split_has_priority(source.blocks);
    build_narrow_source_candidate_with_policy(
        source,
        options,
        individual_prune,
        expired,
        refinement_stop,
    )
}

fn cumulative_no_split_has_priority(blocks: &[ParsedBlock]) -> bool {
    let nonempty_blocks = blocks
        .iter()
        .filter(|block| !block.plain.is_empty())
        .count();
    cumulative_no_split_count_has_priority(nonempty_blocks)
}

fn cumulative_no_split_count_has_priority(nonempty_blocks: usize) -> bool {
    nonempty_blocks >= CUMULATIVE_NO_SPLIT_MIN_SOURCE_BLOCKS
}

fn build_narrow_source_candidate_with_policy(
    source: CandidateInput<'_>,
    options: &Options,
    individual_prune: bool,
    expired: &mut SearchStop<'_>,
    refinement_stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let plans = if individual_prune {
        plan_source_individual_no_split_route(source.blocks, 0, options, &mut *expired)
    } else {
        plan_source_no_split_route(source.blocks, 0, options, &mut *expired)
    };
    let Some(plans) = plans else {
        return Ok(None);
    };
    let mut candidate =
        build_candidate_from_plans(source, plans, options, 0, ReplayPlanner::Full, expired)?;
    if candidate_exposes_new_parent(&candidate, source) && !refinement_stop.reached() {
        let refined = refine_with_default_planner(
            &candidate,
            options,
            source.decoded_limit,
            source.identity,
            refinement_stop,
        )?;
        // A deadline can stop the refinement, so Max keeps the walk it
        // replaces.
        candidate.replace_keeping_parent(refined, options.exhaustive);
    }
    Ok(Some(candidate.named(if individual_prune {
        "Individual no-split source"
    } else {
        "No-split source"
    })))
}

/// Whether a route changed block boundaries or token spellings, giving the
/// Default planner a new input worth one replay. A new Huffman header alone
/// does not: Max has already priced those tokens with a superset of headers.
pub(super) fn candidate_exposes_new_parent(
    candidate: &Candidate,
    source: CandidateInput<'_>,
) -> bool {
    candidate.data.as_slice() != source.compressed
        && (candidate.plans.len() != source.blocks.len()
            || candidate
                .plans
                .iter()
                .zip(source.blocks)
                .any(|(plan, block)| {
                    plan.plain.len() != block.plain.len()
                        || (!std::sync::Arc::ptr_eq(&plan.tokens, &block.tokens)
                            && !same_tokens(&plan.tokens, &block.tokens))
                }))
}

/// Run the deft4j route on a rewritten floor, for when the direct deft4j gain
/// is weak.
pub(super) fn build_deft4j_seed_candidate(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    expired: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let stream =
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    if !deft4j_source_route_eligible(&stream.blocks) {
        return Ok(None);
    }
    let source = rewritten_input(candidate, &stream, decoded_limit, identity);
    build_deft4j_source_candidate(source, options, expired)
}

pub(super) fn refine_with_default_planner(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    expired: &mut SearchStop<'_>,
) -> Result<Candidate> {
    refine_with_default_planner_and_change(candidate, options, decoded_limit, identity, expired)
        .map(|(candidate, _)| candidate)
}

/// Replan a rewritten candidate with the Default planner and report whether the
/// result changed blocks or tokens.
pub(super) fn refine_with_default_planner_and_change(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    expired: &mut SearchStop<'_>,
) -> Result<(Candidate, bool)> {
    let stream =
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    let source = rewritten_input(candidate, &stream, decoded_limit, identity);
    let floor_options = options.without_exhaustive();
    let refined = build_candidate(source, &floor_options, DEFAULT_RAW_REPLAY_LIMIT, expired)?
        .named("Default refinement");
    let exposes_new_parent = candidate_exposes_new_parent(&refined, source);
    Ok((refined, exposes_new_parent))
}

pub(super) fn refine_with_no_split_route(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    route_stop: &mut SearchStop<'_>,
    refinement_stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    let stream =
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    if !narrow_source_route_eligible(&stream.blocks, candidate.data.len()) {
        return Ok(None);
    }
    let source = rewritten_input(candidate, &stream, decoded_limit, identity);
    build_narrow_source_candidate(source, options, route_stop, refinement_stop)
}

pub(super) fn changed_parent_no_split_should_continue(
    exposes_new_parent: bool,
    refined: &Candidate,
    parent: &Candidate,
    completed_no_split: Option<&Candidate>,
) -> bool {
    exposes_new_parent
        && refined.is_strictly_smaller_than(parent)
        && completed_no_split.is_some_and(|no_split| refined.is_strictly_smaller_than(no_split))
}

/// Whether a completed no-split candidate gets one no-split continuation
/// (M2c). Sibling sizes do not decide this, since a smaller sibling may have a
/// different topology.
pub(super) fn changed_narrow_parent_should_continue(
    exposes_new_parent: bool,
    narrow: &Candidate,
    source: CandidateInput<'_>,
) -> bool {
    exposes_new_parent && narrow.is_strictly_smaller_than_source(source)
}

pub(super) fn refine_with_max_planner(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    expired: &mut SearchStop<'_>,
) -> Result<Candidate> {
    let stream =
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    let source = rewritten_input(candidate, &stream, decoded_limit, identity);
    build_candidate(source, options, MAX_RAW_REPLAY_LIMIT, expired)
        .map(|candidate| candidate.named("Columbo max refinement"))
}

/// Apply one linear merge cleanup to a selected seed: price only adjacent
/// merges with bounded table floors, then settle the smaller list with at most
/// two Default replays while time remains.
pub(super) fn refine_with_terminal_merge(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    expired: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    if expired.reached() {
        return Ok(None);
    }
    let stream =
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    let floor_options = options.without_exhaustive();
    let Some(plans) = plan_terminal_merge_route(&stream.blocks, 0, &floor_options, expired) else {
        return Ok(None);
    };
    let source = rewritten_input(candidate, &stream, decoded_limit, identity);
    build_candidate_from_plans(
        source,
        plans,
        &floor_options,
        2,
        ReplayPlanner::Full,
        expired,
    )
    .map(|candidate| Some(candidate.named("Columbo terminal merge")))
}

/// Build the source-max candidate with progress reporting. It is separate so
/// quiet runs do not read clocks or update progress state in hot loops.
fn build_candidate_with_progress(
    source: CandidateInput<'_>,
    options: &Options,
    replay_limit: usize,
    integrated_compact_proven: bool,
    expired: &mut SearchStop<'_>,
    progress: &RouteProgress,
) -> Result<Candidate> {
    let Some(plans) = plan_stream_with_progress(
        source.blocks,
        source.compressed.len(),
        0,
        options,
        true,
        integrated_compact_proven,
        &mut *expired,
        progress,
    ) else {
        return source_candidate(source, options);
    };
    build_candidate_from_plans_with_progress(
        source,
        plans,
        options,
        replay_limit,
        ReplayPlanner::Full,
        expired,
        Some(progress),
        true,
    )
}

#[cfg(test)]
mod tests;
