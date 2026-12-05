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
