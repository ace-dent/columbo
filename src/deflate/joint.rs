// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Joint search over payload code lengths and their run-length encoding, with
//! the code-length code held fixed (R4), and the same search under code-length
//! codes proposed from the parent's run-length counts (R21).
//!
//! A dynamic-programming state is (next symbol position, remaining Kraft
//! capacity, previous length). Each edge emits one code-length symbol (a
//! length 0-15 or a 16/17/18 run) and costs its header bits plus the payload
//! bits of the lengths it assigns. The literal/length and distance codes have
//! separate capacities; a run may cross between them without resetting the
//! previous length.

use super::header::{plan_for_advertised_lengths, token_bits};
use super::huffman::{code_length_tree_shape_is_valid, make_lengths_into, TreeBuildScratch};
use super::model::{
    token_extra_bits, DynamicPlan, ParsedBlock, RleToken, CODE_LENGTH_ORDER,
    MAX_DYNAMIC_CODE_LENGTH_COUNT,
};
use super::stop::SearchStop;

const INF: u64 = u64::MAX / 4;
const MAX_DEPTH: usize = 9;
/// A state no edge has reached. Every stored cost is below the target, which
/// is at most this, so costs take 32 bits.
const UNREACHED: u32 = u32::MAX;

/// Work budget shared by every block in a terminal pass. It charges
/// preparation, dense-state scans and every candidate edge, including illegal
/// ones; header repricing (once per successful block) is not charged.
pub(crate) struct JointBudget {
    work_left: u64,
}

impl JointBudget {
    pub(crate) fn new() -> Self {
        Self { work_left: 1 << 27 }
    }

    /// R21's allowance for one terminal pass: 2^31 work units.
    pub(crate) fn code_length_proposals() -> Self {
        Self { work_left: 1 << 31 }
    }

    /// R22's allowance for one terminal pass, which also pays for the R4 and
    /// R21 searches it runs: 2^32 work units.
    pub(crate) fn restoration_proposals() -> Self {
        Self { work_left: 1 << 32 }
    }

    /// An allowance of `work_left` units lent for one search, whose spending
    /// the lender charges to its own.
    pub(crate) fn lent(work_left: u64) -> Self {
        Self { work_left }
    }

    pub(crate) fn work_left(&self) -> u64 {
        self.work_left
    }

    /// Charge the `work` that a search skipped in its place would have spent,
    /// which the caller checked remains.
    pub(crate) fn charge_skipped(&mut self, work: u64) {
        self.work_left = self.work_left.saturating_sub(work);
    }

    /// Charge `work`; a refused charge empties the budget.
    pub(crate) fn spend(&mut self, work: u64) -> bool {
        if work > self.work_left {
            self.work_left = 0;
            false
        } else {
            self.work_left -= work;
            true
        }
    }
}

// The search's arithmetic cannot wrap: table indices stay below its cell
// count, under 2^21, and a score (a cost, header bits and a payload) plus two
// bounds stays below 2^64, since costs and bounds are at most `INF` (2^62) and
// payloads below 2^46. Wrapping operations keep the release build's overflow
// checks out of the search loop.

/// Entry `column` of row `row` in a table `width` entries wide.
#[inline(always)]
fn entry(row: usize, width: usize, column: usize) -> usize {
    row.wrapping_mul(width).wrapping_add(column)
}

/// A cost or score plus two bounds, header bits or payloads.
#[inline(always)]
fn sum3(cost: u64, first: u64, second: u64) -> u64 {
    cost.wrapping_add(first).wrapping_add(second)
}

fn filled<T: Clone>(size: usize, value: T) -> Option<Vec<T>> {
    let mut values = Vec::new();
    values.try_reserve_exact(size).ok()?;
    values.resize(size, value);
    Some(values)
}

struct Problem<'a> {
    frequencies: &'a [u32],
    split: usize,
    /// First reserved position (distance symbol 30, or the end). Reserved
    /// positions always get length 0.
    reserved_from: usize,
    costs: &'a [u8; 19],
    max_depth: usize,
}

struct Solution {
    lengths: Vec<u8>,
    rle: Vec<RleToken>,
    bits: u64,
}

fn payload_suffix(
    frequencies: &[u32],
    reserved_from: usize,
    capacity: usize,
    allowed: &[(usize, usize)],
    zero: bool,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<u64>> {
    let stride = capacity + 1;
    let mut costs = filled((frequencies.len() + 1) * stride, INF)?;
    costs[frequencies.len() * stride] = 0;
    for i in (0..frequencies.len()).rev() {
        if stop.reached() {
            return None;
        }
        let (prefix, suffix) = costs.split_at_mut((i + 1) * stride);
        let current = &mut prefix[i * stride..];
        let next = &suffix[..stride];
        if frequencies[i] == 0 && zero {
            current.copy_from_slice(next);
        }
        if i < reserved_from {
            for &(length, units) in allowed {
                let price = u64::from(frequencies[i]) * length as u64;
                // Offsetting the rows by `units` tries this length at every
                // capacity where it fits. Entries stay at most `INF` and a
                // price is below 2^36, so the sum cannot wrap, and the loop
                // vectorizes without overflow checks.
                for (best, &rest) in current[units..].iter_mut().zip(next) {
                    *best = (*best).min(rest.wrapping_add(price));
                }
            }
        }
    }
    Some(costs)
}

/// Find the cheapest complete, depth-limited code lengths and run-length
/// encoding below `target` bits, with the code-length code fixed. The result
/// is optimal in that domain unless the budget or stop cuts the search off.
fn solve(
    problem: &Problem<'_>,
    mut target: u64,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<Solution> {
    let Problem {
        frequencies,
        split,
        reserved_from,
        costs: cl,
        max_depth,
    } = *problem;
    let n = frequencies.len();
    if stop.reached()
        || n > MAX_DYNAMIC_CODE_LENGTH_COUNT
        || split == 0
        || split >= n
        || reserved_from < split
        || reserved_from > n
        || max_depth > MAX_DEPTH
        || target > INF
    {
        return None;
    }
    // The target is the parent block's bits, which the terminal searches' size
    // limits keep far below 2^32; a larger one would only lose plans of 2^32
    // bits or more.
    target = target.min(u64::from(UNREACHED));
    // Each nonzero length needs its own code-length symbol (16 only repeats
    // one), so no length can exceed the deepest coded one.
    let depth = (1..=max_depth).rev().find(|&length| cl[length] > 0)?;
    let capacity = 1usize << depth;
    let previous_count = depth + 2;
    let none = depth + 1;
    let stride = (capacity + 1) * previous_count;
    let cells = (n + 1) * stride;
    let allowed: Vec<_> = (1..=depth)
        .filter(|&length| cl[length] > 0)
        .map(|length| (length, 1 << (depth - length)))
        .collect();
    // Charge an upper bound for preparation, allocation and dense scans
    // before allocating, so blocks with no solution also use budget.
    let preparation = 3 * cells
        + (n + 2) * (capacity + 1) * (allowed.len() + 3)
        + n * (depth + 1 + 138 + previous_count * 4);
    if !budget.spend(preparation as u64) {
        return None;
    }
    let zero = cl[0] > 0 || cl[17] > 0 || cl[18] > 0;
    let literal_bound =
        payload_suffix(&frequencies[..split], split, capacity, &allowed, zero, stop)?;
    let distance_bound = payload_suffix(
        &frequencies[split..],
        reserved_from - split,
        capacity,
        &allowed,
        zero,
        stop,
    )?;
    // One table of payload bounds by position and remaining capacity: a
    // literal/length position adds the cheapest complete distance code.
    let bound_width = capacity + 1;
    let distance_minimum = distance_bound[capacity];
    let mut payload_bound = filled((n + 1) * bound_width, INF)?;
    for (bound, &literal) in payload_bound[..split * bound_width]
        .iter_mut()
        .zip(&literal_bound)
    {
        *bound = (literal + distance_minimum).min(INF);
    }
    payload_bound[split * bound_width..].copy_from_slice(&distance_bound);
    drop((literal_bound, distance_bound));
    let mut sums = [0u64; MAX_DYNAMIC_CODE_LENGTH_COUNT + 1];
    let mut used = [0usize; MAX_DYNAMIC_CODE_LENGTH_COUNT + 1];
    let mut zero_run = [0usize; MAX_DYNAMIC_CODE_LENGTH_COUNT + 1];
    for i in 0..n {
        sums[i + 1] = sums[i] + u64::from(frequencies[i]);
        used[i + 1] = used[i] + usize::from(frequencies[i] > 0);
    }
    for i in (0..n).rev() {
        if frequencies[i] == 0 {
            zero_run[i] = zero_run[i + 1] + 1;
        }
    }
    let legal = |i: usize, count: usize, length: usize| -> bool {
        i + count <= n
            && if length == 0 {
                used[i + count] == used[i]
            } else {
                i + count <= reserved_from
            }
    };
    // The payload and header suffix minima are computed independently and may
    // assume different lengths; their sum is still a safe lower bound.
    let mut header = filled((n + 1) * previous_count, INF)?;
    header[n * previous_count..].fill(0);
    for i in (0..n).rev() {
        if stop.reached() {
            return None;
        }
        let mut common = INF;
        for length in 0..=depth {
            if cl[length] > 0 && legal(i, 1, length) {
                common =
                    common.min(u64::from(cl[length]) + header[(i + 1) * previous_count + length]);
            }
        }
        for (symbol, minimum, maximum, extra) in [(17, 3, 10, 3), (18, 11, 138, 7)] {
            if cl[symbol] > 0 {
                for count in minimum..=zero_run[i].min(maximum) {
                    common = common
                        .min(u64::from(cl[symbol]) + extra + header[(i + count) * previous_count]);
                }
            }
        }
        for previous in 0..previous_count {
            let mut best = common;
            if previous != none && cl[16] > 0 {
                for count in 3..=6 {
                    if legal(i, count, previous) {
                        best = best.min(
                            u64::from(cl[16]) + 2 + header[(i + count) * previous_count + previous],
                        );
                    }
                }
            }
            header[i * previous_count + previous] = best;
        }
    }
    if payload_bound[capacity] + header[none] >= target {
        return None;
    }
    // At depth 9 the two tables plus suffix bounds take less than 12 MiB,
    // held for one block at a time. A state's trace holds the kind of edge that
    // reached it (bits 0–1), its predecessor's previous length (bits 2–5) and
    // the run's extra count (bits 6–12), from which the predecessor follows.
    let mut cost = filled(cells, UNREACHED)?;
    let mut trace = filled(cells, 0_u16)?;
    let start = capacity * previous_count + none;
    cost[start] = 0;
    // Capacities with a reached state, one bit each in 32-bit words per
    // position, so the search skips capacities no edge has reached.
    let live_words = capacity / 32 + 1;
    let mut live = filled((n + 1) * live_words, 0_u32)?;
    live[capacity / 32] = 1 << (capacity % 32);
    let mut winner = None;
    // Single code lengths the code-length code can spell, in symbol order,
    // with their header bits and capacity units.
    let singles: Vec<_> = (0..=depth)
        .filter(|&length| cl[length] > 0)
        .map(|length| {
            let units = if length == 0 {
                0
            } else {
                1 << (depth - length)
            };
            (length, u64::from(cl[length]), units)
        })
        .collect();
    let repeat_edges = if cl[16] > 0 { 4 } else { 0 };
    let mut work_left = budget.work_left;
    // Relax the edge into position `j` with `next` capacity and previous
    // length `length` at `score`, unless its bound reaches the target.
    macro_rules! relax {
        ($j:expr, $next:expr, $length:expr, $score:expr, $link:expr) => {{
            let (j, next, length, score): (usize, usize, usize, u64) = ($j, $next, $length, $score);
            if sum3(
                score,
                payload_bound[entry(j, bound_width, next)],
                header[entry(j, previous_count, length)],
            ) < target
            {
                let to = entry(j, stride, entry(next, previous_count, length));
                if score < u64::from(cost[to]) {
                    // Below the target, so below `UNREACHED`.
                    cost[to] = score as u32;
                    trace[to] = $link;
                    live[entry(j, live_words, next / 32)] |= 1 << (next % 32);
                    if j == n {
                        debug_assert_eq!(next, 0);
                        target = score;
                        winner = Some(to);
                    }
                }
            }
        }};
    }
    // Relax the single code lengths from `old` at position `i` and `remaining`
    // capacity: the first `count` the code-length code can spell.
    macro_rules! relax_singles {
        ($i:expr, $remaining:expr, $old:expr, $link:expr, $count:expr) => {{
            let (i, remaining, old, link) = ($i, $remaining, $old, $link);
            let j = i + 1;
            let frequency = u64::from(frequencies[i]);
            for &(length, bits, units) in &singles[..$count] {
                let legal = if length == 0 {
                    frequency == 0
                } else {
                    j <= reserved_from
                };
                if !legal {
                    continue;
                }
                let next = if j == split {
                    if remaining != units {
                        continue;
                    }
                    capacity
                } else {
                    if units > remaining {
                        continue;
                    }
                    remaining - units
                };
                let payload = frequency.wrapping_mul(length as u64);
                relax!(j, next, length, sum3(old, bits, payload), link);
            }
        }};
    }
    // Relax the zero runs (17, then 18) from `old` at position `i` and
    // `remaining` capacity. They stay inside `zero_run[i]`, so they are legal,
    // add no payload and use no capacity; crossing into the distance code
    // needs a complete literal/length code.
    macro_rules! relax_zero_runs {
        ($i:expr, $remaining:expr, $old:expr, $link:expr, $short:expr, $long:expr) => {{
            let (i, remaining, old, link) = ($i, $remaining, $old, $link);
            for (first, count, bits, kind) in [
                (3, $short, u64::from(cl[17]) + 3, 2),
                (11, $long, u64::from(cl[18]) + 7, 3),
            ] {
                let score = old.wrapping_add(bits);
                for j in i + first..i + first + count {
                    let next = if i < split && j >= split {
                        if remaining != 0 {
                            continue;
                        }
                        capacity
                    } else {
                        remaining
                    };
                    relax!(
                        j,
                        next,
                        0,
                        score,
                        link | kind | ((j - i - first) as u16) << 6
                    );
                }
            }
        }};
    }
    'search: for i in 0..n {
        let short_zero_edges = if cl[17] > 0 {
            zero_run[i].min(10).saturating_sub(2)
        } else {
            0
        };
        let long_zero_edges = if cl[18] > 0 {
            zero_run[i].min(138).saturating_sub(10)
        } else {
            0
        };
        // Only an edge that reaches the end lowers the target, so if none can
        // from here, the target holds while position `i` is searched.
        let fixed_target = i + zero_run[i].clamp(6, 138) < n;
        let group_edges = (previous_count
            * (singles.len() + repeat_edges + short_zero_edges + long_zero_edges))
            as u64;
        // The budget and stop are checked at every 32nd capacity, reached or
        // not, before its states.
        for word in 0..live_words {
            if work_left == 0 || stop.reached() {
                break 'search;
            }
            let mut reached = live[i * live_words + word];
            while reached != 0 {
                let remaining = word * 32 + reached.trailing_zeros() as usize;
                reached &= reached - 1;
                let state_bound = payload_bound[i * bound_width + remaining];
                // A single length or zero run from any previous length reaches the
                // same states at the same added cost, and no other edge from this
                // position and capacity reaches them except the 16 repeats of
                // length 0, which come first. With a fixed target and every edge
                // affordable, the first cheapest state's edges therefore set what
                // all of them would, so the others' are charged but not relaxed.
                let merge = fixed_target && group_edges <= work_left;
                let mut cheapest = (INF, 0);
                for previous in 0..previous_count {
                    let from = entry(i, stride, entry(remaining, previous_count, previous));
                    let old = cost[from];
                    if old == UNREACHED {
                        continue;
                    }
                    let old = u64::from(old);
                    if sum3(old, state_bound, header[entry(i, previous_count, previous)]) >= target
                    {
                        continue;
                    }
                    // Every edge is charged, legal or not, in the order below; a
                    // budget that runs out mid-state cuts the remaining edges.
                    let repeats = if previous == none { 0 } else { repeat_edges };
                    let edges = singles.len() + repeats + short_zero_edges + long_zero_edges;
                    let mut allowance = (edges as u64).min(work_left);
                    work_left -= allowance;
                    let mut take = |count: usize| {
                        let taken = (count as u64).min(allowance);
                        allowance -= taken;
                        taken as usize
                    };
                    let link = (previous as u16) << 2;

                    let single_count = take(singles.len());
                    if !merge {
                        relax_singles!(i, remaining, old, link, single_count);
                    }

                    let repeats = take(repeats);
                    if repeats > 0 {
                        let units = if previous == 0 {
                            0
                        } else {
                            1 << (depth - previous)
                        };
                        let bits = u64::from(cl[16]) + 2;
                        for count in 3..3 + repeats {
                            let j = i + count;
                            if !legal(i, count, previous) {
                                continue;
                            }
                            let next = if i < split && j >= split {
                                if remaining != (split - i) * units
                                    || (j - split) * units > capacity
                                {
                                    continue;
                                }
                                capacity - (j - split) * units
                            } else {
                                if count * units > remaining {
                                    continue;
                                }
                                remaining - count * units
                            };
                            let payload =
                                sums[j].wrapping_sub(sums[i]).wrapping_mul(previous as u64);
                            let score = sum3(old, bits, payload);
                            relax!(
                                j,
                                next,
                                previous,
                                score,
                                link | 1 | ((count - 3) as u16) << 6
                            );
                        }
                    }

                    if merge {
                        if old < cheapest.0 {
                            cheapest = (old, link);
                        }
                    } else {
                        let short = take(short_zero_edges);
                        let long = take(long_zero_edges);
                        relax_zero_runs!(i, remaining, old, link, short, long);
                    }
                }
                if merge && cheapest.0 != INF {
                    let (old, link) = cheapest;
                    relax_singles!(i, remaining, old, link, singles.len());
                    relax_zero_runs!(i, remaining, old, link, short_zero_edges, long_zero_edges);
                }
            }
        }
    }
    budget.work_left = work_left;
    let mut at = winner?;
    let bits = u64::from(cost[at]);
    let mut rle = Vec::new();
    rle.try_reserve_exact(n).ok()?;
    let units = |length: usize| {
        if length == 0 {
            0
        } else {
            1 << (depth - length)
        }
    };
    while at != start {
        // Position always advances, so each state's cost and trace were final
        // before its edges were relaxed.
        let link = trace[at];
        let j = at / stride;
        let next = at % stride / previous_count;
        let length = at % previous_count;
        let extra = usize::from(link >> 6);
        let (symbol, count) = match link & 3 {
            0 => (length as u8, 1),
            1 => (16, extra + 3),
            2 => (17, extra + 3),
            _ => (18, extra + 11),
        };
        let i = j - count;
        // The capacity the edge started from, as its relaxation spent it: a
        // single length or 16 repeat that completes the literal/length code
        // starts the distance code at full capacity, and a zero run crossing
        // into it needs the literal/length code complete.
        let crossed = i < split && j >= split;
        let remaining = match (symbol, crossed) {
            (0..=15, true) => units(length),
            (0..=15, false) => next + units(length),
            (16, true) => (split - i) * units(length),
            (16, false) => next + count * units(length),
            (_, true) => 0,
            (_, false) => next,
        };
        rle.push(RleToken {
            symbol,
            extra: extra as u8,
        });
        at = entry(
            i,
            stride,
            entry(remaining, previous_count, usize::from(link >> 2 & 15)),
        );
        debug_assert_ne!(cost[at], UNREACHED);
    }
    rle.reverse();
    let mut lengths = Vec::new();
    lengths.try_reserve_exact(n).ok()?;
    for token in &rle {
        match token.symbol {
            0..=15 => lengths.push(token.symbol),
            16 => {
                let value = *lengths.last()?;
                lengths.resize(lengths.len() + usize::from(token.extra) + 3, value);
            }
            17 => lengths.resize(lengths.len() + usize::from(token.extra) + 3, 0),
            18 => lengths.resize(lengths.len() + usize::from(token.extra) + 11, 0),
            _ => unreachable!(),
        }
    }
    debug_assert_eq!(lengths.len(), n);
    Some(Solution { lengths, rle, bits })
}

/// The payload counts R4 assigns lengths to: the parent's HLIT literal/length
/// counts, then its HDIST distance counts.
fn joint_frequencies(
    block: &ParsedBlock,
    parent: &DynamicPlan,
) -> [u32; MAX_DYNAMIC_CODE_LENGTH_COUNT] {
    let n = parent.hlit + parent.hdist;
    let mut frequencies = [0u32; MAX_DYNAMIC_CODE_LENGTH_COUNT];
    frequencies[..parent.hlit].copy_from_slice(&block.literal_frequencies[..parent.hlit]);
    for (i, frequency) in frequencies[parent.hlit..n].iter_mut().enumerate() {
        *frequency = block.distance_frequencies.get(i).copied().unwrap_or(0);
    }
    frequencies
}

/// The cheapest block below `bar` bits that R4's search finds with the
/// code-length code `costs` sent in `hclen` entries, keeping the parent's HLIT,
/// HDIST and tokens.
#[allow(clippy::too_many_arguments)]
fn plan_under_code_length_code(
    block: &ParsedBlock,
    parent: &DynamicPlan,
    frequencies: &[u32],
    costs: &[u8; 19],
    hclen: usize,
    bar: u64,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<DynamicPlan> {
    let n = frequencies.len();
    let fixed = 17 + 3 * hclen as u64 + token_extra_bits(&block.tokens);
    let solution = solve(
        &Problem {
            frequencies,
            split: parent.hlit,
            reserved_from: n.min(parent.hlit + 30),
            costs,
            max_depth: MAX_DEPTH,
        },
        bar.checked_sub(fixed)?,
        budget,
        stop,
    )?;
    let mut lengths = solution.lengths;
    let distance_lengths = super::model::try_clone_slice(&lengths[parent.hlit..])?;
    lengths.truncate(parent.hlit);
    let mut plan = DynamicPlan {
        literal_lengths: lengths,
        distance_lengths,
        code_length_lengths: *costs,
        rle: solution.rle,
        hlit: parent.hlit,
        hdist: parent.hdist,
        hclen,
        bits: fixed + solution.bits,
    };
    if !plan.has_strictly_compatible_huffman_codes() {
        return None;
    }
    // Reprice the winning lengths with the general header optimizer, which
    // keeps HLIT and HDIST but may change the code-length code.
    if !stop.reached() {
        let payload = token_bits(&block.tokens, &plan.literal_lengths, &plan.distance_lengths)?;
        if let Some(repriced) =
            plan_for_advertised_lengths(&plan.literal_lengths, &plan.distance_lengths, payload)
        {
            if repriced.bits < plan.bits {
                plan = repriced;
            }
        }
    }
    Some(plan)
}

pub(crate) fn plan_joint_tree_rle(
    block: &ParsedBlock,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<DynamicPlan> {
    let parent = block.original_dynamic.as_ref()?;
    // The search produces only strictly compatible codes. Sources outside
    // that domain (possible in relaxed mode) keep their original header.
    if !parent.has_strictly_compatible_huffman_codes() || stop.reached() {
        return None;
    }
    let frequencies = joint_frequencies(block, parent);
    plan_under_code_length_code(
        block,
        parent,
        &frequencies[..parent.hlit + parent.hdist],
        &parent.code_length_lengths,
        parent.hclen,
        block.original?.len,
        budget,
        stop,
    )
}

/// One block's R21 search: R4's inputs, and the code-length codes solved so
/// far, each with the highest bar it was solved below and whether that solve
/// found a plan.
struct ProposalSearch<'a> {
    block: &'a ParsedBlock,
    parent: &'a DynamicPlan,
    frequencies: &'a [u32],
    codes: Vec<SolvedCode>,
}

struct SolvedCode {
    costs: [u8; 19],
    hclen: usize,
    bar: u64,
    found: bool,
}

impl ProposalSearch<'_> {
    /// R4's search under `costs` sent in `hclen` entries, below `bar`, unless
    /// it cannot find a plan not explored already: a code that found one
    /// finds the same plan again, whose refinements were tried, and one that
    /// found none below a bar at least as high finds none again.
    fn solve(
        &mut self,
        costs: &[u8; 19],
        hclen: usize,
        bar: u64,
        budget: &mut JointBudget,
        stop: &mut SearchStop<'_>,
    ) -> Option<DynamicPlan> {
        let at = self
            .codes
            .iter()
            .position(|code| code.hclen == hclen && code.costs == *costs);
        let at = match at {
            Some(at) if self.codes[at].found || self.codes[at].bar >= bar => return None,
            Some(at) => at,
            None => {
                self.codes.try_reserve(1).ok()?;
                self.codes.push(SolvedCode {
                    costs: *costs,
                    hclen,
                    bar,
                    found: false,
                });
                self.codes.len() - 1
            }
        };
        let plan = plan_under_code_length_code(
            self.block,
            self.parent,
            self.frequencies,
            costs,
            hclen,
            bar,
            budget,
            stop,
        );
        let code = &mut self.codes[at];
        code.bar = bar;
        code.found = plan.is_some();
        plan
    }
}

/// The run-length counts R21 proposes codes from, in this order, for each
/// code-length symbol 0–18:
///
/// - one the incumbent's run-length encoding spells: its count removed, so the
///   symbol can be given up, and for a length 1–15, its count moved to the
///   next shorter and then the next longer length;
/// - one it does not spell and R4 can use: a count of 1 added, so the symbol
///   can be taken up. These are 0, 16, 17, 18 and the lengths up to one longer
///   than the longest the encoding spells, at most 9. A longer length deepens
///   R4's search and won nothing more on settled Max outputs.
fn proposed_counts(counts: &[u32; 19], proposals: &mut Vec<[u32; 19]>) -> Option<()> {
    proposals.clear();
    proposals.try_reserve(19 * 3).ok()?;
    let longest = (1..16)
        .rev()
        .find(|&length| counts[length] != 0)
        .unwrap_or(0);
    let longest_added = (longest + 1).min(MAX_DEPTH);
    for symbol in 0..19 {
        let mut proposed = *counts;
        if counts[symbol] == 0 {
            if symbol <= longest_added || symbol >= 16 {
                proposed[symbol] = 1;
                proposals.push(proposed);
            }
            continue;
        }
        proposed[symbol] = 0;
        proposals.push(proposed);
        if (1..16).contains(&symbol) {
            for neighbor in [symbol - 1, symbol + 1] {
                if (1..16).contains(&neighbor) {
                    let mut moved = proposed;
                    moved[neighbor] += counts[symbol];
                    proposals.push(moved);
                }
            }
        }
    }
    Some(())
}

/// R21: R4's search under code-length codes proposed from the incumbent's
/// run-length counts. R4 is exact for one code-length code, the parent's, so
/// it never pays for lengths that only a different code-length code makes
/// cheap. Each proposal is the variant-0 Huffman code (at most 7 bits) of the
/// incumbent's run-length counts with one symbol given up, taken up or, for a
/// length, its count moved to a neighbor ([`proposed_counts`]).
///
/// R4 runs under each proposal for any block below the parent's bits plus its
/// header, since a proposal only approximates the code its plan needs, and the
/// plan it finds is refined: R4 runs again under that plan's code-length code,
/// below its bits, while it finds one. A round's best refined plan below the
/// incumbent becomes the incumbent, and rounds repeat while one improves. A
/// code already solved is solved again only below a higher bar after it found
/// nothing. No proposal starts after the soft deadline; one being solved
/// finishes under the hard stop.
pub(crate) fn plan_code_length_proposals(
    block: &ParsedBlock,
    budget: &mut JointBudget,
    stop: &mut SearchStop<'_>,
) -> Option<DynamicPlan> {
    let parent = block.original_dynamic.as_ref()?;
    if !parent.has_strictly_compatible_huffman_codes() || !stop.may_start_trial() {
        return None;
    }
    let original = block.original?.len;
    let header = original.checked_sub(token_bits(
        &block.tokens,
        &parent.literal_lengths,
        &parent.distance_lengths,
    )?)?;
    let start_bar = original + header;
    let frequencies = joint_frequencies(block, parent);
    let frequencies = &frequencies[..parent.hlit + parent.hdist];
    let mut scratch = TreeBuildScratch::default();
    let mut search = ProposalSearch {
        block,
        parent,
        frequencies,
        codes: Vec::new(),
    };
    let mut bar = original;
    let mut best: Option<DynamicPlan> = None;
    let mut proposals = Vec::new();
    loop {
        let mut counts = [0_u32; 19];
        for token in &best.as_ref().unwrap_or(parent).rle {
            counts[usize::from(token.symbol)] += 1;
        }
        if proposed_counts(&counts, &mut proposals).is_none() {
            return best;
        }
        let mut round: Option<DynamicPlan> = None;
        for proposed in &proposals {
            // A proposal is one trial: none starts after the soft deadline.
            if budget.work_left == 0 || !stop.may_start_trial() {
                return round.or(best);
            }
            let mut costs = [0_u8; 19];
            make_lengths_into(proposed, &mut costs, 7, 0, &mut scratch);
            // A single remaining symbol has an incomplete code.
            if !code_length_tree_shape_is_valid(&costs) {
                continue;
            }
            let hclen = (4..=19)
                .rev()
                .find(|&hclen| costs[CODE_LENGTH_ORDER[hclen - 1]] != 0)
                .unwrap_or(4);
            let Some(mut plan) = search.solve(&costs, hclen, start_bar, budget, stop) else {
                continue;
            };
            while let Some(refined) = search.solve(
                &plan.code_length_lengths,
                plan.hclen,
                plan.bits,
                budget,
                stop,
            ) {
                plan = refined;
            }
            if plan.bits < round.as_ref().map_or(bar, |round| round.bits) {
                round = Some(plan);
            }
        }
        let Some(round) = round else {
            return best;
        };
        bar = round.bits;
        best = Some(round);
    }
}

#[cfg(test)]
mod tests;
