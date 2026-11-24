// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! The work and exact-price allowances that terminal searches share.

/// Work units and exact prices shared by one terminal pass's searches. Each
/// search's module gives its own allowances. With `EXHAUSTING`, an overspend
/// empties the work allowance, failing every later charge; otherwise it leaves
/// the budget as it was.
#[derive(Debug)]
pub(crate) struct WorkBudget<const EXHAUSTING: bool = false> {
    pub(crate) work_left: usize,
    pub(crate) prices_left: usize,
}

/// A [`WorkBudget`] that an overspend empties.
pub(crate) type ExhaustingBudget = WorkBudget<true>;

impl WorkBudget {
    pub(crate) const fn new(work_left: usize, prices_left: usize) -> Self {
        Self {
            work_left,
            prices_left,
        }
    }
}

impl ExhaustingBudget {
    pub(crate) const fn exhausting(work_left: usize, prices_left: usize) -> Self {
        Self {
            work_left,
            prices_left,
        }
    }
}

impl<const EXHAUSTING: bool> WorkBudget<EXHAUSTING> {
    /// Charge `work`, or return `None` when less remains.
    pub(crate) fn spend(&mut self, work: usize) -> Option<()> {
        match self.work_left.checked_sub(work) {
            Some(left) => {
                self.work_left = left;
                Some(())
            }
            None => {
                if EXHAUSTING {
                    self.work_left = 0;
                }
                None
            }
        }
    }
}
