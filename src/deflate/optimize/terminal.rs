// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! The terminal sweep on a complete candidate: original-match restoration
//! (R1), the terminal methods R1b–R11, R21 and R22, the boundary slide (R1c) and
//! the finishing steps R13–R17. Max repeats the sweep while it improves (R12).
//! Also the final header fit (R2–R5 after R18), the relaxed distance code
//! (R19), the payload/header chain (R20), the closing smoothed trees (R14 once
//! more) and the parse cache that the methods share.

use std::time::{Duration, Instant};

use crate::progress::Progress;
use crate::{Options, Result};

use super::tree_floor::improve_with_terminal_tree_floors;
use super::{
    build_candidate_and_parse, build_candidate_from_plans, candidate_progress,
    parse_validated_rewrite, rewritten_input, Candidate, CandidateInput, DefaultFloorWork,
    HeaderFit, ReplayPlanner, StreamIdentity, MAX_TERMINAL_HEADER_MAX_BYTES,
    TERMINAL_HEADER_MAX_BLOCKS, TREE_FINISH_REPEATS,
};
use crate::deflate::block::{reusable_original_bits, stored_block_bits};
use crate::deflate::budget::{ExhaustingBudget, WorkBudget};
use crate::deflate::header::{
    plan_literal_span, plan_payload_header_chain, plan_payload_header_tradeoff,
    plan_rle_smoothed_tree_candidate,
};
use crate::deflate::model::{
    DynamicPlan, ParsedBlock, ParsedStream, PlannedBlock, Representation, SourceBlockType, Token,
};
use crate::deflate::restore::{
    certificates, plan_original_match_restoration, Certificate, MAX_RESTORATION_BLOCKS,
    MAX_RESTORATION_BYTES,
};
use crate::deflate::search::plan_terminal_token_replay;
use crate::deflate::stop::{Deadline, SearchStop};
use crate::deflate::workers;
use memo::{EmptySearch, SearchKey, SearchReads};
pub(crate) use memo::{SplitRefinementKeys, TerminalSearchMemo};
use restoration::RestorationInput;

mod memo;
mod restoration;

/// Default's size limit for R1b–R5, also used by Max's mandatory Default floor.
const TERMINAL_HEADER_MAX_BYTES: usize = 128 * 1024;
/// Full-header prices per R1b, R2 or R3 invocation, shared across blocks.
const TERMINAL_HEADER_MAX_PRICES: usize = 1024;
/// Searched blocks per worker for R4 and R5 planned ahead of their walks. In
/// Default, they cost at least 120 and 141 µs a searched block in any call of
/// two such blocks or more, about five times the 24 µs a worker takes to start.
const HEADER_SEARCH_BLOCKS_PER_WORKER: usize = 1;
/// Searched blocks per worker for R2 and R20: in Default, each cost at least
/// 88 µs a searched block in any call of four such blocks or more, so two give
/// a worker about seven times its start-up cost.
const PAYLOAD_SWAP_BLOCKS_PER_WORKER: usize = 2;

/// R1: restore source-certified matches in a completed candidate. It stays out
/// of the tree floors because its terminal spelling must not redirect the
/// descendants of losing topologies.
pub(super) fn improve_with_original_match_restoration(
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    candidate: Candidate,
) -> Result<Candidate> {
    improve_with_original_match_restoration_keeping(
        source, options, floor_work, progress, false, candidate,
    )
}

/// [`improve_with_original_match_restoration`], keeping the candidate a win
/// replaces among its `replaced_parents` when `keep_replaced`.
fn improve_with_original_match_restoration_keeping(
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    keep_replaced: bool,
    mut candidate: Candidate,
) -> Result<Candidate> {
    if !floor_work.can_start_route()
        || source.identity.decoded_size > MAX_RESTORATION_BYTES as u64
        || source.compressed.len() > MAX_RESTORATION_BYTES
        || candidate.data.len() > MAX_RESTORATION_BYTES
        || source.blocks.len() > MAX_RESTORATION_BLOCKS
        || candidate.data == source.compressed
    {
        return Ok(candidate);
    }
    let step = progress.start("Original-match restoration");
    let restored = refine_with_original_match_restoration(
        source,
        &candidate,
        options,
        &mut floor_work.stop(),
    )?;
    step.finish(restored.as_ref().map(|restored| {
        candidate_progress(
            restored,
            source.meaningful_bits,
            restored.is_strictly_smaller_than_source(source),
        )
    }));
    if let Some(restored) = restored {
        candidate.replace_keeping_parent(restored, keep_replaced);
    }
    Ok(candidate)
}

fn refine_with_original_match_restoration(
    original: CandidateInput<'_>,
    candidate: &Candidate,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Result<Option<Candidate>> {
    if stop.reached() {
        return Ok(None);
    }
    let selected = parse_validated_rewrite(
        &candidate.data,
        original.decoded_limit,
        original.identity,
        &candidate.plans,
    )?;
    // Parsing drops redundant empty blocks; this pass needs the parent's exact
    // block layout.
    if selected.source_block_count != selected.blocks.len() {
        return Ok(None);
    }
    let Some(plans) =
        plan_original_match_restoration(original.blocks, &selected.blocks, options.strict, stop)
    else {
        return Ok(None);
    };
    let source = rewritten_input(
        candidate,
        &selected,
        original.decoded_limit,
        original.identity,
    );
    // Zero replays keeps the exact payload trees and header. The builder
    // records the emitted maximum distance, which a restored match can raise.
    let restored =
        build_candidate_from_plans(source, plans, options, 0, ReplayPlanner::Full, stop)?;
    Ok(restored
        .is_strictly_smaller_than(candidate)
        .then(|| restored.named("Original-match restoration")))
}

/// Terminal methods R1b–R11, R21, R22, R1c and R13–R15, run in that order after R1
/// by [`improve_with_terminal_searches`], and R16 and R17 once the sweep
/// settles.
/// R19 runs outside the sweep, on the candidate every route has finished.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TerminalHeaderSearch {
    StrictDistanceCompletion,
    RelaxedDistanceCode,
    PayloadTradeoff,
    PayloadChain,
    LiteralSpan,
    JointTreeRle,
    SymbolSets,
    DistanceBands,
    SmoothedTrees,
    EntropyCuts,
    Merges,
    TokenReplay,
    AlphabetBoundaries,
    HeaderTree,
    CodeLengthRotations,
    CoupledLengthSwaps,
    HeaderResponse,
    LengthExchange,
    CodeLengthProposals,
    RestorationProposals,
    BoundarySlide,
}

struct TerminalSearchBudget {
    header_prices: usize,
    joint: crate::deflate::joint::JointBudget,
    symbols: WorkBudget,
    alphabet: WorkBudget,
    entropy_cuts: crate::deflate::stream::EntropyCutBudget,
    header_tree: WorkBudget,
    rotations: WorkBudget,
    coupled_swaps: WorkBudget,
    response: ExhaustingBudget,
    proposals: crate::deflate::joint::JointBudget,
    restorations: crate::deflate::joint::JointBudget,
    /// R22's certificates and the offset of its block, when it runs.
    restoration: Option<RestorationInput>,
}

/// What an allowance has left: work, prices and refused charges.
#[derive(Clone, Copy)]
struct Allowance {
    work: usize,
    prices: usize,
    failed_charges: usize,
}

impl Allowance {
    /// Whether a search that spent `spent` would end the same way from this
    /// allowance: with more left than it spent, each of its charges succeeds
    /// again and no allowance runs out. R7 counts no prices.
    fn covers(self, spent: EmptySearch, counts_prices: bool) -> bool {
        self.work > spent.work && (!counts_prices || self.prices > spent.prices)
    }

    /// Whether a search that left this allowance, from `before`, ran to its
    /// end: no charge was refused and no allowance ran out.
    fn ended_unbounded_from(self, before: Self, counts_prices: bool) -> bool {
        self.failed_charges == before.failed_charges
            && self.work > 0
            && (!counts_prices || self.prices > 0)
    }
}

/// R21 and R22 count work only, and a first refused charge empties the
/// allowance.
impl From<&crate::deflate::joint::JointBudget> for Allowance {
    fn from(budget: &crate::deflate::joint::JointBudget) -> Self {
        Self {
            work: usize::try_from(budget.work_left()).unwrap_or(usize::MAX),
            prices: 0,
            failed_charges: 0,
        }
    }
}

impl<const EXHAUSTING: bool> From<&WorkBudget<EXHAUSTING>> for Allowance {
    fn from(budget: &WorkBudget<EXHAUSTING>) -> Self {
        Self {
            work: budget.work_left,
            prices: budget.prices_left,
            failed_charges: budget.failed_charges,
        }
    }
}

impl TerminalSearchBudget {
    /// One invocation's allowances over `blocks`.
    fn for_blocks(blocks: &[ParsedBlock]) -> Self {
        Self {
            header_prices: TERMINAL_HEADER_MAX_PRICES,
            joint: crate::deflate::joint::JointBudget::new(),
            symbols: WorkBudget::symbol_sets(),
            alphabet: WorkBudget::alphabet(),
            entropy_cuts: crate::deflate::stream::EntropyCutBudget::for_stream(blocks),
            header_tree: WorkBudget::header_tree(),
            rotations: WorkBudget::rotations(),
            coupled_swaps: WorkBudget::coupled_swaps(),
            response: ExhaustingBudget::response(),
            proposals: crate::deflate::joint::JointBudget::code_length_proposals(),
            restorations: crate::deflate::joint::JointBudget::restoration_proposals(),
            restoration: None,
        }
    }

    /// The allowance one of R6–R11, R21 and R22 charges; R10 and R11 run in
    /// separate invocations, each with its own.
    fn max_allowance(&self, search: TerminalHeaderSearch) -> Option<Allowance> {
        Some(match search {
            TerminalHeaderSearch::AlphabetBoundaries => Allowance::from(&self.alphabet),
            TerminalHeaderSearch::HeaderTree => Allowance::from(&self.header_tree),
            TerminalHeaderSearch::CodeLengthRotations => Allowance::from(&self.rotations),
            TerminalHeaderSearch::CoupledLengthSwaps => Allowance::from(&self.coupled_swaps),
            TerminalHeaderSearch::HeaderResponse | TerminalHeaderSearch::LengthExchange => {
                Allowance::from(&self.response)
            }
            TerminalHeaderSearch::CodeLengthProposals => Allowance::from(&self.proposals),
            TerminalHeaderSearch::RestorationProposals => Allowance::from(&self.restorations),
            _ => return None,
        })
    }

    /// What a block of `search` can still spend of the allowance the
    /// invocation's blocks share (R2, R4, R5, R15 and R20): work, prices and
    /// refused charges. R2 and R20 count prices only, and R4 work only.
    fn shared(&self, search: TerminalHeaderSearch) -> Option<(usize, usize, usize)> {
        match search {
            TerminalHeaderSearch::EntropyCuts => Some(self.entropy_cuts.state()),
            TerminalHeaderSearch::SymbolSets => Some((
                self.symbols.work_left,
                self.symbols.prices_left,
                self.symbols.failed_charges,
            )),
            TerminalHeaderSearch::JointTreeRle => {
                let work = usize::try_from(self.joint.work_left()).unwrap_or(usize::MAX);
                Some((work, work, 0))
            }
            TerminalHeaderSearch::PayloadTradeoff | TerminalHeaderSearch::PayloadChain => {
                Some((self.header_prices, self.header_prices, 0))
            }
            _ => None,
        }
    }

    /// Set the shared allowance of `search` to `work` and `prices` left.
    fn set_shared(&mut self, search: TerminalHeaderSearch, (work, prices): (usize, usize)) {
        match search {
            TerminalHeaderSearch::EntropyCuts => self.entropy_cuts.set_left(work, prices),
            TerminalHeaderSearch::SymbolSets => self.symbols = WorkBudget::new(work, prices),
            TerminalHeaderSearch::JointTreeRle => {
                self.joint = crate::deflate::joint::JointBudget::lent(work as u64);
            }
            TerminalHeaderSearch::PayloadTradeoff | TerminalHeaderSearch::PayloadChain => {
                self.header_prices = prices;
            }
            _ => {}
        }
    }

    /// Charge the shared allowance of `search` for a block planned on a
    /// worker, which the caller checked remains.
    fn charge_shared(&mut self, search: TerminalHeaderSearch, (work, prices): (usize, usize)) {
        match search {
            TerminalHeaderSearch::EntropyCuts => self.entropy_cuts.charge(work, prices),
            TerminalHeaderSearch::SymbolSets => self.symbols.charge_skipped(work, prices),
            TerminalHeaderSearch::JointTreeRle => self.joint.charge_skipped(work as u64),
            TerminalHeaderSearch::PayloadTradeoff | TerminalHeaderSearch::PayloadChain => {
                self.header_prices = self.header_prices.saturating_sub(prices);
            }
            _ => {}
        }
    }

    /// Charge one of R6–R11's, R21's and R22's allowances for a search answered by
    /// the memo.
    fn charge_skipped_max_search(&mut self, search: TerminalHeaderSearch, spent: EmptySearch) {
        match search {
            TerminalHeaderSearch::AlphabetBoundaries => {
                self.alphabet.charge_skipped(spent.work, spent.prices);
            }
            TerminalHeaderSearch::HeaderTree => {
                self.header_tree.charge_skipped(spent.work, spent.prices);
            }
            TerminalHeaderSearch::CodeLengthRotations => {
                self.rotations.charge_skipped(spent.work, spent.prices);
            }
            TerminalHeaderSearch::CoupledLengthSwaps => {
                self.coupled_swaps.charge_skipped(spent.work, spent.prices);
            }
            TerminalHeaderSearch::HeaderResponse | TerminalHeaderSearch::LengthExchange => {
                self.response.charge_skipped(spent.work, spent.prices);
            }
            TerminalHeaderSearch::CodeLengthProposals => {
                self.proposals.charge_skipped(spent.work as u64);
            }
            TerminalHeaderSearch::RestorationProposals => {
                self.restorations.charge_skipped(spent.work as u64);
            }
            _ => {}
        }
    }
}

impl TerminalHeaderSearch {
    /// The sweep's methods in order: R1b, R2–R11, R21, R22, R1c and R13–R15.
    const SWEEP: [Self; 17] = [
        Self::StrictDistanceCompletion,
        Self::PayloadTradeoff,
        Self::LiteralSpan,
        Self::JointTreeRle,
        Self::SymbolSets,
        Self::AlphabetBoundaries,
        Self::HeaderTree,
        Self::CodeLengthRotations,
        Self::CoupledLengthSwaps,
        Self::HeaderResponse,
        Self::LengthExchange,
        Self::CodeLengthProposals,
        Self::RestorationProposals,
        Self::BoundarySlide,
        Self::DistanceBands,
        Self::SmoothedTrees,
        Self::EntropyCuts,
    ];

    /// R2–R5, which fit the header to the codes as they stand, in sweep
    /// order.
    pub(super) const HEADER_FIT: [Self; 4] = [
        Self::PayloadTradeoff,
        Self::LiteralSpan,
        Self::JointTreeRle,
        Self::SymbolSets,
    ];

    /// R6–R9, Max's code-length searches, in sweep order.
    pub(super) const MAX_CODE_LENGTH_SEARCHES: [Self; 4] = [
        Self::AlphabetBoundaries,
        Self::HeaderTree,
        Self::CodeLengthRotations,
        Self::CoupledLengthSwaps,
    ];

    /// R13–R15, the sweep's linear tree finish, in order.
    const TREE_FINISH: [Self; 3] = [Self::DistanceBands, Self::SmoothedTrees, Self::EntropyCuts];

    fn name(self) -> &'static str {
        match self {
            Self::StrictDistanceCompletion => "Strict distance completion",
            Self::RelaxedDistanceCode => "Relaxed distance code",
            Self::PayloadTradeoff => "Payload/header tradeoff",
            Self::PayloadChain => "Payload/header chain",
            Self::LiteralSpan => "Literal/length span",
            Self::JointTreeRle => "Joint tree/RLE",
            Self::SymbolSets => "Symbol set removal",
            Self::DistanceBands => "Distance-alphabet ladder",
            Self::SmoothedTrees => "Smoothed-tree finish",
            Self::EntropyCuts => "Entropy cuts",
            Self::Merges => "Terminal merges",
            Self::TokenReplay => "Terminal token replay",
            Self::AlphabetBoundaries => "Alphabet boundary search",
            Self::HeaderTree => "Code-length tree search",
            Self::CodeLengthRotations => "Code-length rotations",
            Self::CoupledLengthSwaps => "Coupled code-length swaps",
            Self::HeaderResponse => "Header-directed match response",
            Self::LengthExchange => "Length-symbol exchange",
            Self::CodeLengthProposals => "Code-length code proposals",
            Self::RestorationProposals => "Proposed-code restoration",
            Self::BoundarySlide => "Fixed-tree boundary slide",
        }
    }

    fn max_bytes(self, exhaustive: bool) -> usize {
        // R1c, R13–R17 and R19 are linear and parse one candidate, costing no
        // more than a replay round, so they have no size limit.
        if self.is_linear() {
            return usize::MAX;
        }
        // R22 runs R1's certificate search, within R1's limits.
        if self == Self::RestorationProposals {
            return MAX_RESTORATION_BYTES;
        }
        if exhaustive || self.max_only() {
            MAX_TERMINAL_HEADER_MAX_BYTES
        } else {
            TERMINAL_HEADER_MAX_BYTES
        }
    }

    fn max_blocks(self) -> usize {
        match self {
            _ if self.is_linear() => usize::MAX,
            _ => TERMINAL_HEADER_MAX_BLOCKS,
        }
    }

    /// R1c, R13–R17 and R19: one pass over the blocks, with bounded work in
    /// each.
    fn is_linear(self) -> bool {
        self == Self::BoundarySlide || self == Self::RelaxedDistanceCode || self.is_tree_finish()
    }

    /// Max methods that run only when no earlier method in the sweep changed
    /// the candidate.
    fn waits_for_settled_sweep(self) -> bool {
        self.slides_or_finishes_sweep()
            || matches!(
                self,
                Self::HeaderResponse
                    | Self::LengthExchange
                    | Self::CodeLengthProposals
                    | Self::RestorationProposals
            )
    }

    /// R1c and R13–R15, the sweep's last methods.
    fn slides_or_finishes_sweep(self) -> bool {
        self == Self::BoundarySlide || Self::TREE_FINISH.contains(&self)
    }

    /// R13–R17: linear finishing steps, each followed by R1c after a win.
    fn is_tree_finish(self) -> bool {
        Self::TREE_FINISH.contains(&self) || matches!(self, Self::Merges | Self::TokenReplay)
    }

    /// R2–R5: fits to the codes as they stand, or compares against that fit
    /// ([`HeaderFit`]).
    fn fits_codes(self) -> bool {
        Self::HEADER_FIT.contains(&self)
    }

    /// For a block search that workers plan ahead of its walk: how many of
    /// `blocks` it searches past its first checks, and how many of those give
    /// a worker enough work. `None` for searches that stay in order.
    fn speculation(self, blocks: &[ParsedBlock], strict: bool) -> Option<(usize, usize)> {
        let dynamic = |strict: bool| {
            blocks
                .iter()
                .filter(|block| {
                    block.original_dynamic.as_ref().is_some_and(|parent| {
                        !strict || parent.has_strictly_compatible_huffman_codes()
                    })
                })
                .count()
        };
        Some(match self {
            Self::DistanceBands | Self::SmoothedTrees | Self::TokenReplay | Self::EntropyCuts => {
                (blocks.len(), 1)
            }
            Self::SymbolSets => (
                blocks
                    .iter()
                    .filter(|block| crate::deflate::symbol_set::searches_block(block))
                    .count(),
                HEADER_SEARCH_BLOCKS_PER_WORKER,
            ),
            Self::JointTreeRle => (dynamic(true), HEADER_SEARCH_BLOCKS_PER_WORKER),
            Self::PayloadTradeoff | Self::PayloadChain => {
                (dynamic(strict), PAYLOAD_SWAP_BLOCKS_PER_WORKER)
            }
            _ => return None,
        })
    }

    /// R6–R11, R21 and R22.
    fn max_only(self) -> bool {
        self.max_method().is_some()
    }

    /// R6–R11's, R21's and R22's method numbers, which key [`TerminalSearchMemo`].
    fn max_method(self) -> Option<u8> {
        match self {
            Self::AlphabetBoundaries => Some(6),
            Self::HeaderTree => Some(7),
            Self::CodeLengthRotations => Some(8),
            Self::CoupledLengthSwaps => Some(9),
            Self::HeaderResponse => Some(10),
            Self::LengthExchange => Some(11),
            Self::CodeLengthProposals => Some(21),
            Self::RestorationProposals => Some(22),
            _ => None,
        }
    }

    fn plan(
        self,
        block: &ParsedBlock,
        alignment: u8,
        options: &Options,
        budget: &mut TerminalSearchBudget,
        stop: &mut SearchStop<'_>,
    ) -> Option<Vec<PlannedBlock>> {
        let plan = match self {
            Self::AlphabetBoundaries => {
                return crate::deflate::stream::plan_alphabet_boundaries(
                    block,
                    alignment,
                    options,
                    &mut budget.alphabet,
                    stop,
                )
            }
            Self::HeaderResponse => crate::deflate::header::plan_header_response(
                block,
                options.strict,
                &mut budget.response,
                stop,
            )?,
            Self::LengthExchange => crate::deflate::header::plan_length_exchange(
                block,
                options.strict,
                &mut budget.response,
                stop,
            )?,
            Self::SymbolSets => crate::deflate::symbol_set::plan_symbol_sets(
                block,
                alignment,
                options,
                &mut budget.symbols,
                stop,
            )?,
            Self::DistanceBands => {
                crate::deflate::distance_band::plan_distance_bands(block, alignment, options, stop)?
            }
            Self::TokenReplay => plan_terminal_token_replay(block, alignment, options, stop)?,
            Self::RestorationProposals => restoration::plan_restoration_proposals(
                block,
                alignment,
                options,
                budget.restoration.as_ref()?,
                &mut budget.restorations,
                stop,
            )?,
            Self::EntropyCuts => {
                return crate::deflate::stream::plan_entropy_cuts(
                    block,
                    alignment,
                    options,
                    &mut budget.entropy_cuts,
                    stop,
                )
            }
            _ => {
                let dynamic = match self {
                    Self::StrictDistanceCompletion => {
                        crate::deflate::header::plan_strict_distance_completion(
                            block,
                            options.strict,
                            &mut budget.header_prices,
                            stop,
                        )
                    }
                    Self::RelaxedDistanceCode => {
                        crate::deflate::header::plan_relaxed_distance_code(
                            block,
                            options.strict,
                            &mut budget.header_prices,
                            stop,
                        )
                    }
                    Self::PayloadTradeoff => plan_payload_header_tradeoff(
                        block,
                        options.strict,
                        &mut budget.header_prices,
                        stop,
                    ),
                    Self::PayloadChain => plan_payload_header_chain(
                        block,
                        options.strict,
                        &mut budget.header_prices,
                        stop,
                    ),
                    Self::LiteralSpan => {
                        plan_literal_span(block, options.strict, &mut budget.header_prices, stop)
                    }
                    Self::JointTreeRle => {
                        crate::deflate::joint::plan_joint_tree_rle(block, &mut budget.joint, stop)
                    }
                    Self::CodeLengthProposals => crate::deflate::joint::plan_code_length_proposals(
                        block,
                        &mut budget.proposals,
                        stop,
                    ),
                    Self::HeaderTree => crate::deflate::header::plan_header_tree(
                        block,
                        options.strict,
                        &mut budget.header_tree,
                        stop,
                    ),
                    Self::CodeLengthRotations => {
                        crate::deflate::header::plan_code_length_rotations(
                            block,
                            options.strict,
                            &mut budget.rotations,
                            stop,
                        )
                    }
                    Self::CoupledLengthSwaps => crate::deflate::header::plan_coupled_length_swaps(
                        block,
                        options.strict,
                        &mut budget.coupled_swaps,
                        stop,
                    ),
                    Self::SmoothedTrees => plan_smoothed_tree_finish(block, options.strict, stop),
                    Self::BoundarySlide
                    | Self::SymbolSets
                    | Self::DistanceBands
                    | Self::EntropyCuts
                    | Self::Merges
                    | Self::TokenReplay
                    | Self::AlphabetBoundaries
                    | Self::HeaderResponse
                    | Self::LengthExchange
                    | Self::RestorationProposals => {
                        unreachable!()
                    }
                }?;
                PlannedBlock {
                    tokens: block.tokens.clone(),
                    plain: block.plain.clone(),
                    bits: dynamic.bits,
                    representation: Representation::Dynamic(dynamic),
                    source_type: block.source_type,
                }
            }
        };
        let mut plans = Vec::new();
        plans.try_reserve_exact(1).ok()?;
        plans.push(plan);
        Some(plans)
    }
}

/// Run the terminal methods (R1, R1b–R11, R21, R22, R1c, R13–R17) on the final
/// candidate. Max repeats the sweep while it improves and time remains (R12);
/// Default runs one sweep. Every accepted candidate strictly decreases (bytes,
/// meaningful bits), so a method's input score identifies an unchanged
/// candidate, and the sweep skips methods already tried on it.
///
/// With `keep_replaced`, each candidate a method replaces that may start only
/// while routes may (R1, R1b–R11, R21, R22) is kept among the result's
/// `replaced_parents`: a deadline before that method would have handed it to
/// the finishing steps.
#[allow(clippy::too_many_arguments)]
pub(super) fn improve_with_terminal_searches(
    source: CandidateInput<'_>,
    options: &Options,
    default_work: DefaultFloorWork<'_>,
    max_work: DefaultFloorWork<'_>,
    progress: Progress,
    header_fit: HeaderFit,
    keep_replaced: bool,
    candidate: Candidate,
) -> Result<Candidate> {
    improve_with_terminal_searches_noting_fit(
        source,
        options,
        default_work,
        max_work,
        progress,
        header_fit,
        keep_replaced,
        &mut (0, 0),
        None,
        candidate,
    )
}

/// Max's closes of the candidates its sweeps replace (M14), run between the
/// sweeps of a stream that finalizes replaced candidates. Each sweep win owes
/// one close, so closes left to the end grow with the sweeps' time and would
/// all start after the soft deadline.
pub(super) struct SweepCloses<'a> {
    /// The stream's terminal deadline: a close starts before its soft
    /// deadline and runs under its hard stop.
    deadline: &'a Deadline,
    smallest: Option<Candidate>,
    /// The longest close so far, which a later sweep leaves before the soft
    /// deadline for the closes it will owe.
    longest: Duration,
}

impl<'a> SweepCloses<'a> {
    pub(super) fn new(deadline: &'a Deadline) -> Self {
        Self {
            deadline,
            smallest: None,
            longest: Duration::ZERO,
        }
    }

    /// The smallest closed candidate, if any close ran.
    pub(super) fn into_smallest(self) -> Option<Candidate> {
        self.smallest
    }

    /// Give `replaced` the tree floors, then the finishing steps that need no
    /// route start (R1c, R13–R18), as M14's final close does.
    fn close(
        &mut self,
        source: CandidateInput<'_>,
        options: &Options,
        default_work: DefaultFloorWork<'_>,
        max_work: DefaultFloorWork<'_>,
        progress: Progress,
        replaced: Candidate,
    ) -> Result<()> {
        let started = Instant::now();
        let mut closed = improve_with_terminal_tree_floors(
            source,
            options,
            max_work,
            progress,
            replaced.clone(),
        )?;
        let finalization = self.deadline.finalization_only();
        let work = DefaultFloorWork::Timed(&finalization);
        let restoration_work = if default_work.is_mandatory() {
            default_work
        } else {
            work
        };
        let finished = improve_with_terminal_searches_noting_fit(
            source,
            options,
            restoration_work,
            work,
            progress,
            HeaderFit::InSweep,
            true,
            &mut (0, 0),
            None,
            replaced,
        )?;
        let finished =
            improve_with_terminal_tree_floors(source, options, work, progress, finished)?;
        closed.replace_if_smaller(finished);
        closed.replaced_parents.clear();
        match &mut self.smallest {
            Some(smallest) => {
                smallest.replace_if_smaller(closed);
            }
            None => self.smallest = Some(closed),
        }
        self.longest = self.longest.max(started.elapsed());
        Ok(())
    }
}

/// Whether Max may start another sweep: while a route may start and, where
/// closes run between sweeps, while the time left before the soft deadline
/// exceeds the longest close so far. The sweep yields early enough for the
/// closes it owes to start before that deadline.
fn later_sweep_may_start(max_work: DefaultFloorWork<'_>, closes: Option<&SweepCloses<'_>>) -> bool {
    max_work.can_start_route()
        && closes.map_or(true, |closes| closes.deadline.remaining() > closes.longest)
}

/// [`improve_with_terminal_searches`], setting `fitted` to the candidate's
/// score when R2–R5 last saw it: on entry, then after each of them. Default's
/// closing header fit ([`improve_with_closing_header_fit`]) runs only when
/// the finish ends on another score.
///
/// With `closes`, each sweep's replaced candidates are closed before the next
/// sweep, newest first, while a route may start. Those a deadline leaves
/// unclosed stay among the result's `replaced_parents`.
#[allow(clippy::too_many_arguments)]
pub(super) fn improve_with_terminal_searches_noting_fit(
    source: CandidateInput<'_>,
    options: &Options,
    default_work: DefaultFloorWork<'_>,
    max_work: DefaultFloorWork<'_>,
    progress: Progress,
    header_fit: HeaderFit,
    keep_replaced: bool,
    fitted: &mut (usize, u64),
    mut closes: Option<&mut SweepCloses<'_>>,
    mut candidate: Candidate,
) -> Result<Candidate> {
    *fitted = (candidate.data.len(), candidate.bits);
    // Moved here after each method, so a later replacement that keeps
    // nothing cannot drop them.
    let mut kept = Vec::new();
    if keep_replaced {
        kept.append(&mut candidate.replaced_parents);
    }
    let mut visited = [None; 18];
    let mut merged = None;
    let mut first_sweep = true;
    let mut parse_cache = TerminalParseCache::default();
    loop {
        let ordinary_work = if first_sweep { default_work } else { max_work };
        // The score before the first R13–R15 step this sweep runs.
        let mut finish_start = None;
        let before = (candidate.data.len(), candidate.bits);
        if visited[0] != Some(before) {
            visited[0] = Some(before);
            // Restoration parses its own model; do not hold a second one.
            parse_cache.clear();
            candidate = improve_with_original_match_restoration_keeping(
                source,
                options,
                ordinary_work,
                progress,
                keep_replaced,
                candidate,
            )?;
            if keep_replaced {
                kept.append(&mut candidate.replaced_parents);
            }
        }
        for (index, search) in TerminalHeaderSearch::SWEEP.into_iter().enumerate() {
            let max_only = search.max_only();
            if max_only && !options.exhaustive {
                continue;
            }
            if !options.exhaustive
                && header_fit == HeaderFit::AfterTreeFloors
                && search.fits_codes()
            {
                continue;
            }
            let score = (candidate.data.len(), candidate.bits);
            // Fitting payloads, boundaries or trees too early can redirect a
            // later search. R1c and R13–R15 still run once no later sweep can
            // start, as in Default.
            let later_sweep_possible = options.exhaustive
                && !(search.slides_or_finishes_sweep()
                    && !later_sweep_may_start(max_work, closes.as_deref()));
            if later_sweep_possible && search.waits_for_settled_sweep() && score != before {
                continue;
            }
            if visited[index + 1] == Some(score) {
                continue;
            }
            visited[index + 1] = Some(score);
            let work = if max_only { max_work } else { ordinary_work };
            if search.is_tree_finish() {
                finish_start.get_or_insert(score);
            }
            candidate = if search.is_tree_finish() {
                improve_with_tree_finish(
                    search,
                    source,
                    options,
                    work,
                    progress,
                    &mut parse_cache,
                    candidate,
                )?
            } else {
                improve_with_terminal_header_search_keeping(
                    search,
                    source,
                    options,
                    work,
                    progress,
                    &mut parse_cache,
                    keep_replaced,
                    candidate,
                )?
            };
            if keep_replaced {
                kept.append(&mut candidate.replaced_parents);
            }
            if search.fits_codes() {
                *fitted = (candidate.data.len(), candidate.bits);
            }
            // A win re-slides the blocks, which can expose another R13, R14 or
            // R15 win; repeat here when no later sweep can revisit them.
            let finish_changed = matches!(search, TerminalHeaderSearch::EntropyCuts)
                && finish_start
                    .is_some_and(|start| start != (candidate.data.len(), candidate.bits));
            if finish_changed
                && (!options.exhaustive || !later_sweep_may_start(max_work, closes.as_deref()))
            {
                candidate = improve_with_repeated_tree_finish(
                    TREE_FINISH_REPEATS,
                    source,
                    options,
                    work,
                    progress,
                    &mut parse_cache,
                    candidate,
                )?;
            }
        }
        if let Some(closes) = closes.as_deref_mut() {
            while let Some(replaced) = kept.pop() {
                if !closes.deadline.can_start_route() {
                    kept.push(replaced);
                    break;
                }
                if replaced.data != candidate.data {
                    closes.close(source, options, default_work, max_work, progress, replaced)?;
                }
            }
        }
        let settled = !options.exhaustive
            || (candidate.data.len(), candidate.bits) == before
            || !later_sweep_may_start(max_work, closes.as_deref());
        if settled {
            // R16 waits for the settled finish, so it never redirects R13–R15.
            let score = (candidate.data.len(), candidate.bits);
            if merged != Some(score) {
                merged = Some(score);
                candidate = improve_with_terminal_merges(
                    source,
                    options,
                    ordinary_work,
                    progress,
                    &mut parse_cache,
                    candidate,
                )?;
            }
            // A merge win is a strict improvement, so Max sweeps again while
            // it can.
            if !options.exhaustive
                || (candidate.data.len(), candidate.bits) == score
                || !later_sweep_may_start(max_work, closes.as_deref())
            {
                if keep_replaced {
                    candidate.replaced_parents = kept;
                }
                return Ok(candidate);
            }
        }
        first_sweep = false;
    }
}

/// Run one terminal method, keeping the candidate unless the result is
/// strictly smaller.
pub(super) fn improve_with_terminal_header_search(
    search: TerminalHeaderSearch,
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    candidate: Candidate,
) -> Result<Candidate> {
    improve_with_terminal_header_search_keeping(
        search,
        source,
        options,
        floor_work,
        progress,
        parse_cache,
        false,
        candidate,
    )
}

/// [`improve_with_terminal_header_search`]. With `keep_replaced`, a method
/// that may start only while routes may (not R1c or R13–R17) keeps the
/// candidate its win replaces among its `replaced_parents`.
#[allow(clippy::too_many_arguments)]
fn improve_with_terminal_header_search_keeping(
    search: TerminalHeaderSearch,
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    keep_replaced: bool,
    mut candidate: Candidate,
) -> Result<Candidate> {
    // Relaxed output may omit or halve a degenerate distance tree instead.
    let strict_only = matches!(search, TerminalHeaderSearch::StrictDistanceCompletion);
    // R1c and R13–R17 are linear finalization: they may start until the hard
    // stop, not only before the soft deadline.
    let finalization = search == TerminalHeaderSearch::BoundarySlide || search.is_tree_finish();
    let may_start = if finalization {
        floor_work.can_finalize()
    } else {
        floor_work.can_start_route()
    };
    if (strict_only && !options.strict)
        || !may_start
        || candidate.data.len() > search.max_bytes(options.exhaustive)
        || source.identity.decoded_size > search.max_bytes(options.exhaustive) as u64
    {
        return Ok(candidate);
    }
    let step = progress.start(search.name());
    let refined = refine_with_terminal_header_search_from(
        search,
        &candidate,
        options,
        source.decoded_limit,
        source.identity,
        &mut floor_work.stop(),
        parse_cache,
        source.search_memo,
        Some(source.blocks),
    )?;
    step.finish(refined.as_ref().map(|refined| {
        candidate_progress(
            refined,
            source.meaningful_bits,
            refined.is_strictly_smaller_than_source(source),
        )
    }));
    if let Some(refined) = refined {
        candidate.replace_keeping_parent(refined, keep_replaced && !finalization);
    }
    Ok(candidate)
}

/// R14 for one block: the Brotli fixed-point and Zopfli nearby-count smoothed
/// payload trees at maximum depths 15 through 9, priced against the true
/// counts, when strictly smaller than the block's current bits. Running after
/// every tree-changing method, they cannot redirect one.
fn plan_smoothed_tree_finish(
    block: &ParsedBlock,
    strict: bool,
    stop: &mut SearchStop<'_>,
) -> Option<DynamicPlan> {
    if block.source_type == SourceBlockType::Stored || block.tokens.is_empty() || stop.reached() {
        return None;
    }
    let original = block.original?;
    plan_rle_smoothed_tree_candidate(
        &block.tokens,
        &block.literal_frequencies,
        &block.distance_frequencies,
        strict,
    )
    .filter(|plan| {
        plan.bits < original.len && (!strict || plan.has_strictly_compatible_huffman_codes())
    })
}

/// Run one of R13–R17. A win replaces the trees that R1c fitted its cuts to,
/// so the result is slid once more under its new trees.
// Out of line: each call runs a terminal header search or two.
#[inline(never)]
fn improve_with_tree_finish(
    search: TerminalHeaderSearch,
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    candidate: Candidate,
) -> Result<Candidate> {
    let before = (candidate.data.len(), candidate.bits);
    let candidate = improve_with_terminal_header_search(
        search,
        source,
        options,
        floor_work,
        progress,
        parse_cache,
        candidate,
    )?;
    if (candidate.data.len(), candidate.bits) == before {
        return Ok(candidate);
    }
    improve_with_terminal_header_search(
        TerminalHeaderSearch::BoundarySlide,
        source,
        options,
        floor_work,
        progress,
        parse_cache,
        candidate,
    )
}

/// R16 after the settled finish: merge adjacent blocks, slide once more after
/// a win, and let R15 re-cut the merged blocks; then R17 replays the token
/// floor on the blocks as they stand, sliding once more after a win.
pub(super) fn improve_with_terminal_merges(
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    candidate: Candidate,
) -> Result<Candidate> {
    let before = (candidate.data.len(), candidate.bits);
    let mut candidate = improve_with_tree_finish(
        TerminalHeaderSearch::Merges,
        source,
        options,
        floor_work,
        progress,
        parse_cache,
        candidate,
    )?;
    if (candidate.data.len(), candidate.bits) != before {
        candidate = improve_with_tree_finish(
            TerminalHeaderSearch::EntropyCuts,
            source,
            options,
            floor_work,
            progress,
            parse_cache,
            candidate,
        )?;
    }
    improve_with_tree_finish(
        TerminalHeaderSearch::TokenReplay,
        source,
        options,
        floor_work,
        progress,
        parse_cache,
        candidate,
    )
}

/// Run R13, R14 and R15, each with its re-slide, for at most `passes` passes,
/// stopping after a pass in which none wins.
pub(super) fn improve_with_repeated_tree_finish(
    passes: usize,
    source: CandidateInput<'_>,
    options: &Options,
    floor_work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    mut candidate: Candidate,
) -> Result<Candidate> {
    for _ in 0..passes {
        let before = (candidate.data.len(), candidate.bits);
        for search in TerminalHeaderSearch::TREE_FINISH {
            candidate = improve_with_tree_finish(
                search,
                source,
                options,
                floor_work,
                progress,
                parse_cache,
                candidate,
            )?;
        }
        if (candidate.data.len(), candidate.bits) == before {
            break;
        }
    }
    Ok(candidate)
}

/// The validated parse of the current terminal candidate, so consecutive
/// methods that find nothing do not reparse identical bytes. The bytes alone
/// are the key: decoded limit and stream identity are fixed within one
/// terminal sequence.
#[derive(Default)]
pub(super) struct TerminalParseCache {
    entry: Option<(Vec<u8>, ParsedStream)>,
}

enum TerminalParse<'a> {
    Cached(&'a ParsedStream),
    Owned(ParsedStream),
}

impl std::ops::Deref for TerminalParse<'_> {
    type Target = ParsedStream;

    fn deref(&self) -> &ParsedStream {
        match self {
            Self::Cached(stream) => stream,
            Self::Owned(stream) => stream,
        }
    }
}

impl TerminalParseCache {
    fn clear(&mut self) {
        self.entry = None;
    }

    /// Keep a validated parse of `data` made elsewhere.
    fn keep(&mut self, data: &[u8], stream: ParsedStream) {
        self.entry = None;
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(data.len()).is_ok() {
            bytes.extend_from_slice(data);
            self.entry = Some((bytes, stream));
        }
    }

    fn parse(
        &mut self,
        data: &[u8],
        decoded_limit: u64,
        identity: StreamIdentity,
        plans: &[PlannedBlock],
    ) -> Result<TerminalParse<'_>> {
        let hit = matches!(&self.entry, Some((bytes, _)) if bytes.as_slice() == data);
        if hit {
            let (_, stream) = self.entry.as_ref().expect("cache hit has an entry");
            return Ok(TerminalParse::Cached(stream));
        }
        // Release a stale model before building its replacement.
        self.entry = None;
        let stream = parse_validated_rewrite(data, decoded_limit, identity, plans)?;
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(data.len()).is_err() {
            return Ok(TerminalParse::Owned(stream));
        }
        bytes.extend_from_slice(data);
        let (_, stream) = self.entry.insert((bytes, stream));
        Ok(TerminalParse::Cached(stream))
    }
}

/// Plan one terminal header method block by block, retaining every block it
/// leaves unchanged. Returns `None` when no block changed. R6–R11, R21 and R22
/// skip a block search that `memo` holds. R22 reads `certificates`, the
/// source's.
fn plan_terminal_blocks(
    search: TerminalHeaderSearch,
    blocks: &[ParsedBlock],
    options: &Options,
    memo: Option<&TerminalSearchMemo>,
    certificates: Option<Vec<Certificate>>,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let speculation = search
        .speculation(blocks, options.strict)
        .filter(|_| blocks.len() >= 2 && stop.share().is_some());
    let mut speculated = match speculation {
        Some((searched, per_worker)) => speculate_blocks(
            search,
            blocks,
            options,
            workers::most_workers(searched, per_worker),
            stop,
        )?,
        None => Vec::new(),
    };
    let mut spec_alignment = 0_u64;
    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    let mut budget = TerminalSearchBudget::for_blocks(blocks);
    budget.restoration = certificates.map(|certificates| RestorationInput {
        certificates,
        offset: 0,
    });
    let mut bits = 0_u64;
    let mut offset = 0_usize;
    let mut changed = false;
    for (block_index, block) in blocks.iter().enumerate() {
        let alignment = (bits % 8) as u8;
        if let Some(input) = &mut budget.restoration {
            input.offset = offset;
        }
        offset = offset.checked_add(block.plain.len())?;
        // A block planned on a worker at its original alignment is kept when
        // its alignment is unchanged or its planning met no choice that
        // alignment could change. R2, R4, R5, R15 and R20 share one allowance
        // across the blocks: a block planned with the whole allowance is kept
        // only if it never ran short and what is left here strictly covers
        // what it spent, so that each of its charges succeeds here too; what
        // it spent is then charged.
        let proposed = match speculated.get_mut(block_index).and_then(Option::take) {
            Some((result, sensitive, spent))
                if (alignment == (spec_alignment % 8) as u8 || !sensitive)
                    && spent.map_or(true, |(work, prices, ran_short)| {
                        budget
                            .shared(search)
                            .is_some_and(|(work_left, prices_left, _)| {
                                !ran_short && work_left > work && prices_left > prices
                            })
                    }) =>
            {
                if workers::VERIFY {
                    verify_terminal_block(
                        search, blocks, block, alignment, options, &budget, &result, spent,
                    );
                }
                if let Some((work, prices, _)) = spent {
                    budget.charge_shared(search, (work, prices));
                }
                result
            }
            // R6–R11, R21 and R22 search one block at a time: after the soft
            // deadline the blocks not searched yet keep their plans.
            _ if search.max_only() && !stop.may_start_trial() => None,
            _ => plan_remembering_empty_searches(
                search,
                block,
                alignment,
                options,
                &mut budget,
                memo,
                stop,
            ),
        };
        spec_alignment =
            spec_alignment.checked_add(block.original.map_or(0, |original| original.len))?;
        if let Some(proposed) = proposed {
            // Reserve for the remaining blocks too, so later pushes never
            // allocate infallibly.
            let remaining = blocks.len() - block_index - 1;
            plans.try_reserve(proposed.len() + remaining).ok()?;
            bits = proposed
                .iter()
                .try_fold(bits, |sum, plan| sum.checked_add(plan.bits))?;
            plans.extend(proposed);
            changed = true;
            continue;
        }
        let plan = {
            let (representation, block_bits) =
                if let Some(original) = reusable_original_bits(block, alignment, options.strict) {
                    (Representation::Original(original), original.len)
                } else if block.source_type == SourceBlockType::Stored {
                    // Earlier savings can change a stored block's alignment
                    // and so its padding.
                    (
                        Representation::Stored,
                        stored_block_bits(alignment, block.plain.len()),
                    )
                } else {
                    return None;
                };
            PlannedBlock {
                tokens: block.tokens.clone(),
                plain: block.plain.clone(),
                representation,
                bits: block_bits,
                source_type: block.source_type,
            }
        };
        bits = bits.checked_add(plan.bits)?;
        plans.push(plan);
    }

    changed.then_some(plans)
}

/// A block planned on a worker: its search's result, whether alignment could
/// change it, and for R2, R4, R5, R15 and R20 the work and prices it spent of
/// the whole shared allowance and whether it ran short.
type Speculated = (
    Option<Vec<PlannedBlock>>,
    bool,
    Option<(usize, usize, bool)>,
);

/// Plan every block on up to `most_workers` workers at the alignment the
/// blocks' original bits give it. A block the stop reached is left to the walk.
fn speculate_blocks(
    search: TerminalHeaderSearch,
    blocks: &[ParsedBlock],
    options: &Options,
    most_workers: usize,
    stop: &SearchStop<'_>,
) -> Option<Vec<Option<Speculated>>> {
    let mut alignments = Vec::new();
    let mut bits = 0_u64;
    for block in blocks {
        alignments.push((bits % 8) as u8);
        bits = bits.checked_add(block.original.map_or(0, |original| original.len))?;
    }
    let results: Vec<std::sync::Mutex<Option<Speculated>>> =
        blocks.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    // The caller waits, so one worker would only do the in-order work again.
    let workers = workers::workers(workers::cores().min(blocks.len()).min(most_workers));
    if workers < 2 {
        return Some(Vec::new());
    }
    let _lent = workers::lend();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let Some(shared) = stop.share() else {
                continue;
            };
            let (results, next, alignments) = (&results, &next, &alignments);
            scope.spawn(move || {
                let mut stop = shared.stop();
                let mut budget = TerminalSearchBudget::for_blocks(blocks);
                let whole = budget.shared(search);
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if index >= blocks.len() {
                        break;
                    }
                    let _core = workers::core();
                    if stop.reached() {
                        break;
                    }
                    crate::deflate::block::clear_alignment_sensitive();
                    // Each block gets the whole allowance, as the first would.
                    if let Some((work, prices, _)) = whole {
                        budget.set_shared(search, (work, prices));
                    }
                    let before = budget.shared(search);
                    let result = search.plan(
                        &blocks[index],
                        alignments[index],
                        options,
                        &mut budget,
                        &mut stop,
                    );
                    // Stops only move forward: one not reached now left the
                    // search whole.
                    if stop.reached() {
                        break;
                    }
                    let sensitive = crate::deflate::block::alignment_sensitive();
                    let spent = before.zip(budget.shared(search)).map(|(before, after)| {
                        (
                            before.0.saturating_sub(after.0),
                            before.1.saturating_sub(after.1),
                            after.2 > before.2 || after.0 == 0 || after.1 == 0,
                        )
                    });
                    if let Ok(mut slot) = results[index].lock() {
                        *slot = Some((result, sensitive, spent));
                    }
                }
            });
        }
    });
    Some(
        results
            .into_iter()
            .map(|slot| slot.into_inner().ok().flatten())
            .collect(),
    )
}

/// Plan a block kept from a worker again in order, without a stop, from the
/// shared allowance `budget` has left, and report whether its plans or its
/// spending differ.
#[allow(clippy::too_many_arguments)]
fn verify_terminal_block(
    search: TerminalHeaderSearch,
    blocks: &[ParsedBlock],
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    budget: &TerminalSearchBudget,
    kept: &Option<Vec<PlannedBlock>>,
    spent: Option<(usize, usize, bool)>,
) {
    let mut again = TerminalSearchBudget::for_blocks(blocks);
    let left = budget.shared(search);
    if let Some((work, prices, _)) = left {
        again.set_shared(search, (work, prices));
    }
    let expected = search.plan(
        block,
        alignment,
        options,
        &mut again,
        &mut SearchStop::never(),
    );
    let spent_again = left.zip(again.shared(search)).map(|(before, after)| {
        (
            before.0.saturating_sub(after.0),
            before.1.saturating_sub(after.1),
        )
    });
    let same = match (&expected, kept) {
        (None, None) => true,
        (Some(expected), Some(kept)) => crate::deflate::block::same_plans(expected, kept),
        _ => false,
    };
    if same && spent.map(|(work, prices, _)| (work, prices)) == spent_again {
        workers::note(format_args!("kept terminal block, {}", search.name()));
    } else {
        workers::mismatch(format_args!(
            "terminal block, {} at alignment {alignment}",
            search.name()
        ));
    }
}

/// [`TerminalHeaderSearch::plan`] for one block. For R6–R11, R21 and R22, a search
/// that `memo` shows found nothing on the same input is skipped and its
/// spending charged; a search that runs to its end and finds nothing is
/// recorded.
fn plan_remembering_empty_searches(
    search: TerminalHeaderSearch,
    block: &ParsedBlock,
    alignment: u8,
    options: &Options,
    budget: &mut TerminalSearchBudget,
    memo: Option<&TerminalSearchMemo>,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let pending = match memo.and_then(|memo| {
        recall_empty_search(search, block, alignment, options.strict, budget, memo)
    }) {
        Some(Recall::Answered) => return None,
        Some(Recall::Found(plan)) => {
            let mut plans = Vec::new();
            plans.try_reserve_exact(1).ok()?;
            plans.push(plan);
            return Some(plans);
        }
        Some(Recall::Search(pending)) => Some(pending),
        None => None,
    };
    // The one call of the method dispatch.
    let plan = search.plan(block, alignment, options, budget, stop);
    if let Some(pending) = pending {
        pending.record(plan.as_deref(), budget, stop);
    }
    plan
}

/// The memo's answer to one R6–R11, R21 or R22 block search.
enum Recall<'m> {
    /// It found nothing before, and its spending was charged.
    Answered,
    /// R22 found this plan before, and its spending was charged.
    Found(PlannedBlock),
    /// Search, and record the search if it finds nothing.
    Search(PendingSearch<'m>),
}

/// A search that the memo records if it finds nothing by running to its end.
struct PendingSearch<'m> {
    memo: &'m TerminalSearchMemo,
    search: TerminalHeaderSearch,
    key: SearchKey,
    parent_bits: u64,
    before: Allowance,
}

impl PendingSearch<'_> {
    /// R7, R21 and R22 spend work only.
    fn counts_prices(&self) -> bool {
        !matches!(
            self.search,
            TerminalHeaderSearch::HeaderTree
                | TerminalHeaderSearch::CodeLengthProposals
                | TerminalHeaderSearch::RestorationProposals
        )
    }

    /// Record the search's result `plans`: nothing, or for R22 one plan.
    fn record(
        self,
        plans: Option<&[PlannedBlock]>,
        budget: &TerminalSearchBudget,
        stop: &mut SearchStop<'_>,
    ) {
        let Some(after) = budget.max_allowance(self.search) else {
            return;
        };
        // A stop or the soft deadline may also have cut the search short.
        if !stop.may_start_trial() || !after.ended_unbounded_from(self.before, self.counts_prices())
        {
            return;
        }
        let work = self.before.work.saturating_sub(after.work);
        match plans {
            None => self.memo.record_empty_search(
                self.key,
                EmptySearch {
                    work,
                    prices: self.before.prices.saturating_sub(after.prices),
                    parent_bits: self.parent_bits,
                },
            ),
            Some([plan]) if self.search == TerminalHeaderSearch::RestorationProposals => {
                self.memo.record_found_search(self.key, work, plan);
            }
            Some(_) => {}
        }
    }
}

/// Look up one block search of R6–R11, R21 or R22 in `memo`; `None` for other
/// methods and for blocks they return on at once.
fn recall_empty_search<'m>(
    search: TerminalHeaderSearch,
    block: &ParsedBlock,
    alignment: u8,
    strict: bool,
    budget: &mut TerminalSearchBudget,
    memo: &'m TerminalSearchMemo,
) -> Option<Recall<'m>> {
    let method = search.max_method()?;
    let before = budget.max_allowance(search)?;
    // Blocks a method returns on at once are not worth a fingerprint: R6
    // skips stored blocks, R7–R11, R21 and R22 need a dynamic parent, R10 and
    // R11 a small block, and R22 the source's certificates.
    let (reads, searches) = match search {
        TerminalHeaderSearch::AlphabetBoundaries => (
            SearchReads::Block,
            block.source_type != SourceBlockType::Stored,
        ),
        TerminalHeaderSearch::HeaderResponse | TerminalHeaderSearch::LengthExchange => (
            SearchReads::BlockAndParent,
            block.original_dynamic.is_some()
                && crate::deflate::header::response_block_in_class(block),
        ),
        TerminalHeaderSearch::RestorationProposals => (
            SearchReads::BlockAndParent,
            block.original_dynamic.is_some() && budget.restoration.is_some(),
        ),
        _ => (
            SearchReads::CountsAndParent,
            block.original_dynamic.is_some(),
        ),
    };
    if !searches {
        return None;
    }
    // R22 reads the certificates within the block.
    let mut words = Vec::new();
    if let Some(input) = &budget.restoration {
        let intervals =
            crate::deflate::restore::certified_intervals(block, input.offset, &input.certificates)?;
        words.try_reserve_exact(2 * intervals.len()).ok()?;
        for interval in intervals {
            let (distance, symbol) = match interval.seed {
                Token::Match {
                    distance,
                    distance_symbol,
                    ..
                } => (distance, distance_symbol),
                Token::Literal(_) => return None,
            };
            words.push((interval.plain.start as u64) << 32 | interval.plain.end as u64);
            words.push(u64::from(distance) << 8 | u64::from(symbol));
        }
    }
    let parent = reusable_original_bits(block, alignment, strict);
    let pending = PendingSearch {
        memo,
        search,
        key: SearchKey::reading(
            method,
            reads,
            block,
            alignment,
            strict,
            parent.is_some(),
            &words,
        ),
        parent_bits: parent.map_or(0, |parent| parent.len),
        before,
    };
    if let Some(spent) = memo.empty_search(&pending.key, pending.parent_bits) {
        if before.covers(spent, pending.counts_prices()) {
            budget.charge_skipped_max_search(search, spent);
            return Some(Recall::Answered);
        }
    }
    if search == TerminalHeaderSearch::RestorationProposals {
        if let Some((work, plan)) = memo.found_search(&pending.key) {
            let spent = EmptySearch {
                work,
                prices: 0,
                parent_bits: pending.parent_bits,
            };
            if before.covers(spent, false) {
                budget.charge_skipped_max_search(search, spent);
                return Some(Recall::Found(plan));
            }
        }
    }
    Some(Recall::Search(pending))
}

/// Run one terminal method on `candidate`, keeping its result only when
/// strictly smaller. R6–R11 and R21 skip the block searches that `memo` holds.
/// R22, which needs the source's blocks, finds nothing here.
#[allow(clippy::too_many_arguments)]
pub(super) fn refine_with_terminal_header_search_cached(
    search: TerminalHeaderSearch,
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    stop: &mut SearchStop<'_>,
    parse_cache: &mut TerminalParseCache,
    memo: Option<&TerminalSearchMemo>,
) -> Result<Option<Candidate>> {
    refine_with_terminal_header_search_from(
        search,
        candidate,
        options,
        decoded_limit,
        identity,
        stop,
        parse_cache,
        memo,
        None,
    )
}

/// [`refine_with_terminal_header_search_cached`], with the `original`
/// source blocks whose certificates R22 re-spells.
#[allow(clippy::too_many_arguments)]
fn refine_with_terminal_header_search_from(
    search: TerminalHeaderSearch,
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    stop: &mut SearchStop<'_>,
    parse_cache: &mut TerminalParseCache,
    memo: Option<&TerminalSearchMemo>,
    original: Option<&[ParsedBlock]>,
) -> Result<Option<Candidate>> {
    if stop.reached()
        || candidate.data.len() > search.max_bytes(options.exhaustive)
        || identity.decoded_size > search.max_bytes(options.exhaustive) as u64
    {
        return Ok(None);
    }
    let selected = parse_cache.parse(&candidate.data, decoded_limit, identity, &candidate.plans)?;
    // Parsing drops redundant empty blocks; these methods need the exact
    // layout.
    if selected.source_block_count != selected.blocks.len()
        || selected.blocks.len() > search.max_blocks()
    {
        return Ok(None);
    }
    let plans = match search {
        TerminalHeaderSearch::BoundarySlide => {
            crate::deflate::slide::plan_boundary_slide_in_stream(
                &selected.blocks,
                options,
                crate::deflate::slide::SlideStream {
                    decoded_size: identity.decoded_size,
                    crc32: identity.crc32,
                    adler32: identity.adler32,
                },
                stop,
            )
        }
        TerminalHeaderSearch::Merges => {
            crate::deflate::stream::plan_terminal_merges(&selected.blocks, options, stop)
        }
        _ => {
            let certificates = if search == TerminalHeaderSearch::RestorationProposals {
                // R1's limits on the source whose certificates it reads.
                let certificates = original
                    .filter(|original| original.len() <= MAX_RESTORATION_BLOCKS)
                    .and_then(|original| certificates(original, stop))
                    .filter(|certificates| !certificates.is_empty());
                if certificates.is_none() {
                    return Ok(None);
                }
                certificates
            } else {
                None
            };
            plan_terminal_blocks(search, &selected.blocks, options, memo, certificates, stop)
        }
    };
    let Some(plans) = plans else {
        return Ok(None);
    };
    let source = rewritten_input(candidate, &selected, decoded_limit, identity);
    // Zero replays keeps exactly the proposed tokens and tables.
    let (refined, parsed) = build_candidate_and_parse(
        source,
        plans,
        options,
        0,
        ReplayPlanner::Full,
        stop,
        None,
        false,
    )?;
    if !refined.is_strictly_smaller_than(candidate) {
        return Ok(None);
    }
    // The caller keeps the smaller candidate, which the next method parses.
    if let Some(parsed) = parsed {
        parse_cache.keep(&refined.data, parsed);
    }
    Ok(Some(refined.named(search.name())))
}

/// R2–R5 after R18, for [`HeaderFit::AfterTreeFloors`] and for Default's
/// closing header fit. R5 rewrites tokens,
/// which in every other order the tree finish and the token replay then see;
/// here, after an R5 win, R14 chooses trees for the new counts and R17 replays
/// the token floor under them, each sliding once more after a win.
pub(super) fn improve_with_final_header_fit(
    source: CandidateInput<'_>,
    options: &Options,
    work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    mut candidate: Candidate,
) -> Result<Candidate> {
    for search in TerminalHeaderSearch::HEADER_FIT {
        let before = (candidate.data.len(), candidate.bits);
        candidate = improve_with_terminal_header_search(
            search,
            source,
            options,
            work,
            progress,
            parse_cache,
            candidate,
        )?;
        if search == TerminalHeaderSearch::SymbolSets
            && (candidate.data.len(), candidate.bits) != before
        {
            for finish in [
                TerminalHeaderSearch::SmoothedTrees,
                TerminalHeaderSearch::TokenReplay,
            ] {
                candidate = improve_with_tree_finish(
                    finish,
                    source,
                    options,
                    work,
                    progress,
                    parse_cache,
                    candidate,
                )?;
            }
        }
    }
    Ok(candidate)
}

/// Default's closing header fit: R2–R5 once more, when the finish changed the
/// stream after the sweep's fit, so `fitted`, the score R2–R5 last saw, is no
/// longer the candidate's. R1c and R13–R18 move boundaries and replace trees,
/// and the sweep's fit was made to the codes before them. A stream the finish
/// left alone pays nothing.
pub(super) fn improve_with_closing_header_fit(
    source: CandidateInput<'_>,
    options: &Options,
    work: DefaultFloorWork<'_>,
    progress: Progress,
    parse_cache: &mut TerminalParseCache,
    fitted: (usize, u64),
    candidate: Candidate,
) -> Result<Candidate> {
    if (candidate.data.len(), candidate.bits) == fitted {
        return Ok(candidate);
    }
    improve_with_final_header_fit(source, options, work, progress, parse_cache, candidate)
}

/// R19: in relaxed mode, give each block that uses at most one distance
/// symbol the cheapest distance code its header allows. Returns the rewrite
/// only when it is strictly smaller.
///
/// It runs on a candidate that every route has finished, so it redirects no
/// search, and it is linear finalization that no deadline skips: Default and
/// Max then apply it alike, and Max can compare its result with Default's.
pub(super) fn refine_with_relaxed_distance_codes(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
) -> Result<Option<Candidate>> {
    if options.strict || !may_use_degenerate_distance_code(&candidate.plans) {
        return Ok(None);
    }
    refine_with_terminal_header_search_cached(
        TerminalHeaderSearch::RelaxedDistanceCode,
        candidate,
        options,
        decoded_limit,
        identity,
        &mut SearchStop::never(),
        &mut TerminalParseCache::default(),
        None,
    )
}

/// The payload/header chain (R20): R2 repeated from each winning swap until
/// a round finds nothing cheaper, on a candidate that every route has
/// finished, after R19. Returns the rewrite only when it is strictly smaller.
///
/// R2 elsewhere keeps its single round. Chained in the sweep or in a header
/// fit, the deeper fit left R4, R5, the tree finish and the token replay
/// less to find, and four of 365 raw streams ended up to 9 bytes larger. Last
/// but for the closing smoothed trees, which only shrink its result, it
/// redirects no search. Like R19, no deadline skips it: its first round has
/// R2's price budget, and each later round follows one that saved a bit. Max
/// applies it to its own result and to each Default endpoint it keeps, so Max
/// can still compare with Default.
pub(super) fn refine_with_payload_header_chain(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    parse_cache: &mut TerminalParseCache,
) -> Result<Option<Candidate>> {
    refine_with_terminal_header_search_cached(
        TerminalHeaderSearch::PayloadChain,
        candidate,
        options,
        decoded_limit,
        identity,
        &mut SearchStop::never(),
        parse_cache,
        None,
    )
}

/// The closing smoothed trees: R14 once more, and R1c after a win, on a
/// candidate that every route has finished, after R20. Returns the rewrite
/// only when it is strictly smaller.
///
/// R15–R17 cut, merge and re-spell blocks after the finish last prices R14,
/// and R18 prices only the bounded-depth trees of most streams. Run right
/// after R17 instead, R14 left R18, the closing header fit and R20 less to
/// find, and four of 432 files ended 1–2 bytes larger. Last, it redirects
/// nothing, so no output can grow. Like R20, no deadline skips it, and Max
/// applies it to its own result and to each Default endpoint it keeps.
pub(super) fn refine_with_closing_smoothed_trees(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
    parse_cache: &mut TerminalParseCache,
) -> Result<Option<Candidate>> {
    let mut refine = |search, candidate: &Candidate| {
        refine_with_terminal_header_search_cached(
            search,
            candidate,
            options,
            decoded_limit,
            identity,
            &mut SearchStop::never(),
            parse_cache,
            None,
        )
    };
    let Some(smoothed) = refine(TerminalHeaderSearch::SmoothedTrees, candidate)? else {
        return Ok(None);
    };
    let slid = refine(TerminalHeaderSearch::BoundarySlide, &smoothed)?;
    Ok(Some(slid.unwrap_or(smoothed)))
}

/// Whether some dynamic block may use fewer than two distance symbols, so
/// that R19 need not parse a candidate it cannot change. A candidate without
/// its plans has to be parsed to tell.
fn may_use_degenerate_distance_code(plans: &[PlannedBlock]) -> bool {
    plans.is_empty()
        || plans.iter().any(|plan| {
            let dynamic = match plan.representation {
                Representation::Dynamic(_) => true,
                Representation::Original(_) => plan.source_type == SourceBlockType::Dynamic,
                Representation::Stored | Representation::Fixed => false,
            };
            if !dynamic {
                return false;
            }
            let mut first = None;
            !plan.tokens.iter().any(|token| match *token {
                Token::Literal(_) => false,
                Token::Match {
                    distance_symbol, ..
                } => *first.get_or_insert(distance_symbol) != distance_symbol,
            })
        })
}

#[cfg(test)]
mod tests;
