// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::*;

#[test]
fn bounded_finalization_belongs_to_one_graced_hard_deadline() {
    let graced = Deadline::with_grace(
        Instant::now(),
        Duration::from_secs(1),
        Duration::from_secs(1),
    );
    assert!(graced.hard_stop().permits_bounded_finalization());
    assert!(!graced.bounded_stop(true).permits_bounded_finalization());
    assert!(!RouteWindow::full(&graced)
        .stop()
        .permits_bounded_finalization());

    let ungraced = Deadline::with_grace(Instant::now(), Duration::from_secs(1), Duration::ZERO);
    assert!(!ungraced.hard_stop().permits_bounded_finalization());

    graced.cancel_routes();
    assert!(!graced.hard_stop().permits_bounded_finalization());
    assert!(SearchStop::always().permits_bounded_finalization());
}

#[test]
fn finalization_only_keeps_the_hard_stop_and_starts_no_route() {
    let deadline = Deadline::with_grace(
        Instant::now(),
        Duration::from_secs(60),
        Duration::from_secs(7),
    );
    let finalization = deadline.finalization_only();
    assert!(deadline.can_start_route());
    assert!(!finalization.can_start_route());
    assert!(!finalization.expired());
    assert!(finalization.hard_stop().permits_bounded_finalization());
    assert_eq!(
        finalization.duration + finalization.grace,
        deadline.duration + deadline.grace
    );

    let spent = Deadline::with_grace(Instant::now(), Duration::ZERO, Duration::ZERO);
    assert!(spent.finalization_only().expired());
}

#[test]
fn a_monitored_callback_shares_the_stop_it_checks() {
    let spent = Deadline::with_grace(Instant::now(), Duration::ZERO, Duration::ZERO);
    let mut checks = 0;
    let mut check = || {
        checks += 1;
        true
    };
    assert!(SearchStop::callback(&mut check).share().is_none());

    let mut hard = spent.hard_stop();
    let shared = hard.share();
    let mut report = || {
        checks += 1;
        hard.reached()
    };
    let mut monitored = SearchStop::monitored(&mut report, shared);
    let worker = monitored.share().expect("workers check the deadline");
    assert!(worker.stop().reached());
    assert!(monitored.reached());
    assert_eq!(checks, 1, "only this thread's checks report");
}

#[test]
fn a_deadline_can_end_its_searches_at_the_soft_deadline_and_keep_the_grace_to_finish() {
    let spent = || Deadline::with_grace(Instant::now(), Duration::ZERO, Duration::from_secs(60));

    let plain = spent();
    assert!(!plain.hard_stop().reached());
    assert!(!plain.finishing_stop().reached());

    let cut = spent().ending_searches_at_soft_deadline();
    assert!(cut.hard_stop().reached());
    assert!(cut.bounded_stop(false).reached());
    assert!(!cut.finishing_stop().reached());
    assert!(cut.hard_stop().permits_bounded_finalization());
    assert!(cut.finishing_stop().permits_bounded_finalization());
    let worker = cut.hard_stop().share().expect("workers check the deadline");
    assert!(worker.stop().reached());
    let finishing = cut
        .finishing_stop()
        .share()
        .expect("workers check the deadline");
    assert!(!finishing.stop().reached());

    let open = Deadline::with_grace(
        Instant::now(),
        Duration::from_secs(60),
        Duration::from_secs(60),
    )
    .ending_searches_at_soft_deadline();
    assert!(!open.hard_stop().reached());
    open.cancel_routes();
    assert!(open.hard_stop().reached());
    assert!(open.finishing_stop().reached());
}
