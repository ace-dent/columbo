// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Cooperative stopping shared by Deflate search planners: deadlines, grace
//! periods and route cancellation.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

const DEADLINE_TIMED_OUT: u8 = 1;
const DEADLINE_ROUTES_CANCELED: u8 = 2;
pub(crate) const TIMEOUT_GRACE_DIVISOR: u32 = 10;
pub(crate) const TIMEOUT_GRACE_BASE: Duration = Duration::from_secs(1);
const INITIAL_BOUNDED_PHASE_NUMERATOR: u32 = 4;
const INITIAL_BOUNDED_PHASE_DENOMINATOR: u32 = 5;

/// Grace period after the soft deadline.
pub(crate) fn timeout_grace(duration: Duration) -> Duration {
    if duration.is_zero() {
        return Duration::ZERO;
    }
    TIMEOUT_GRACE_BASE.saturating_add(duration / TIMEOUT_GRACE_DIVISOR)
}

pub(crate) fn initial_bounded_phase_share(remaining: Duration) -> Duration {
    remaining.saturating_mul(INITIAL_BOUNDED_PHASE_NUMERATOR) / INITIAL_BOUNDED_PHASE_DENOMINATOR
}

pub(crate) struct Deadline {
    pub(crate) started: Instant,
    pub(crate) duration: Duration,
    pub(crate) grace: Duration,
    /// Whether a route's search ends at the soft deadline, leaving the grace
    /// to finishing work; see [`Deadline::ending_searches_at_soft_deadline`].
    searches_end_at_soft_deadline: bool,
    /// Timeout and route-cancellation flags share one atomic, so a stop check
    /// is one load. They guard no other data, so relaxed ordering is enough.
    state: AtomicU8,
}

impl Deadline {
    pub(crate) fn with_grace(started: Instant, duration: Duration, grace: Duration) -> Self {
        Self {
            started,
            duration,
            grace,
            searches_end_at_soft_deadline: false,
            state: AtomicU8::new(0),
        }
    }

    /// This deadline with every route search under [`Self::hard_stop`] ending
    /// at the soft deadline. A planner search chains stages that each poll
    /// only their stop, so one in flight at the soft deadline would otherwise
    /// search through the whole grace. It returns its best complete result
    /// instead, and the grace is left to [`Self::finishing_stop`] work and to
    /// bounded finalization.
    pub(crate) fn ending_searches_at_soft_deadline(mut self) -> Self {
        self.searches_end_at_soft_deadline = true;
        self
    }

    pub(crate) fn remaining(&self) -> Duration {
        self.duration.saturating_sub(self.started.elapsed())
    }

    /// A deadline with this one's hard stop whose soft deadline is now, so
    /// work under it gets only linear finalization: no route can start.
    pub(crate) fn finalization_only(&self) -> Self {
        let hard_duration = self.duration.saturating_add(self.grace);
        let elapsed = self.started.elapsed().min(hard_duration);
        Self::with_grace(self.started, elapsed, hard_duration - elapsed)
    }

    // Deadline checks read the clock, so a call costs little, while an inlined
    // copy at each of their many call sites costs code size.
    #[inline(never)]
    pub(crate) fn can_start_route(&self) -> bool {
        if self.soft_expired() {
            return false;
        }
        self.state.load(Ordering::Relaxed) & DEADLINE_ROUTES_CANCELED == 0
    }

    #[inline(never)]
    pub(crate) fn soft_expired(&self) -> bool {
        if self.started.elapsed() < self.duration {
            return false;
        }
        self.state.fetch_or(DEADLINE_TIMED_OUT, Ordering::Relaxed);
        true
    }

    /// Hard stop for an active route finishing a candidate.
    #[inline(never)]
    pub(crate) fn expired(&self) -> bool {
        if self.state.load(Ordering::Relaxed) & DEADLINE_ROUTES_CANCELED != 0 {
            return true;
        }
        let hard_duration = self.duration.saturating_add(self.grace);
        if self.started.elapsed() < hard_duration {
            return false;
        }
        self.state.fetch_or(DEADLINE_TIMED_OUT, Ordering::Relaxed);
        true
    }

    #[inline(never)]
    pub(crate) fn route_should_stop(&self) -> bool {
        self.expired()
    }

    pub(crate) fn cancel_routes(&self) {
        // `fetch_or` keeps a timeout flag set concurrently by another thread.
        self.state
            .fetch_or(DEADLINE_ROUTES_CANCELED, Ordering::Relaxed);
    }

    pub(crate) fn was_triggered(&self) -> bool {
        self.soft_expired();
        self.state.load(Ordering::Relaxed) & DEADLINE_TIMED_OUT != 0
    }

    pub(crate) fn hard_stop(&self) -> SearchStop<'_> {
        SearchStop::Deadline {
            deadline: self,
            ends: StopEnds::Hard,
        }
    }

    /// Hard stop for work that completes a result already held, such as the
    /// Default floor inside Max: it keeps the grace even when this deadline
    /// ends its searches at the soft deadline.
    pub(crate) fn finishing_stop(&self) -> SearchStop<'_> {
        SearchStop::Deadline {
            deadline: self,
            ends: StopEnds::Finishing,
        }
    }

    pub(crate) fn bounded_stop(&self, stop_at_soft_deadline: bool) -> SearchStop<'_> {
        SearchStop::Deadline {
            deadline: self,
            ends: if stop_at_soft_deadline {
                StopEnds::Soft
            } else {
                StopEnds::Hard
            },
        }
    }
}

/// Cooperative stop boundary for one route phase. Reaching it does not mark
/// the file as timed out: the route passes its complete incumbent to the next
/// phase, which still starts if the soft deadline allows.
pub(crate) struct RouteWindow<'a> {
    deadline: &'a Deadline,
    stop_after: Option<Duration>,
}

impl<'a> RouteWindow<'a> {
    pub(crate) fn full(deadline: &'a Deadline) -> Self {
        Self {
            deadline,
            stop_after: None,
        }
    }

    /// Window that closes after 4/5 of the remaining time, leaving the rest
    /// for follow-up phases.
    pub(crate) fn reserving_follow_up(deadline: &'a Deadline) -> Self {
        let elapsed = deadline.started.elapsed();
        let initial_share = initial_bounded_phase_share(deadline.remaining());
        Self {
            deadline,
            stop_after: Some(elapsed.saturating_add(initial_share)),
        }
    }

    pub(crate) fn can_start_route(&self) -> bool {
        self.deadline.can_start_route()
            && self.stop_after.map_or(true, |stop_after| {
                self.deadline.started.elapsed() < stop_after
            })
    }

    pub(crate) fn stop(&self) -> SearchStop<'_> {
        SearchStop::Window {
            deadline: self.deadline,
            stop_after: self.stop_after,
        }
    }

    /// Hard stop that lets a dependent refinement, once started, run into the
    /// file's grace period.
    pub(crate) fn hard_stop(&self) -> SearchStop<'_> {
        self.deadline.hard_stop()
    }
}

/// Where a deadline stop ends the work that polls it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopEnds {
    /// At the hard stop, or at the soft deadline when the deadline ends its
    /// searches there.
    Hard,
    /// At the soft deadline.
    Soft,
    /// At the hard stop.
    Finishing,
}

/// A [`SearchStop`] that worker threads can rebuild: every stop but a
/// callback, whose closure stays on its own thread.
#[derive(Clone, Copy)]
pub(crate) enum SharedStop<'a> {
    Deadline(&'a Deadline, StopEnds),
    Window(&'a Deadline, Option<Duration>),
    Never,
    Always,
}

impl<'a> SharedStop<'a> {
    pub(crate) fn stop(self) -> SearchStop<'a> {
        match self {
            Self::Deadline(deadline, ends) => SearchStop::Deadline { deadline, ends },
            Self::Window(deadline, stop_after) => SearchStop::Window {
                deadline,
                stop_after,
            },
            Self::Never => SearchStop::Never,
            Self::Always => SearchStop::Always,
        }
    }
}

/// Stop policy passed through all planners: an enum rather than a generic
/// closure, so each planner is compiled once and deadline checks stay direct
/// calls.
pub(crate) enum SearchStop<'a> {
    Deadline {
        deadline: &'a Deadline,
        ends: StopEnds,
    },
    Window {
        deadline: &'a Deadline,
        stop_after: Option<Duration>,
    },
    Never,
    Always,
    /// A closure checked on this thread, and the stop it checks, if any, for
    /// workers to check without it.
    Callback(&'a mut dyn FnMut() -> bool, Option<SharedStop<'a>>),
}

impl<'a> SearchStop<'a> {
    pub(crate) fn never() -> Self {
        Self::Never
    }

    /// A description another thread can rebuild, unless the stop
    /// is a callback.
    pub(crate) fn share(&self) -> Option<SharedStop<'a>> {
        match self {
            Self::Deadline { deadline, ends } => Some(SharedStop::Deadline(deadline, *ends)),
            Self::Window {
                deadline,
                stop_after,
            } => Some(SharedStop::Window(deadline, *stop_after)),
            Self::Never => Some(SharedStop::Never),
            Self::Always => Some(SharedStop::Always),
            Self::Callback(_, shared) => *shared,
        }
    }

    pub(crate) fn always() -> Self {
        Self::Always
    }

    pub(crate) fn callback(callback: &'a mut dyn FnMut() -> bool) -> Self {
        Self::Callback(callback, None)
    }

    /// A callback that reports progress and stops when `shared` does: workers
    /// check `shared` without the reports.
    pub(crate) fn monitored(
        callback: &'a mut dyn FnMut() -> bool,
        shared: Option<SharedStop<'a>>,
    ) -> Self {
        Self::Callback(callback, shared)
    }

    /// Whether a started route may use its stream's grace period for one small,
    /// deterministic finalization step.
    ///
    /// Each raw optimizer call has its own grace, 1 second plus 10% of a nonzero
    /// timeout, except that ZIP members share the file's grace so that together
    /// their graces stay within it.
    pub(crate) fn permits_bounded_finalization(&self) -> bool {
        match self {
            Self::Deadline {
                deadline,
                ends: StopEnds::Hard | StopEnds::Finishing,
            } => {
                !deadline.grace.is_zero()
                    && deadline.state.load(Ordering::Relaxed) & DEADLINE_ROUTES_CANCELED == 0
            }
            Self::Always => true,
            Self::Deadline { .. } | Self::Window { .. } | Self::Never | Self::Callback(..) => false,
        }
    }

    /// Kept out of line like the deadline checks: a stop is polled at hundreds
    /// of call sites, and an inlined copy cost hundreds of bytes at each.
    #[inline(never)]
    pub(crate) fn reached(&mut self) -> bool {
        match self {
            Self::Deadline { deadline, ends } => match ends {
                StopEnds::Soft => deadline.soft_expired(),
                StopEnds::Hard if deadline.searches_end_at_soft_deadline => {
                    deadline.soft_expired() || deadline.expired()
                }
                StopEnds::Hard | StopEnds::Finishing => deadline.expired(),
            },
            Self::Window {
                deadline,
                stop_after,
            } => {
                stop_after.is_some_and(|stop_after| deadline.started.elapsed() >= stop_after)
                    || deadline.route_should_stop()
            }
            Self::Never => false,
            Self::Always => true,
            Self::Callback(callback, _) => callback(),
        }
    }

    /// Whether a search that tries one proposal after another may start the
    /// next: the stop is not reached and the soft deadline has not passed. A
    /// trial already running finishes under [`Self::reached`], so the grace
    /// period completes work and starts none.
    #[inline(never)]
    pub(crate) fn may_start_trial(&mut self) -> bool {
        if self.reached() {
            return false;
        }
        match self {
            Self::Deadline { deadline, .. } | Self::Window { deadline, .. } => {
                !deadline.soft_expired()
            }
            Self::Callback(_, Some(shared)) => shared.stop().may_start_trial(),
            Self::Never | Self::Always | Self::Callback(_, None) => true,
        }
    }
}

#[cfg(test)]
mod tests;
