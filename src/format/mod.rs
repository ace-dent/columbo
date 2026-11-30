// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Format detection, shared resource limits, and container-specific rewriting.

mod deadline;
mod gzip;
mod png;
mod zip;
mod zlib;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Instant;

use deadline::{scale_duration, SearchDeadline};

use crate::deflate::{with_settled_streams, SettledStreams};
use crate::{Error, ErrorKind, Format, Optimization, Options, Result};

/// Allocate a vector fallibly, so a capacity taken from untrusted input yields
/// a wrapper error instead of an allocation panic or abort. `what` names the
/// buffer in the error (see [`Error::allocation`]), as in the helpers below.
pub(super) fn try_vec_with_capacity<T>(capacity: usize, what: &'static str) -> Result<Vec<T>> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| Error::allocation(what))?;
    Ok(output)
}

pub(super) fn try_copy_bytes(source: &[u8], what: &'static str) -> Result<Vec<u8>> {
    let mut output = try_vec_with_capacity(source.len(), what)?;
    output.extend_from_slice(source);
    Ok(output)
}

/// Fallibly append to a wrapper output, which can outgrow its input-sized
/// reservation (for example in strict mode).
// Out of line: each call copies a whole buffer.
#[inline(never)]
pub(super) fn try_append_bytes(
    output: &mut Vec<u8>,
    source: &[u8],
    what: &'static str,
) -> Result<()> {
    output
        .try_reserve(source.len())
        .map_err(|_| Error::allocation(what))?;
    output.extend_from_slice(source);
    Ok(())
}

pub(crate) fn optimize(input: &[u8], requested: Format, options: &Options) -> Result<Optimization> {
    optimize_with_runs(
        input,
        requested,
        options,
        &mut |_| ControlFlow::Continue(()),
    )
}

/// [`optimize`], handing each kept `--repeat` run's result to `on_run`; see
/// [`crate::optimize_with_runs`].
pub(crate) fn optimize_with_runs(
    input: &[u8],
    requested: Format,
    options: &Options,
    on_run: &mut dyn FnMut(&Optimization) -> ControlFlow<()>,
) -> Result<Optimization> {
    if input.len() as u64 > options.max_input_bytes {
        return Err(Error::resource_limit(
            "input exceeds configured safety limit",
        ));
    }

    // The expansion limit follows the caller's input, so a later pass or run
    // over the smaller output keeps the first pass's limit.
    let effective_options = options_with_input_expansion_limit(input.len(), options);
    let options = &effective_options;
    let detected = match requested {
        Format::Auto => detect(input).format(),
        explicit => explicit,
    };
    // The file's Default runs share the streams they leave unchanged: later
    // runs, and in Max M16's Default runs, copy them. A single Default run
    // could only reuse a stream it meets twice, so it keeps no record.
    let settled =
        (options.repeat || options.exhaustive).then(|| Arc::new(SettledStreams::default()));
    with_settled_streams(settled, || {
        let (mut optimized, fixed_point) = optimize_run(input, requested, detected, options)?;
        if options.repeat {
            repeat_runs(
                input,
                detected,
                options,
                fixed_point,
                &mut optimized,
                on_run,
            );
        }
        Ok(optimized)
    })
}

/// One run over a file: its first pass and, in Max, M15's repeated passes and
/// M16's Default passes, all within one allowance. Also returns whether the
/// run ended at Max's fixed point for its allowance: M15's last pass changed
/// nothing and ran to its end before the deadline, so another Max run would
/// change nothing either.
fn optimize_run(
    input: &[u8],
    requested: Format,
    detected: Format,
    options: &Options,
) -> Result<(Optimization, bool)> {
    let started = Instant::now();
    let mut optimized = optimize_pass(input, requested, detected, options, 1)?;
    if !options.exhaustive {
        return Ok((optimized, false));
    }
    let (finished, pass) = repeat_max_passes(input, detected, options, started, &mut optimized);
    if !finished {
        replan_with_default_passes(input, detected, options, pass, &mut optimized);
    }
    let fixed_point = finished && pass > 1 && !optimized.timed_out;
    Ok((optimized, fixed_point))
}

/// Repeated runs (`--repeat`): run the whole file again from its own output,
/// each run with the full allowance, while a run makes it strictly smaller in
/// bytes, then in meaningful bits. This is what rerunning by hand does, and
/// the stop is M15's. Later runs mostly re-plan the streams that the run
/// before them finished, which no route of a run does. A run that changed
/// nothing would only be repeated, and one that fails leaves the result of
/// the run before it. A Max run that ends at its fixed point is the last: on
/// 186 small streams whose Max run did, another changed none, for half the
/// first run's work.
///
/// `on_run` receives the result after the first run and after each later run
/// that is kept, before the next run starts, so a caller can keep it; a
/// [`ControlFlow::Break`] stops the runs there.
// Out of line: one cold call per file.
#[inline(never)]
fn repeat_runs(
    input: &[u8],
    format: Format,
    options: &Options,
    first_run_fixed_point: bool,
    optimized: &mut Optimization,
    on_run: &mut dyn FnMut(&Optimization) -> ControlFlow<()>,
) {
    if optimized.data == input || on_run(optimized).is_break() || first_run_fixed_point {
        return;
    }
    let mut run = 1_usize;
    loop {
        run += 1;
        crate::progress::run_started(options, run, optimized.data.len());
        let Ok((next, fixed_point)) = optimize_run(&optimized.data, format, format, options) else {
            return;
        };
        if !optimized.replace_with_later_pass(input.len(), next)
            || on_run(optimized).is_break()
            || fixed_point
        {
            return;
        }
    }
}

/// Default re-plans (M16) on the whole file: when M15 stops after a pass that
/// still changed the file, because the deadline cut that pass or no time
/// remained, run Default passes over Max's output while each makes it
/// smaller. M15's next pass would have re-planned the finished streams; a
/// Default pass is the cheapest form of that re-plan, and it reaches every
/// stream of every container, APNG frames and archive members included. Like
/// R19 and R20 it runs whatever the deadline, and each pass has the full
/// allowance, as a Default run would. One that fails leaves the result of the
/// pass before it. Each pass copies the streams that an earlier Default run
/// over the file settled, M16's stream-level runs included.
// Out of line: one cold call per Max file.
#[inline(never)]
fn replan_with_default_passes(
    input: &[u8],
    format: Format,
    options: &Options,
    mut pass: usize,
    optimized: &mut Optimization,
) {
    let default_options = options.without_exhaustive();
    loop {
        pass += 1;
        let Ok(next) = optimize_pass(&optimized.data, format, format, &default_options, pass)
        else {
            return;
        };
        if !optimized.replace_with_later_pass(input.len(), next) {
            return;
        }
    }
}

/// Repeated passes (M15): run the whole file again on Max's own output, while
/// the last pass made the file smaller and time remains.
///
/// No route re-plans the stream it finished: the planner, the feedback routes
/// and the source topology never see the blocks and trees the terminal stage
/// leaves. A pass over the output is that re-plan, with every container rule
/// applied as on a first run. It ends at a file that Max, run again with time
/// to finish, leaves unchanged.
///
/// A later pass has the time the earlier ones left, so the file's allowance
/// and hard stop hold. One that fails leaves the result of the pass before it.
///
/// Returns whether the passes settled, with a last pass that changed nothing
/// or failed, and the number of that last pass. A run that stops while its
/// last pass still changed the file gets M16's Default passes instead.
// Out of line: one cold call per Max file.
#[inline(never)]
fn repeat_max_passes(
    input: &[u8],
    format: Format,
    options: &Options,
    started: Instant,
    optimized: &mut Optimization,
) -> (bool, usize) {
    // A pass that changed nothing would only be repeated.
    let mut changed = optimized.data != input;
    let mut pass = 1_usize;
    while changed && !optimized.timed_out {
        let remaining = options.timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        pass += 1;
        let pass_options = Options {
            timeout: remaining,
            ..options.clone()
        };
        let Ok(next) = optimize_pass(&optimized.data, format, format, &pass_options, pass) else {
            return (true, pass);
        };
        changed = optimized.replace_with_later_pass(input.len(), next);
    }
    (!changed, pass)
}

/// One pass over a file in the `detected` format. A pass after the first,
/// over an earlier pass's output, announces itself in the report.
fn optimize_pass(
    input: &[u8],
    requested: Format,
    detected: Format,
    options: &Options,
    pass: usize,
) -> Result<Optimization> {
    let reporting = options.verbose;
    // Held until this call's report is finished, after `finish_file`.
    let _report_session = crate::progress::begin_report_session(options);
    if pass > 1 {
        crate::progress::pass_started(options, pass, input.len());
    }

    let result = match detected {
        Format::Auto | Format::Raw => {
            crate::progress::format_detected(options, detected, reporting.then_some(1));
            super::deflate::optimize_raw(input, options)
                .and_then(|raw| {
                    // Raw Deflate has no signature or checksum, and any file
                    // can begin with a short valid stream by accident, so
                    // accepting trailing data requires --raw.
                    if requested == Format::Auto && raw.consumed != input.len() {
                        return Err(Error::unsupported_format(
                            "raw Deflate with trailing data requires --raw",
                        ));
                    }
                    let removed = if options.strip_metadata {
                        input.len() - raw.consumed
                    } else {
                        0
                    };
                    Ok(Optimization::from_metrics(
                        input.len(),
                        raw.data,
                        raw.info.source_deflate_bits,
                        raw.info.deflate_bits,
                        raw.timed_out,
                    )
                    .with_removed_data(removed))
                })
                .map_err(|error| {
                    // Undetected input that is not valid raw Deflate is a
                    // format error. Resource and internal errors keep their
                    // kind so callers can tell them apart from damaged data.
                    if requested == Format::Auto && error.kind() == ErrorKind::InvalidInput {
                        Error::unsupported_format("unsupported or invalid input format")
                    } else {
                        error
                    }
                })
        }
        Format::Png => {
            let parsed = png::preflight(input, options.strip_metadata)?;
            let count = if reporting {
                Some(png::stream_count(&parsed)?)
            } else {
                None
            };
            crate::progress::format_detected(options, detected, count);
            png::optimize_preflight(input, options, parsed)
        }
        Format::Zlib => {
            crate::progress::format_detected(options, detected, reporting.then_some(1));
            zlib::optimize(input, options)
        }
        Format::Gzip => {
            let members = gzip::preflight(input, options.max_decoded_bytes)?;
            let count = reporting.then_some(members.len());
            crate::progress::format_detected(options, detected, count);
            gzip::optimize_preflight(input, options, members)
        }
        Format::Zip => {
            let parsed = zip::preflight(input, options.strip_metadata, options.max_decoded_bytes)?;
            let count = reporting.then_some(zip::stream_count(&parsed));
            crate::progress::format_detected(options, detected, count);
            zip::optimize_preflight(input, options, &parsed)
        }
    };
    crate::progress::finish_file(options);
    result.map(|mut optimized| {
        // --strip requests a rewrite even when it saves no bytes or strict
        // mode makes the stream larger.
        if options.strip_metadata && optimized.data != input {
            optimized.require_rewrite();
        }
        optimized
    })
}

pub(crate) fn deflate_stream_count(
    input: &[u8],
    requested: Format,
    options: &Options,
) -> Result<usize> {
    if input.len() as u64 > options.max_input_bytes {
        return Err(Error::resource_limit(
            "input exceeds configured safety limit",
        ));
    }
    let effective_options = options_with_input_expansion_limit(input.len(), options);
    let options = &effective_options;
    let detected = match requested {
        Format::Auto => detect(input).format(),
        explicit => explicit,
    };
    match detected {
        Format::Auto | Format::Raw | Format::Zlib => Ok(1),
        Format::Png => png::deflate_stream_count(input, options.strip_metadata),
        Format::Gzip => gzip::deflate_stream_count(input, options.max_decoded_bytes),
        Format::Zip => zip::deflate_stream_count(input),
    }
}

/// Apply the expansion-ratio limit once, to the whole input, so container
/// members share one allowance instead of each getting the minimum.
fn options_with_input_expansion_limit(input_bytes: usize, options: &Options) -> Options {
    let mut effective = options.clone();
    if let Some(ratio) = options.max_expansion_ratio {
        let ratio_limit = u64::try_from(input_bytes)
            .unwrap_or(u64::MAX)
            .saturating_mul(ratio)
            .max(crate::MIN_EXPANSION_LIMIT_BYTES);
        effective.max_decoded_bytes = effective.max_decoded_bytes.min(ratio_limit);
    }
    effective
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detection {
    Confirmed(Format),
    Recognized(Format),
    RawCandidate,
}

impl Detection {
    fn format(self) -> Format {
        match self {
            Self::Confirmed(format) | Self::Recognized(format) => format,
            Self::RawCandidate => Format::Raw,
        }
    }
}

fn detect(input: &[u8]) -> Detection {
    if input.starts_with(b"\x89PNG\r\n\x1a\n") {
        Detection::Confirmed(Format::Png)
    } else if gzip::has_rfc1952_header(input) {
        Detection::Confirmed(Format::Gzip)
    } else if zip::has_plausible_end_record(input) {
        Detection::Confirmed(Format::Zip)
    } else if looks_like_zlib(input) {
        Detection::Confirmed(Format::Zlib)
    } else if gzip::has_signature(input) {
        Detection::Recognized(Format::Gzip)
    } else if zip::has_recognizable_structure(input) {
        Detection::Recognized(Format::Zip)
    } else {
        Detection::RawCandidate
    }
}

fn looks_like_zlib(input: &[u8]) -> bool {
    zlib::has_rfc1950_header(input)
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
