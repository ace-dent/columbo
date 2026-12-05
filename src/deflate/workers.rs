// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Worker threads for the steps of a planning call that would otherwise run in
//! order, and the cores they may take.
//!
//! A step runs its independent pieces on scoped workers ([`on_workers`]) or on
//! the Normal route's pool, and keeps a worker's result only where the
//! in-order work would make the same one, so output never depends on the
//! workers. A step starts workers only for enough work to repay their start
//! ([`most_workers`], [`least_work`]).
//!
//! A ZIP or GZIP member worker and a PNG image worker count themselves for as
//! long as they run ([`busy`]); a pool started inside them takes no more
//! workers than the cores they leave ([`workers`]). `--threads` caps the cores
//! counted ([`limit_cores`]) and the container workers ([`within_limit`]). Max's routes, Default's
//! rerun and fixed point beside Max, and the pools' own workers are not
//! counted: on one stream they keep few cores busy, and counting them, or
//! holding a pool's cores while its workers waited, slowed the Default work
//! that ends a Max run and the large members of an archive.
//!
//! Unit tests and builds with the `verify-parallel` feature ([`VERIFY`]) take
//! every step to workers whatever its size and repeat the in-order work for
//! each worker result kept. A difference panics under test, and is reported on
//! standard error in a feature build, which also notes each result checked so
//! that a corpus run can count them.

use std::marker::PhantomData;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::stop::SearchStop;

/// Whether every step takes its work to workers whatever its size, and each
/// worker result kept is checked against the in-order work.
pub(crate) const VERIFY: bool = cfg!(any(test, feature = "verify-parallel"));

/// The most workers a step starts.
const MOST_WORKERS: usize = 8;

/// Container workers at work.
static BUSY: AtomicUsize = AtomicUsize::new(0);

/// The most cores this process uses, from `--threads`; zero for all.
static CORE_LIMIT: AtomicUsize = AtomicUsize::new(0);

/// Use at most `limit` cores for the rest of the process (`--threads`).
pub(crate) fn limit_cores(limit: NonZeroUsize) {
    CORE_LIMIT.store(limit.get(), Ordering::Relaxed);
}

/// `count`, at most the `--threads` limit: the container workers that start
/// their own count whatever the cores.
pub(crate) fn within_limit(count: usize) -> usize {
    capped(count, CORE_LIMIT.load(Ordering::Relaxed))
}

/// `count`, at most `limit` unless it is zero.
fn capped(count: usize, limit: usize) -> usize {
    if limit == 0 {
        count
    } else {
        count.min(limit)
    }
}

/// A container worker counted at work until dropped.
#[must_use]
pub(crate) struct Busy {
    counter: &'static AtomicUsize,
    _thread: PhantomData<*const ()>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Count this container worker at work until the guard drops.
pub(crate) fn busy() -> Busy {
    busy_in(&BUSY)
}

/// [`busy`] against `counter`.
fn busy_in(counter: &'static AtomicUsize) -> Busy {
    counter.fetch_add(1, Ordering::Relaxed);
    Busy {
        counter,
        _thread: PhantomData,
    }
}

/// Up to `wanted` workers for a pool: no more than the cores the container
/// workers at work leave. Tests run beside each other in one process and would
/// limit each other's pools, so under test a pool takes all it wants; this
/// module's tests check the limit directly.
pub(crate) fn workers(wanted: usize) -> usize {
    if cfg!(test) {
        return wanted;
    }
    grant(wanted, BUSY.load(Ordering::Relaxed), cores())
}

/// The cores this process may use: the system's, at most the `--threads`
/// limit.
pub(crate) fn cores() -> usize {
    within_limit(std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// The workers granted for `wanted` with `busy` container workers at work.
fn grant(wanted: usize, busy: usize, cores: usize) -> usize {
    wanted.min(cores.saturating_sub(busy))
}

/// `work`, the least a step takes to workers; none when verifying.
pub(crate) const fn least_work(work: usize) -> usize {
    if VERIFY {
        0
    } else {
        work
    }
}

/// At most eight workers, one per `per_worker` of `work`; eight when
/// verifying.
pub(crate) fn most_workers(work: usize, per_worker: usize) -> usize {
    work.checked_div(least_work(per_worker))
        .map_or(MOST_WORKERS, |workers| workers.min(MOST_WORKERS))
}

/// Run `job` for each index below `count` on up to `most_workers` scoped
/// workers, each with its own copy of the stop. Empty when the stop cannot be
/// shared or fewer than two workers are granted, as the caller waits and one
/// worker would only do its work again; a job's `None` leaves its result to
/// the caller.
pub(crate) fn on_workers<T: Send>(
    count: usize,
    most_workers: usize,
    stop: &SearchStop<'_>,
    job: impl Fn(usize, &mut SearchStop<'_>) -> Option<T> + Sync,
) -> Vec<Option<T>> {
    let Some(shared) = stop.share() else {
        return Vec::new();
    };
    let workers = workers(cores().min(count).min(most_workers));
    if workers < 2 {
        return Vec::new();
    }
    let results: Vec<Mutex<Option<T>>> = (0..count).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (results, next, job) = (&results, &next, &job);
            scope.spawn(move || {
                let mut stop = shared.stop();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= count {
                        break;
                    }
                    let result = job(index, &mut stop);
                    if let Ok(mut slot) = results[index].lock() {
                        *slot = result;
                    }
                }
            });
        }
    });
    results
        .into_iter()
        .map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

/// Report a worker result that differs from the in-order work at `at`.
#[cold]
pub(crate) fn mismatch(at: std::fmt::Arguments<'_>) {
    if cfg!(test) {
        panic!("parallel mismatch at {at}");
    }
    eprintln!("parallel mismatch at {at}");
}

/// Note `what` happened to a worker result in a `verify-parallel` build.
pub(crate) fn note(what: std::fmt::Arguments<'_>) {
    if cfg!(feature = "verify-parallel") {
        eprintln!("parallel {what}");
    }
}

#[cfg(test)]
mod tests;
