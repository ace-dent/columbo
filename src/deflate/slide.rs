// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Slide block boundaries under the transmitted Huffman trees (R1c).
//!
//! A boundary changes neither the decoded bytes nor the history window, so a
//! token may join its neighboring block whenever that block's trees can code
//! it. Unlike the boundary searches in `stream`, which plan fresh trees for a
//! few sampled cuts, this pass prices every token cut under the current trees.
//! Moved blocks are then re-planned, and the slide repeats under any new trees
//! until no block moves.

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use crate::Options;

use super::block::{plan_block, reusable_original_bits, stored_block_bits};
use super::huffman::{FIXED_DISTANCE_CODE_LENGTHS, FIXED_LITERAL_CODE_LENGTHS};
use super::model::{
    alignment_after, DynamicPlan, ParsedBlock, PlannedBlock, Representation, SourceBlockType, Token,
};
use super::restore::token_cost;
use super::stop::SearchStop;
use super::workers::{most_workers, on_workers};

const MAX_SWEEPS: usize = 16;
const MAX_ROUNDS: usize = 16;
const STOP_POLL_TOKENS: usize = 1 << 16;

type Trees<'a> = (&'a [u8], &'a [u8]);

/// How a block is coded while the slide runs.
enum Code<'a> {
    /// Stored, or re-planned as stored: its boundaries stay fixed.
    Stored,
    /// The parsed block's own trees, dynamic or fixed.
    Transmitted(Trees<'a>),
    /// The fixed trees, chosen by re-planning a moved block.
    Fixed,
    /// A dynamic header chosen by re-planning a moved block.
    Dynamic(DynamicPlan),
}

impl Code<'_> {
    fn trees(&self) -> Option<Trees<'_>> {
        match self {
            Self::Stored => None,
            Self::Transmitted(trees) => Some(*trees),
            Self::Fixed => Some((
                &FIXED_LITERAL_CODE_LENGTHS[..],
                &FIXED_DISTANCE_CODE_LENGTHS[..],
            )),
            Self::Dynamic(dynamic) => Some((&dynamic.literal_lengths, &dynamic.distance_lengths)),
        }
    }
}

struct Slot<'a> {
    tokens: Arc<Vec<Token>>,
    plain: Arc<Vec<u8>>,
    code: Code<'a>,
    payload: u64,
    /// Bits under `code` besides the payload: block header, trees and
    /// end-of-block code.
    overhead: u64,
    /// Whether a sweep moved the block since it was last planned.
    moved: bool,
    /// Bumped whenever the block's tokens or code change.
    generation: u32,
}

impl Slot<'_> {
    /// The block coded as it stands, at `alignment`.
    fn planned(&self, block: &ParsedBlock, alignment: u8) -> Option<(Representation, u64)> {
        if matches!(self.code, Code::Stored) {
            let bits = stored_block_bits(alignment, self.plain.len());
            return Some((Representation::Stored, bits));
        }
        let bits = self.overhead.checked_add(self.payload)?;
        let dynamic = match &self.code {
            Code::Transmitted(_) => block.original_dynamic.as_ref(),
            Code::Dynamic(dynamic) => Some(dynamic),
            Code::Stored | Code::Fixed => None,
        };
        let representation = match dynamic {
            Some(dynamic) => {
                let mut dynamic = dynamic.try_clone()?;
                dynamic.bits = bits;
                Representation::Dynamic(dynamic)
            }
            None => Representation::Fixed,
        };
        Some((representation, bits))
    }

    /// Code the block from now on as `replanned` chose.
    fn adopt(&mut self, replanned: &PlannedBlock) -> Option<()> {
        self.generation = self.generation.wrapping_add(1);
        self.code = match &replanned.representation {
            Representation::Stored => Code::Stored,
            Representation::Fixed => Code::Fixed,
            Representation::Dynamic(dynamic) => Code::Dynamic(dynamic.try_clone()?),
            Representation::Original(_) => return None,
        };
        if let Some(trees) = self.code.trees() {
            self.payload = payload_bits(&self.tokens, trees)?;
            self.overhead = replanned.bits.checked_sub(self.payload)?;
        }
        Some(())
    }
}

/// The stream a slide belongs to: its decoded size and checksums, the identity
/// every candidate of the stream is validated against. All its candidates
/// decode to the same bytes, so a block's decoded bytes are those at its
/// offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlideStream {
    pub(crate) decoded_size: u64,
    pub(crate) crc32: u32,
    pub(crate) adler32: u32,
}

/// A boundary that a slide of the stream found settled: no cut is cheaper
/// under its blocks' trees. [`cheaper_cut`] depends only on the two blocks'
/// tokens, decoded bytes and trees, so a later slide that finds the same
/// tokens and trees at the same offset need not walk the boundary again.
///
/// The tokens are held weakly, so the memo never keeps the moved blocks of a
/// discarded candidate alive. A boundary whose buffers were freed is walked
/// again, which finds the same cut.
struct SettledBoundary {
    /// The left block's decoded offset.
    offset: usize,
    /// The blocks' tokens and their token counts.
    left: Weak<Vec<Token>>,
    right: Weak<Vec<Token>>,
    left_len: usize,
    right_len: usize,
    /// The left block's literal/length and distance code lengths, then the
    /// right block's, with where the first three end.
    trees: Vec<u8>,
    ends: [usize; 3],
}

impl SettledBoundary {
    fn new(offset: usize, left: &Slot<'_>, right: &Slot<'_>) -> Option<Self> {
        let (left_literal, left_distance) = left.code.trees()?;
        let (right_literal, right_distance) = right.code.trees()?;
        let mut trees = Vec::new();
        trees
            .try_reserve_exact(
                left_literal.len()
                    + left_distance.len()
                    + right_literal.len()
                    + right_distance.len(),
            )
            .ok()?;
        let mut ends = [0; 3];
        for (index, lengths) in [left_literal, left_distance, right_literal]
            .into_iter()
            .enumerate()
        {
            trees.extend_from_slice(lengths);
            ends[index] = trees.len();
        }
        trees.extend_from_slice(right_distance);
        Some(Self {
            offset,
            left: Arc::downgrade(&left.tokens),
            right: Arc::downgrade(&right.tokens),
            left_len: left.tokens.len(),
            right_len: right.tokens.len(),
            trees,
            ends,
        })
    }

    /// Whether `left` and `right` are this boundary, compared in full: the
    /// token counts and trees first, which tell most changed blocks apart.
    fn matches(&self, left: &Slot<'_>, right: &Slot<'_>) -> bool {
        let (Some(left_trees), Some(right_trees)) = (left.code.trees(), right.code.trees()) else {
            return false;
        };
        let [a, b, c] = self.ends;
        self.left_len == left.tokens.len()
            && self.right_len == right.tokens.len()
            && self.trees[..a] == *left_trees.0
            && self.trees[a..b] == *left_trees.1
            && self.trees[b..c] == *right_trees.0
            && self.trees[c..] == *right_trees.1
            && same_tokens(&self.left, &left.tokens)
            && same_tokens(&self.right, &right.tokens)
    }
}

fn same_tokens(stored: &Weak<Vec<Token>>, tokens: &Arc<Vec<Token>>) -> bool {
    stored
        .upgrade()
        .is_some_and(|stored| Arc::ptr_eq(&stored, tokens) || stored[..] == tokens[..])
}

/// The boundaries the stream's last slide on this thread left settled, in
/// stream order, so by offset.
struct SlideMemo {
    stream: SlideStream,
    boundaries: Vec<SettledBoundary>,
}

thread_local! {
    /// Settled boundaries kept from one slide of a stream to the next. A
    /// stream's later finishing steps change few blocks, and its later
    /// candidates share the kept candidate's token buffers, so a slide after
    /// them meets most boundaries an earlier slide settled.
    static SLIDE_MEMO: RefCell<Option<SlideMemo>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Boundaries this thread's slides have taken as settled from the memo.
    static MEMO_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Drop this thread's settled boundaries, which belong to one stream.
pub(crate) fn release_thread_slide_memo() {
    let _ = SLIDE_MEMO.try_with(|memo| {
        if let Ok(mut memo) = memo.try_borrow_mut() {
            *memo = None;
        }
    });
}

/// Mark settled each boundary of `slots` that the stream's last slide on this
/// thread left settled. Each slot's decoded bytes start at its offset.
fn settle_from_memo(stream: SlideStream, slots: &[Slot<'_>], settled: &mut [Option<(u32, u32)>]) {
    let _ = SLIDE_MEMO.try_with(|memo| {
        let Ok(memo) = memo.try_borrow() else {
            return;
        };
        let Some(memo) = memo.as_ref().filter(|memo| memo.stream == stream) else {
            return;
        };
        let mut offset = 0;
        for (k, state) in settled.iter_mut().enumerate() {
            let left_offset = offset;
            offset += slots[k].plain.len();
            let Ok(index) = memo
                .boundaries
                .binary_search_by_key(&left_offset, |boundary| boundary.offset)
            else {
                continue;
            };
            if memo.boundaries[index].matches(&slots[k], &slots[k + 1]) {
                *state = Some((slots[k].generation, slots[k + 1].generation));
                #[cfg(test)]
                MEMO_HITS.with(|hits| hits.set(hits.get() + 1));
            }
        }
    });
}

/// Keep the boundaries this slide leaves settled for the stream's next slide,
/// in place of the last slide's.
fn record_in_memo(stream: SlideStream, slots: &[Slot<'_>], settled: &[Option<(u32, u32)>]) {
    let mut boundaries = Vec::new();
    let mut offset = 0;
    for (k, &state) in settled.iter().enumerate() {
        let left_offset = offset;
        offset += slots[k].plain.len();
        if state != Some((slots[k].generation, slots[k + 1].generation)) {
            continue;
        }
        if let Some(boundary) = SettledBoundary::new(left_offset, &slots[k], &slots[k + 1]) {
            if boundaries.try_reserve(1).is_err() {
                break;
            }
            boundaries.push(boundary);
        }
    }
    let _ = SLIDE_MEMO.try_with(|memo| {
        if let Ok(mut memo) = memo.try_borrow_mut() {
            *memo = Some(SlideMemo { stream, boundaries });
        }
    });
}

fn payload_bits(tokens: &[Token], (literal, distances): Trees<'_>) -> Option<u64> {
    tokens.iter().try_fold(0_u64, |bits, &token| {
        bits.checked_add(token_cost(token, literal, distances)?)
    })
}

/// A token's payload bits in one block, and whether it is spelled as literals.
///
/// A token keeps its spelling in its own block. A joining match takes the
/// cheaper codable spelling, its own or its decoded literals; a tie keeps the
/// match.
fn price(token: Token, bytes: &[u8], trees: Trees<'_>, joining: bool) -> Option<(u64, bool)> {
    let own = token_cost(token, trees.0, trees.1);
    if !joining || matches!(token, Token::Literal(_)) {
        return own.map(|bits| (bits, false));
    }
    // Literal costs are never negative, so once their sum reaches the match's
    // own cost the match is kept and the rest need not be priced.
    let mut literals = 0_u64;
    for &byte in bytes {
        let Some(sum) = token_cost(Token::Literal(byte), trees.0, trees.1)
            .and_then(|bits| literals.checked_add(bits))
        else {
            return own.map(|bits| (bits, false));
        };
        literals = sum;
        if own.is_some_and(|own| literals >= own) {
            return own.map(|bits| (bits, false));
        }
    }
    Some((literals, true))
}

struct Pair<'a> {
    left: &'a [Token],
    left_plain: &'a [u8],
    right: &'a [Token],
    right_plain: &'a [u8],
    left_trees: Trees<'a>,
    right_trees: Trees<'a>,
}

impl<'a> Pair<'a> {
    /// Every token in order with its decoded bytes and whether it comes from
    /// the left block; `None` if a token overruns its block.
    fn walk(&self) -> impl Iterator<Item = Option<(Token, &'a [u8], bool)>> + 'a {
        let side = |tokens: &'a [Token], plain: &'a [u8], from_left: bool| {
            tokens.iter().scan(0_usize, move |at, &token| {
                let start = *at;
                *at = start.saturating_add(token.decoded_len());
                Some(plain.get(start..*at).map(|bytes| (token, bytes, from_left)))
            })
        };
        side(self.left, self.left_plain, true).chain(side(self.right, self.right_plain, false))
    }

    fn left_price(&self, token: Token, bytes: &[u8], from_left: bool) -> Option<(u64, bool)> {
        price(token, bytes, self.left_trees, !from_left)
    }

    fn right_price(&self, token: Token, bytes: &[u8], from_left: bool) -> Option<(u64, bool)> {
        price(token, bytes, self.right_trees, from_left)
    }

    /// Rebuild both token lists for `cut`, spelling each joining token as its
    /// price chose.
    fn split(&self, cut: usize) -> Option<(Vec<Token>, Vec<Token>)> {
        let mut first = Vec::new();
        let mut second = Vec::new();
        for (index, item) in self.walk().enumerate() {
            let (token, bytes, from_left) = item?;
            let (side, (_, literals)) = if index < cut {
                (&mut first, self.left_price(token, bytes, from_left)?)
            } else {
                (&mut second, self.right_price(token, bytes, from_left)?)
            };
            if literals {
                side.try_reserve(bytes.len()).ok()?;
                side.extend(bytes.iter().copied().map(Token::Literal));
            } else {
                side.try_reserve(1).ok()?;
                side.push(token);
            }
        }
        Some((first, second))
    }
}

fn signed(bits: u64) -> Option<i64> {
    i64::try_from(bits).ok()
}

/// Find the cheapest cut of two adjacent blocks under their current trees.
///
/// Returns the new left token count and both payloads only when that cut is
/// strictly cheaper; ties keep the cut nearest the current one.
fn cheaper_cut(pair: &Pair<'_>, stop: &mut SearchStop<'_>) -> Option<(usize, u64, u64)> {
    let current = pair.left.len();
    // The current cut must lie inside the scanned range to be compared.
    if current == 0 || pair.right.is_empty() {
        return None;
    }
    let n = current.checked_add(pair.right.len())?;
    // One walk prices each token once, under the trees of both blocks. A cut's
    // total is the left prices before it plus the right prices from it on, so
    // cuts compare by their difference from the lowest usable cut `lo`: the
    // left minus right prices of the tokens between them. A left token the
    // right trees cannot code moves `lo` past it and restarts the comparison;
    // a right token the left trees cannot code is the last cut (`hi`). Every
    // token must be codable in its own block, as before.
    let (mut lo, mut hi) = (1, n - 1);
    let mut cuts_open = true;
    // Left prices of every token before the walk, while cuts remain.
    let mut prefix = 0_u64;
    // Right prices of the tokens from `lo` on, and the cut total less `lo`'s.
    let mut right_since_lo = 0_u64;
    let mut difference = 0_i64;
    // The best cut: its difference, index, prefix and right prices before it.
    let mut best: Option<(i64, usize, u64, u64)> = None;
    for (index, item) in pair.walk().enumerate() {
        let (token, bytes, from_left) = item?;
        if cuts_open && index >= lo {
            if index % STOP_POLL_TOKENS == 0 && stop.reached() {
                return None;
            }
            let better = best.map_or(true, |(best_difference, best_cut, _, _)| {
                (difference, index.abs_diff(current))
                    < (best_difference, best_cut.abs_diff(current))
            });
            if better {
                best = Some((difference, index, prefix, right_since_lo));
            }
        }
        let right = pair.right_price(token, bytes, from_left);
        if from_left {
            let left = pair.left_price(token, bytes, true)?.0;
            prefix = prefix.checked_add(left)?;
            match right {
                Some((right, _)) => {
                    right_since_lo = right_since_lo.checked_add(right)?;
                    difference =
                        difference.checked_add(signed(left)?.checked_sub(signed(right)?)?)?;
                }
                None => {
                    lo = index + 1;
                    right_since_lo = 0;
                    difference = 0;
                    best = None;
                }
            }
        } else {
            let right = right?.0;
            right_since_lo = right_since_lo.checked_add(right)?;
            if cuts_open {
                match pair.left_price(token, bytes, false) {
                    Some((left, _)) => {
                        prefix = prefix.checked_add(left)?;
                        difference =
                            difference.checked_add(signed(left)?.checked_sub(signed(right)?)?)?;
                    }
                    None => {
                        hi = index;
                        cuts_open = false;
                    }
                }
            }
        }
    }
    if lo >= hi {
        return None;
    }
    let (_, cut, left_bits, right_before) = best?;
    let right_bits = right_since_lo.checked_sub(right_before)?;
    (cut != current).then_some((cut, left_bits, right_bits))
}

fn replan(
    block: &ParsedBlock,
    slot: &Slot<'_>,
    alignment: u8,
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<PlannedBlock> {
    let moved = ParsedBlock::from_tokens(
        Arc::clone(&slot.tokens),
        Arc::clone(&slot.plain),
        Vec::new(),
        block.source_type,
    );
    (!stop.reached()).then(|| plan_block(&moved, alignment, options, stop))
}

/// Split the concatenation of two slices at `cut` without infallible growth.
fn split_pair<T: Copy>(left: &[T], right: &[T], cut: usize) -> Option<(Vec<T>, Vec<T>)> {
    let total = left.len().checked_add(right.len())?;
    let mut first = Vec::new();
    let mut second = Vec::new();
    first.try_reserve_exact(cut).ok()?;
    second.try_reserve_exact(total.checked_sub(cut)?).ok()?;
    if cut <= left.len() {
        first.extend_from_slice(&left[..cut]);
        second.extend_from_slice(&left[cut..]);
        second.extend_from_slice(right);
    } else {
        first.extend_from_slice(left);
        first.extend_from_slice(right.get(..cut - left.len())?);
        second.extend_from_slice(&right[cut - left.len()..]);
    }
    Some((first, second))
}

/// [`plan_boundary_slide_in_stream`] without a stream's settled-boundary memo.
#[cfg(test)]
pub(crate) fn plan_boundary_slide(
    blocks: &[ParsedBlock],
    options: &Options,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    plan_slide(blocks, options, true, MAX_ROUNDS, stop)
}

/// Run the slide with re-planning for a candidate of `stream`, skipping the
/// boundaries the stream's last slide on this thread left settled.
///
/// Stored blocks and their boundaries stay in place, and every Huffman block
/// keeps at least one token, preserving the block layout later terminal methods
/// need. The caller must compare the complete emission because stored padding
/// can absorb a saving.
pub(crate) fn plan_boundary_slide_in_stream(
    blocks: &[ParsedBlock],
    options: &Options,
    stream: SlideStream,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    plan_slide_with_memo(blocks, options, true, MAX_ROUNDS, Some(stream), stop)
}

/// [`plan_slide_with_memo`] without a stream memo. Without `refit`, moved
/// blocks keep their transmitted trees, so one round suffices; tests check
/// that result by brute force.
#[cfg(test)]
fn plan_slide(
    blocks: &[ParsedBlock],
    options: &Options,
    refit: bool,
    max_rounds: usize,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    plan_slide_with_memo(blocks, options, refit, max_rounds, None, stop)
}

/// Run the slide, re-planning moved blocks when `refit` is set, for at most
/// `max_rounds` rounds; with `stream`, through the stream's settled-boundary
/// memo.
fn plan_slide_with_memo(
    blocks: &[ParsedBlock],
    options: &Options,
    refit: bool,
    max_rounds: usize,
    stream: Option<SlideStream>,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    let strict = options.strict;
    if blocks.len() < 2 {
        return None;
    }
    let mut slots = Vec::new();
    slots.try_reserve_exact(blocks.len()).ok()?;
    for block in blocks {
        let code = match block.source_type {
            SourceBlockType::Stored => Code::Stored,
            // The slide prices with the transmitted trees, so they must pass
            // the strict policy here.
            _ if reusable_original_bits(block, 0, strict).is_none() => return None,
            SourceBlockType::Fixed => Code::Transmitted((
                &FIXED_LITERAL_CODE_LENGTHS[..],
                &FIXED_DISTANCE_CODE_LENGTHS[..],
            )),
            SourceBlockType::Dynamic => {
                let dynamic = block.original_dynamic.as_ref()?;
                Code::Transmitted((&dynamic.literal_lengths[..], &dynamic.distance_lengths[..]))
            }
        };
        let (payload, overhead) = match code.trees() {
            Some(trees) => {
                let payload = payload_bits(&block.tokens, trees)?;
                let original = reusable_original_bits(block, 0, strict)?;
                (payload, original.len.checked_sub(payload)?)
            }
            None => (0, 0),
        };
        slots.push(Slot {
            tokens: Arc::clone(&block.tokens),
            plain: Arc::clone(&block.plain),
            code,
            payload,
            overhead,
            moved: false,
            generation: 0,
        });
    }

    let mut settled = Vec::new();
    settled.try_reserve_exact(slots.len() - 1).ok()?;
    settled.resize(slots.len() - 1, None);
    if let Some(stream) = stream {
        settle_from_memo(stream, &slots, &mut settled);
    }
    let plans = slide_rounds(
        blocks,
        &mut slots,
        &mut settled,
        options,
        refit,
        max_rounds,
        stop,
    );
    if let Some(stream) = stream {
        record_in_memo(stream, &slots, &settled);
    }
    plans
}

/// Sweep and re-plan until no block moves, no re-plan changes trees, or
/// `max_rounds` rounds have run.
fn slide_rounds(
    blocks: &[ParsedBlock],
    slots: &mut [Slot<'_>],
    settled: &mut [Option<(u32, u32)>],
    options: &Options,
    refit: bool,
    max_rounds: usize,
    stop: &mut SearchStop<'_>,
) -> Option<Vec<PlannedBlock>> {
    // Another round helps only after a re-plan changes some trees.
    let mut plans = None;
    for _ in 0..max_rounds {
        if !sweep(slots, settled, stop)? {
            break;
        }
        let (round, refitted) = assemble(blocks, slots, options, refit, stop)?;
        plans = Some(round);
        if !refitted {
            break;
        }
    }
    plans
}

/// Sweep every boundary between two Huffman blocks until none moves, at most
/// `MAX_SWEEPS` times. Returns whether any block moved.
///
/// A boundary's cheapest cut depends only on its two blocks' tokens and
/// trees, so `settled[k]` keeps the generations of blocks `k` and `k + 1` when
/// boundary `k` last found no cheaper cut, and an unchanged pair is skipped.
fn sweep(
    slots: &mut [Slot<'_>],
    settled: &mut [Option<(u32, u32)>],
    stop: &mut SearchStop<'_>,
) -> Option<bool> {
    let mut changed = false;
    'sweeps: for _ in 0..MAX_SWEEPS {
        let mut moved = false;
        // Every unsettled pair walked on workers first; a result is kept
        // while both blocks keep the generations it was walked at.
        let mut speculated = speculate_moves(slots, settled, stop);
        for k in 0..slots.len() - 1 {
            if stop.reached() {
                break 'sweeps;
            }
            let generations = (slots[k].generation, slots[k + 1].generation);
            if settled[k] == Some(generations) {
                continue;
            }
            let found = match speculated
                .get_mut(k)
                .and_then(Option::take)
                .filter(|(walked, _)| *walked == generations)
            {
                Some((_, found)) => found,
                None => {
                    let (Some(left_trees), Some(right_trees)) =
                        (slots[k].code.trees(), slots[k + 1].code.trees())
                    else {
                        continue;
                    };
                    let pair = Pair {
                        left: &slots[k].tokens,
                        left_plain: &slots[k].plain,
                        right: &slots[k + 1].tokens,
                        right_plain: &slots[k + 1].plain,
                        left_trees,
                        right_trees,
                    };
                    match cheaper_cut(&pair, stop) {
                        Some((cut, left_bits, right_bits)) => {
                            Some(moved_pair(&pair, cut, left_bits, right_bits)?)
                        }
                        None => None,
                    }
                }
            };
            let Some(Move {
                left_bits,
                right_bits,
                left_tokens,
                right_tokens,
                left_plain,
                right_plain,
            }) = found
            else {
                // A stop can end the search early; only a complete one settles.
                if !stop.reached() {
                    settled[k] = Some(generations);
                }
                continue;
            };
            for (slot, tokens, plain, payload) in [
                (k, left_tokens, left_plain, left_bits),
                (k + 1, right_tokens, right_plain, right_bits),
            ] {
                let slot = &mut slots[slot];
                slot.tokens = Arc::new(tokens);
                slot.plain = Arc::new(plain);
                slot.payload = payload;
                slot.moved = true;
                slot.generation = slot.generation.wrapping_add(1);
            }
            moved = true;
            changed = true;
        }
        if !moved {
            break;
        }
    }
    Some(changed)
}

/// A boundary move: both blocks' payloads, tokens and decoded bytes.
struct Move {
    left_bits: u64,
    right_bits: u64,
    left_tokens: Vec<Token>,
    right_tokens: Vec<Token>,
    left_plain: Vec<u8>,
    right_plain: Vec<u8>,
}

/// The pair rebuilt for `cut`.
fn moved_pair(pair: &Pair<'_>, cut: usize, left_bits: u64, right_bits: u64) -> Option<Move> {
    let (left_tokens, right_tokens) = pair.split(cut)?;
    let left_plain_len = left_tokens.iter().try_fold(0_usize, |total, token| {
        total.checked_add(token.decoded_len())
    })?;
    let (left_plain, right_plain) = split_pair(pair.left_plain, pair.right_plain, left_plain_len)?;
    Some(Move {
        left_bits,
        right_bits,
        left_tokens,
        right_tokens,
        left_plain,
        right_plain,
    })
}

/// Walked tokens per worker. Starting and joining a worker costs about 24 µs
/// of CPU, and a walk about 9 ns per token, so a worker given 16,384 tokens
/// does about 150 µs of work, at least four times its start.
const WALK_TOKENS_PER_WORKER: usize = 1 << 14;
/// Re-planned tokens per worker: about 14 ns per token, so 8,192 tokens are
/// about 115 µs of work.
const PLAN_TOKENS_PER_WORKER: usize = 1 << 13;

/// Each unsettled pair of Huffman blocks walked on a worker, by boundary,
/// with the generations it was walked at. A walk the stop ended is left out.
#[allow(clippy::type_complexity)]
fn speculate_moves(
    slots: &[Slot<'_>],
    settled: &[Option<(u32, u32)>],
    stop: &SearchStop<'_>,
) -> Vec<Option<((u32, u32), Option<Move>)>> {
    let boundaries: Vec<usize> = (0..slots.len() - 1)
        .filter(|&k| {
            settled[k] != Some((slots[k].generation, slots[k + 1].generation))
                && slots[k].code.trees().is_some()
                && slots[k + 1].code.trees().is_some()
        })
        .collect();
    let mut speculated: Vec<Option<((u32, u32), Option<Move>)>> =
        (0..slots.len() - 1).map(|_| None).collect();
    let tokens = boundaries
        .iter()
        .map(|&k| slots[k].tokens.len() + slots[k + 1].tokens.len())
        .sum::<usize>();
    let most_workers = most_workers(tokens, WALK_TOKENS_PER_WORKER);
    if boundaries.len() < 2 || most_workers < 2 {
        return speculated;
    }
    let walked = on_workers(boundaries.len(), most_workers, stop, |index, stop| {
        let k = boundaries[index];
        let (left, right) = (&slots[k], &slots[k + 1]);
        let pair = Pair {
            left: &left.tokens,
            left_plain: &left.plain,
            right: &right.tokens,
            right_plain: &right.plain,
            left_trees: left.code.trees()?,
            right_trees: right.code.trees()?,
        };
        let found = cheaper_cut(&pair, stop);
        if stop.reached() {
            return None;
        }
        let found = match found {
            Some((cut, left_bits, right_bits)) => {
                Some(moved_pair(&pair, cut, left_bits, right_bits)?)
            }
            None => None,
        };
        Some(((left.generation, right.generation), found))
    });
    for (index, result) in walked.into_iter().enumerate() {
        speculated[boundaries[index]] = result;
    }
    speculated
}

/// Each moved Huffman block re-planned on a worker, at the alignment the blocks give it if no re-plan is adopted, with whether its
/// planning met a choice alignment could change.
fn speculate_replans(
    blocks: &[ParsedBlock],
    slots: &[Slot<'_>],
    options: &Options,
    stop: &SearchStop<'_>,
) -> Vec<Option<(u8, bool, PlannedBlock)>> {
    let strict = options.strict;
    let mut jobs = Vec::new();
    let mut alignment = 0_u8;
    for (index, (block, slot)) in blocks.iter().zip(slots).enumerate() {
        let bits = if block.source_type == SourceBlockType::Stored {
            match reusable_original_bits(block, alignment, strict) {
                Some(original) => original.len,
                None => stored_block_bits(alignment, block.plain.len()),
            }
        } else if Arc::ptr_eq(&slot.tokens, &block.tokens) {
            match reusable_original_bits(block, alignment, strict) {
                Some(original) => original.len,
                None => return Vec::new(),
            }
        } else if matches!(slot.code, Code::Stored) {
            stored_block_bits(alignment, slot.plain.len())
        } else {
            if slot.moved {
                jobs.push((index, alignment));
            }
            match slot.overhead.checked_add(slot.payload) {
                Some(bits) => bits,
                None => return Vec::new(),
            }
        };
        alignment = alignment_after(alignment, bits);
    }
    let mut speculated: Vec<Option<(u8, bool, PlannedBlock)>> =
        (0..blocks.len()).map(|_| None).collect();
    let tokens = jobs
        .iter()
        .map(|&(index, _)| slots[index].tokens.len())
        .sum::<usize>();
    let most_workers = most_workers(tokens, PLAN_TOKENS_PER_WORKER);
    if jobs.len() < 2 || most_workers < 2 {
        return speculated;
    }
    let planned = on_workers(jobs.len(), most_workers, stop, |job, stop| {
        let (index, alignment) = jobs[job];
        let slot = &slots[index];
        let moved = ParsedBlock::from_tokens(
            Arc::clone(&slot.tokens),
            Arc::clone(&slot.plain),
            Vec::new(),
            blocks[index].source_type,
        );
        if stop.reached() {
            return None;
        }
        super::block::clear_alignment_sensitive();
        let plan = plan_block(&moved, alignment, options, stop);
        if stop.reached() {
            return None;
        }
        Some((alignment, super::block::alignment_sensitive(), plan))
    });
    for (job, result) in planned.into_iter().enumerate() {
        speculated[jobs[job].0] = result;
    }
    speculated
}

/// Plan every block at its actual alignment. With `refit`, each block moved
/// since it was last planned is re-planned and adopts a strictly cheaper plan;
/// also returns whether any block did.
fn assemble(
    blocks: &[ParsedBlock],
    slots: &mut [Slot<'_>],
    options: &Options,
    refit: bool,
    stop: &mut SearchStop<'_>,
) -> Option<(Vec<PlannedBlock>, bool)> {
    let strict = options.strict;
    let mut plans = Vec::new();
    plans.try_reserve_exact(blocks.len()).ok()?;
    let mut speculated = if refit {
        speculate_replans(blocks, slots, options, stop)
    } else {
        Vec::new()
    };
    let mut alignment = 0_u8;
    let mut refitted = false;
    for (index, (block, slot)) in blocks.iter().zip(slots.iter_mut()).enumerate() {
        let original = reusable_original_bits(block, alignment, strict);
        let (representation, bits) = if block.source_type == SourceBlockType::Stored {
            // Earlier savings can shift a stored block's padding.
            match original {
                Some(original) => (Representation::Original(original), original.len),
                None => (
                    Representation::Stored,
                    stored_block_bits(alignment, block.plain.len()),
                ),
            }
        } else if Arc::ptr_eq(&slot.tokens, &block.tokens) {
            let original = original?;
            (Representation::Original(original), original.len)
        } else {
            let current = slot.planned(block, alignment)?;
            let moved = std::mem::take(&mut slot.moved);
            // A worker's re-plan is kept when planned at this alignment or
            // when alignment could not change it.
            let speculative = speculated.get_mut(index).and_then(Option::take);
            let replanned = (refit && moved).then(|| match speculative {
                Some((planned_at, sensitive, plan)) if planned_at == alignment || !sensitive => {
                    (!stop.reached()).then_some(plan)
                }
                _ => replan(block, slot, alignment, options, stop),
            });
            match replanned {
                Some(Some(replanned)) if replanned.bits < current.1 => {
                    slot.adopt(&replanned)?;
                    refitted = true;
                    (replanned.representation, replanned.bits)
                }
                _ => current,
            }
        };
        alignment = alignment_after(alignment, bits);
        plans.push(PlannedBlock {
            tokens: Arc::clone(&slot.tokens),
            plain: Arc::clone(&slot.plain),
            representation,
            bits,
            source_type: block.source_type,
        });
    }
    Some((plans, refitted))
}

#[cfg(test)]
mod tests;
