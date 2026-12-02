// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::sync::Arc;

use super::*;
use crate::deflate::model::{SourceBlockType, Token};
use crate::deflate::stream::test_support::{assert_same_plan, literal_block};

#[test]
fn adaptive_split_requires_a_material_exact_saving() {
    assert!(!adaptive_split_is_worth_replay(969, 1_000));
    assert!(adaptive_split_is_worth_replay(968, 1_000));
    assert!(!adaptive_split_is_worth_replay(u64::MAX, u64::MAX));
}

#[test]
fn split_first_route_requires_measured_structural_dominance() {
    assert!(!search_split_before_whole_block(true, None, 1_000,));
    assert!(!search_split_before_whole_block(false, Some(999), 1_000,));
    assert!(search_split_before_whole_block(true, Some(999), 1_000,));
    assert!(!search_split_before_whole_block(true, Some(1_000), 1_000,));
}

#[test]
fn midpoint_refinement_keeps_snap_and_adds_exact_inside_match_cut() {
    let mut block = literal_block(&[0; 128], SourceBlockType::Dynamic);
    block.tokens = Arc::new((0..10).map(|_| Token::Literal(0)).collect());
    Arc::make_mut(&mut block.tokens).push(Token::Match {
        length: 100,
        distance: 1,
        length_symbol: 279,
        distance_symbol: 0,
    });
    Arc::make_mut(&mut block.tokens).extend((0..18).map(|_| Token::Literal(0)));
    block.recount_frequencies();

    let blocks = [block];
    let composite = Composite::new(&blocks).unwrap();
    let midpoints = midpoint_cuts(
        &composite,
        Cut { token: 0, plain: 0 },
        Cut {
            token: 29,
            plain: 128,
        },
    );

    // Decoded offset 64 lies inside the 100-byte match. Keep the prior
    // token boundary and add the exact proven-submatch sibling.
    assert_eq!(
        midpoints,
        [
            Some(Cut {
                token: 10,
                plain: 10,
            }),
            Some(Cut {
                token: 10,
                plain: 64,
            }),
        ]
    );
}

#[test]
fn a_recorded_refinement_that_cannot_beat_the_best_is_skipped() {
    let bytes = (0..=255).collect::<Vec<u8>>();
    let blocks = [literal_block(&bytes, SourceBlockType::Dynamic)];
    let composite = Composite::new(&blocks).unwrap();
    let end = Cut {
        token: 256,
        plain: 256,
    };
    let ranked = [64, 128, 192].map(|token| {
        (
            0,
            Cut {
                token,
                plain: token,
            },
        )
    });
    let options = Options {
        exhaustive: true,
        ..Options::default()
    };
    let whole = plan_block(&blocks[0], 0, &options, &mut SearchStop::never());
    let settled = Arc::new(SettledStreams::default());
    let refine = |polls: &mut usize| {
        let mut best = vec![try_clone_planned_block(&whole).unwrap()];
        let mut polled = || {
            *polls += 1;
            false
        };
        let mut stop = SearchStop::callback(&mut polled);
        let record = RefinementRecord {
            settled: Arc::clone(&settled),
            keys: SplitRefinementKeys::new(&blocks[0], 0, options.strict),
        };
        refine_ranked_splits(
            &composite,
            end,
            0,
            &options,
            Some(&record),
            &ranked,
            &mut best,
            &mut stop,
        );
        best
    };
    let (mut first_polls, mut second_polls) = (0, 0);
    let first = refine(&mut first_polls);
    let second = refine(&mut second_polls);
    // No split of 256 distinct literals beats the whole block, so every
    // refinement is recorded and the second walk polls only its loop.
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_same_plan(&first[0], &second[0]);
    assert!(first_polls > ranked.len());
    assert_eq!(second_polls, ranked.len());
    let keys = SplitRefinementKeys::new(&blocks[0], 0, options.strict);
    for (_, cut) in ranked {
        assert!(settled
            .split_refinements()
            .refinement_cannot_beat(&keys.key(cut.token, cut.plain), total_bits(&first)));
    }
}
