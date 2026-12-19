// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Streams that an optimization of the current file returned unchanged.
//!
//! Default is deterministic for a stream whose search ended before its soft
//! deadline: the same bytes, floor policy and options give the same result. A
//! later Default pass over the same file, a `--repeat` run or one of M16's file
//! passes, can therefore copy a stream that an earlier one returned unchanged
//! instead of optimizing it again. APNG frames and archive members settle at
//! different times, so in a later pass many of them already have.
//!
//! Max's results depend on the time they get, so Max keeps a record only under
//! `--repeat`, whose runs each give every stream the same share of the same
//! allowance. A Max call that returns a stream unchanged records the hard stop
//! it had, and a later run copies the stream for a call with no more time than
//! that: the search it would repeat. The first run copies nothing, so it is
//! one Max run.
//!
//! A call that can run Default on a file more than once (`--repeat`, or Max
//! with M16) installs one [`SettledStreams`] for the calling thread with
//! [`with_settled_streams`], and the containers hand it to their member and
//! frame workers. Default runs use it under Default's own floor policies,
//! M16's stream-level runs included. The stream optimizer checks it after
//! parsing, keyed on the stream's own bytes, so a stream matches however it is
//! reached.
//!
//! The same record keeps Max's split refinements that ran to their end
//! ([`SettledStreams::split_refinements`]). Max's walks refine the same source
//! blocks again, in other routes of a pass and in later passes and runs, and a
//! completed refinement's result depends only on its block, cut, alignment and
//! strictness. Max's route threads inherit the record for it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::checksum::{adler32_update, crc32_update};
use crate::Options;

use super::{DefaultFloor, TerminalSearchMemo};

/// The settled streams of one file, shared by its passes and their workers.
#[derive(Default)]
pub(crate) struct SettledStreams {
    /// Each settled stream, with the latest hard stop of a Max call that
    /// returned it unchanged; a Default stream's is unused.
    streams: Mutex<HashMap<SettledKey, Duration>>,
    /// Whether Max calls record the streams they return unchanged
    /// (`--repeat`).
    records_max: bool,
    /// Whether Max calls copy them: from the second `--repeat` run on.
    copies_max: AtomicBool,
    /// Max's split refinements that ran to their end, with their bits.
    split_refinements: TerminalSearchMemo,
    /// Default fixed points (M16) running beside Max's first pass, one per
    /// stream with a Default run of its own.
    beside_fixed_points: Mutex<Vec<BesideFixedPoint>>,
    /// The finished fixed points that a last Default pass puts in place of
    /// their streams.
    final_streams: Mutex<Vec<FinalStream>>,
    /// The running Max file's timeout, after which no Default re-plan (M16)
    /// starts, and the instant half of M16's reserve before it, which leaves
    /// the Default passes over Max's result one Default pass's time.
    default_replans_end: Mutex<Option<(std::time::Instant, std::time::Instant)>>,
}

/// A stream's decoded content and the strictness its encodings keep, which
/// every encoding of it shares, pass after pass.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StreamContent {
    pub(crate) decoded_size: u64,
    pub(crate) crc32: u32,
    pub(crate) adler32: u32,
    pub(crate) strict: bool,
}

/// A thread running a stream's Default fixed point (M16): the stream's bytes
/// and meaningful bits when the fixed point is strictly smaller than its
/// start.
pub(crate) type FixedPointRun = JoinHandle<Option<(Vec<u8>, u64)>>;

/// Default's fixed point (M16) from Max's Default endpoint of one stream,
/// running on its own thread beside Max's search, with the size of the stream
/// Max's own search ended with, in bytes and meaningful bits.
pub(crate) struct BesideFixedPoint {
    pub(crate) content: StreamContent,
    pub(crate) max_size: (usize, u64),
    pub(crate) run: FixedPointRun,
}

/// A finished fixed point: the stream's bytes and meaningful bits.
struct FinalStream {
    content: StreamContent,
    data: Vec<u8>,
    bits: u64,
}

/// Whether `size` is strictly smaller than `than`, by bytes, then meaningful
/// bits.
fn strictly_smaller(size: (usize, u64), than: (usize, u64)) -> bool {
    size.0 < than.0 || (size.0 == than.0 && size.1 < than.1)
}

/// What decides a stream's result: its bytes, by length and two checksums,
/// the mode, its floor policy, its decoded limit and the options that shape
/// the output. A checksum collision could only copy a stream that would have
/// improved; the copy is still the valid source.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SettledKey {
    exhaustive: bool,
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
        (!options.exhaustive && default_policy)
            .then(|| Self::new(input, options, decoded_limit, policy))
    }

    /// The key of `input` for a Max call under any policy.
    pub(crate) fn for_max_stream(
        input: &[u8],
        options: &Options,
        decoded_limit: u64,
        policy: DefaultFloor,
    ) -> Self {
        Self::new(input, options, decoded_limit, policy)
    }

    fn new(input: &[u8], options: &Options, decoded_limit: u64, policy: DefaultFloor) -> Self {
        Self {
            exhaustive: options.exhaustive,
            policy,
            decoded_limit,
            strict: options.strict,
            strip_metadata: options.strip_metadata,
            length: input.len(),
            crc32: crc32_update(0, input),
            adler32: adler32_update(1, input),
        }
    }
}

impl SettledStreams {
    /// A record whose Max calls also record what they return unchanged
    /// (`--repeat`), when `records_max`.
    pub(crate) fn new(records_max: bool) -> Self {
        Self {
            records_max,
            ..Self::default()
        }
    }

    /// Max's split refinements that ran to their end in this file.
    pub(crate) fn split_refinements(&self) -> &TerminalSearchMemo {
        &self.split_refinements
    }

    /// Whether Max calls keep a record.
    pub(crate) fn keeps_max_streams(&self) -> bool {
        self.records_max
    }

    /// Note the running Max file's timeout, the instant after which no
    /// Default re-plan (M16) and no final close of a kept candidate (M14)
    /// starts, with M16's `reserve` before it.
    pub(crate) fn set_default_replans_end(&self, end: std::time::Instant, reserve: Duration) {
        if let Ok(mut replans_end) = self.default_replans_end.lock() {
            *replans_end = Some((end, end.checked_sub(reserve / 2).unwrap_or(end)));
        }
    }

    /// Whether that instant has passed.
    pub(crate) fn default_replans_ended(&self) -> bool {
        self.default_replans_end
            .lock()
            .is_ok_and(|end| end.is_some_and(|(end, _)| std::time::Instant::now() >= end))
    }

    /// Whether a Default re-plan of a runner-up (M16) may start: while more
    /// than half of the reserve is left before the file's timeout.
    pub(crate) fn runner_up_replans_open(&self) -> bool {
        self.default_replans_end
            .lock()
            .is_ok_and(|end| end.is_some_and(|(_, end)| std::time::Instant::now() < end))
    }

    /// From now on, Max calls copy what earlier runs recorded.
    pub(crate) fn copy_max_streams(&self) {
        self.copies_max.store(self.records_max, Ordering::Relaxed);
    }

    /// Whether to copy the stream of `key` for a call with `timeout`: a Default
    /// stream whatever its time, a Max stream in a later run whose call has no
    /// more time than the latest that returned it unchanged had to its hard
    /// stop.
    pub(crate) fn contains(&self, key: SettledKey, timeout: Duration) -> bool {
        if key.exhaustive && !self.copies_max.load(Ordering::Relaxed) {
            return false;
        }
        self.streams.lock().is_ok_and(|streams| {
            streams
                .get(&key)
                .is_some_and(|&hard_stop| !key.exhaustive || timeout <= hard_stop)
        })
    }

    /// Keep a fixed point running beside Max's first pass, for the run to
    /// collect after its passes.
    pub(crate) fn keep_beside_fixed_point(&self, fixed_point: BesideFixedPoint) {
        if let Ok(mut fixed_points) = self.beside_fixed_points.lock() {
            fixed_points.push(fixed_point);
        }
    }

    /// Wait for the fixed points running beside Max, and keep each that ended
    /// strictly smaller than the stream Max's search ended with as a final
    /// stream. Returns whether any is kept.
    pub(crate) fn finish_beside_fixed_points(&self) -> bool {
        let fixed_points = match self.beside_fixed_points.lock() {
            Ok(mut fixed_points) => std::mem::take(&mut *fixed_points),
            Err(_) => return false,
        };
        let mut kept = Vec::new();
        for fixed_point in fixed_points {
            let Ok(Some((data, bits))) = fixed_point.run.join() else {
                continue;
            };
            if strictly_smaller((data.len(), bits), fixed_point.max_size) {
                kept.push(FinalStream {
                    content: fixed_point.content,
                    data,
                    bits,
                });
            }
        }
        let any = !kept.is_empty();
        if let Ok(mut final_streams) = self.final_streams.lock() {
            *final_streams = kept;
        }
        any
    }

    /// The final stream for a stream of `content` that is `size` long, in bytes
    /// and meaningful bits, when it is strictly smaller.
    pub(crate) fn final_stream(
        &self,
        content: StreamContent,
        size: (usize, u64),
    ) -> Option<Vec<u8>> {
        let final_streams = self.final_streams.lock().ok()?;
        let stream = final_streams.iter().find(|stream| {
            stream.content == content && strictly_smaller((stream.data.len(), stream.bits), size)
        })?;
        let mut data = Vec::new();
        data.try_reserve_exact(stream.data.len()).ok()?;
        data.extend_from_slice(&stream.data);
        Some(data)
    }

    /// Drop the final streams once their pass has run.
    pub(crate) fn clear_final_streams(&self) {
        if let Ok(mut final_streams) = self.final_streams.lock() {
            final_streams.clear();
        }
    }

    /// Record the stream of `key` as returned unchanged by a call that had
    /// until `hard_stop`.
    pub(crate) fn insert(&self, key: SettledKey, hard_stop: Duration) {
        if let Ok(mut streams) = self.streams.lock() {
            let recorded = streams.entry(key).or_insert(hard_stop);
            *recorded = (*recorded).max(hard_stop);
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
/// then run their own Default fixed point on a thread of its own, beside
/// Max's search, from when their Default endpoints are final, rather than
/// after Max's deadline. Only streams with a Default run of their own compute
/// one, and they run on the calling thread.
pub(crate) fn with_default_fixed_point_beside<T>(operation: impl FnOnce() -> T) -> T {
    let previous = FIXED_POINT_BESIDE.with(|beside| beside.replace(true));
    let _guard = FixedPointBesideGuard(previous);
    operation()
}

/// Whether Default reruns this thread's file beside Max, so that its streams'
/// Default fixed points run beside Max's search too.
pub(crate) fn default_fixed_point_runs_beside() -> bool {
    FIXED_POINT_BESIDE.with(Cell::get)
}
