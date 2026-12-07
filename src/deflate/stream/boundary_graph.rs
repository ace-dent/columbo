// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Choose block layouts by dynamic programming over cut positions.
//!
//! The source-aligned floor chooses which runs of consecutive source blocks to
//! merge, keeping only original boundaries; Huffman prices do not depend on bit
//! alignment, so one price per range keeps that program exact. The global
//! boundary graph adds new cuts, inside matches and from the entropy-state
//! scout among them, and keeps one state per bit residue, so stored and Huffman
//! ranges compete at their real alignment. Each edge is priced once and rebuilt
//! from its template when the shortest path is resolved.

use crate::deflate::block::{
    plan_block_cached, plan_reusable_block, plan_reusable_block_unstored, reusable_original_bits,
    store_block_plan, stored_block_plan, CanonicalPlanCache, ReusableBlockPlan,
};
use crate::deflate::header::score_existing_dynamic;
use crate::deflate::model::{
    DynamicPlan, OriginalBits, ParsedBlock, PlannedBlock, Representation, SourceBlockType, Token,
};
use crate::deflate::search::{
    improve_plan_with_deft4j_tree_floor, improve_plan_with_floor,
    improve_plan_with_same_distance_floor, improve_plan_with_short_family_floor,
    replay_extended_floor, replay_table_ladder, same_distance_opportunities,
    try_clone_planned_block,
};
use crate::deflate::stop::SearchStop;
use crate::deflate::workers;
use crate::progress::RouteProgress;
use crate::sort::SortShared;
use crate::Options;

use super::entropy_scout::entropy_state_boundary_cuts;
use super::pool::{Found, PricedEdge, Search};
use super::{
    add_cut, add_eighth_cuts, add_exact_eighth_cuts, include_inside_match_cuts, make_range,
    overlapping_source_range, push_cut, push_optional_cut, sort_cuts_by_plain, total_bits,
    try_shared_slice, Composite, Cut, SourceSpan, COLLECTED_RUN_MAX_TOKENS, MAX_BOUNDARY_DP_CUTS,
    MAX_MERGED_PLAIN, MAX_MERGED_TOKENS, MAX_REGROUP_SOURCE_BLOCKS,
};

/// Minimum decoded size for the deadline-independent whole-stream replay;
/// smaller streams reach its result within their normal search slice.
const WHOLE_STREAM_RECODE_MIN_PLAIN: usize = 100_000;
const WHOLE_STREAM_REPLAY_MARGIN_BITS: u64 = 256;

/// Whether to run the global boundary graph before the source-order search once
/// a complete incumbent exists: with several same-distance repartition runs,
/// distant cuts can pay off together.
pub(super) fn established_boundary_graph_priority(blocks: &[ParsedBlock]) -> bool {
    if blocks.is_empty() || blocks.len() > 2 {
        return false;
    }
    let Some(token_count) = blocks.iter().try_fold(0_usize, |total, block| {
        total.checked_add(block.tokens.len())
    }) else {
        return false;
    };
    let Some(plain_count) = blocks
        .iter()
        .try_fold(0_usize, |total, block| total.checked_add(block.plain.len()))
    else {
        return false;
    };
    token_count <= COLLECTED_RUN_MAX_TOKENS
        && plain_count >= WHOLE_STREAM_RECODE_MIN_PLAIN
        && same_distance_opportunities(blocks).repartition_runs >= 2
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_global_boundary_graph(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    allow_regroup: bool,
    plan_cache: &mut CanonicalPlanCache,
    stop: &mut SearchStop<'_>,
    progress: &RouteProgress,
    detailed_progress: Option<&RouteProgress>,
) -> Option<Vec<PlannedBlock>> {
    progress.phase(
        "Building global boundary graph",
        blocks.len(),
        "source block",
        "source blocks",
    );
    let composite = Composite::new(blocks)?;
    let mut cuts = choose_cuts(&composite, options.exhaustive, allow_regroup)?;
    if options.exhaustive && cuts.len() < MAX_BOUNDARY_DP_CUTS && !stop.reached() {
        progress.activity("Scouting entropy-state boundaries");
        if let Some(scouted) = entropy_state_boundary_cuts(&composite, options.strict, stop) {
            for cut in scouted {
                if push_optional_cut(&mut cuts, &composite, cut).is_none() {
                    break;
                }
            }
            sort_cuts_by_plain(&mut cuts);
        }
    }
    if cuts.len() <= 2 {
        return None;
    }

    progress.phase(
        "Pricing block boundaries",
        cuts.len().saturating_sub(1),
        "cut anchor",
        "cut anchors",
    );
    let candidate = boundary_dp(
        blocks,
        &composite,
        &cuts,
        start_alignment,
        options,
        allow_regroup,
        plan_cache,
        stop,
        detailed_progress,
    )?;
    progress.advance(cuts.len().saturating_sub(1));
    progress.checkpoint("Boundary result", total_bits(&candidate), candidate.len());
    Some(candidate)
}

/// Find the cheapest grouping of Huffman source blocks at their original
/// boundaries by pricing every contiguous range (36 for eight blocks), before
/// deep search can use up the deadline.
pub(super) fn source_aligned_huffman_floor(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    plan_cache: &mut CanonicalPlanCache,
) -> Option<Vec<PlannedBlock>> {
    source_aligned_huffman_floor_with_limit(
        blocks,
        start_alignment,
        options,
        MAX_REGROUP_SOURCE_BLOCKS,
        plan_cache,
    )
}

pub(super) fn source_aligned_huffman_floor_with_limit(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    max_blocks: usize,
    plan_cache: &mut CanonicalPlanCache,
) -> Option<Vec<PlannedBlock>> {
    if !(2..=max_blocks).contains(&blocks.len())
        || blocks
            .iter()
            .any(|block| block.source_type == SourceBlockType::Stored)
    {
        return None;
    }

    let composite = Composite::new(blocks)?;
    // Deterministic and deadline-independent; Max keeps the result as an upper
    // bound for deeper searches.
    let structural_options = options.without_exhaustive();

    struct Node {
        bits: u64,
        previous: usize,
        plan: SourceAlignedPlan,
    }

    /// A template rebuilds its payload from the composite; a recode has its own
    /// spelling, so it keeps its complete plan.
    enum SourceAlignedPlan {
        Template(PlanTemplate),
        Recode(PlannedBlock),
    }

    let mut best: Vec<Option<Node>> = Vec::new();
    best.try_reserve_exact(blocks.len().checked_add(1)?).ok()?;
    best.resize_with(blocks.len() + 1, || None);
    let mut prefix_bits = Vec::new();
    prefix_bits
        .try_reserve_exact(blocks.len().checked_add(1)?)
        .ok()?;
    prefix_bits.resize(blocks.len() + 1, u64::MAX);
    prefix_bits[0] = 0;
    let mut ahead = aligned_ranges_ahead(
        blocks,
        &composite,
        start_alignment,
        &structural_options,
        plan_cache,
    );

    for end_index in 1..=blocks.len() {
        for start_index in 0..end_index {
            let prefix = prefix_bits[start_index];
            if prefix == u64::MAX {
                continue;
            }
            let Some((start, end)) = aligned_range(&composite, start_index, end_index) else {
                continue;
            };

            let (template, recode) = match ahead
                .as_mut()
                .and_then(|ahead| ahead.get_mut(range_slot(start_index, end_index))?.take())
            {
                Some(priced) => {
                    let (template, recode) = priced?;
                    if workers::VERIFY {
                        verify_aligned(
                            blocks,
                            &composite,
                            (start_index, start),
                            (end_index, end),
                            start_alignment,
                            &structural_options,
                            plan_cache,
                            (&template, recode.as_ref()),
                        );
                    }
                    (template, recode)
                }
                None => {
                    let base = aligned_base(
                        blocks,
                        &composite,
                        (start_index, start),
                        (end_index, end),
                        start_alignment,
                        &structural_options,
                        plan_cache,
                    )?;
                    let recode = aligned_recode(
                        blocks.len(),
                        (start_index, end_index),
                        base.range.as_ref().unwrap_or(&blocks[start_index]),
                        base.base,
                        base.template.bits,
                        start_alignment,
                        &structural_options,
                    );
                    (base.template, recode)
                }
            };
            let (candidate_bits, candidate_plan) = match recode {
                Some(recode) => (recode.bits, SourceAlignedPlan::Recode(recode)),
                None => {
                    if matches!(template.representation, Representation::Stored) {
                        // Stored output's price depends on the prefix
                        // alignment; only the eight-state boundary DP handles
                        // that.
                        continue;
                    }
                    (template.bits, SourceAlignedPlan::Template(template))
                }
            };
            let bits = prefix.checked_add(candidate_bits)?;
            if bits < prefix_bits[end_index] {
                prefix_bits[end_index] = bits;
                best[end_index] = Some(Node {
                    bits,
                    previous: start_index,
                    plan: candidate_plan,
                });
            }
        }
    }

    let mut at = blocks.len();
    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    while at != 0 {
        let node = best[at].take()?;
        debug_assert_eq!(node.bits, prefix_bits[at]);
        let first = composite.sources[node.previous];
        let last = composite.sources[at - 1];
        plans.push(match node.plan {
            SourceAlignedPlan::Template(template) => template.instantiate(
                &composite,
                Cut {
                    token: first.token_start,
                    plain: first.plain_start,
                },
                Cut {
                    token: last.token_end,
                    plain: last.plain_end,
                },
            )?,
            SourceAlignedPlan::Recode(plan) => plan,
        });
        at = node.previous;
    }
    plans.reverse();
    Some(plans)
}

/// The cuts that bound source blocks `start_index..end_index`, unless the
/// range is too large to merge.
fn aligned_range(
    composite: &Composite,
    start_index: usize,
    end_index: usize,
) -> Option<(Cut, Cut)> {
    let first = composite.sources[start_index];
    let last = composite.sources[end_index - 1];
    let start = Cut {
        token: first.token_start,
        plain: first.plain_start,
    };
    let end = Cut {
        token: last.token_end,
        plain: last.plain_end,
    };
    (end.token - start.token <= MAX_MERGED_TOKENS && end.plain - start.plain <= MAX_MERGED_PLAIN)
        .then_some((start, end))
}

/// The position of source blocks `start_index..end_index` among a floor's
/// ranges, in the floor's order. A floor on `n` blocks has `range_slot(0, n + 1)`
/// ranges.
fn range_slot(start_index: usize, end_index: usize) -> usize {
    end_index * (end_index - 1) / 2 + start_index
}

/// A source-aligned range's own plan, the template it offers the floor, and
/// for more than one source block, the merged range.
struct AlignedBase {
    template: PlanTemplate,
    base: PlannedBlock,
    range: Option<ParsedBlock>,
}

/// Plan source blocks `start_index..end_index` as one block from the planning
/// call's cache, and pick the template the floor prices: that plan or, for a
/// range of whole source blocks, their shared table when cheaper.
fn aligned_base(
    blocks: &[ParsedBlock],
    composite: &Composite,
    (start_index, start): (usize, Cut),
    (end_index, end): (usize, Cut),
    start_alignment: u8,
    structural_options: &Options,
    plan_cache: &mut CanonicalPlanCache,
) -> Option<AlignedBase> {
    // Huffman blocks have no alignment padding, so one price (including an
    // exact source block's original bits) is valid at every bit offset.
    if end_index - start_index == 1 {
        let block = &blocks[start_index];
        let base = plan_block_cached(block, start_alignment, structural_options, plan_cache);
        let template = PlanTemplate::try_from_planned(&base)?;
        return Some(AlignedBase {
            template,
            base,
            range: None,
        });
    }
    let range = make_range(composite, start, end)?;
    let base = plan_block_cached(&range, start_alignment, structural_options, plan_cache);
    let mut template = PlanTemplate::try_from_planned(&base)?;
    if let Some(shared) = shared_dynamic_plan(
        &blocks[start_index..end_index],
        &range.tokens,
        structural_options.strict,
    ) {
        if shared.bits < template.bits {
            template.bits = shared.bits;
            template.representation = Representation::Dynamic(shared);
        }
    }
    Some(AlignedBase {
        template,
        base,
        range: Some(range),
    })
}

/// A search for a cheaper spelling of a source-aligned range.
#[derive(Clone, Copy)]
enum RecodeKind {
    SameDistance,
    Deft4j,
    ShortFamily,
    WholeStream,
}

/// The searches the floor makes for a range, in the order it compares them.
/// A singleton range can be part of the best segmentation, so it carries its
/// same-distance spelling in this DP, not only in the all-singleton floor.
/// Same-distance runs can cross an erased source boundary, and deft4j rebuilds
/// a merged range before pruning matches, so a merged range gets those
/// searches and the short-length bands; each enforces its own model limits. A
/// container shares one deadline across its streams, so a large whole-stream
/// range gets one deadline-independent extended floor pass instead of the
/// same-distance search, which that floor starts with; an earlier frame then
/// cannot hide its best whole-stream spelling.
fn recode_kinds(singleton: bool, large_whole_stream: bool) -> &'static [RecodeKind] {
    match (singleton, large_whole_stream) {
        (true, _) => &[RecodeKind::SameDistance],
        (false, false) => &[
            RecodeKind::SameDistance,
            RecodeKind::Deft4j,
            RecodeKind::ShortFamily,
        ],
        (false, true) => &[
            RecodeKind::Deft4j,
            RecodeKind::ShortFamily,
            RecodeKind::WholeStream,
        ],
    }
}

/// Whether source blocks `start_index..end_index` of `block_count`, spelled as
/// `block`, are a large whole-stream range.
fn large_whole_stream(
    block_count: usize,
    (start_index, end_index): (usize, usize),
    block: &ParsedBlock,
) -> bool {
    end_index - start_index > 1
        && start_index == 0
        && end_index == block_count
        && block.plain.len() >= WHOLE_STREAM_RECODE_MIN_PLAIN
}

/// One search for a cheaper spelling of `block`, from `base`. Deterministic and
/// deadline-independent.
fn search_recode(
    kind: RecodeKind,
    block: &ParsedBlock,
    base: PlannedBlock,
    start_alignment: u8,
    structural_options: &Options,
) -> PlannedBlock {
    match kind {
        RecodeKind::SameDistance => {
            improve_plan_with_same_distance_floor(block, start_alignment, structural_options, base)
        }
        RecodeKind::Deft4j => {
            improve_plan_with_deft4j_tree_floor(block, start_alignment, structural_options, base)
        }
        RecodeKind::ShortFamily => {
            improve_plan_with_short_family_floor(block, structural_options, base)
        }
        RecodeKind::WholeStream => {
            improve_plan_with_floor(block, start_alignment, structural_options, true, base)
        }
    }
}

/// A whole-stream seed's extended floor replay, then its table ladder. A
/// changed tree can expose another spelling win, and a costlier table can be
/// the intermediate state the ladder needs.
fn replay_seed(
    mut recode: PlannedBlock,
    start_alignment: u8,
    structural_options: &Options,
) -> PlannedBlock {
    if let Some(replay) = replay_extended_floor(&recode, start_alignment, structural_options) {
        recode = replay;
    }
    if let Some(ladder) = replay_table_ladder(&recode, start_alignment, structural_options) {
        recode = ladder;
    }
    recode
}

/// The bits a large whole-stream seed is replayed within: the cheapest of the
/// template and every search's result, plus a margin that keeps weak seeds from
/// using later frames' shared time.
fn replay_bound<'a>(
    template_bits: u64,
    recodes: impl IntoIterator<Item = &'a Option<PlannedBlock>>,
) -> u64 {
    recodes
        .into_iter()
        .flatten()
        .map(|plan| plan.bits)
        .fold(template_bits, u64::min)
        .saturating_add(WHOLE_STREAM_REPLAY_MARGIN_BITS)
}

/// The cheapest of a range's searched spellings `recodes`, in the floor's
/// order, that is not stored and costs less than `template_bits`. For a large
/// whole-stream range, `replay` gives a seed within the replay bound by its
/// index.
fn select_recode(
    recodes: Vec<Option<PlannedBlock>>,
    template_bits: u64,
    large_whole_stream: bool,
    mut replay: impl FnMut(usize, PlannedBlock) -> PlannedBlock,
) -> Option<PlannedBlock> {
    let bound = replay_bound(template_bits, &recodes);
    let mut candidate_bits = template_bits;
    let mut selected = None;
    for (index, recode) in recodes.into_iter().enumerate() {
        let Some(mut recode) = recode else {
            continue;
        };
        if large_whole_stream && recode.bits <= bound {
            recode = replay(index, recode);
        }
        if !matches!(recode.representation, Representation::Stored) && recode.bits < candidate_bits
        {
            candidate_bits = recode.bits;
            selected = Some(recode);
        }
    }
    selected
}

/// The cheapest recode of source blocks `start_index..end_index` (`block`, the
/// source block or the merged range) that is not stored and costs less than
/// `template_bits`, searched in order from the range's own plan `base`.
/// Deterministic and deadline-independent.
fn aligned_recode(
    block_count: usize,
    (start_index, end_index): (usize, usize),
    block: &ParsedBlock,
    base: PlannedBlock,
    template_bits: u64,
    start_alignment: u8,
    structural_options: &Options,
) -> Option<PlannedBlock> {
    let large = large_whole_stream(block_count, (start_index, end_index), block);
    let kinds = recode_kinds(end_index - start_index == 1, large);
    // Each search but the last starts from a copy of `base`; the last takes it.
    let mut base = Some(base);
    let mut recodes = Vec::new();
    recodes.try_reserve_exact(kinds.len()).ok()?;
    for (index, &kind) in kinds.iter().enumerate() {
        let seed = if index + 1 == kinds.len() {
            base.take()
        } else {
            base.as_ref().and_then(try_clone_planned_block)
        };
        recodes.push(
            seed.map(|seed| search_recode(kind, block, seed, start_alignment, structural_options)),
        );
    }
    select_recode(recodes, template_bits, large, |_, recode| {
        replay_seed(recode, start_alignment, structural_options)
    })
}

/// A source-aligned range's priced plans, from its template and its recode.
type AlignedPrice = Option<(PlanTemplate, Option<PlannedBlock>)>;

/// Every source-aligned range's template, planned in the
/// floor's order on the calling thread from the planning call's cache, and its
/// recode, each of its searches run in a batch that the Normal route pool's
/// workers and the calling thread take from, largest range first, then each
/// large whole-stream seed's replay in a second batch. Searches are
/// deterministic and take no deadline, so the floor takes them as it would have
/// made them. A range whose plans could not be made maps to `None`, which ends
/// the floor if it reaches the range, as in order; a range one of whose
/// searches could not run is left to the floor. `None` without a pool.
///
/// The floor runs on two to eight source blocks, so it searches at least three
/// ranges; on the Default inputs it cost at least 0.8 ms in order, at least 267
/// µs per range, so every floor asks the pool.
///
/// Except for a large whole-stream range, whose seeds replay by their bits, a
/// search keeps its plan only while it could still be the range's recode: not
/// stored, below the template, and no costlier than the cheapest such plan
/// found so far. The floor takes the first of the cheapest, so a plan dropped
/// for costing more than another could not have been taken.
fn aligned_ranges_ahead(
    blocks: &[ParsedBlock],
    composite: &Composite,
    start_alignment: u8,
    structural_options: &Options,
    plan_cache: &mut CanonicalPlanCache,
) -> Option<Vec<Option<AlignedPrice>>> {
    if !super::pool::active() {
        return None;
    }
    let mut ranges = Vec::new();
    for end_index in 1..=blocks.len() {
        for start_index in 0..end_index {
            let Some((start, end)) = aligned_range(composite, start_index, end_index) else {
                continue;
            };
            let base = aligned_base(
                blocks,
                composite,
                (start_index, start),
                (end_index, end),
                start_alignment,
                structural_options,
                plan_cache,
            );
            ranges.try_reserve(1).ok()?;
            ranges.push(((start_index, end_index), base));
        }
    }
    let block_of = |index: usize| {
        let ((start_index, _), base) = &ranges[index];
        let base: &AlignedBase = base.as_ref()?;
        Some(base.range.as_ref().unwrap_or(&blocks[*start_index]))
    };
    let kinds_of = |index: usize| {
        let (pair, _) = ranges[index];
        block_of(index).map_or(&[][..], |block| {
            recode_kinds(
                pair.1 - pair.0 == 1,
                large_whole_stream(blocks.len(), pair, block),
            )
        })
    };

    // Every search, largest range first, so that no long search starts last.
    let mut searches = Vec::new();
    for index in 0..ranges.len() {
        for kind in 0..kinds_of(index).len() {
            searches.try_reserve(1).ok()?;
            searches.push((index, kind));
        }
    }
    searches.sort_shared_by_key(|&(index, _)| {
        std::cmp::Reverse(block_of(index).map_or(0, |block| block.tokens.len()))
    });
    let cheapest: std::sync::Arc<[std::sync::atomic::AtomicU64]> = ranges
        .iter()
        .map(|(_, base)| {
            std::sync::atomic::AtomicU64::new(base.as_ref().map_or(0, |base| base.template.bits))
        })
        .collect();
    // A range one of whose searches could not run is left to the floor.
    let mut complete = vec![true; ranges.len()];
    let mut batch: Vec<Search> = Vec::new();
    batch.try_reserve_exact(searches.len()).ok()?;
    for &(index, kind) in &searches {
        let base = ranges[index].1.as_ref();
        let (Some(base), Some(block), Some(seed)) = (
            base,
            block_of(index),
            base.and_then(|base| try_clone_planned_block(&base.base)),
        ) else {
            complete[index] = false;
            batch.push(Box::new(|| None));
            continue;
        };
        let block = block.clone();
        let (kind, template_bits) = (kinds_of(index)[kind], base.template.bits);
        let large = large_whole_stream(blocks.len(), ranges[index].0, &block);
        let (options, cheapest) = (structural_options.clone(), std::sync::Arc::clone(&cheapest));
        batch.push(Box::new(move || {
            let plan = search_recode(kind, &block, seed, start_alignment, &options);
            if large {
                return Some(Found::Plan(plan));
            }
            if matches!(plan.representation, Representation::Stored) || plan.bits >= template_bits {
                return None;
            }
            let cheaper =
                cheapest[index].fetch_min(plan.bits, std::sync::atomic::Ordering::Relaxed);
            (plan.bits <= cheaper).then_some(Found::Plan(plan))
        }));
    }
    let searched = super::pool::run_batch(batch)?;
    let mut recodes: Vec<Vec<Option<PlannedBlock>>> = Vec::new();
    recodes.try_reserve_exact(ranges.len()).ok()?;
    for index in 0..ranges.len() {
        recodes.push(vec![None; kinds_of(index).len()]);
    }
    for (search, &(index, kind)) in searches.iter().enumerate() {
        match searched.take(search) {
            Some(plan) => recodes[index][kind] = plan,
            None => complete[index] = false,
        }
    }
    drop(searched);

    // Then every large whole-stream seed within its replay bound; a seed whose
    // replay could not run is replayed when selected.
    let mut seeds = Vec::new();
    for index in 0..ranges.len() {
        let (Some(base), Some(block)) = (ranges[index].1.as_ref(), block_of(index)) else {
            continue;
        };
        if !complete[index] || !large_whole_stream(blocks.len(), ranges[index].0, block) {
            continue;
        }
        let bound = replay_bound(base.template.bits, &recodes[index]);
        for (kind, recode) in recodes[index].iter().enumerate() {
            if recode.as_ref().is_some_and(|plan| plan.bits <= bound) {
                seeds.try_reserve(1).ok()?;
                seeds.push((index, kind));
            }
        }
    }
    // Each seed's replay, by its position in `seeds`.
    let mut replays: Vec<Option<PlannedBlock>> = Vec::new();
    if !seeds.is_empty() {
        let mut batch: Vec<Search> = Vec::new();
        batch.try_reserve_exact(seeds.len()).ok()?;
        replays.try_reserve_exact(seeds.len()).ok()?;
        for &(index, kind) in &seeds {
            let seed = recodes[index][kind]
                .as_ref()
                .and_then(try_clone_planned_block);
            let options = structural_options.clone();
            batch.push(Box::new(move || {
                Some(Found::Plan(replay_seed(seed?, start_alignment, &options)))
            }));
        }
        let replayed = super::pool::run_batch(batch)?;
        for seed in 0..seeds.len() {
            replays.push(replayed.take(seed).flatten());
        }
    }

    let mut ahead = Vec::new();
    let slots = range_slot(0, blocks.len() + 1);
    ahead.try_reserve_exact(slots).ok()?;
    ahead.resize_with(slots, || None);
    for (index, (((start_index, end_index), base), recodes)) in
        ranges.into_iter().zip(recodes).enumerate()
    {
        let slot = &mut ahead[range_slot(start_index, end_index)];
        let Some(base) = base else {
            *slot = Some(None);
            continue;
        };
        if !complete[index] {
            // Searched in order when the floor reaches it.
            continue;
        }
        let large = large_whole_stream(
            blocks.len(),
            (start_index, end_index),
            base.range.as_ref().unwrap_or(&blocks[start_index]),
        );
        let recode = select_recode(recodes, base.template.bits, large, |kind, recode| {
            seeds
                .iter()
                .position(|&seed| seed == (index, kind))
                .and_then(|seed| replays[seed].take())
                .unwrap_or_else(|| replay_seed(recode, start_alignment, structural_options))
        });
        *slot = Some(Some((base.template, recode)));
    }
    Some(ahead)
}

/// Plan and search a source-aligned range priced ahead again in order, and
/// report whether its template and recode differ.
#[allow(clippy::too_many_arguments)]
fn verify_aligned(
    blocks: &[ParsedBlock],
    composite: &Composite,
    (start_index, start): (usize, Cut),
    (end_index, end): (usize, Cut),
    start_alignment: u8,
    structural_options: &Options,
    plan_cache: &mut CanonicalPlanCache,
    (template, recode): (&PlanTemplate, Option<&PlannedBlock>),
) {
    let same = aligned_base(
        blocks,
        composite,
        (start_index, start),
        (end_index, end),
        start_alignment,
        structural_options,
        plan_cache,
    )
    .is_some_and(|base| {
        let expected = aligned_recode(
            blocks.len(),
            (start_index, end_index),
            base.range.as_ref().unwrap_or(&blocks[start_index]),
            base.base,
            base.template.bits,
            start_alignment,
            structural_options,
        );
        base.template.bits == template.bits
            && base.template.source_type == template.source_type
            && std::mem::discriminant(&base.template.representation)
                == std::mem::discriminant(&template.representation)
            && match (expected, recode) {
                (Some(expected), Some(recode)) => crate::deflate::block::same_plans(
                    std::slice::from_ref(&expected),
                    std::slice::from_ref(recode),
                ),
                (None, None) => true,
                _ => false,
            }
    });
    if same {
        workers::note(format_args!("kept SAF range"));
    } else {
        workers::mismatch(format_args!("SAF range {start_index}..{end_index}"));
    }
}

/// Choose the cut anchors for the boundary graph.
pub(super) fn choose_cuts(
    composite: &Composite,
    exhaustive: bool,
    allow_regroup: bool,
) -> Option<Vec<Cut>> {
    let mut cuts = Vec::new();
    add_cut(&mut cuts, composite, 0)?;
    add_cut(&mut cuts, composite, composite.tokens.len())?;

    for source in &composite.sources {
        add_cut(&mut cuts, composite, source.token_start)?;
        add_cut(&mut cuts, composite, source.token_end)?;
        let token_count = source.token_end - source.token_start;
        let plain_count = source.plain_end - source.plain_start;
        if token_count >= 16 && plain_count >= 128 && (exhaustive || plain_count >= 32_768) {
            add_eighth_cuts(
                &mut cuts,
                composite,
                source.token_start,
                source.token_end,
                source.plain_start,
                source.plain_end,
                false,
            )?;
        }
        if exhaustive && token_count <= 512 {
            for token in (source.token_start + 32..source.token_end.saturating_sub(32)).step_by(32)
            {
                add_cut(&mut cuts, composite, token)?;
            }
        }
    }

    // Eighth cuts over each joined Huffman run let a boundary move away from
    // every original encoder flush point.
    if allow_regroup && composite.sources.len() <= MAX_REGROUP_SOURCE_BLOCKS {
        for (run_start, run_end) in huffman_runs(&composite.sources)? {
            let first = composite.sources[run_start];
            let last = composite.sources[run_end - 1];
            add_eighth_cuts(
                &mut cuts,
                composite,
                first.token_start,
                last.token_end,
                first.plain_start,
                last.plain_end,
                false,
            )?;

            // Pair and group cuts help when the winning stream keeps some
            // source boundaries but regroups their neighbors.
            for start in run_start..run_end {
                for end in start + 2..=run_end {
                    let first = composite.sources[start];
                    let last = composite.sources[end - 1];
                    add_eighth_cuts(
                        &mut cuts,
                        composite,
                        first.token_start,
                        last.token_end,
                        first.plain_start,
                        last.plain_end,
                        false,
                    )?;
                }
            }
        }
    }

    // Collect every token-boundary anchor first, so inside-match cuts cannot
    // crowd them out of the cut budget.
    sort_cuts_by_plain(&mut cuts);
    cuts.dedup_by_key(|cut| cut.plain);

    // Inside-match cuts enlarge the boundary graph, so Default adds them only
    // for compact composites.
    let mut inside_cuts = Vec::new();
    if include_inside_match_cuts(exhaustive, composite.tokens.len()) {
        for source in &composite.sources {
            let token_count = source.token_end - source.token_start;
            let plain_count = source.plain_end - source.plain_start;
            if token_count < 16 || plain_count < 128 || (!exhaustive && plain_count < 32_768) {
                continue;
            }
            add_exact_eighth_cuts(
                &mut inside_cuts,
                composite,
                source.token_start,
                source.token_end,
                source.plain_start,
                source.plain_end,
            )?;
        }
        if allow_regroup && composite.sources.len() <= MAX_REGROUP_SOURCE_BLOCKS {
            for (run_start, run_end) in huffman_runs(&composite.sources)? {
                let first = composite.sources[run_start];
                let last = composite.sources[run_end - 1];
                add_exact_eighth_cuts(
                    &mut inside_cuts,
                    composite,
                    first.token_start,
                    last.token_end,
                    first.plain_start,
                    last.plain_end,
                )?;
                for start in run_start..run_end {
                    for end in start + 2..=run_end {
                        let first = composite.sources[start];
                        let last = composite.sources[end - 1];
                        add_exact_eighth_cuts(
                            &mut inside_cuts,
                            composite,
                            first.token_start,
                            last.token_end,
                            first.plain_start,
                            last.plain_end,
                        )?;
                    }
                }
            }
        }
    }
    sort_cuts_by_plain(&mut inside_cuts);
    inside_cuts.dedup_by_key(|cut| cut.plain);
    for cut in inside_cuts {
        if cuts.len() >= MAX_BOUNDARY_DP_CUTS {
            break;
        }
        push_cut(&mut cuts, composite, cut)?;
    }
    sort_cuts_by_plain(&mut cuts);
    Some(cuts)
}

fn huffman_runs(sources: &[SourceSpan]) -> Option<Vec<(usize, usize)>> {
    let mut runs = Vec::new();
    runs.try_reserve(sources.len()).ok()?;
    let mut start = 0;
    while start < sources.len() {
        if sources[start].source_type == SourceBlockType::Stored {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < sources.len() && sources[end].source_type != SourceBlockType::Stored {
            end += 1;
        }
        if end - start >= 2 {
            runs.push((start, end));
        }
        start = end;
    }
    Some(runs)
}

/// A block's representation and bits without its payload; `instantiate`
/// rebuilds the block from a composite range.
#[derive(Clone)]
pub(super) struct PlanTemplate {
    representation: Representation,
    pub(super) bits: u64,
    source_type: SourceBlockType,
}

impl PlanTemplate {
    fn try_from_planned(plan: &PlannedBlock) -> Option<Self> {
        Some(Self {
            representation: plan.representation.try_clone()?,
            bits: plan.bits,
            source_type: plan.source_type,
        })
    }

    pub(super) fn instantiate(
        &self,
        composite: &Composite,
        start: Cut,
        end: Cut,
    ) -> Option<PlannedBlock> {
        Some(PlannedBlock {
            tokens: composite.materialize_range_tokens(start, end)?,
            plain: try_shared_slice(&composite.plain[start.plain..end.plain])?,
            representation: self.representation.try_clone()?,
            bits: self.bits,
            source_type: self.source_type,
        })
    }
}

#[derive(Clone)]
struct Previous {
    cut: usize,
    alignment: u8,
    plan: PlanTemplate,
}

#[derive(Clone)]
struct DpNode {
    bits: u64,
    previous: Option<Previous>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn boundary_dp(
    blocks: &[ParsedBlock],
    composite: &Composite,
    cuts: &[Cut],
    start_alignment: u8,
    options: &Options,
    allow_regroup: bool,
    plan_cache: &mut CanonicalPlanCache,
    stop: &mut SearchStop<'_>,
    progress: Option<&RouteProgress>,
) -> Option<Vec<PlannedBlock>> {
    if cuts.len() > MAX_BOUNDARY_DP_CUTS {
        return None;
    }
    let mut graph = BoundaryGraph::new(cuts.len(), start_alignment)?;
    let mut ahead = EdgesAhead::new(composite, cuts, options, allow_regroup);

    for start_index in 0..cuts.len() - 1 {
        if let Some(progress) = progress {
            progress.advance(start_index);
        }
        if stop.reached() {
            return None;
        }
        if graph.states[start_index].iter().all(Option::is_none) {
            continue;
        }

        for end_index in start_index + 1..cuts.len() {
            let start = cuts[start_index];
            let end = cuts[end_index];
            if !edge_allowed(composite, start, end, options.exhaustive, allow_regroup) {
                continue;
            }
            if stop.reached() {
                return None;
            }
            let edge = match ahead
                .as_mut()
                .and_then(|ahead| ahead.take(start_index, end_index, plan_cache))
            {
                Some((range, reusable)) => {
                    let edge =
                        finish_range_edge(blocks, composite, start, end, &range, reusable, options);
                    if workers::VERIFY {
                        verify_edge(blocks, composite, (start_index, start), end, options, &edge);
                    }
                    Some(edge)
                }
                None => prepare_edge(
                    blocks, composite, start, end, options, plan_cache, &mut *stop,
                ),
            };
            let Some(edge) = edge else {
                continue;
            };

            graph.consider(start_index, end_index, &edge, stop)?;
        }
    }

    graph.resolve(composite, cuts)
}

/// Range edges a program needs before its edges are asked of the pool. With every range asked, programs of at most 14 range edges lost about
/// 0.2 ms each on the pool, and edges cost at least about 4.3 µs each in order,
/// so 64 range edges cost at least about 0.28 ms in order.
const MIN_RANGE_EDGES: usize = 64;

/// Range edges asked ahead of the program, eight per worker.
const EDGES_IN_FLIGHT: usize = 64;
/// Range tokens and bytes the edges asked ahead may hold, besides
/// the first, which is always asked. 256 Ki tokens is about the largest range
/// the program makes, `MAX_MERGED_TOKENS`. On the eight inputs with the most
/// program time, these bounds held peak memory 13% above pricing in order,
/// against 32% with eight times as much, for 7% more wall time.
const TOKENS_IN_FLIGHT: usize = 1 << 18;
const PLAIN_IN_FLIGHT: usize = 1 << 21;

/// The program's range edges, those that span more than one
/// source block or part of one, priced ahead of it in its order. A range the
/// planning call's cache or this thread's plan store holds takes its price
/// from there, as the program would. Each other range goes to the Normal route
/// pool's worker its content selects, and its price joins this thread's store
/// when the program takes it, as the program's own pricing would have stored
/// it; a stored price is the complete plan for its key, so it equals the
/// worker's. Edge prices do not depend on alignment, so the program takes them
/// as it would have made them.
struct EdgesAhead<'a> {
    composite: &'a Composite,
    cuts: &'a [Cut],
    options: &'a Options,
    pairs: Vec<(usize, usize)>,
    /// The first pair not yet asked.
    next: usize,
    /// Asked edges, in order, with their ranges.
    asked: std::collections::VecDeque<((usize, usize), ParsedBlock, Price)>,
    tokens: usize,
    plain: usize,
}

impl<'a> EdgesAhead<'a> {
    /// `None` without a pool, or with fewer range edges than
    /// [`MIN_RANGE_EDGES`].
    fn new(
        composite: &'a Composite,
        cuts: &'a [Cut],
        options: &'a Options,
        allow_regroup: bool,
    ) -> Option<Self> {
        if !super::pool::active() {
            return None;
        }
        let mut pairs = Vec::new();
        for start_index in 0..cuts.len() - 1 {
            for end_index in start_index + 1..cuts.len() {
                let (start, end) = (cuts[start_index], cuts[end_index]);
                if edge_allowed(composite, start, end, options.exhaustive, allow_regroup)
                    && exact_source(composite, start, end).is_none()
                {
                    pairs.try_reserve(1).ok()?;
                    pairs.push((start_index, end_index));
                }
            }
        }
        (!pairs.is_empty() && pairs.len() >= workers::least_work(MIN_RANGE_EDGES)).then(|| Self {
            composite,
            cuts,
            options,
            pairs,
            next: 0,
            asked: std::collections::VecDeque::new(),
            tokens: 0,
            plain: 0,
        })
    }

    /// Ask for edges ahead, up to the bounds.
    fn fill(&mut self, plan_cache: &mut CanonicalPlanCache) {
        while let Some(&(start, end)) = self.pairs.get(self.next) {
            if !self.asked.is_empty()
                && (self.asked.len() >= EDGES_IN_FLIGHT
                    || self.tokens >= TOKENS_IN_FLIGHT
                    || self.plain >= PLAIN_IN_FLIGHT)
            {
                return;
            }
            self.next += 1;
            let Some(range) = make_range(self.composite, self.cuts[start], self.cuts[end]) else {
                continue;
            };
            let priced = match plan_cache
                .lookup_reusable(&range, self.options)
                .or_else(|| stored_block_plan(&range, self.options))
            {
                Some(reusable) => Price::Cached(reusable),
                None => Price::Asked(super::pool::price_edge(&range, self.options)),
            };
            self.tokens += range.tokens.len();
            self.plain += range.plain.len();
            if self.asked.try_reserve(1).is_err() {
                return;
            }
            self.asked.push_back(((start, end), range, priced));
        }
    }

    fn pop(&mut self) -> Option<((usize, usize), ParsedBlock, Price)> {
        let front = self.asked.pop_front()?;
        self.tokens -= front.1.tokens.len();
        self.plain -= front.1.plain.len();
        Some(front)
    }

    /// The range edge from cut `start` to cut `end` if it was asked ahead, with
    /// its range; `None` leaves it to the program.
    fn take(
        &mut self,
        start: usize,
        end: usize,
        plan_cache: &mut CanonicalPlanCache,
    ) -> Option<(ParsedBlock, ReusableBlockPlan)> {
        // The program skips edges from cuts it never reached; dropping them
        // lets a worker skip any it has not started.
        while self
            .asked
            .front()
            .is_some_and(|&(pair, _, _)| pair < (start, end))
        {
            self.pop();
        }
        if self.asked.is_empty() {
            while self
                .pairs
                .get(self.next)
                .is_some_and(|&pair| pair < (start, end))
            {
                self.next += 1;
            }
        }
        self.fill(plan_cache);
        if self.asked.front().map(|&(pair, _, _)| pair) != Some((start, end)) {
            return None;
        }
        let (_, range, price) = self.pop()?;
        self.fill(plan_cache);
        let reusable = match price {
            Price::Cached(reusable) => reusable,
            Price::Asked(priced) => {
                let reusable = priced?.take()?;
                store_block_plan(&range, self.options, &reusable);
                reusable
            }
        };
        Some((range, reusable))
    }
}

/// A range edge's price asked ahead.
enum Price {
    /// From the planning call's cache or this thread's plan store.
    Cached(ReusableBlockPlan),
    /// From the pool; `None` when it refused the range.
    Asked(Option<PricedEdge>),
}

/// Price a range edge priced ahead again in order, without this thread's plan
/// store, which may hold the price being checked, and report whether it gives
/// another plan at any alignment.
fn verify_edge(
    blocks: &[ParsedBlock],
    composite: &Composite,
    (start_index, start): (usize, Cut),
    end: Cut,
    options: &Options,
    edge: &PreparedEdge,
) {
    let expected = make_range(composite, start, end).map(|range| {
        let reusable = plan_reusable_block_unstored(&range, options);
        finish_range_edge(blocks, composite, start, end, &range, reusable, options)
    });
    let same = expected.is_some_and(|expected| {
        edge.plain_len == expected.plain_len
            && edge.source_type == expected.source_type
            && (0..8).all(|alignment| {
                let (left, right) = (edge.plan(alignment), expected.plan(alignment));
                left.bits == right.bits
                    && left.source_type == right.source_type
                    && std::mem::discriminant(&left.representation)
                        == std::mem::discriminant(&right.representation)
            })
    });
    if same {
        workers::note(format_args!("kept DP edge"));
    } else {
        workers::mismatch(format_args!("DP edge from cut {start_index}"));
    }
}

/// Shortest-path search over cut anchors, with one state per bit alignment.
pub(super) struct BoundaryGraph {
    states: Vec<[Option<DpNode>; 8]>,
    start_alignment: u8,
}

impl BoundaryGraph {
    pub(super) fn new(cut_count: usize, start_alignment: u8) -> Option<Self> {
        if !(2..=MAX_BOUNDARY_DP_CUTS).contains(&cut_count) || start_alignment >= 8 {
            return None;
        }
        let mut states = Vec::new();
        states.try_reserve_exact(cut_count).ok()?;
        for _ in 0..cut_count {
            states.push(std::array::from_fn(|_| None));
        }
        states[0][usize::from(start_alignment)] = Some(DpNode {
            bits: 0,
            previous: None,
        });
        Some(Self {
            states,
            start_alignment,
        })
    }

    pub(super) fn consider(
        &mut self,
        start: usize,
        end: usize,
        edge: &PreparedEdge,
        stop: &mut SearchStop<'_>,
    ) -> Option<()> {
        let mut visited = false;
        for alignment in 0..8 {
            let Some(prefix_bits) = self.states[start][alignment].as_ref().map(|node| node.bits)
            else {
                continue;
            };
            // A finished edge may update its first reachable state even if
            // pricing used up the last of the allowance.
            if visited && stop.reached() {
                return None;
            }
            visited = true;
            let template = edge.plan(alignment as u8);
            let Some(bits) = prefix_bits.checked_add(template.bits) else {
                continue;
            };
            let next = ((u64::from(self.start_alignment) + bits) & 7) as usize;
            let destination = &mut self.states[end][next];
            if destination.as_ref().map_or(true, |old| bits < old.bits) {
                *destination = Some(DpNode {
                    bits,
                    previous: Some(Previous {
                        cut: start,
                        alignment: alignment as u8,
                        plan: template,
                    }),
                });
            }
        }
        Some(())
    }

    pub(super) fn resolve(&self, composite: &Composite, cuts: &[Cut]) -> Option<Vec<PlannedBlock>> {
        let end_index = cuts.len() - 1;
        let (mut alignment, _) = self.states[end_index]
            .iter()
            .enumerate()
            .filter_map(|(alignment, node)| node.as_ref().map(|node| (alignment as u8, node.bits)))
            .min_by_key(|&(_, bits)| bits)?;

        let mut at = end_index;
        let mut plans = Vec::new();
        plans.try_reserve_exact(cuts.len().saturating_sub(1)).ok()?;
        while at != 0 {
            let previous = self.states[at][usize::from(alignment)]
                .as_ref()?
                .previous
                .as_ref()?;
            plans.push(
                previous
                    .plan
                    .instantiate(composite, cuts[previous.cut], cuts[at])?,
            );
            at = previous.cut;
            alignment = previous.alignment;
        }
        plans.reverse();
        Some(plans)
    }
}

fn edge_allowed(
    composite: &Composite,
    start: Cut,
    end: Cut,
    exhaustive: bool,
    allow_regroup: bool,
) -> bool {
    if !composite.cut_is_valid(start) || !composite.cut_is_valid(end) || start.plain >= end.plain {
        return false;
    }
    let source_range = overlapping_source_range(composite, start, end);
    let sources = &composite.sources[source_range];
    let Some((first, rest)) = sources.split_first() else {
        return false;
    };
    if rest.is_empty() {
        // Default allows one new boundary per source block: a prefix or suffix.
        return exhaustive || start.plain == first.plain_start || end.plain == first.plain_end;
    }

    let Some(token_count) = composite.range_token_count_upper_bound(start, end) else {
        return false;
    };
    let plain_count = end.plain - start.plain;
    if token_count > MAX_MERGED_TOKENS || plain_count > MAX_MERGED_PLAIN {
        return false;
    }
    let all_stored = sources
        .iter()
        .all(|source| source.source_type == SourceBlockType::Stored);
    let all_huffman = sources
        .iter()
        .all(|source| source.source_type != SourceBlockType::Stored);
    let whole_sources = start.plain == first.plain_start
        && end.plain == sources.last().expect("the range is nonempty").plain_end;

    if all_stored {
        return whole_sources && plain_count <= 65_535;
    }
    if !all_huffman {
        return false;
    }

    // Cross-source partial ranges are the regroup search. Default builds the
    // graph only with regroup on short source lists, and keeps one end of each
    // edge on a source boundary.
    exhaustive
        || (allow_regroup
            && composite.sources.len() <= MAX_REGROUP_SOURCE_BLOCKS
            && sources
                .iter()
                .any(|source| start.plain == source.plain_start || end.plain == source.plain_end))
}

/// One boundary-DP edge, priced once. Only stored padding and reuse of a
/// stored source block vary with alignment.
pub(super) struct PreparedEdge {
    pub(super) plain_len: usize,
    pub(super) source_type: SourceBlockType,
    pub(super) original: Option<OriginalBits>,
    pub(super) reusable: ReusableBlockPlan,
    pub(super) shared_dynamic: Option<DynamicPlan>,
}

impl PreparedEdge {
    pub(super) fn plan(&self, alignment: u8) -> PlanTemplate {
        let original = self.original.filter(|original| {
            original.block_type != SourceBlockType::Stored || original.alignment == alignment
        });

        // Prefer a strictly cheaper shared tree before copying the base table.
        let mut shared_clone_failed = false;
        if let Some(shared) = self.shared_dynamic.as_ref() {
            let theoretical_base_bits =
                self.reusable
                    .bits_at_alignment(self.plain_len, alignment, original);
            if shared.bits < theoretical_base_bits {
                if let Some(shared) = shared.try_clone() {
                    return PlanTemplate {
                        bits: shared.bits,
                        representation: Representation::Dynamic(shared),
                        source_type: self.source_type,
                    };
                }
                shared_clone_failed = true;
            }
        }

        let (representation, bits) =
            self.reusable
                .at_alignment(self.plain_len, alignment, original);
        // A failed base-table clone can fall back to a costlier plan; give the
        // shared table one more chance against it.
        if !shared_clone_failed {
            if let Some(shared) = self
                .shared_dynamic
                .as_ref()
                .filter(|shared| shared.bits < bits)
                .and_then(DynamicPlan::try_clone)
            {
                return PlanTemplate {
                    bits: shared.bits,
                    representation: Representation::Dynamic(shared),
                    source_type: self.source_type,
                };
            }
        }
        PlanTemplate {
            representation,
            bits,
            source_type: self.source_type,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_edge(
    blocks: &[ParsedBlock],
    composite: &Composite,
    start: Cut,
    end: Cut,
    options: &Options,
    plan_cache: &mut CanonicalPlanCache,
    stop: &mut SearchStop<'_>,
) -> Option<PreparedEdge> {
    // Edges split only a match that an edge end cuts. Match-to-literal searches
    // stay in the sequential and replay passes, so memory does not grow with
    // cuts × alignments.
    if let Some(source_index) = exact_source(composite, start, end) {
        let block = &blocks[source_index];
        let reusable = plan_cache
            .lookup_reusable(block, options)
            .unwrap_or_else(|| plan_reusable_block(block, options, stop));
        return Some(PreparedEdge {
            plain_len: block.plain.len(),
            source_type: block.source_type,
            original: usable_original(block, options.strict),
            reusable,
            shared_dynamic: None,
        });
    }

    let range = make_range(composite, start, end)?;
    // Price the ordinary fixed/dynamic plans before the optional shared-table
    // probe, so they keep deadline priority.
    let reusable = plan_cache
        .lookup_reusable(&range, options)
        .unwrap_or_else(|| plan_reusable_block(&range, options, &mut *stop));
    Some(finish_range_edge(
        blocks, composite, start, end, &range, reusable, options,
    ))
}

/// A range edge from its range and price.
fn finish_range_edge(
    blocks: &[ParsedBlock],
    composite: &Composite,
    start: Cut,
    end: Cut,
    range: &ParsedBlock,
    reusable: ReusableBlockPlan,
    options: &Options,
) -> PreparedEdge {
    let source_range = overlapping_source_range(composite, start, end);
    let source_spans = &composite.sources[source_range.clone()];
    let whole_sources = source_spans.first().is_some_and(|first| {
        start.plain == first.plain_start
            && end.plain == source_spans.last().expect("first was present").plain_end
    });
    let shared_dynamic = if whole_sources && source_spans.len() > 1 {
        shared_dynamic_plan(&blocks[source_range], &range.tokens, options.strict)
    } else {
        None
    };
    PreparedEdge {
        plain_len: range.plain.len(),
        source_type: range.source_type,
        original: usable_original(range, options.strict),
        reusable,
        shared_dynamic,
    }
}

/// Return the block's original bits when reusable at their own alignment under
/// the strict policy; [`PreparedEdge::plan`] checks stored originals'
/// alignment.
pub(super) fn usable_original(block: &ParsedBlock, strict: bool) -> Option<OriginalBits> {
    let original = block.original?;
    reusable_original_bits(block, original.alignment, strict)
}

pub(super) fn exact_source(composite: &Composite, start: Cut, end: Cut) -> Option<usize> {
    let range = overlapping_source_range(composite, start, end);
    if range.len() != 1 {
        return None;
    }
    let index = range.start;
    let source = composite.sources[index];
    (composite.cut_is_token_boundary(start)
        && composite.cut_is_token_boundary(end)
        && source.plain_start == start.plain
        && source.plain_end == end.plain)
        .then_some(index)
}

/// When every block transmits the same dynamic trees, price `tokens` with the
/// first block's header.
fn shared_dynamic_plan(
    blocks: &[ParsedBlock],
    tokens: &[Token],
    strict: bool,
) -> Option<DynamicPlan> {
    let (first_block, rest) = blocks.split_first()?;
    let first = first_block.original_dynamic.as_ref()?;
    if !rest.iter().all(|block| {
        block.original_dynamic.as_ref().is_some_and(|plan| {
            plan.literal_lengths == first.literal_lengths
                && plan.distance_lengths == first.distance_lengths
        })
    }) {
        return None;
    }
    score_existing_dynamic(tokens, first, strict)
}

#[cfg(test)]
mod tests;
