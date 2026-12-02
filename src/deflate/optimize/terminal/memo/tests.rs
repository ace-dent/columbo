// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::*;
use crate::deflate::header::test_support::{header_tree_test_block, rotation_test_block};

fn spent(parent_bits: u64) -> EmptySearch {
    EmptySearch {
        work: 100,
        prices: 3,
        parent_bits,
    }
}

#[test]
fn empty_searches_answer_parents_no_dearer_and_keep_the_higher_bar() {
    let block = header_tree_test_block();
    let key = SearchKey::new(6, SearchReads::Block, &block, 0, true, true);
    let memo = TerminalSearchMemo::default();
    assert_eq!(memo.empty_search(&key, 1000), None);
    memo.record_empty_search(key, spent(1000));
    assert_eq!(memo.empty_search(&key, 1000), Some(spent(1000)));
    assert_eq!(memo.empty_search(&key, 990), Some(spent(1000)));
    assert_eq!(memo.empty_search(&key, 1001), None);
    // A search against a dearer parent raises the bar; a cheaper one cannot
    // lower it.
    memo.record_empty_search(key, spent(1200));
    memo.record_empty_search(key, spent(900));
    assert_eq!(memo.empty_search(&key, 1200), Some(spent(1200)));
    let other = SearchKey::new(7, SearchReads::CountsAndParent, &block, 0, true, true);
    assert_eq!(memo.empty_search(&other, 0), None);
}

#[test]
fn search_keys_follow_what_each_method_reads() {
    let block = header_tree_test_block();
    for reads in [
        SearchReads::Block,
        SearchReads::CountsAndParent,
        SearchReads::BlockAndParent,
    ] {
        let key = |block: &ParsedBlock, alignment, strict| {
            SearchKey::new(7, reads, block, alignment, strict, true)
        };
        let base = key(&block, 3, true);
        assert_eq!(base, key(&block.clone(), 3, true));
        assert_ne!(base, key(&block, 4, true));
        assert_ne!(base, key(&block, 3, false));
        assert_ne!(base, key(&rotation_test_block(&[1, 1]), 3, true));
        assert_ne!(base, SearchKey::new(8, reads, &block, 3, true, true));
        assert_ne!(base, SearchKey::new(7, reads, &block, 3, true, false));

        // The parent's offset in the stream is never read.
        let mut moved = block.clone();
        moved.original.as_mut().unwrap().start += 8;
        assert_eq!(base, key(&moved, 3, true));

        // Only R7–R11 read the parent's encoding and bits.
        let mut retreed = block.clone();
        retreed.original_dynamic.as_mut().unwrap().bits += 1;
        let mut repriced = block.clone();
        repriced.original.as_mut().unwrap().len -= 1;
        let reads_parent = reads != SearchReads::Block;
        assert_eq!(base != key(&retreed, 3, true), reads_parent);
        assert_eq!(base != key(&repriced, 3, true), reads_parent);

        // R7–R9 read the symbol counts, not the tokens that spell them.
        let mut respelled = block.clone();
        let mut tokens = (*respelled.tokens).clone();
        tokens.reverse();
        respelled.tokens = tokens.into();
        assert_eq!(
            base != key(&respelled, 3, true),
            reads != SearchReads::CountsAndParent
        );
    }
}

#[test]
fn split_refinement_keys_follow_the_block_cut_alignment_and_strictness() {
    let block = header_tree_test_block();
    let base = SplitRefinementKeys::new(&block, 3, true).key(10, 40);
    assert_eq!(
        base,
        SplitRefinementKeys::new(&block.clone(), 3, true).key(10, 40)
    );
    assert_ne!(base, SplitRefinementKeys::new(&block, 3, true).key(11, 40));
    assert_ne!(base, SplitRefinementKeys::new(&block, 3, true).key(10, 41));
    assert_ne!(base, SplitRefinementKeys::new(&block, 4, true).key(10, 40));
    assert_ne!(base, SplitRefinementKeys::new(&block, 3, false).key(10, 40));
    assert_ne!(
        base,
        SplitRefinementKeys::new(&rotation_test_block(&[1, 1]), 3, true).key(10, 40)
    );
    // The children are made from the tokens, not from the parent's encoding.
    let mut retreed = block.clone();
    retreed.original_dynamic.as_mut().unwrap().bits += 1;
    retreed.original.as_mut().unwrap().len -= 1;
    assert_eq!(
        base,
        SplitRefinementKeys::new(&retreed, 3, true).key(10, 40)
    );
    let mut respelled = block.clone();
    let mut tokens = (*respelled.tokens).clone();
    tokens.reverse();
    respelled.tokens = tokens.into();
    assert_ne!(
        base,
        SplitRefinementKeys::new(&respelled, 3, true).key(10, 40)
    );
    // Apart from R6's key of the same block.
    assert_ne!(
        base,
        SearchKey::new(6, SearchReads::Block, &block, 3, true, true)
    );
}

#[test]
fn a_recorded_refinement_cannot_beat_a_best_of_no_more_bits() {
    let key = SplitRefinementKeys::new(&header_tree_test_block(), 0, true).key(10, 40);
    let memo = TerminalSearchMemo::default();
    assert!(!memo.refinement_cannot_beat(&key, 0));
    memo.record_refinement(key, 1000);
    assert!(memo.refinement_cannot_beat(&key, 1000));
    assert!(memo.refinement_cannot_beat(&key, 900));
    assert!(!memo.refinement_cannot_beat(&key, 1001));
}
