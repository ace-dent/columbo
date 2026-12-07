// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Split source blocks during the sequential walk (the source split family).
//!
//! Small blocks get only the whole-block search. Larger ones price their
//! decoded-eighth cuts, and the cuts' inside-match siblings, structurally
//! first, because the whole-block Max search can use up the deadline before a
//! useful split is reached. Max adds 32-token cuts on compact blocks and the
//! adaptive probe's cut, then token-searches the split children, which a walk
//! over several blocks defers after the first cuts ([`DeferredSplits`]);
//! Default may split the larger child of a near-tied runner-up split again. A
//! split replaces the block only with strictly fewer bits.

use std::sync::Arc;

use crate::deflate::block::{
    lookup_block_cached, pack_block_plan, plan_block, plan_block_from_reusable,
    plan_reusable_block, plan_reusable_block_unstored, store_packed_block_plan, stored_block_plan,
    CanonicalPlanCache, PackedBlockPlan, ReusableBlockPlan,
};
use crate::deflate::model::{alignment_after, ParsedBlock, PlannedBlock, Representation, Token};
use crate::deflate::search::{
    improve_plan_with_integrated_proven_floor, improve_plan_with_short_family_floor,
    plan_block_with_complete_base_search, plan_block_with_complete_integrated_proven_search,
    plan_block_with_search, try_clone_planned_block,
};
use crate::deflate::stop::SearchStop;
use crate::deflate::workers;
use crate::deflate::{SettledStreams, SplitRefinementKeys};
use crate::sort::SortShared;
use crate::Options;

use super::adaptive_split::add_adaptive_split_cut;
use super::pool::{start_batch, Found, Search, Started};
use super::{
    add_cut, add_eighth_cuts, include_inside_match_cuts, make_range, plan_structural_ranges,
    total_bits, Composite, Cut,
};

/// Holds every source-split cut: seven decoded-eighth cuts, their seven
/// inside-match siblings and at most fourteen 32-token anchors.
const MAX_SOURCE_SPLIT_CUTS: usize = 32;
/// Max mode adds a split anchor every 32 tokens to source blocks of at most
/// this many tokens.
pub(crate) const COMPACT_SOURCE_SPLIT_MAX_TOKENS: usize = 512;
/// Four bytes: a marginal adaptive split can trigger a whole-stream replay that
/// costs far more than it saves.
const ADAPTIVE_SPLIT_MIN_EXACT_SAVINGS_BITS: u64 = 32;
/// Only near-tied first splits justify an extra child refinement in Default
/// mode; one added header rarely recovers a wider gap.
const NESTED_RUNNER_UP_MARGIN_BITS: u64 = 64;

/// Split refinements a block's own search runs in a walk that defers the rest
/// ([`DeferredSplits`]). On 24 APNG frames at a 33-second allowance the first
/// two ranked cuts gave 690 of the 757 bits that refinement found.
const HEAD_SPLIT_REFINEMENTS: usize = 2;

/// The split refinements a Max walk has put off until every source block has
/// had its whole-block search.
///
/// Refining a block's ranked cuts takes most of a source block's search time
/// and finds little after the first cuts, while each block's own search may
/// use all the time left. Run in block order, the first blocks' refinements
/// therefore used up a short allowance, and later blocks kept their unsearched
/// plans. A first walk records each block's result and its unrefined cuts
/// here; a second walk resumes from them.
#[derive(Default)]
pub(super) struct DeferredSplits {
    resume: bool,
    blocks: Vec<DeferredSplit>,
}

struct DeferredSplit {
    /// Identifies the source block: both walks plan the same parsed blocks.
    tokens: Arc<Vec<Token>>,
    alignment: u8,
    best: Vec<PlannedBlock>,
    /// The ranked cuts not yet refined, in ranked order.
    unrefined: Vec<(u64, Cut)>,
}

impl DeferredSplits {
    /// Whether the first walk left any cut unrefined.
    pub(super) fn has_unrefined(&self) -> bool {
        self.blocks.iter().any(|block| !block.unrefined.is_empty())
    }

    /// Make the next walk resume from the recorded blocks.
    pub(super) fn resume(&mut self) {
        self.resume = true;
    }

    /// Take the record of `block`. A record made at another alignment is
    /// reused only when none of its plans is stored or original bits, whose
    /// cost or validity depends on the alignment.
    fn take(&mut self, block: &ParsedBlock, alignment: u8) -> Option<DeferredSplit> {
        let index = self.blocks.iter().position(|recorded| {
            Arc::ptr_eq(&recorded.tokens, &block.tokens)
                && (recorded.alignment == alignment
                    || recorded.best.iter().all(|plan| {
                        matches!(
                            plan.representation,
                            Representation::Fixed | Representation::Dynamic(_)
                        )
                    }))
        })?;
        Some(self.blocks.swap_remove(index))
    }

    fn record(
        &mut self,
        block: &ParsedBlock,
        alignment: u8,
        best: &[PlannedBlock],
        unrefined: Vec<(u64, Cut)>,
    ) {
        let mut copy = Vec::new();
        if copy.try_reserve_exact(best.len()).is_err() || self.blocks.try_reserve(1).is_err() {
            return;
        }
        for plan in best {
            let Some(plan) = try_clone_planned_block(plan) else {
                return;
            };
            copy.push(plan);
        }
        self.blocks.push(DeferredSplit {
            tokens: Arc::clone(&block.tokens),
            alignment,
            best: copy,
            unrefined,
        });
    }
}

fn search_split_before_whole_block(
    exhaustive: bool,
    best_split_bits: Option<u64>,
    unsplit_floor_bits: u64,
) -> bool {
    exhaustive && best_split_bits.is_some_and(|bits| bits < unsplit_floor_bits)
}

/// Plan one source block, trying bounded single-boundary splits.
///
/// Default tries the seven decoded-eighth cuts. Max also tries 32-token cuts on
/// compact blocks and a Turtledeflate-inspired adaptive cut, then refines split
/// children with token search.
pub(super) fn plan_source_with_splits(
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    integrated_compact_proven: bool,
    plan_cache: &mut CanonicalPlanCache,
    mut deferred: Option<&mut DeferredSplits>,
    stop: &mut SearchStop<'_>,
) -> Vec<PlannedBlock> {
    if let Some(recorded) = deferred
        .as_deref_mut()
        .filter(|deferred| deferred.resume)
        .and_then(|deferred| deferred.take(block, alignment))
    {
        let mut best = recorded.best;
        if recorded.unrefined.is_empty() || stop.reached() {
            return best;
        }
        let Some(composite) = Composite::new(std::slice::from_ref(block)) else {
            return best;
        };
        let end = Cut {
            token: block.tokens.len(),
            plain: block.plain.len(),
        };
        refine_ranked_splits(
            &composite,
            end,
            alignment,
            options,
            RefinementRecord::new(block, alignment, options).as_ref(),
            &recorded.unrefined,
            &mut best,
            stop,
        );
        return best;
    }
    if block.tokens.len() < 16
        || block.plain.len() < 128
        || (!options.exhaustive && block.plain.len() < 32_768)
    {
        let plan = match lookup_block_cached(block, alignment, options, plan_cache) {
            Some(base) => {
                plan_block_with_complete_base_search(block, alignment, options, base, stop)
            }
            None => plan_block_with_search(block, alignment, options, stop),
        };
        return vec![plan];
    }

    let start = Cut { token: 0, plain: 0 };
    let end = Cut {
        token: block.tokens.len(),
        plain: block.plain.len(),
    };
    // Default prices the cuts on the pool while this thread searches the whole
    // block: the cuts do not depend on it.
    let early = (!options.exhaustive).then(|| {
        let prepared = source_cuts(block, options);
        let ahead = prepared.as_ref().and_then(|(composite, cuts)| {
            let mut boundaries = Vec::new();
            boundaries
                .try_reserve_exact(cuts.len().checked_mul(3)?)
                .ok()?;
            for &cut in cuts {
                boundaries.extend_from_slice(&[start, cut, end]);
            }
            Some(start_ranges_ahead(
                composite,
                &boundaries,
                3,
                options,
                plan_cache,
                stop,
            ))
        });
        (prepared, ahead)
    });

    let base = if options.exhaustive {
        lookup_block_cached(block, alignment, options, plan_cache)
            .unwrap_or_else(|| plan_block(block, alignment, options, &mut *stop))
    } else {
        match lookup_block_cached(block, alignment, options, plan_cache) {
            Some(base) => {
                plan_block_with_complete_base_search(block, alignment, options, base, stop)
            }
            None => plan_block_with_search(block, alignment, options, stop),
        }
    };
    let complete_base = options
        .exhaustive
        .then(|| try_clone_planned_block(&base))
        .flatten();
    let mut best = vec![base];
    let mut best_bits = total_bits(&best);
    let unsplit_floor_bits = best_bits;
    if stop.reached() {
        return best;
    }

    let (prepared, ahead) = early.unwrap_or_else(|| (source_cuts(block, options), None));
    let Some((composite, cuts)) = prepared else {
        return best;
    };

    // Price every cut structurally first: the whole-block Max beam search can
    // use up the deadline before a useful split is reached.
    let mut ranked_splits = Vec::new();
    if ranked_splits.try_reserve_exact(cuts.len()).is_err() {
        return best;
    }
    let mut ahead = ahead.map_or_else(Vec::new, RangesAhead::finish);
    for (index, &split) in cuts.iter().enumerate() {
        if stop.reached() {
            break;
        }
        let boundaries = [start, split, end];
        if let Some((candidate_bits, candidate)) = ahead
            .get_mut(index)
            .and_then(Option::take)
            .and_then(|priced| priced.keep(&composite, &boundaries, alignment, options, best_bits))
        {
            ranked_splits.push((candidate_bits, split));
            if let Some(candidate) = candidate {
                best_bits = candidate_bits;
                best = candidate;
            }
            continue;
        }
        let Some(candidate) = plan_structural_ranges(
            &composite,
            &boundaries,
            alignment,
            options,
            plan_cache,
            stop,
        ) else {
            continue;
        };
        let candidate_bits = total_bits(&candidate);
        ranked_splits.push((candidate_bits, split));
        if candidate_bits < best_bits {
            best_bits = candidate_bits;
            best = candidate;
        }
    }

    ranked_splits.sort_shared_by_key(|&(bits, split)| (bits, split.plain, split.token));
    let record = options
        .exhaustive
        .then(|| RefinementRecord::new(block, alignment, options))
        .flatten();

    // The adaptive probe is cheap (at most 128 histogram samples, one priced
    // cut), so it runs before the costlier searches.
    if options.exhaustive && !stop.reached() {
        if let Some(candidate) = plan_adaptive_split(
            &composite, start, end, &cuts, alignment, options, plan_cache, stop,
        ) {
            let candidate_bits = total_bits(&candidate);
            if adaptive_split_is_worth_replay(candidate_bits, best_bits) {
                best_bits = candidate_bits;
                best = candidate;
            }
        }
    }

    let mut refined_splits = 0;
    if search_split_before_whole_block(
        options.exhaustive,
        ranked_splits.first().map(|&(bits, _)| bits),
        unsplit_floor_bits,
    ) && !stop.reached()
    {
        if let Some(&(_, split)) = ranked_splits.first() {
            if let Some(candidate) = refine_split(
                record.as_ref(),
                &composite,
                split,
                end,
                alignment,
                options,
                best_bits,
                stop,
            ) {
                let candidate_bits = total_bits(&candidate);
                if candidate_bits < best_bits {
                    best_bits = candidate_bits;
                    best = candidate;
                }
            }
            refined_splits = 1;
        }
    }

    // Compact Max blocks have a separate proven-first route, so unless
    // `integrated_compact_proven` is set they use the ordinary state order plus
    // the bounded proven and short-length floors. Larger blocks use the
    // integrated order: their completed comparison route covers the ordinary
    // one.
    if options.exhaustive && !stop.reached() {
        let searched_base = match complete_base {
            Some(base)
                if block.tokens.len() <= COMPACT_SOURCE_SPLIT_MAX_TOKENS
                    && !integrated_compact_proven =>
            {
                let base =
                    plan_block_with_complete_base_search(block, alignment, options, base, stop);
                let base = improve_plan_with_integrated_proven_floor(
                    block, alignment, options, true, base,
                );
                improve_plan_with_short_family_floor(block, options, base)
            }
            Some(base) => plan_block_with_complete_integrated_proven_search(
                block, alignment, options, base, stop,
            ),
            None => plan_block_with_search(block, alignment, options, stop),
        };
        if searched_base.bits < best_bits {
            best_bits = searched_base.bits;
            best = vec![searched_base];
        }
    }

    if !options.exhaustive {
        // A near-tied runner-up first split can win after its larger child is
        // split again. Whole-stream replay already does this for the winning
        // split.
        if ranked_splits.len() >= 2
            && ranked_splits[1].0
                <= ranked_splits[0]
                    .0
                    .saturating_add(NESTED_RUNNER_UP_MARGIN_BITS)
        {
            let outer = ranked_splits[1].1;
            let left_plain = outer.plain - start.plain;
            let right_plain = end.plain - outer.plain;
            let (child_start, child_end) = if left_plain >= right_plain {
                (start, outer)
            } else {
                (outer, end)
            };
            if stop.reached() {
                return best;
            }
            // Default tries the inside-match midpoint only on small sources;
            // pricing both cuts on larger ones could use up the deadline.
            let inner_cuts = if include_inside_match_cuts(false, block.tokens.len()) {
                2
            } else {
                1
            };
            let mut nested = Vec::new();
            if nested.try_reserve_exact(inner_cuts * 4).is_err() {
                return best;
            }
            for inner in midpoint_cuts(&composite, child_start, child_end)
                .into_iter()
                .take(inner_cuts)
                .flatten()
            {
                nested.extend_from_slice(&if inner.plain < outer.plain {
                    [start, inner, outer, end]
                } else {
                    [start, outer, inner, end]
                });
            }
            // The pool plans the candidates' new ranges together.
            let mut ahead =
                start_ranges_ahead(&composite, &nested, 4, options, plan_cache, stop).finish();
            for (index, boundaries) in nested.chunks_exact(4).enumerate() {
                if stop.reached() {
                    return best;
                }
                if let Some((candidate_bits, candidate)) = ahead
                    .get_mut(index)
                    .and_then(Option::take)
                    .and_then(|priced| {
                        priced.keep(&composite, boundaries, alignment, options, best_bits)
                    })
                {
                    if let Some(candidate) = candidate {
                        best_bits = candidate_bits;
                        best = candidate;
                    }
                    continue;
                }
                let Some(candidate) = plan_structural_ranges(
                    &composite, boundaries, alignment, options, plan_cache, stop,
                ) else {
                    return best;
                };
                let candidate_bits = total_bits(&candidate);
                if candidate_bits < best_bits {
                    best_bits = candidate_bits;
                    best = candidate;
                }
            }
        }
        return best;
    }
    if stop.reached() {
        return best;
    }

    // Refine split children while time remains, cheapest direct price first;
    // the ranking keeps Max mode deterministic.
    let unrefined = ranked_splits.get(refined_splits..).unwrap_or_default();
    let Some(deferred) = deferred.filter(|deferred| !deferred.resume) else {
        refine_ranked_splits(
            &composite,
            end,
            alignment,
            options,
            record.as_ref(),
            unrefined,
            &mut best,
            stop,
        );
        return best;
    };
    let (head, rest) = unrefined.split_at(
        HEAD_SPLIT_REFINEMENTS
            .saturating_sub(refined_splits)
            .min(unrefined.len()),
    );
    refine_ranked_splits(
        &composite,
        end,
        alignment,
        options,
        record.as_ref(),
        head,
        &mut best,
        stop,
    );
    if !stop.reached() {
        let mut unrefined = Vec::new();
        if unrefined.try_reserve_exact(rest.len()).is_ok() {
            unrefined.extend_from_slice(rest);
            deferred.record(block, alignment, &best, unrefined);
        }
    }
    best
}

/// The block's composite view, shared so that the pool's workers can make
/// ranges of it, and the cuts the split search prices, in pricing order.
fn source_cuts(block: &ParsedBlock, options: &Options) -> Option<(Arc<Composite>, Vec<Cut>)> {
    let composite = Arc::new(Composite::new(std::slice::from_ref(block))?);
    let source = composite.sources[0];
    let mut cuts = Vec::new();
    add_eighth_cuts(
        &mut cuts,
        &composite,
        source.token_start,
        source.token_end,
        source.plain_start,
        source.plain_end,
        include_inside_match_cuts(options.exhaustive, block.tokens.len()),
    )?;
    if options.exhaustive && block.tokens.len() <= COMPACT_SOURCE_SPLIT_MAX_TOKENS {
        for token in (32..block.tokens.len().saturating_sub(32)).step_by(32) {
            add_cut(&mut cuts, &composite, token)?;
        }
    }
    // `push_cut` keeps one cut per decoded offset, so the key breaks every tie.
    cuts.sort_shared_by_key(|&cut| {
        (
            usize::from(!composite.cut_is_token_boundary(cut)),
            cut.plain,
        )
    });
    cuts.dedup_by_key(|cut| cut.plain);
    cuts.truncate(MAX_SOURCE_SPLIT_CUTS);
    Some((composite, cuts))
}

/// One range of a candidate priced ahead of the in-order pricing: its decoded
/// length and reusable plan, a worker's packed for this thread's store.
struct PricedRange {
    plain: usize,
    plan: Option<ReusableBlockPlan>,
    packed: Option<PackedBlockPlan>,
    on_worker: bool,
}

/// A candidate's ranges, between each pair of its boundaries, priced ahead of
/// the in-order pricing.
struct PricedRanges(Vec<PricedRange>);

impl PricedRanges {
    /// The candidate's bits at `alignment` and, when strictly below
    /// `best_bits`, its plans, as [`plan_structural_ranges`] gives them over
    /// `boundaries`. A worker's plans go to this thread's store, as planning
    /// them here would have put them. `None` leaves the candidate to the
    /// in-order pricing.
    fn keep(
        mut self,
        composite: &Composite,
        boundaries: &[Cut],
        alignment: u8,
        options: &Options,
        best_bits: u64,
    ) -> Option<(u64, Option<Vec<PlannedBlock>>)> {
        if self.0.iter().any(|range| range.plan.is_none()) {
            return None;
        }
        if workers::VERIFY {
            for (range, bounds) in self.0.iter().zip(boundaries.windows(2)) {
                let Some(plan) = range.plan.as_ref().filter(|_| range.on_worker) else {
                    continue;
                };
                let expected = make_range(composite, bounds[0], bounds[1])
                    .map(|range| plan_reusable_block_unstored(&range, options));
                if expected.is_some_and(|expected| expected.same_as(plan)) {
                    workers::note(format_args!("kept cut range"));
                } else {
                    workers::mismatch(format_args!("cut range of {} bytes", range.plain));
                }
            }
        }
        for packed in self.0.iter_mut().filter_map(|range| range.packed.take()) {
            store_packed_block_plan(packed);
        }
        // A range has no original bits to reuse.
        let mut bits = 0_u64;
        let mut range_alignment = alignment;
        for range in &self.0 {
            let range_bits =
                range
                    .plan
                    .as_ref()?
                    .bits_at_alignment(range.plain, range_alignment, None);
            range_alignment = alignment_after(range_alignment, range_bits);
            bits = bits.checked_add(range_bits)?;
        }
        if bits >= best_bits {
            return Some((bits, None));
        }
        // Only a candidate that improves on the best is made again, so the
        // ranges of every candidate are never held at once.
        let mut plans = Vec::new();
        plans.try_reserve_exact(self.0.len()).ok()?;
        let mut range_alignment = alignment;
        for (range, bounds) in self.0.into_iter().zip(boundaries.windows(2)) {
            let block = make_range(composite, bounds[0], bounds[1])?;
            let plan =
                plan_block_from_reusable(&block, range_alignment, options.strict, range.plan?);
            range_alignment = alignment_after(range_alignment, plan.bits);
            plans.push(plan);
        }
        Some((bits, Some(plans)))
    }
}

/// Default's candidates priced ahead of the in-order pricing, by candidate,
/// while the pool's workers plan the ranges that this thread did not find.
struct RangesAhead {
    priced: Vec<Option<PricedRanges>>,
    /// Each range the pool plans: its candidate's index, its place among the
    /// candidate's ranges, and its bounds.
    pending: Vec<(usize, usize, Cut, Cut)>,
    started: Option<Started>,
}

impl RangesAhead {
    /// The candidates priced ahead, taking the pool's remaining searches with
    /// its workers first.
    fn finish(self) -> Vec<Option<PricedRanges>> {
        let Self {
            mut priced,
            pending,
            started,
        } = self;
        let Some(searched) = started.map(Started::join) else {
            return priced;
        };
        for (search, &(index, side, ..)) in pending.iter().enumerate() {
            let Some(slot) = priced.get_mut(index) else {
                continue;
            };
            match (
                searched.take_range(search),
                slot.as_mut().and_then(|ranges| ranges.0.get_mut(side)),
            ) {
                (Some((plan, packed)), Some(range)) => {
                    range.plan = Some(plan);
                    range.packed = packed;
                    range.on_worker = true;
                }
                _ => *slot = None,
            }
        }
        priced
    }
}

/// Start pricing Default's candidates ahead of the in-order pricing, each
/// `width` consecutive entries of `boundaries`: the ranges this thread's plan cache or store
/// holds, as that pricing would find them, here, and every other range on the
/// Normal route pool, whose workers keep their stores between calls. Fresh
/// workers planned a range at 2.5 times this thread's cost, and pricing every
/// range on them replanned the 44% that this thread had stored. Empty in Max,
/// without a pool or with a stop that cannot be shared; a candidate whose range
/// could not be made, or that no thread priced, is left to the in-order
/// pricing.
fn start_ranges_ahead(
    composite: &Arc<Composite>,
    boundaries: &[Cut],
    width: usize,
    options: &Options,
    plan_cache: &mut CanonicalPlanCache,
    stop: &mut SearchStop<'_>,
) -> RangesAhead {
    let none = || RangesAhead {
        priced: Vec::new(),
        pending: Vec::new(),
        started: None,
    };
    if options.exhaustive || stop.share().is_none() || !super::pool::active() {
        return none();
    }
    let candidates = boundaries.chunks_exact(width);
    let mut priced = Vec::new();
    let mut pending = Vec::new();
    if priced.try_reserve_exact(candidates.len()).is_err()
        || pending
            .try_reserve_exact(candidates.len().saturating_mul(width.saturating_sub(1)))
            .is_err()
    {
        return none();
    }
    for (index, candidate) in candidates.enumerate() {
        if stop.reached() {
            break;
        }
        let mut ranges = Vec::new();
        if ranges.try_reserve_exact(width.saturating_sub(1)).is_err() {
            return none();
        }
        for (side, bounds) in candidate.windows(2).enumerate() {
            let Some(range) = make_range(composite, bounds[0], bounds[1]) else {
                break;
            };
            let plan = plan_cache
                .lookup_reusable(&range, options)
                .or_else(|| stored_block_plan(&range, options));
            if plan.is_none() {
                pending.push((index, side, bounds[0], bounds[1]));
            }
            ranges.push(PricedRange {
                plain: range.plain.len(),
                plan,
                packed: None,
                on_worker: false,
            });
        }
        if ranges.len() + 1 < candidate.len() {
            pending.retain(|&(pending_index, ..)| pending_index != index);
            priced.push(None);
            continue;
        }
        priced.push(Some(PricedRanges(ranges)));
    }
    if pending.is_empty() {
        return RangesAhead {
            priced,
            pending,
            started: None,
        };
    }
    let mut searches: Vec<Search> = Vec::new();
    if searches.try_reserve_exact(pending.len()).is_err() {
        return none();
    }
    let shared_options = Arc::new(options.clone());
    let asking = std::thread::current().id();
    for &(_, _, from, to) in &pending {
        let (composite, options) = (Arc::clone(composite), Arc::clone(&shared_options));
        searches.push(Box::new(move || {
            let range = make_range(&composite, from, to)?;
            let plan = plan_reusable_block(&range, &options, &mut SearchStop::never());
            // The asking thread's own search stored its plan as it made it.
            let packed = (std::thread::current().id() != asking)
                .then(|| pack_block_plan(&range, &options, &plan))
                .flatten();
            Some(Found::Range(plan, packed))
        }));
    }
    let Some(started) = start_batch(searches) else {
        return none();
    };
    RangesAhead {
        priced,
        pending,
        started: Some(started),
    }
}

/// The file's record of split refinements, with the keys of one block's at
/// one alignment.
struct RefinementRecord {
    settled: Arc<SettledStreams>,
    keys: SplitRefinementKeys,
}

impl RefinementRecord {
    /// The record for refining `block`'s splits at `alignment`, when the file
    /// keeps one.
    fn new(block: &ParsedBlock, alignment: u8, options: &Options) -> Option<Self> {
        let settled = crate::deflate::current_settled_streams()?;
        Some(Self {
            settled,
            keys: SplitRefinementKeys::new(block, alignment, options.strict),
        })
    }
}

/// Token-search the children of the block's split at `split`
/// ([`plan_searched_split`]), unless the file's record shows that refinement
/// ran to its end at no fewer bits than `best_bits`: it would find the same
/// bits again and lose. A refinement that runs to its end is recorded.
#[allow(clippy::too_many_arguments)]
fn refine_split(
    record: Option<&RefinementRecord>,
    composite: &Composite,
    split: Cut,
    end: Cut,
    alignment: u8,
    options: &Options,
    best_bits: u64,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let key = record.map(|record| record.keys.key(split.token, split.plain));
    if let (Some(record), Some(key)) = (record, key.as_ref()) {
        if record
            .settled
            .split_refinements()
            .refinement_cannot_beat(key, best_bits)
        {
            return None;
        }
    }
    let start = Cut { token: 0, plain: 0 };
    let candidate = plan_searched_split(composite, start, split, end, alignment, options, stop)?;
    // A stop reached during either child's search stays reached.
    if let (Some(record), Some(key)) = (record, key) {
        if !stop.reached() {
            record
                .settled
                .split_refinements()
                .record_refinement(key, total_bits(&candidate));
        }
    }
    Some(candidate)
}

/// Token-search the children of each ranked cut in turn, keeping a split that
/// is strictly smaller than `best`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_ranked_splits(
    composite: &Composite,
    end: Cut,
    alignment: u8,
    options: &Options,
    record: Option<&RefinementRecord>,
    ranked_splits: &[(u64, Cut)],
    best: &mut Vec<PlannedBlock>,
    stop: &mut SearchStop<'_>,
) {
    let mut best_bits = total_bits(best);
    for &(_, split) in ranked_splits {
        if stop.reached() {
            break;
        }
        let Some(candidate) = refine_split(
            record, composite, split, end, alignment, options, best_bits, stop,
        ) else {
            continue;
        };
        let candidate_bits = total_bits(&candidate);
        if candidate_bits < best_bits {
            best_bits = candidate_bits;
            *best = candidate;
        }
    }
}

fn plan_searched_split(
    composite: &Composite,
    start: Cut,
    split: Cut,
    end: Cut,
    alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let left = make_range(composite, start, split)?;
    let left_plan = plan_block_with_search(&left, alignment, options, stop);
    if stop.reached() {
        return None;
    }
    let right_alignment = alignment_after(alignment, left_plan.bits);
    let right = make_range(composite, split, end)?;
    let right_plan = plan_block_with_search(&right, right_alignment, options, stop);
    Some(vec![left_plan, right_plan])
}

#[allow(clippy::too_many_arguments)]
fn plan_adaptive_split(
    composite: &Composite,
    start: Cut,
    end: Cut,
    established_cuts: &[Cut],
    alignment: u8,
    options: &Options,
    plan_cache: &mut CanonicalPlanCache,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let mut adaptive_cut = Vec::new();
    add_adaptive_split_cut(
        &mut adaptive_cut,
        composite,
        start,
        end,
        options.strict,
        stop,
    )?;
    let &split = adaptive_cut.first()?;
    if established_cuts.contains(&split) {
        return None;
    }

    let boundaries = [start, split, end];
    // Structural planning is enough to validate this cut; child token search
    // costs far more for little gain.
    plan_structural_ranges(composite, &boundaries, alignment, options, plan_cache, stop)
}

fn adaptive_split_is_worth_replay(candidate_bits: u64, established_bits: u64) -> bool {
    candidate_bits
        .checked_add(ADAPTIVE_SPLIT_MIN_EXACT_SAVINGS_BITS)
        .is_some_and(|required_bits| required_bits <= established_bits)
}

/// Return the decoded midpoint snapped down to a token boundary, and the exact
/// midpoint when it falls inside a match.
fn midpoint_cuts(composite: &Composite, start: Cut, end: Cut) -> [Option<Cut>; 2] {
    if end.plain <= start.plain + 1 {
        return [None, None];
    }
    let target = start.plain + (end.plain - start.plain) / 2;
    let token = composite
        .token_plain_offsets
        .partition_point(|&offset| offset <= target)
        .saturating_sub(1);
    let snapped = composite
        .token_plain_offsets
        .get(token)
        .copied()
        .map(|plain| Cut { token, plain })
        .filter(|cut| start.plain < cut.plain && cut.plain < end.plain);
    let exact = composite
        .cut_at_plain(target)
        .filter(|&cut| !composite.cut_is_token_boundary(cut))
        .filter(|cut| Some(*cut) != snapped)
        .filter(|cut| start.plain < cut.plain && cut.plain < end.plain);
    [snapped, exact]
}

#[cfg(test)]
mod tests;
