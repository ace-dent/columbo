// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! One stream's memo of the Max-only block searches (R6–R11 and R21) that
//! found nothing.
//!
//! Max runs these searches on the same blocks many times: in each repeated
//! sweep (R12), on its Default endpoints, in each lineage's finish and on the
//! candidates its wins replaced. R6 reads only the block, and a parent with
//! fewer bits only raises the bar it must beat; R7–R11 and R21 read the block
//! and its parent's encoding. A search that ran to its end and found nothing
//! therefore finds nothing again on the same input. The memo answers it without
//! searching, and the caller charges the work and prices the search spent, so
//! the blocks after it see the same allowance and no output changes.
//!
//! The file's record of Max's split refinements is another such memo
//! ([`SplitRefinementKeys`]): a refinement that ran to its end at some bits
//! cannot replace a best of no more bits. Refinements are bounded by time, not
//! work, so a skipped one leaves its time to the searches after it.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Mutex;

use crate::deflate::model::{DynamicPlan, ParsedBlock, SourceBlockType, Token};

/// Most searches one stream's memo records; later searches still run, unrecorded.
const MAX_SEARCHES: usize = 1 << 15;

/// One stream's record of R6–R11 and R21 block searches that found nothing,
/// shared by Max's threads.
#[derive(Default)]
pub(crate) struct TerminalSearchMemo {
    searches: Mutex<HashMap<SearchKey, EmptySearch, BuildHasherDefault<KeyHasher>>>,
}

/// What one block search read: a 128-bit fingerprint of the method, what it
/// reads ([`SearchReads`]), the block's alignment and the strictness, and
/// whether the parent's bits are reusable there. A collision can only skip a
/// search, never change a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SearchKey {
    fingerprint: u128,
}

impl Hash for SearchKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Already mixed: the memo's table uses its low bits as they are.
        state.write_u64(self.fingerprint as u64);
    }
}

/// Passes a [`SearchKey`]'s low fingerprint bits through as its table hash.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(byte);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 ^= value;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A search that ran to its end and found nothing: the work and prices it
/// spent, and the parent's bits it had to beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EmptySearch {
    pub(super) work: usize,
    pub(super) prices: usize,
    pub(super) parent_bits: u64,
}

/// The parts of a block that a method's search reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchReads {
    /// R6: the tokens, decoded bytes, source boundaries and type. It compares
    /// the parent's bits instead ([`TerminalSearchMemo::empty_search`]).
    Block,
    /// R7–R9 and R21: the symbol counts and the parent's code lengths, header
    /// and bits.
    CountsAndParent,
    /// R10 and R11: the block and its parent.
    BlockAndParent,
}

/// A 128-bit fingerprint fed one word at a time: two multiply-rotate lanes
/// with different constants, mixed once more at the end. It is not built to
/// resist crafted collisions, which can only make the memo skip a search.
#[derive(Clone)]
struct Fingerprint([u64; 2]);

impl Fingerprint {
    const MULTIPLIERS: [u64; 2] = [0x9e37_79b9_7f4a_7c15, 0xc2b2_ae3d_27d4_eb4f];

    /// Nonzero starting lanes, so that a leading zero word still moves them.
    fn new() -> Self {
        Self([0x243f_6a88_85a3_08d3, 0x1319_8a2e_0370_7344])
    }

    fn word(&mut self, word: u64) {
        for (lane, multiplier) in self.0.iter_mut().zip(Self::MULTIPLIERS) {
            *lane = (*lane ^ word).wrapping_mul(multiplier).rotate_left(29);
        }
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        let mut chunks = bytes.chunks_exact(8);
        let mut word = [0; 8];
        for chunk in &mut chunks {
            word.copy_from_slice(chunk);
            self.word(u64::from_le_bytes(word));
        }
        let tail = chunks.remainder();
        word = [0; 8];
        word[..tail.len()].copy_from_slice(tail);
        self.word(u64::from_le_bytes(word));
    }

    /// The block's tokens, decoded bytes and source boundaries.
    fn contents(&mut self, block: &ParsedBlock) {
        for &token in block.tokens.iter() {
            self.word(match token {
                Token::Literal(byte) => u64::from(byte),
                Token::Match {
                    length,
                    distance,
                    length_symbol,
                    distance_symbol,
                } => {
                    1 << 63
                        | u64::from(length) << 32
                        | u64::from(distance) << 16
                        | u64::from(length_symbol) << 5
                        | u64::from(distance_symbol)
                }
            });
        }
        self.bytes(&block.plain);
        self.word(block.source_splits.len() as u64);
        for &split in &block.source_splits {
            self.word(split as u64);
        }
    }

    fn counts(&mut self, counts: &[u32]) {
        for &count in counts {
            self.word(u64::from(count));
        }
    }

    fn parent(&mut self, parent: &DynamicPlan) {
        self.bytes(&parent.literal_lengths);
        self.bytes(&parent.distance_lengths);
        self.bytes(&parent.code_length_lengths);
        self.word(parent.rle.len() as u64);
        for token in &parent.rle {
            self.word(u64::from(token.symbol) << 8 | u64::from(token.extra));
        }
        for value in [parent.hlit, parent.hdist, parent.hclen] {
            self.word(value as u64);
        }
        self.word(parent.bits);
    }

    fn finish(self) -> u128 {
        let [first, second] = self.0.map(|lane| {
            let lane = (lane ^ (lane >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
            lane ^ (lane >> 32)
        });
        (u128::from(first) << 64) | u128::from(second)
    }
}

fn block_type_word(block_type: SourceBlockType) -> u64 {
    match block_type {
        SourceBlockType::Stored => 0,
        SourceBlockType::Fixed => 1,
        SourceBlockType::Dynamic => 2,
    }
}

impl SearchKey {
    /// The key of `method`'s search of `block` at `alignment`.
    pub(super) fn new(
        method: u8,
        reads: SearchReads,
        block: &ParsedBlock,
        alignment: u8,
        strict: bool,
        parent_reusable: bool,
    ) -> Self {
        let mut fingerprint = Fingerprint::new();
        fingerprint.word(u64::from(method) << 1 | u64::from(parent_reusable));
        fingerprint.word(block.tokens.len() as u64);
        fingerprint.word(block.plain.len() as u64);
        fingerprint.word(block_type_word(block.source_type));
        fingerprint.word(u64::from(alignment) << 1 | u64::from(strict));
        if reads == SearchReads::CountsAndParent {
            fingerprint.counts(&block.literal_frequencies);
            fingerprint.counts(&block.distance_frequencies);
        } else {
            fingerprint.contents(block);
        }
        if reads != SearchReads::Block {
            match &block.original_dynamic {
                Some(parent) => fingerprint.parent(parent),
                None => fingerprint.word(u64::MAX),
            }
            // The parent's offset in the stream is not read.
            match block.original {
                Some(original) => {
                    fingerprint.word(original.len);
                    fingerprint.word(
                        u64::from(original.alignment) << 2 | block_type_word(original.block_type),
                    );
                }
                None => fingerprint.word(u64::MAX),
            }
        }
        Self {
            fingerprint: fingerprint.finish(),
        }
    }
}

/// The method number of a split refinement, apart from R6–R11's and R21's.
const SPLIT_REFINEMENT: u8 = 64;

/// The keys of refining a source block's splits at one alignment: the block's
/// fingerprint once, extended by each cut. A refinement token-searches the
/// cut's two children, which are made from the block's tokens, decoded bytes,
/// source boundaries and type alone, so these, the cut, the alignment and the
/// strictness decide its result.
pub(crate) struct SplitRefinementKeys(Fingerprint);

impl SplitRefinementKeys {
    pub(crate) fn new(block: &ParsedBlock, alignment: u8, strict: bool) -> Self {
        let mut fingerprint = Fingerprint::new();
        fingerprint.word(u64::from(SPLIT_REFINEMENT) << 1);
        fingerprint.word(block.tokens.len() as u64);
        fingerprint.word(block.plain.len() as u64);
        fingerprint.word(block_type_word(block.source_type));
        fingerprint.word(u64::from(alignment) << 1 | u64::from(strict));
        fingerprint.contents(block);
        Self(fingerprint)
    }

    /// The key of the refinement at the cut before `token`, at decoded
    /// offset `plain`.
    pub(crate) fn key(&self, token: usize, plain: usize) -> SearchKey {
        let mut fingerprint = self.0.clone();
        fingerprint.word(token as u64);
        fingerprint.word(plain as u64);
        SearchKey {
            fingerprint: fingerprint.finish(),
        }
    }
}

impl TerminalSearchMemo {
    /// Whether the refinement of `key` ran to its end at no fewer bits than
    /// `best_bits`, so it cannot replace that best.
    pub(crate) fn refinement_cannot_beat(&self, key: &SearchKey, best_bits: u64) -> bool {
        self.empty_search(key, best_bits).is_some()
    }

    /// Record the refinement of `key`, which ran to its end at `bits`.
    pub(crate) fn record_refinement(&self, key: SearchKey, bits: u64) {
        self.record_empty_search(
            key,
            EmptySearch {
                work: 0,
                prices: 0,
                parent_bits: bits,
            },
        );
    }

    /// The recorded search of `key`, if it found nothing against a parent of
    /// at least `parent_bits`: below a cheaper parent it finds nothing too.
    pub(super) fn empty_search(&self, key: &SearchKey, parent_bits: u64) -> Option<EmptySearch> {
        let searches = self.searches.lock().ok()?;
        searches
            .get(key)
            .copied()
            .filter(|search| parent_bits <= search.parent_bits)
    }

    /// Record a search of `key` that ran to its end and found nothing,
    /// keeping the larger parent bits when `key` is already recorded.
    pub(super) fn record_empty_search(&self, key: SearchKey, search: EmptySearch) {
        let Ok(mut searches) = self.searches.lock() else {
            return;
        };
        if let Some(recorded) = searches.get_mut(&key) {
            if recorded.parent_bits < search.parent_bits {
                *recorded = search;
            }
            return;
        }
        if searches.len() < MAX_SEARCHES && searches.try_reserve(1).is_ok() {
            searches.insert(key, search);
        }
    }
}

#[cfg(test)]
mod tests;
