// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! R22: original-match restoration under proposed codes.
//!
//! R1 restores certified source matches under a block's codes as they are,
//! and R2–R21 change codes and headers for the tokens as they are. A
//! restoration that pays only under a code the block lacks, together with the
//! codes that pay only once matches are restored, is a step neither takes.
//! R22 proposes the codes, re-spells every certified interval under each
//! proposal with R1's search, plans the tokens, and re-spells again under the
//! planned codes while that improves. It fits each candidate's header with
//! R1b–R5, tries R7 and then R21 once each on the best, and keeps it only when
//! strictly smaller than the block.

use std::sync::Arc;

use crate::deflate::block::plan_block;
use crate::deflate::joint::JointBudget;
use crate::deflate::model::{
    DynamicPlan, OriginalBits, ParsedBlock, PlannedBlock, Representation, SourceBlockType, Token,
    LENGTH_BASE,
};
use crate::deflate::restore::{
    certified_intervals, respell_certified_intervals, Budget, Certificate, CertifiedInterval,
    Prices, MAX_BLOCK_TOKENS,
};
use crate::deflate::search::{parsed_block_from_plan, plan_lengths, try_clone_planned_block};
use crate::deflate::stop::SearchStop;
use crate::Options;

use super::{TerminalHeaderSearch, TerminalSearchBudget};

/// Plans per proposal: the first under the proposed codes, each later one
/// under the codes the last plan chose.
const ROUNDS: usize = 4;
/// Distinct candidates fitted per block; later proposals are not planned.
const MAX_CANDIDATES: usize = 16;
/// Fitting passes per candidate, each trying every fitting method once.
const FIT_PASSES: usize = 4;
/// Edges per re-spelling of a block, as R1 allows one pass.
const RESPELL_EDGES: usize = 1 << 20;
/// Work charged per token planned, in R4's units.
const PLAN_WORK_PER_TOKEN: u64 = 1 << 12;
/// Most work one R4 or R21 search inside R22 may spend: R4's allowance for a
/// whole terminal pass. Each R22 search runs R21 on its best candidate, so
/// R21's own allowance of 2^31 would make every block cost as much as R21's
/// pass over the stream.
const SEARCH_WORK: u64 = 1 << 27;

/// R1b–R5, which fit every candidate's header.
const FIT: [TerminalHeaderSearch; 5] = [
    TerminalHeaderSearch::StrictDistanceCompletion,
    TerminalHeaderSearch::PayloadTradeoff,
    TerminalHeaderSearch::LiteralSpan,
    TerminalHeaderSearch::JointTreeRle,
    TerminalHeaderSearch::SymbolSets,
];

/// R7 and R21, tried once each on the best fitted candidate.
const FINISH: [TerminalHeaderSearch; 2] = [
    TerminalHeaderSearch::HeaderTree,
    TerminalHeaderSearch::CodeLengthProposals,
];

/// What R22 reads besides the block: the source's certificates and the
/// decoded offset of the block it searches.
pub(super) struct RestorationInput {
    pub(super) certificates: Vec<Certificate>,
    pub(super) offset: usize,
}

/// R22 for one block: a strictly smaller plan, or `None`. Every search it
/// makes is charged to `budget`, which an exhausted search leaves empty.
pub(super) fn plan_restoration_proposals(
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    input: &RestorationInput,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<PlannedBlock> {
    let parent = block.original_dynamic.as_ref()?;
    let original = block.original?;
    if !parent.has_strictly_compatible_huffman_codes()
        || block.tokens.len() > MAX_BLOCK_TOKENS
        || !stop.may_start_trial()
    {
        return None;
    }
    let intervals = certified_intervals(block, input.offset, &input.certificates)?;
    let proposals = proposed_prices(parent, &intervals)?;
    let mut planned: Vec<PlannedBlock> = Vec::new();
    let mut candidates: Vec<PlannedBlock> = Vec::new();
    for proposal in proposals {
        // A proposal is one trial: none starts after the soft deadline, and
        // the candidates found so far are fitted.
        if candidates.len() == MAX_CANDIDATES || !stop.may_start_trial() {
            break;
        }
        let candidate = refine(
            block,
            &intervals,
            proposal,
            alignment,
            options,
            &mut planned,
            budget,
            stop,
        )?;
        if let Some(candidate) = candidate {
            if !candidates.iter().any(|c| c.tokens == candidate.tokens) {
                candidates.try_reserve(1).ok()?;
                candidates.push(candidate);
            }
        }
    }
    // Fit each candidate's header. Unless the smallest already wins, when the
    // sweeps that follow run them, R7 and then R21 try it once each, and the
    // fit runs again after a win.
    let mut best: Option<PlannedBlock> = None;
    for candidate in candidates {
        let fitted = fit(
            block, candidate, alignment, options, &FIT, FIT_PASSES, budget, stop,
        )?;
        if best.as_ref().map_or(true, |best| fitted.bits < best.bits) {
            best = Some(fitted);
        }
    }
    let mut best = best?;
    for search in FINISH {
        if best.bits < original.len || !stop.may_start_trial() {
            break;
        }
        let before = best.bits;
        best = fit(block, best, alignment, options, &[search], 1, budget, stop)?;
        if best.bits < before {
            best = fit(
                block, best, alignment, options, &FIT, FIT_PASSES, budget, stop,
            )?;
        }
    }
    (best.bits < original.len).then_some(best)
}

/// The proposed prices: the parent's, with each length or distance symbol
/// that some interval could use but the parent does not code given a code as
/// long as its alphabet's longest or one longer, and, when there are several
/// such symbols, all of them at one longer. `None` when there are none.
fn proposed_prices(parent: &DynamicPlan, intervals: &[CertifiedInterval]) -> Option<Vec<Prices>> {
    let base = Prices::from_lengths(&parent.literal_lengths, &parent.distance_lengths);
    let longest = intervals
        .iter()
        .map(|interval| interval.plain.len())
        .max()?;
    let lengths = LENGTH_BASE
        .iter()
        .take_while(|&&first| usize::from(first) <= longest)
        .enumerate()
        .map(|(index, _)| (false, 257 + index));
    let distances = intervals.iter().filter_map(|interval| match interval.seed {
        Token::Match {
            distance_symbol, ..
        } => Some((true, usize::from(distance_symbol))),
        Token::Literal(_) => None,
    });
    let depths = [&parent.literal_lengths, &parent.distance_lengths]
        .map(|lengths| lengths.iter().copied().max().unwrap_or(0).max(1));
    let mut proposals: Vec<Prices> = Vec::new();
    let mut all = base;
    let mut additions = 0_usize;
    for (distance, symbol) in lengths.chain(distances) {
        // Coded by the parent, or already proposed.
        if *code(&mut all, distance, symbol) != 0 {
            continue;
        }
        let depth = depths[usize::from(distance)];
        for length in [depth, depth + 1] {
            if length <= 15 {
                let mut proposal = base;
                *code(&mut proposal, distance, symbol) = length;
                proposals.try_reserve(1).ok()?;
                proposals.push(proposal);
            }
        }
        *code(&mut all, distance, symbol) = (depth + 1).min(15);
        additions += 1;
    }
    if additions > 1 {
        proposals.try_reserve(1).ok()?;
        proposals.push(all);
    }
    (additions != 0).then_some(proposals)
}

/// The price of a literal/length or, when `distance`, a distance symbol.
fn code(prices: &mut Prices, distance: bool, symbol: usize) -> &mut u8 {
    if distance {
        &mut prices.distance[symbol]
    } else {
        &mut prices.literal[symbol]
    }
}

/// Re-spell under `prices`, plan, and re-spell under each plan's codes while
/// the planned bits fall. Returns the smallest plan whose tokens differ from
/// the block's, `Some(None)` when there is none, and `None` when the budget
/// runs out.
#[allow(clippy::too_many_arguments)]
fn refine(
    block: &ParsedBlock,
    intervals: &[CertifiedInterval],
    mut prices: Prices,
    alignment: u8,
    options: &Options,
    planned: &mut Vec<PlannedBlock>,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<Option<PlannedBlock>> {
    let mut best: Option<PlannedBlock> = None;
    for _ in 0..ROUNDS {
        let mut edges = Budget::new(RESPELL_EDGES, stop);
        let tokens = respell_certified_intervals(block, intervals, &prices, &mut edges);
        let spent = RESPELL_EDGES - edges.remaining();
        if !budget.spend(spent as u64) || stop.reached() {
            return None;
        }
        let Some(tokens) = tokens else {
            break;
        };
        if tokens == *block.tokens {
            break;
        }
        let plan = match planned.iter().find(|plan| *plan.tokens == tokens) {
            Some(plan) => try_clone_planned_block(plan)?,
            None => {
                let work = PLAN_WORK_PER_TOKEN.saturating_mul(tokens.len() as u64);
                if !budget.spend(work) {
                    return None;
                }
                let tokens = ParsedBlock::from_tokens(
                    Arc::new(tokens),
                    block.plain.clone(),
                    block.source_splits.clone(),
                    block.source_type,
                );
                let plan = plan_block(&tokens, alignment, options, stop);
                if stop.reached() {
                    return None;
                }
                planned.try_reserve(1).ok()?;
                planned.push(try_clone_planned_block(&plan)?);
                plan
            }
        };
        if best.as_ref().is_some_and(|best| plan.bits >= best.bits) {
            break;
        }
        let lengths = plan_lengths(&plan);
        best = Some(plan);
        let Some((literal, distance)) = lengths else {
            break;
        };
        prices = Prices::from_lengths(&literal, &distance);
    }
    Some(best)
}

/// `plan` after at most `passes` passes of `searches` that each keep any
/// strictly smaller result, until a pass keeps none. `None` when the budget
/// runs out.
#[allow(clippy::too_many_arguments)]
fn fit(
    block: &ParsedBlock,
    mut plan: PlannedBlock,
    alignment: u8,
    options: &Options,
    searches: &[TerminalHeaderSearch],
    passes: usize,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<PlannedBlock> {
    for _ in 0..passes {
        let mut improved = false;
        for &search in searches {
            if search == TerminalHeaderSearch::StrictDistanceCompletion && !options.strict {
                continue;
            }
            if !matches!(plan.representation, Representation::Dynamic(_)) {
                return Some(plan);
            }
            // The candidate as a block whose own encoding is `plan`; these
            // methods read its bits, never its source position.
            let mut view = parsed_block_from_plan(&plan)?;
            view.original = Some(OriginalBits {
                start: 0,
                len: plan.bits,
                alignment,
                block_type: SourceBlockType::Dynamic,
            });
            view.source_splits = block.source_splits.clone();
            let mut lent = TerminalSearchBudget::for_blocks(std::slice::from_ref(&view));
            let work = budget.work_left().min(SEARCH_WORK);
            lent.joint = JointBudget::lent(work);
            lent.proposals = JointBudget::lent(work);
            let result = search.plan(&view, alignment, options, &mut lent, stop);
            let spent = (work - lent.joint.work_left()) + (work - lent.proposals.work_left());
            if !budget.spend(spent) || stop.reached() {
                return None;
            }
            if let Some(next) = result.and_then(single) {
                if next.bits < plan.bits {
                    plan = next;
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
    Some(plan)
}

fn single(mut plans: Vec<PlannedBlock>) -> Option<PlannedBlock> {
    if plans.len() == 1 {
        plans.pop()
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
