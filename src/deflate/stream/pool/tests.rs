// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::super::test_support::{assert_same_plan, literal_block, overlapping_match_block};
use super::*;
use crate::deflate::model::SourceBlockType;
use crate::deflate::stop::SearchStop;

fn empty_reply() -> Reply {
    Reply {
        plans: Vec::new(),
        reusable: None,
        packed: None,
        value: None,
        sensitive: false,
        stopped: false,
    }
}

fn ticket(replies: &Arc<Replies>, index: usize) -> Ticket {
    Ticket {
        replies: Arc::clone(replies),
        index,
    }
}

#[test]
fn a_ticket_settles_its_slot_once() {
    let replies = Arc::new(Replies::new(2).expect("two slots"));
    ticket(&replies, 0).settle(empty_reply());
    // A later settlement of a settled slot changes nothing.
    drop(ticket(&replies, 0));
    drop(ticket(&replies, 1));

    assert!(
        replies.take(0).is_some(),
        "the planned slot keeps its reply"
    );
    assert!(replies.take(0).is_none(), "a reply is taken once");
    assert!(replies.take(1).is_none(), "a dropped ticket settles empty");
}

#[test]
fn closing_a_queue_settles_its_requests_empty() {
    let replies = Arc::new(Replies::new(2).expect("two slots"));
    let block = literal_block(b"abc", SourceBlockType::Dynamic);
    let request = |index| {
        Request::Plan(PlanRequest {
            block: block.clone(),
            alignment: 0,
            options: Options::default(),
            job: Job::Floor {
                compose: false,
                extended: false,
            },
            call: 0,
            ticket: ticket(&replies, index),
        })
    };
    let queue = Queue::default();
    assert!(queue.push(request(0)));
    queue.close();

    assert!(!queue.push(request(1)), "a closed queue refuses requests");
    assert!(queue.next().is_none(), "a closed queue ends its worker");
    assert!(replies.take(0).is_none());
    assert!(replies.take(1).is_none());
}

#[test]
fn an_unwinding_worker_settles_its_queue() {
    let replies = Arc::new(Replies::new(1).expect("one slot"));
    let queue = Queue::default();
    assert!(queue.push(Request::Plan(PlanRequest {
        block: literal_block(b"abc", SourceBlockType::Dynamic),
        alignment: 0,
        options: Options::default(),
        job: Job::Floor {
            compose: false,
            extended: false,
        },
        call: 0,
        ticket: ticket(&replies, 0),
    })));
    let worker = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _closing = Closing(std::slice::from_ref(&queue));
                panic!("a worker fails");
            })
            .join()
    });

    assert!(worker.is_err());
    assert!(
        replies.take(0).is_none(),
        "the walk plans the block itself instead of waiting"
    );
}

#[test]
fn workers_plan_blocks_as_the_walk_would() {
    let blocks = [
        literal_block(b"abcabcabcabc", SourceBlockType::Dynamic),
        overlapping_match_block(10),
        literal_block(b"zz", SourceBlockType::Fixed),
    ];
    let options = Options::default();
    let floor = Job::Floor {
        compose: false,
        extended: true,
    };
    let source = Job::Source {
        integrated_compact_proven: false,
    };
    run_pool(SharedStop::Never, 2, || {
        begin_call();
        let floors = speculate(&blocks, 3, &options, floor).expect("the pool is running");
        let sources = speculate(&blocks, 3, &options, source).expect("the pool is running");
        let mut plan_cache = CanonicalPlanCache::new();
        for (index, block) in blocks.iter().enumerate() {
            let alignment = floors.alignments[index];
            let (plans, moved) = floors.take(index, alignment).expect("a kept floor plan");
            assert!(!moved);
            let expected = super::super::floor_block_plan(
                block,
                alignment,
                &options,
                false,
                true,
                &mut plan_cache,
            );
            assert_eq!(plans.len(), 1);
            assert_same_plan(&plans[0], &expected);

            let (plans, moved) = sources.take(index, alignment).expect("a kept source plan");
            assert!(!moved);
            let expected = super::super::sequential_walk::plan_source_full(
                block,
                alignment,
                &options,
                false,
                &mut plan_cache,
                &mut SearchStop::never(),
            );
            assert_eq!(plans.len(), expected.len());
            for (plan, expected) in plans.iter().zip(&expected) {
                assert_same_plan(plan, expected);
            }
        }
    });
    assert!(
        speculate(&blocks, 3, &options, floor).is_none(),
        "the pool detaches when its body ends"
    );
}

#[test]
fn workers_price_edges_as_the_program_would() {
    let ranges = [
        literal_block(b"abcabcabcabc", SourceBlockType::Dynamic),
        overlapping_match_block(10),
        literal_block(b"zz", SourceBlockType::Fixed),
    ];
    let options = Options::default();
    assert!(!active());
    run_pool(SharedStop::Never, 2, || {
        assert!(active());
        let priced = ranges
            .iter()
            .map(|range| price_edge(range, &options).expect("the pool is running"))
            .collect::<Vec<_>>();
        for (range, priced) in ranges.iter().zip(&priced) {
            let reusable = priced.take().expect("a priced edge");
            let expected = plan_reusable_block(range, &options, &mut SearchStop::never());
            for alignment in 0..8 {
                let (representation, bits) =
                    reusable.at_alignment(range.plain.len(), alignment, None);
                let (expected_representation, expected_bits) =
                    expected.at_alignment(range.plain.len(), alignment, None);
                assert_eq!(bits, expected_bits);
                assert_eq!(
                    std::mem::discriminant(&representation),
                    std::mem::discriminant(&expected_representation)
                );
            }
            assert!(priced.take().is_none(), "a price is taken once");
        }
    });
    assert!(!active(), "the pool detaches when its body ends");
    assert!(price_edge(&ranges[0], &options).is_none());
}

#[test]
fn an_edge_goes_to_the_least_loaded_worker() {
    let queues: Vec<Queue> = (0..4).map(|_| Queue::default()).collect();
    for (queue, outstanding) in queues.iter().zip([2, 1, 3, 1]) {
        queue.outstanding.store(outstanding, Ordering::Relaxed);
    }
    // Counting from the affinity's worker, the first of the least loaded.
    assert_eq!(least_loaded(&queues, 0), 1);
    assert_eq!(least_loaded(&queues, 2), 3);
    assert_eq!(least_loaded(&queues, 7), 3);
    assert_eq!(least_loaded(&queues, usize::MAX), 3);
    queues[0].outstanding.store(0, Ordering::Relaxed);
    assert_eq!(least_loaded(&queues, 5), 0);
}

#[test]
fn a_batch_settles_every_search_once() {
    let block = literal_block(b"abcabcabcabc", SourceBlockType::Dynamic);
    let options = Options::default();
    let expected = super::super::floor_block_plan(
        &block,
        0,
        &options,
        false,
        false,
        &mut CanonicalPlanCache::new(),
    );
    run_pool(SharedStop::Never, 2, || {
        let searches: Vec<Search> = (0..16)
            .map(|index| -> Search {
                let block = block.clone();
                let options = options.clone();
                Box::new(move || {
                    (index % 4 != 3).then(|| {
                        Found::Plan(super::super::floor_block_plan(
                            &block,
                            0,
                            &options,
                            false,
                            false,
                            &mut CanonicalPlanCache::new(),
                        ))
                    })
                })
            })
            .collect();
        let searched = run_batch(searches).expect("the pool is running");
        for index in 0..16 {
            match searched.take(index).expect("a thread ran every search") {
                Some(plan) => {
                    assert_ne!(index % 4, 3);
                    assert_same_plan(&plan, &expected);
                }
                None => assert_eq!(index % 4, 3, "a search that found none has no plan"),
            }
            assert!(searched.take(index).is_none(), "a search is taken once");
        }
    });
    assert!(run_batch(Vec::new()).is_none(), "no pool, no batch");
}

#[test]
fn a_dropped_batch_settles_the_searches_no_one_took() {
    let replies = Arc::new(Replies::new(3).expect("three slots"));
    let batch = Batch {
        searches: (0..3)
            .map(|_| -> Mutex<Option<Search>> { Mutex::new(Some(Box::new(|| None))) })
            .collect(),
        next: AtomicUsize::new(1),
        replies: Arc::clone(&replies),
    };
    drop(batch);
    assert!(replies.take(1).is_none());
    assert!(replies.take(2).is_none());
}
