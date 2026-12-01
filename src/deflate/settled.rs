// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Streams that a Default optimization of the current file returned unchanged.
//!
//! Default is deterministic for a stream whose search ended before its soft
//! deadline: the same bytes, floor policy and options give the same result. A
//! later Default pass over the same file, a `--repeat` run or one of M16's file
//! passes, can therefore copy a stream that an earlier one returned unchanged
//! instead of optimizing it again. APNG frames and archive members settle at
//! different times, so in a later pass many of them already have.
//!
//! A call that can run Default on a file more than once (`--repeat`, or Max
//! with M16) installs one [`SettledStreams`] for the calling thread with
//! [`with_settled_streams`], and the containers hand it to their member and
//! frame workers. Only Default runs under Default's own floor policies use it,
//! M16's stream-level runs included: Max's results depend on the time they
//! get. The stream optimizer checks it after parsing, keyed on the stream's
//! own bytes, so a stream matches however it is reached.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::checksum::{adler32_update, crc32_update};
use crate::Options;

use super::DefaultFloor;

/// The settled streams of one file, shared by its Default passes and their
/// workers.
#[derive(Default)]
pub(crate) struct SettledStreams {
    keys: Mutex<HashSet<SettledKey>>,
}

/// What decides a stream's Default result: its bytes, by length and two
/// checksums, its floor policy, its decoded limit and the options that shape
/// the output. A checksum collision could only copy a stream that would have
/// improved; the copy is still the valid source.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SettledKey {
    policy: DefaultFloor,
    decoded_limit: u64,
    strict: bool,
    strip_metadata: bool,
    length: usize,
    crc32: u32,
    adler32: u32,
}

impl SettledKey {
    /// The key of `input` under Default's own floor policies; `None` in Max,
    /// or under a policy that only Max's branches use.
    pub(crate) fn for_stream(
        input: &[u8],
        options: &Options,
        decoded_limit: u64,
        policy: DefaultFloor,
    ) -> Option<Self> {
        let default_policy = matches!(
            policy,
            DefaultFloor::Complete
                | DefaultFloor::CompleteThenBounded
                | DefaultFloor::Shared
                | DefaultFloor::ApngDefault
        );
        (!options.exhaustive && default_policy).then(|| Self {
            policy,
            decoded_limit,
            strict: options.strict,
            strip_metadata: options.strip_metadata,
            length: input.len(),
            crc32: crc32_update(0, input),
            adler32: adler32_update(1, input),
        })
    }
}

impl SettledStreams {
    pub(crate) fn contains(&self, key: SettledKey) -> bool {
        self.keys.lock().is_ok_and(|keys| keys.contains(&key))
    }

    pub(crate) fn insert(&self, key: SettledKey) {
        if let Ok(mut keys) = self.keys.lock() {
            keys.insert(key);
        }
    }
}

thread_local! {
    static SETTLED_STREAMS: RefCell<Option<Arc<SettledStreams>>> = const { RefCell::new(None) };
}

struct SettledStreamsGuard(Option<Arc<SettledStreams>>);

impl Drop for SettledStreamsGuard {
    fn drop(&mut self) {
        SETTLED_STREAMS.with(|settled| {
            settled.replace(self.0.take());
        });
    }
}

/// Run `operation` with `settled` as this thread's settled streams.
pub(crate) fn with_settled_streams<T>(
    settled: Option<Arc<SettledStreams>>,
    operation: impl FnOnce() -> T,
) -> T {
    let previous = SETTLED_STREAMS.with(|current| current.replace(settled));
    let _guard = SettledStreamsGuard(previous);
    operation()
}

/// This thread's settled streams, for handing to worker threads.
pub(crate) fn current_settled_streams() -> Option<Arc<SettledStreams>> {
    SETTLED_STREAMS.with(|settled| settled.borrow().clone())
}

thread_local! {
    static FIXED_POINT_BESIDE: Cell<bool> = const { Cell::new(false) };
}

struct FixedPointBesideGuard(bool);

impl Drop for FixedPointBesideGuard {
    fn drop(&mut self) {
        FIXED_POINT_BESIDE.with(|beside| beside.set(self.0));
    }
}

/// Run `operation`, a Max pass from the file's source, while Default reruns
/// the whole file on another thread (M16): the streams this thread optimizes
/// then leave their Default fixed point to that rerun. Only streams with a
/// Default run of their own compute one, and they run on the calling thread.
pub(crate) fn with_default_fixed_point_beside<T>(operation: impl FnOnce() -> T) -> T {
    let previous = FIXED_POINT_BESIDE.with(|beside| beside.replace(true));
    let _guard = FixedPointBesideGuard(previous);
    operation()
}

/// Whether Default's fixed point of this thread's file runs beside Max.
pub(crate) fn default_fixed_point_runs_beside() -> bool {
    FIXED_POINT_BESIDE.with(Cell::get)
}
