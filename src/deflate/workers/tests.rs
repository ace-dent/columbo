// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::*;

#[test]
fn a_pool_takes_only_the_cores_container_workers_leave() {
    assert_eq!(grant(8, 0, 8), 8);
    assert_eq!(grant(8, 6, 8), 2);
    assert_eq!(grant(3, 2, 8), 3, "never more than wanted");
    assert_eq!(grant(8, 8, 8), 0);
    assert_eq!(grant(8, 12, 8), 0, "more workers than cores");
}

#[test]
fn the_thread_limit_caps_a_count_only_when_set() {
    assert_eq!(capped(8, 0), 8, "no limit");
    assert_eq!(capped(8, 2), 2);
    assert_eq!(capped(2, 8), 2, "never more than the count");
    assert_eq!(capped(8, 1), 1);
}

#[test]
fn a_container_worker_is_counted_while_it_runs() {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let first = busy_in(&COUNT);
    let counted = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _running = busy_in(&COUNT);
                COUNT.load(Ordering::Relaxed)
            })
            .join()
            .expect("the worker ends")
    });
    assert_eq!(counted, 2);
    assert_eq!(
        COUNT.load(Ordering::Relaxed),
        1,
        "the ended worker is released"
    );
    drop(first);
    assert_eq!(COUNT.load(Ordering::Relaxed), 0);
}

#[test]
fn a_gate_never_lets_more_threads_hold_a_core_than_it_has() {
    const CORES: usize = 3;
    let gate = Gate::new();
    let (at_work, most, jobs) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..50 {
                    gate.take(|| CORES);
                    most.fetch_max(at_work.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::yield_now();
                    at_work.fetch_sub(1, Ordering::SeqCst);
                    gate.free();
                    jobs.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert!(most.into_inner() <= CORES);
    assert_eq!(jobs.into_inner(), 400, "every thread gets its turns");
    assert_eq!(*gate.held.lock().unwrap(), 0);
}

#[test]
fn a_waiting_container_worker_lets_a_job_run_whatever_the_limit() {
    // Two container workers at a limit of one, as in a ZIP Max race.
    let gate = Gate::new();
    let cores = || gate_cores(1, 2);
    gate.take_now();
    gate.take_now();
    std::thread::scope(|scope| {
        let job = scope.spawn(|| {
            gate.take(cores);
            gate.free();
        });
        // One lends its core while the other works on.
        gate.free();
        job.join().expect("the job runs");
        gate.take(cores);
    });
    assert_eq!(*gate.held.lock().unwrap(), 2);
}

#[test]
fn a_gate_hands_out_the_limit_or_a_core_per_container_worker() {
    assert_eq!(gate_cores(4, 0), 4);
    assert_eq!(gate_cores(4, 3), 4);
    assert_eq!(gate_cores(4, 8), 8, "two sets of members in a ZIP Max race");
}

#[test]
fn without_a_limit_no_thread_holds_or_lends_a_core() {
    let _busy = busy();
    assert!(!HOLDS_CORE.get());
    assert!(!lend().lent);
    assert!(!core().held);
}
