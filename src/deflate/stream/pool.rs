// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Persistent workers that plan the Normal route's source blocks ahead of its
//! in-order walks.
//!
//! The pool lives for one route, so a worker keeps its thread's plan stores
//! across the route's replay rounds. Each block goes to the worker its content
//! selects, so a block that recurs in a later round meets the stores that
//! planned it. A walk keeps a worker's plans for a block when they were made at
//! the block's actual alignment, or when their planning met no choice that
//! alignment could change; otherwise it plans the block itself. The boundary
//! program's range edges go to the least-loaded worker instead, and the
//! source-aligned floor's searches to a batch that every worker takes from.
//!
//! Requests and replies pass through mutex-guarded queues and slots rather
//! than standard channels, whose three channel kinds would each be built for
//! both message types. Every request carries a ticket that settles its block's
//! reply slot exactly once: with the worker's plans, or empty if the request is
//! dropped unplanned, as when its queue closes or its worker unwinds. A walk
//! therefore never waits on a block that no worker will plan.

use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::deflate::block::{
    alignment_sensitive, clear_alignment_sensitive, plan_reusable_block, CanonicalPlanCache,
    PackedBlockPlan, ReusableBlockPlan,
};
use crate::deflate::model::{alignment_after, ParsedBlock, PlannedBlock};
use crate::deflate::stop::SharedStop;
use crate::deflate::workers;
use crate::Options;

/// Source tokens below which a route plans alone: starting eight workers costs
/// about 0.2 ms of CPU, and planning costs well over 100 ns per token.
const MIN_POOL_TOKENS: usize = 1 << 14;

/// What a worker plans for one block.
#[derive(Clone, Copy)]
pub(super) enum Job {
    /// The mandatory token floor's plan.
    Floor { compose: bool, extended: bool },
    /// The source-order walk's whole-block and split search.
    Source { integrated_compact_proven: bool },
    /// The boundary program's price of a range edge.
    Edge,
}

/// What a worker takes from its queue. Plan requests are by far the most
/// common, so they are not boxed.
#[allow(clippy::large_enum_variant)]
enum Request {
    /// One block to plan.
    Plan(PlanRequest),
    /// Searches to take from with the other workers.
    Batch(Arc<Batch>),
}

struct PlanRequest {
    block: ParsedBlock,
    alignment: u8,
    options: Options,
    job: Job,
    call: u64,
    ticket: Ticket,
}

struct Reply {
    plans: Vec<PlannedBlock>,
    /// An edge's or a range's price.
    reusable: Option<ReusableBlockPlan>,
    /// A range's price, packed for the asking thread's store; boxed, as
    /// every slot of a speculation holds a reply.
    packed: Option<Box<PackedBlockPlan>>,
    /// Any other result of a batch's search.
    value: Option<Box<dyn Any + Send>>,
    sensitive: bool,
    stopped: bool,
}

/// Lock `mutex` whether or not a panic poisoned it: each guarded update here is
/// a single assignment or queue operation, so the state stays consistent.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One worker's pending requests.
#[derive(Default)]
struct Queue {
    state: Mutex<QueueState>,
    ready: Condvar,
    /// Plan requests pushed and not yet finished or skipped.
    outstanding: AtomicUsize,
}

#[derive(Default)]
struct QueueState {
    requests: VecDeque<Request>,
    closed: bool,
}

impl Queue {
    /// Add `request` unless the queue has closed; a refused request settles
    /// empty.
    fn push(&self, request: Request) -> bool {
        self.push_at(request, false)
    }

    /// Add `request` at the back, or at the front when `urgent`.
    fn push_at(&self, request: Request, urgent: bool) -> bool {
        let mut state = lock(&self.state);
        if state.closed {
            return false;
        }
        if let Request::Plan(_) = request {
            self.outstanding.fetch_add(1, Ordering::Relaxed);
        }
        if urgent {
            state.requests.push_front(request);
        } else {
            state.requests.push_back(request);
        }
        drop(state);
        self.ready.notify_one();
        true
    }

    /// The next request, waiting for one, or `None` once the queue has closed.
    fn next(&self) -> Option<Request> {
        let state = lock(&self.state);
        let mut state = self
            .ready
            .wait_while(state, |state| state.requests.is_empty() && !state.closed)
            .unwrap_or_else(PoisonError::into_inner);
        state.requests.pop_front()
    }

    /// Refuse further requests and drop the pending ones, settling them empty.
    fn close(&self) {
        let pending = {
            let mut state = lock(&self.state);
            state.closed = true;
            std::mem::take(&mut state.requests)
        };
        self.ready.notify_all();
        drop(pending);
    }
}

/// Closes its queues when dropped, even on unwinding, so that their pending
/// requests settle empty and their workers end.
struct Closing<'a>(&'a [Queue]);

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        for queue in self.0 {
            queue.close();
        }
    }
}

/// One speculation's reply slots, one per block.
struct Replies {
    slots: Mutex<Vec<Slot>>,
    ready: Condvar,
    /// Set when the speculation is dropped: workers skip its pending requests.
    abandoned: AtomicBool,
}

enum Slot {
    Pending,
    Planned(Reply),
    Empty,
}

impl Replies {
    fn new(blocks: usize) -> Option<Self> {
        let mut slots = Vec::new();
        slots.try_reserve_exact(blocks).ok()?;
        slots.extend((0..blocks).map(|_| Slot::Pending));
        Some(Self {
            slots: Mutex::new(slots),
            ready: Condvar::new(),
            abandoned: AtomicBool::new(false),
        })
    }

    /// Settle slot `index` if it is still pending.
    fn settle(&self, index: usize, value: Slot) {
        let mut slots = lock(&self.slots);
        let Some(slot) = slots.get_mut(index) else {
            return;
        };
        if matches!(slot, Slot::Pending) {
            *slot = value;
            drop(slots);
            self.ready.notify_all();
        }
    }

    /// Wait for slot `index` to settle and take its reply, if it has one.
    fn take(&self, index: usize) -> Option<Reply> {
        let pending = |slots: &mut Vec<Slot>| matches!(slots.get(index), Some(Slot::Pending));
        let mut slots = lock(&self.slots);
        if pending(&mut slots) {
            drop(slots);
            let lent = workers::lend();
            slots = lock(&self.slots);
            slots = self
                .ready
                .wait_while(slots, pending)
                .unwrap_or_else(PoisonError::into_inner);
            // Workers settle under this lock, so wait for a core without it.
            drop(slots);
            drop(lent);
            slots = lock(&self.slots);
        }
        match std::mem::replace(slots.get_mut(index)?, Slot::Empty) {
            Slot::Planned(reply) => Some(reply),
            Slot::Pending | Slot::Empty => None,
        }
    }
}

/// A request's claim on its reply slot: settled with the worker's reply, or
/// empty when dropped unplanned.
struct Ticket {
    replies: Arc<Replies>,
    index: usize,
}

impl Ticket {
    fn abandoned(&self) -> bool {
        self.replies.abandoned.load(Ordering::Relaxed)
    }

    fn settle(self, reply: Reply) {
        self.replies.settle(self.index, Slot::Planned(reply));
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.replies.settle(self.index, Slot::Empty);
    }
}

struct Pool {
    queues: Arc<[Queue]>,
    call: u64,
}

thread_local! {
    static POOL: RefCell<Option<Pool>> = const { RefCell::new(None) };
}

/// Run `body` with a pool of workers on this thread when the stop can be
/// shared and the source is large enough.
pub(crate) fn with_pool<R>(
    stop: Option<SharedStop<'_>>,
    blocks: &[ParsedBlock],
    regroups: bool,
    body: impl FnOnce() -> R,
) -> R {
    let tokens = blocks.iter().map(|block| block.tokens.len()).sum::<usize>();
    let active = POOL.with(|pool| pool.borrow().is_some());
    // A route that may regroup its blocks starts the pool whatever its size,
    // for the boundary program's edges, whose number grows with the square of
    // its cuts, and the source-aligned floor's searches. The minimum covers the
    // pool's start-up, so once started, the pool plans the route's blocks ahead
    // too.
    let wanted = tokens >= workers::least_work(MIN_POOL_TOKENS) || regroups;
    let Some(shared) = stop.filter(|_| wanted && !active) else {
        return body();
    };
    let count = workers::workers_beside_caller(8);
    if count == 0 {
        return body();
    }
    run_pool(shared, count, body)
}

/// Run `body` with `count` workers that plan the requests it makes.
pub(super) fn run_pool<R>(shared: SharedStop<'_>, count: usize, body: impl FnOnce() -> R) -> R {
    let queues: Arc<[Queue]> = (0..count.max(1)).map(|_| Queue::default()).collect();
    // The scope ends by waiting for the workers, on a lent core.
    let mut lent = None;
    let result = std::thread::scope(|scope| {
        for queue in queues.iter() {
            scope.spawn(move || work(queue, shared));
        }
        // Detach the pool, then close its queues, even on unwinding.
        struct Detach;
        impl Drop for Detach {
            fn drop(&mut self) {
                POOL.with(|pool| pool.borrow_mut().take());
            }
        }
        let _closing = Closing(&queues);
        POOL.with(|pool| {
            *pool.borrow_mut() = Some(Pool {
                queues: Arc::clone(&queues),
                call: 0,
            });
        });
        let _detach = Detach;
        let result = body();
        lent = Some(workers::lend());
        result
    });
    drop(lent);
    result
}

/// Counts a plan request out of its queue's outstanding requests when dropped.
struct Finished<'a>(&'a AtomicUsize);

impl Drop for Finished<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn work(queue: &Queue, shared: SharedStop<'_>) {
    // A worker that unwinds settles its queue's pending requests on the way.
    let _closing = Closing(std::slice::from_ref(queue));
    let mut stop = shared.stop();
    let mut plan_cache = CanonicalPlanCache::new();
    let mut call = u64::MAX;
    while let Some(request) = queue.next() {
        let request = match request {
            Request::Plan(request) => request,
            Request::Batch(batch) => {
                let _core = workers::core();
                batch.run();
                continue;
            }
        };
        let _finished = Finished(&queue.outstanding);
        let _core = workers::core();
        // A dropped speculation's requests settle empty unplanned.
        if request.ticket.abandoned() {
            continue;
        }
        // One cache per planning call, as the caller keeps.
        if request.call != call {
            plan_cache = CanonicalPlanCache::new();
            call = request.call;
        }
        clear_alignment_sensitive();
        if let Job::Edge = request.job {
            // As the program prices a range edge.
            let reusable = plan_cache
                .lookup_reusable(&request.block, &request.options)
                .unwrap_or_else(|| {
                    plan_reusable_block(&request.block, &request.options, &mut stop)
                });
            request.ticket.settle(Reply {
                plans: Vec::new(),
                reusable: Some(reusable),
                packed: None,
                value: None,
                sensitive: false,
                stopped: stop.reached(),
            });
            continue;
        }
        let plans = match request.job {
            Job::Floor { compose, extended } => vec![super::floor_block_plan(
                &request.block,
                request.alignment,
                &request.options,
                compose,
                extended,
                &mut plan_cache,
            )],
            Job::Source {
                integrated_compact_proven,
            } => super::sequential_walk::plan_source_full(
                &request.block,
                request.alignment,
                &request.options,
                integrated_compact_proven,
                &mut plan_cache,
                &mut stop,
            ),
            Job::Edge => Vec::new(),
        };
        request.ticket.settle(Reply {
            plans,
            reusable: None,
            packed: None,
            value: None,
            sensitive: alignment_sensitive(),
            stopped: stop.reached(),
        });
    }
}

/// Start a planning call: later requests use fresh worker caches.
pub(super) fn begin_call() {
    POOL.with(|pool| {
        if let Some(pool) = pool.borrow_mut().as_mut() {
            pool.call = pool.call.wrapping_add(1);
        }
    });
}

/// Workers' plans for `blocks`, requested now and taken in order. Dropping it
/// abandons the requests no worker has started.
pub(super) struct Speculation {
    replies: Arc<Replies>,
    alignments: Vec<u8>,
}

impl Drop for Speculation {
    fn drop(&mut self) {
        self.replies.abandoned.store(true, Ordering::Relaxed);
    }
}

/// Ask the pool, if any, to plan every block for `job`, each at the alignment
/// the blocks' original bits give it.
pub(super) fn speculate(
    blocks: &[ParsedBlock],
    start_alignment: u8,
    options: &Options,
    job: Job,
) -> Option<Speculation> {
    POOL.with(|pool| {
        let pool = pool.borrow();
        let pool = pool.as_ref()?;
        let mut speculation = Speculation {
            replies: Arc::new(Replies::new(blocks.len())?),
            alignments: Vec::new(),
        };
        speculation
            .alignments
            .try_reserve_exact(blocks.len())
            .ok()?;
        let mut bits = 0_u64;
        for (index, block) in blocks.iter().enumerate() {
            let alignment = alignment_after(start_alignment, bits);
            speculation.alignments.push(alignment);
            bits = bits.checked_add(block.original.map_or(0, |original| original.len))?;
            let queue = &pool.queues[affinity(block) % pool.queues.len()];
            let request = Request::Plan(PlanRequest {
                block: block.clone(),
                alignment,
                options: options.clone(),
                job,
                call: pool.call,
                ticket: Ticket {
                    replies: Arc::clone(&speculation.replies),
                    index,
                },
            });
            if !queue.push(request) {
                return None;
            }
        }
        Some(speculation)
    })
}

/// Whether this thread has a pool.
pub(super) fn active() -> bool {
    POOL.with(|pool| pool.borrow().is_some())
}

/// A range edge's price, asked of the pool's worker for the range's content.
/// Dropping it before it is taken lets the worker skip it.
pub(super) struct PricedEdge {
    replies: Arc<Replies>,
}

impl Drop for PricedEdge {
    fn drop(&mut self) {
        self.replies.abandoned.store(true, Ordering::Relaxed);
    }
}

impl PricedEdge {
    /// The worker's price, waiting for it; `None` when the stop cut it short
    /// or no worker priced it.
    pub(super) fn take(&self) -> Option<ReusableBlockPlan> {
        let reply = self.replies.take(0)?;
        if reply.stopped {
            return None;
        }
        reply.reusable
    }
}

/// The worker with the fewest outstanding plan requests, counting from the one
/// `affinity` selects, which wins a tie. Content affinity alone left half the
/// workers idle while the boundary program waited for an edge queued behind
/// others, and the program stores each price it takes on its own thread, so an
/// edge gains little from its worker's stores.
fn least_loaded(queues: &[Queue], affinity: usize) -> usize {
    let count = queues.len().max(1);
    let home = affinity % count;
    (0..count)
        .map(|offset| (home + offset) % count)
        .min_by_key(|&index| {
            queues.get(index).map_or(usize::MAX, |queue| {
                queue.outstanding.load(Ordering::Relaxed)
            })
        })
        .unwrap_or(0)
}

/// Ask the pool, if any, to price the range edge `range` on its least-loaded
/// worker.
pub(super) fn price_edge(range: &ParsedBlock, options: &Options) -> Option<PricedEdge> {
    POOL.with(|pool| {
        let pool = pool.borrow();
        let pool = pool.as_ref()?;
        let replies = Arc::new(Replies::new(1)?);
        let queue = &pool.queues[least_loaded(&pool.queues, affinity(range))];
        let request = Request::Plan(PlanRequest {
            block: range.clone(),
            alignment: 0,
            options: options.clone(),
            job: Job::Edge,
            call: pool.call,
            ticket: Ticket {
                replies: Arc::clone(&replies),
                index: 0,
            },
        });
        queue.push(request).then_some(PricedEdge { replies })
    })
}

/// What a batch's search finds.
pub(super) enum Found {
    /// A block's searched plan.
    Plan(PlannedBlock),
    /// A range's reusable plan, packed for the asking thread's store.
    Range(ReusableBlockPlan, Option<PackedBlockPlan>),
    /// Any other result, for [`Searched::take_value`].
    Value(Box<dyn Any + Send>),
}

/// A search a batch runs: deterministic and deadline-independent, so any
/// thread may run it.
pub(super) type Search = Box<dyn FnOnce() -> Option<Found> + Send>;

/// Searches that every worker, and the thread that asked for them, take from
/// in order until none is left.
pub(super) struct Batch {
    searches: Vec<Mutex<Option<Search>>>,
    /// The first search not yet taken.
    next: AtomicUsize,
    replies: Arc<Replies>,
}

impl Batch {
    /// Take searches and settle their slots until none is left or the batch
    /// is abandoned.
    fn run(&self) {
        while !self.replies.abandoned.load(Ordering::Relaxed) {
            let index = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(search) = self.searches.get(index) else {
                return;
            };
            // Settles empty if the search is gone or unwinds.
            let ticket = Ticket {
                replies: Arc::clone(&self.replies),
                index,
            };
            let Some(search) = lock(search).take() else {
                continue;
            };
            let mut reply = Reply {
                plans: Vec::new(),
                reusable: None,
                packed: None,
                value: None,
                sensitive: false,
                stopped: false,
            };
            match search() {
                Some(Found::Plan(plan)) => reply.plans.push(plan),
                Some(Found::Range(plan, packed)) => {
                    reply.reusable = Some(plan);
                    reply.packed = packed.map(Box::new);
                }
                Some(Found::Value(value)) => reply.value = Some(value),
                None => {}
            }
            ticket.settle(reply);
        }
    }
}

impl Drop for Batch {
    /// Settle the searches no thread took, so that no one waits on them.
    fn drop(&mut self) {
        for index in *self.next.get_mut()..self.searches.len() {
            self.replies.settle(index, Slot::Empty);
        }
    }
}

/// A batch's results, by search. Dropping it lets the threads still taking
/// from it stop.
pub(super) struct Searched {
    replies: Arc<Replies>,
}

impl Drop for Searched {
    fn drop(&mut self) {
        self.replies.abandoned.store(true, Ordering::Relaxed);
    }
}

impl Searched {
    /// Search `index`'s plan, waiting for it, if it found one; `None` when no
    /// thread ran it.
    pub(super) fn take(&self, index: usize) -> Option<Option<PlannedBlock>> {
        self.replies
            .take(index)
            .map(|reply| reply.plans.into_iter().next())
    }

    /// Search `index`'s range price, waiting for it; `None` when no thread
    /// priced it.
    pub(super) fn take_range(
        &self,
        index: usize,
    ) -> Option<(ReusableBlockPlan, Option<PackedBlockPlan>)> {
        let reply = self.replies.take(index)?;
        Some((reply.reusable?, reply.packed.map(|packed| *packed)))
    }

    /// Search `index`'s value, waiting for it; `None` when no thread found
    /// one of type `T`.
    pub(super) fn take_value<T: Any>(&self, index: usize) -> Option<T> {
        let value = self.replies.take(index)?.value?;
        value.downcast::<T>().ok().map(|value| *value)
    }
}

/// A batch asked of the pool that this thread has not joined yet. Dropping it
/// lets the workers stop taking from it.
pub(super) struct Started {
    batch: Arc<Batch>,
    searched: Searched,
}

impl Started {
    /// Take the batch's remaining searches with the workers, then its results.
    pub(super) fn join(self) -> Searched {
        self.batch.run();
        self.searched
    }
}

/// Run `searches` on the pool, if any, ahead of its queued requests, with this
/// thread taking from them too.
pub(super) fn run_batch(searches: Vec<Search>) -> Option<Searched> {
    start_batch(searches).map(Started::join)
}

/// Ask the pool, if any, to run `searches` ahead of its queued requests, for
/// this thread to join later.
pub(super) fn start_batch(searches: Vec<Search>) -> Option<Started> {
    let queues = POOL.with(|pool| pool.borrow().as_ref().map(|pool| Arc::clone(&pool.queues)))?;
    let replies = Arc::new(Replies::new(searches.len())?);
    let mut slots = Vec::new();
    slots.try_reserve_exact(searches.len()).ok()?;
    slots.extend(searches.into_iter().map(|search| Mutex::new(Some(search))));
    let batch = Arc::new(Batch {
        searches: slots,
        next: AtomicUsize::new(0),
        replies: Arc::clone(&replies),
    });
    for queue in queues.iter() {
        queue.push_at(Request::Batch(Arc::clone(&batch)), true);
    }
    Some(Started {
        batch,
        searched: Searched { replies },
    })
}

/// The worker a block goes to, from its content, so that the same block in a
/// later round goes to the same worker.
fn affinity(block: &ParsedBlock) -> usize {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for value in [block.tokens.len() as u64, block.plain.len() as u64]
        .into_iter()
        .chain(
            block
                .literal_frequencies
                .iter()
                .map(|&count| u64::from(count)),
        )
        .chain(
            block
                .distance_frequencies
                .iter()
                .map(|&count| u64::from(count)),
        )
    {
        hash ^= value;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash ^ (hash >> 32)) as usize
}

impl Speculation {
    /// The worker's plans for block `index` if usable at `alignment`, waiting
    /// for them, and whether they were made at another alignment.
    pub(super) fn take(&self, index: usize, alignment: u8) -> Option<(Vec<PlannedBlock>, bool)> {
        let moved = *self.alignments.get(index)? != alignment;
        let reply = self.replies.take(index)?;
        (!reply.stopped && (!moved || !reply.sensitive)).then_some((reply.plans, moved))
    }
}

/// `compute`'s plans for block `index`, or the worker's when usable. When
/// verifying, every kept plan is compared with `compute`'s.
pub(super) fn speculated_or(
    speculation: Option<&mut Speculation>,
    index: Option<usize>,
    alignment: u8,
    compute: impl FnOnce() -> Vec<PlannedBlock>,
) -> Vec<PlannedBlock> {
    let Some((index, (plans, moved))) = speculation.zip(index).and_then(|(speculation, index)| {
        speculation.take(index, alignment).map(|kept| (index, kept))
    }) else {
        return compute();
    };
    if workers::VERIFY {
        let expected = compute();
        if !crate::deflate::block::same_plans(&expected, &plans) {
            workers::mismatch(format_args!(
                "block {index}, alignment {alignment}, moved {moved}"
            ));
        }
    }
    plans
}

#[cfg(test)]
mod tests;
