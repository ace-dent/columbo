// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::sync::Arc;

use super::*;
use crate::deflate::model::{SourceBlockType, Token};
use crate::deflate::stop::SharedStop;
use crate::deflate::stream::pool::run_pool;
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

#[test]
fn cuts_priced_ahead_match_the_in_order_pricing() {
    // Halves with disjoint alphabets, so a cut beats the whole block.
    let mut seed = 1_u32;
    let bytes: Vec<u8> = (0..36_000)
        .map(|index| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let value = (seed >> 16) as u8;
            if index < 18_000 {
                value % 5
            } else {
                200 + value % 37
            }
        })
        .collect();
    let block = literal_block(&bytes, SourceBlockType::Dynamic);
    let options = Options::default();
    let split = || {
        plan_source_with_splits(
            &block,
            3,
            &options,
            false,
            &mut CanonicalPlanCache::new(),
            None,
            &mut SearchStop::never(),
        )
    };
    // Without a pool, every cut is priced in order; on another thread, so that
    // this one's store starts empty.
    let in_order = std::thread::scope(|scope| scope.spawn(split).join().unwrap());
    assert!(in_order.len() >= 2, "a cut beats the whole block");
    // The pool prices the cuts first; this thread's store holds them after.
    let (ahead, stored) = run_pool(SharedStop::Never, 2, || (split(), split()));
    for plans in [&ahead, &stored] {
        assert_eq!(plans.len(), in_order.len());
        for (plan, expected) in plans.iter().zip(&in_order) {
            assert_same_plan(plan, expected);
        }
    }
}

#[test]
fn nested_candidates_priced_ahead_match_the_in_order_pricing() {
    // A small alphabet at both ends, mirrored, around a large one: the cuts
    // near 3/8 and 5/8 tie, and the runner-up's larger side splits again at its
    // midpoint, whose ranges the pool plans.
    let mut seed = 7_u32;
    let mut bytes: Vec<u8> = (0..13_500)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((seed >> 16) as u8) % 5
        })
        .collect();
    let end: Vec<u8> = bytes.iter().rev().copied().collect();
    bytes.extend((0..9_000).map(|_| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        200 + ((seed >> 16) as u8) % 37
    }));
    bytes.extend(end);
    let block = literal_block(&bytes, SourceBlockType::Dynamic);
    let options = Options::default();
    let split = || {
        plan_source_with_splits(
            &block,
            3,
            &options,
            false,
            &mut CanonicalPlanCache::new(),
            None,
            &mut SearchStop::never(),
        )
    };
    let in_order = std::thread::scope(|scope| scope.spawn(split).join().unwrap());
    assert_eq!(
        in_order.len(),
        3,
        "the runner-up's larger side splits again"
    );
    let (ahead, stored) = run_pool(SharedStop::Never, 2, || (split(), split()));
    for plans in [&ahead, &stored] {
        assert_eq!(plans.len(), in_order.len());
        for (plan, expected) in plans.iter().zip(&in_order) {
            assert_same_plan(plan, expected);
        }
    }
}
