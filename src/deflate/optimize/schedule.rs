// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Route scheduling for one raw Deflate stream.
//!
//! [`optimize_raw_prefix_with_floor_and_grace`] validates the source, then
//! [`select_candidate`] runs the route phases in a fixed order. Every phase
//! reads the immutable [`RouteContext`] and updates the complete lineages in
//! [`RouteState`]. The order is part of the output contract: equal candidates
//! keep the earlier incumbent, and each optional route checks its deadline
//! where it would start.
//!
//! Route algorithms, eligibility rules and candidate builders live in the
//! parent module; this module decides which run, when, on which worker, and
//! what each lineage retains.

use std::thread;
use std::time::{Duration, Instant};

use crate::progress::{
    reports_enabled, BalancedTreeProgress, CandidateProgress, Progress, SameDistanceProgress,
    StreamProgress,
};
use crate::{Error, Options, Result};

use super::{
    bounded_png_max_policy, build_apng_default_candidate, build_bounded_floor_candidate,
    build_bounded_generic_max_candidates, build_bounded_phase_candidates, build_candidate,
    build_candidate_from_plans, build_compact_proven_feedback_candidate,
    build_complementary_narrow_source_candidate, build_complete_apng_default_floor_candidate,
    build_complete_default_floor, build_complete_default_floor_candidate,
    build_deft4j_source_candidate, build_prepared_compact_source_split_floors,
    build_source_family_candidate, build_source_max_candidate, candidate_exposes_new_parent,
    candidate_progress, capture_source_block_report, changed_narrow_parent_should_continue,
    compact_balanced_tree_source_eligible, compact_dependent_deft4j_work_class,
    compact_split_parent_is_completed, complete_png_parallel_source_max_work_class,
    continuation_source_max, default_source_topology_eligible, deft4j_source_route_eligible,
    established_floor_candidate, floor_exposes_new_search_states,
    floor_seeded_priority_with_structural_sibling, gain_is_below, has_multiple_nonempty_blocks,
    improve_default_floor_with_feedback, improve_with_closing_header_fit,
    improve_with_final_header_fit, improve_with_terminal_searches_noting_fit,
    improve_with_terminal_tree_floors, independent_deft4j_refinement_can_overlap,
    is_strictly_better, join_route, narrow_source_route_eligible, normalize_258_aliases,
    parallel_route_is_bounded, parse_validated_rewrite, prebuild_bounded_floor,
    prepare_compact_source_split_seed, refine_bounded_deft4j_lineage,
    refine_with_closing_smoothed_trees, refine_with_compact_balanced_tree_floor,
    refine_with_compact_proven_feedback, refine_with_compact_source_split_floor,
    refine_with_compact_source_split_floor_until, refine_with_max_planner,
    refine_with_no_split_route, refine_with_payload_header_chain,
    refine_with_relaxed_distance_codes, refine_with_terminal_source_split_floor_until,
    release_kept_validated_parse, replace_optional_if_smaller, replace_optional_keeping_parent,
    source_run_match_count_exceeds, spawn_route, BoundedFollowUpCandidates, BoundedPhaseCandidates,
    BoundedPngMaxPolicy, BoundedRoutes, Candidate, CandidateInput, CompactSplitSeed,
    CompleteDefaultFloor, ContinuationSourceMax, DefaultEndpoint, DefaultFloor, DefaultFloorWork,
    HeaderFit, RawInfo, RawOptimization, ReplayPlanner, StreamIdentity, SweepCloses,
    TerminalParseCache, TerminalSearchMemo, TerminalShare, COMPACT_SPLIT_FLOOR_MAX_COMPRESSED,
    DEFAULT_RAW_REPLAY_LIMIT, MAX_RAW_REPLAY_LIMIT, WEAK_DEFT4J_GAIN_BASIS_POINTS,
};
use crate::deflate::block::release_thread_block_plans;
use crate::deflate::header::{balanced_tree_opportunities, BalancedTreeOpportunities};
use crate::deflate::model::{ParsedBlock, ParsedStream};
use crate::deflate::parse::parse_stream;
use crate::deflate::search::{
    compact_proven_submatch_route_eligible, same_distance_opportunities,
    PROVEN_SUBMATCH_FULL_MATCH_LIMIT,
};
use crate::deflate::settled::{BesideFixedPoint, FixedPointRun, SettledKey, StreamContent};
use crate::deflate::stop::{initial_bounded_phase_share, timeout_grace, Deadline, SearchStop};
use crate::deflate::stream::fragmented_collect_seed;

pub(crate) fn optimize_raw_prefix_with_floor_and_grace(
    input: &[u8],
    options: &Options,
    decoded_limit: u64,
    default_floor: DefaultFloor,
    grace: Duration,
) -> Result<RawOptimization> {
    let result = optimize_stream(input, options, decoded_limit, default_floor, grace);
    // Block plans, parses and settled slide boundaries repeat within a
    // stream, rarely across streams, and APNG frames and ZIP members reuse
    // worker threads: release this thread's.
    release_thread_block_plans();
    release_kept_validated_parse();
    crate::deflate::slide::release_thread_slide_memo();
    result
}

/// This thread's settled streams and `stream`'s key in them, when a run over
/// this file keeps a record: a Default run under one of Default's own
/// policies, or a `--repeat` Max run.
fn settled_stream_key(
    stream: &[u8],
    options: &Options,
    decoded_limit: u64,
    default_floor: DefaultFloor,
) -> Option<(std::sync::Arc<crate::deflate::SettledStreams>, SettledKey)> {
    let streams = crate::deflate::current_settled_streams()?;
    let key = if options.exhaustive {
        streams
            .keeps_max_streams()
            .then(|| SettledKey::for_max_stream(stream, options, decoded_limit, default_floor))?
    } else {
        SettledKey::for_stream(stream, options, decoded_limit, default_floor)?
    };
    Some((streams, key))
}

/// A settled stream's result: its source, as the Default run that settled it
/// returned it, reported in one line.
// Out of line: one cold call per settled stream.
#[inline(never)]
fn copy_settled_stream(
    original: &[u8],
    parsed: &ParsedStream,
    progress: Progress,
) -> Result<RawOptimization> {
    let mut data = Vec::new();
    data.try_reserve_exact(original.len())
        .map_err(|_| Error::allocation("settled Deflate stream"))?;
    data.extend_from_slice(original);
    Ok(finished_stream(
        "Settled stream",
        data,
        parsed,
        parsed.meaningful_bits,
        parsed.max_distance,
        progress,
    ))
}

/// The result of a stream that `data`, with `bits` meaningful bits and
/// `max_distance`, replaces whole, reported in one line.
fn finished_stream(
    route: &'static str,
    data: Vec<u8>,
    parsed: &ParsedStream,
    bits: u64,
    max_distance: u16,
    progress: Progress,
) -> RawOptimization {
    progress.finish(route, data.len(), parsed.meaningful_bits, bits, false);
    RawOptimization {
        data,
        consumed: parsed.consumed,
        info: RawInfo {
            crc32: parsed.crc32,
            adler32: parsed.adler32,
            size: parsed.decoded_size,
            max_distance: parsed.max_distance,
            source_deflate_bits: parsed.meaningful_bits,
            deflate_bits: bits,
            source_block_count: parsed.source_block_count,
            source_empty_block_count: parsed.source_empty_block_count,
        },
        output_max_distance: max_distance,
        timed_out: false,
        default_endpoint: None,
    }
}

/// The finished fixed point (M16) of a stream with `parsed`'s content, when
/// the run has one strictly smaller than the stream.
fn final_stream_for(parsed: &ParsedStream, length: usize, options: &Options) -> Option<Vec<u8>> {
    crate::deflate::current_settled_streams()?.final_stream(
        StreamContent {
            decoded_size: parsed.decoded_size,
            crc32: parsed.crc32,
            adler32: parsed.adler32,
            strict: options.strict,
        },
        (length, parsed.meaningful_bits),
    )
}

/// `stream`, a finished fixed point of `parsed`'s content, as the stream's
/// result, reported in one line; `None` when it does not parse to the same
/// content.
// Out of line: one cold call per final stream.
#[inline(never)]
fn use_final_stream(
    parsed: &ParsedStream,
    stream: Vec<u8>,
    decoded_limit: u64,
    progress: Progress,
) -> Option<RawOptimization> {
    let output = parse_stream(&stream, decoded_limit).ok()?;
    if output.consumed != stream.len()
        || output.decoded_size != parsed.decoded_size
        || output.crc32 != parsed.crc32
        || output.adler32 != parsed.adler32
    {
        return None;
    }
    Some(finished_stream(
        "Default fixed point",
        stream,
        parsed,
        output.meaningful_bits,
        output.max_distance,
        progress,
    ))
}

fn optimize_stream(
    input: &[u8],
    options: &Options,
    decoded_limit: u64,
    default_floor: DefaultFloor,
    grace: Duration,
) -> Result<RawOptimization> {
    if input.len() as u64 > options.max_input_bytes {
        return Err(Error::resource_limit(
            "input exceeds configured safety limit",
        ));
    }

    let started = Instant::now();
    let mut parsed = parse_stream(input, decoded_limit.min(options.max_decoded_bytes))?;
    let reporting = reports_enabled(options);
    let parse_elapsed = if reporting {
        started.elapsed()
    } else {
        std::time::Duration::ZERO
    };
    let mut blocks = std::mem::take(&mut parsed.blocks);
    let progress = Progress::begin(
        options,
        started,
        StreamProgress {
            blocks: parsed.source_block_count,
            compressed_bytes: parsed.consumed,
            decoded_bytes: parsed.decoded_size,
            empty_blocks: parsed.source_empty_block_count,
            meaningful_bits: parsed.meaningful_bits,
            parse_elapsed,
        },
    );
    // Unused high bits in the final byte belong to the source bytes and are
    // retained when the source wins.
    let original = &input[..parsed.consumed];
    // The last Default pass of a Max run puts a fixed point that ran beside
    // Max in place of its stream, when it is strictly smaller.
    if let Some(stream) = final_stream_for(&parsed, original.len(), options) {
        if let Some(optimized) = use_final_stream(&parsed, stream, decoded_limit, progress) {
            return Ok(optimized);
        }
    }
    // A stream that an earlier Default run over this file returned unchanged,
    // before its deadline, would be returned unchanged again, as would one
    // that an earlier `--repeat` Max run returned unchanged with no less time.
    let settled = settled_stream_key(
        original,
        options,
        decoded_limit.min(options.max_decoded_bytes),
        default_floor,
    );
    if let Some((streams, key)) = settled.as_ref() {
        if streams.contains(*key, options.timeout) {
            return copy_settled_stream(original, &parsed, progress);
        }
    }
    prepare_source_blocks(options, progress, &mut blocks)?;
    progress.routes();
    let deadlines = StreamDeadlines::new(started, grace, options, default_floor, &parsed);

    let decoded_limit = decoded_limit.min(options.max_decoded_bytes);
    let identity = StreamIdentity {
        decoded_size: parsed.decoded_size,
        crc32: parsed.crc32,
        adler32: parsed.adler32,
    };
    // Shared by Max's threads; Default runs none of R6–R11 and R21.
    let search_memo = TerminalSearchMemo::default();
    let source = CandidateInput {
        compressed: original,
        blocks: &blocks,
        meaningful_bits: parsed.meaningful_bits,
        decoded_limit,
        identity,
        search_memo: options.exhaustive.then_some(&search_memo),
    };
    let context = RouteContext {
        source,
        options,
        default_floor,
        deadline: &deadlines.primary,
        progress,
    };
    let (mut candidate, exact_default, default_start) =
        select_candidate(&context, &deadlines, grace)?;
    if let Some(default_start) = default_start {
        let allowance_spent = started.elapsed() >= options.timeout;
        improve_with_default_replans(
            &context,
            &mut candidate,
            default_start,
            allowance_spent,
            grace,
        )?;
    }

    let keep_original = !options.strict && !candidate.is_strictly_smaller_than_source(source);
    let deflate_bits = if keep_original {
        parsed.meaningful_bits
    } else {
        candidate.bits
    };
    let mut final_report = if keep_original {
        capture_source_block_report(&blocks, parsed.source_block_count, reporting)
    } else {
        candidate.block_report.take()
    };
    let mut selected_route = if keep_original {
        "Original source"
    } else {
        candidate.route
    };
    let output_max_distance = if keep_original {
        parsed.max_distance
    } else if let Some(max_distance) = candidate.output_max_distance {
        max_distance
    } else {
        // A known-losing child skipped its validation parse, but an outer
        // route selected its bytes, so validate them now.
        parse_validated_rewrite(&candidate.data, decoded_limit, identity, &candidate.plans)?
            .max_distance
    };
    debug_assert!(output_max_distance <= parsed.max_distance);
    let timed_out = default_floor != DefaultFloor::MandatoryComplete
        && deadlines.terminal_work().was_triggered();

    // Drop the model and reuse the output allocation, so keeping the source
    // never holds two source-sized outputs plus the parsed model at once.
    drop(blocks);
    drop(std::mem::take(&mut candidate.plans));
    if keep_original {
        candidate.data.clear();
        candidate
            .data
            .try_reserve_exact(original.len())
            .map_err(|_| Error::allocation("Deflate output"))?;
        candidate.data.extend_from_slice(original);
    }
    let mut data = candidate.data;
    if options.strip_metadata {
        crate::deflate::parse::normalize_padding(&mut data, decoded_limit)?;
    }
    // Finish Default's endpoint as Default finishes its own selection.
    let default_endpoint = match exact_default {
        Some(mut endpoint) => {
            if !options.strict
                && !is_strictly_better(
                    endpoint.data.len(),
                    endpoint.deflate_bits,
                    original.len(),
                    parsed.meaningful_bits,
                )
            {
                endpoint.data.clear();
                endpoint
                    .data
                    .try_reserve_exact(original.len())
                    .map_err(|_| Error::allocation("Default endpoint"))?;
                endpoint.data.extend_from_slice(original);
                endpoint.deflate_bits = parsed.meaningful_bits;
            }
            if options.strip_metadata {
                crate::deflate::parse::normalize_padding(&mut endpoint.data, decoded_limit)?;
            }
            Some(endpoint)
        }
        None => None,
    };

    let mut optimized = RawOptimization {
        data,
        consumed: parsed.consumed,
        info: RawInfo {
            crc32: parsed.crc32,
            adler32: parsed.adler32,
            size: parsed.decoded_size,
            max_distance: parsed.max_distance,
            source_deflate_bits: parsed.meaningful_bits,
            deflate_bits,
            source_block_count: parsed.source_block_count,
            source_empty_block_count: parsed.source_empty_block_count,
        },
        output_max_distance,
        timed_out,
        default_endpoint,
    };
    // The model is gone by now, so the strict run does not raise the peak
    // memory.
    if !options.strict && default_floor.strict_floor_may_start(options, started) {
        let step = progress.start("Strict floor");
        let (floor, floor_won) = keep_strict_floor(
            &mut optimized,
            input,
            options,
            decoded_limit,
            default_floor,
            started,
            grace,
        )?;
        step.finish(Some(floor));
        if floor_won {
            selected_route = "Strict floor";
            final_report = None;
        }
    }
    // Settled: unchanged, in Default with every route that would have started
    // started. A Max call records the time it had instead, and a kept Default
    // endpoint must be the stream too, as a copy keeps none.
    if let Some((streams, key)) = settled {
        let unchanged = optimized.data == original;
        if options.exhaustive {
            let endpoint_unchanged = optimized
                .default_endpoint
                .as_ref()
                .map_or(true, |endpoint| endpoint.data == original);
            if unchanged && endpoint_unchanged {
                streams.insert(key, options.timeout.saturating_add(grace));
            }
        } else if unchanged && !optimized.timed_out {
            streams.insert(key, Duration::ZERO);
        }
    }
    progress.blocks(final_report);
    progress.finish(
        selected_route,
        optimized.data.len(),
        optimized.info.deflate_bits,
        parsed.meaningful_bits,
        optimized.timed_out,
    );
    Ok(optimized)
}

/// Relaxed mode's strict floor: build the stream strict mode returns for the
/// same input and policy, apply R19 to it, and keep it in `optimized` when it
/// is strictly smaller. Returns the floor's report, and whether it won.
///
/// Every strict stream is valid relaxed output, but the relaxed routes do not
/// search a superset of the strict ones: an empty distance alphabet costs
/// them almost nothing, so they can turn every match of a block into literals
/// where strict mode keeps the matches and ends smaller.
///
/// The strict run reports nothing and has only the time the relaxed run
/// left, up to the same hard stop ([`DefaultFloor::strict_floor_may_start`]).
// Out of line: one cold call per relaxed stream.
#[inline(never)]
fn keep_strict_floor(
    optimized: &mut RawOptimization,
    input: &[u8],
    options: &Options,
    decoded_limit: u64,
    default_floor: DefaultFloor,
    started: Instant,
    grace: Duration,
) -> Result<(CandidateProgress, bool)> {
    // The relaxed run's plans and parses are of no use to the strict run.
    release_thread_block_plans();
    release_kept_validated_parse();
    crate::deflate::slide::release_thread_slide_memo();

    let elapsed = started.elapsed();
    let timeout = options.timeout.saturating_sub(elapsed);
    let hard_stop = options
        .timeout
        .saturating_add(grace)
        .saturating_sub(elapsed);
    let strict_options = Options {
        strict: true,
        verbose: false,
        timeout,
        ..options.clone()
    };
    let mut floor = optimize_raw_prefix_with_floor_and_grace(
        input,
        &strict_options,
        decoded_limit,
        default_floor,
        hard_stop.saturating_sub(timeout),
    )?;
    let identity = StreamIdentity {
        decoded_size: floor.info.size,
        crc32: floor.info.crc32,
        adler32: floor.info.adler32,
    };
    close_stream_bytes(
        &mut floor.data,
        &mut floor.info.deflate_bits,
        options,
        decoded_limit,
        identity,
    )?;
    let report = CandidateProgress {
        bytes: floor.data.len(),
        bits: floor.info.deflate_bits,
        reference_bits: floor.info.source_deflate_bits,
        profitable: is_strictly_better(
            floor.data.len(),
            floor.info.deflate_bits,
            floor.consumed,
            floor.info.source_deflate_bits,
        ),
    };
    let won = is_strictly_better(
        floor.data.len(),
        floor.info.deflate_bits,
        optimized.data.len(),
        optimized.info.deflate_bits,
    );
    optimized.timed_out |= floor.timed_out;
    if won {
        optimized.data = floor.data;
        optimized.info.deflate_bits = floor.info.deflate_bits;
        optimized.output_max_distance = floor.output_max_distance;
    }
    if let (Some(endpoint), Some(mut strict)) =
        (optimized.default_endpoint.as_mut(), floor.default_endpoint)
    {
        close_stream_bytes(
            &mut strict.data,
            &mut strict.deflate_bits,
            options,
            decoded_limit,
            identity,
        )?;
        if is_strictly_better(
            strict.data.len(),
            strict.deflate_bits,
            endpoint.data.len(),
            endpoint.deflate_bits,
        ) {
            *endpoint = strict;
        }
    }
    Ok((report, won))
}

/// [`close_finished_candidate`] on a complete stream held as bytes.
fn close_stream_bytes(
    data: &mut Vec<u8>,
    bits: &mut u64,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
) -> Result<()> {
    let candidate = Candidate::from_bytes(std::mem::take(data), *bits, "Strict floor");
    let closed = close_finished_candidate(&candidate, options, decoded_limit, identity)?
        .unwrap_or(candidate);
    *bits = closed.bits;
    *data = closed.data;
    Ok(())
}

#[derive(Clone, Copy)]
struct RouteContext<'a> {
    source: CandidateInput<'a>,
    options: &'a Options,
    default_floor: DefaultFloor,
    /// Primary optional-route deadline; see [`StreamDeadlines`].
    deadline: &'a Deadline,
    progress: Progress,
}

// The report helpers run once per candidate from dozens of call sites, so
// they stay out of line with the report clones they make.
impl<'a> RouteContext<'a> {
    #[inline(never)]
    fn report(&self, candidate: &Candidate) -> CandidateProgress {
        candidate_progress(
            candidate,
            self.source.meaningful_bits,
            candidate.is_strictly_smaller_than_source(self.source),
        )
    }

    #[inline(never)]
    fn report_optional(&self, candidate: Option<&Candidate>) -> Option<CandidateProgress> {
        candidate.map(|candidate| self.report(candidate))
    }

    fn timed(&self) -> DefaultFloorWork<'a> {
        DefaultFloorWork::Timed(self.deadline)
    }
}

/// The primary route deadline and the complete file allowance. When a stream
/// reserves terminal time (G0t), optional routes use a shorter primary window
/// and the full allowance governs only terminal work and timeout reporting.
struct StreamDeadlines {
    primary: Deadline,
    terminal: Deadline,
    reserve_terminal: bool,
    share: TerminalShare,
}

impl StreamDeadlines {
    fn new(
        started: Instant,
        grace: Duration,
        options: &Options,
        default_floor: DefaultFloor,
        parsed: &ParsedStream,
    ) -> Self {
        let terminal = Deadline::with_grace(started, options.timeout, grace);
        let share = default_floor.terminal_share(
            options,
            parsed.consumed,
            parsed.decoded_size,
            parsed.source_block_count,
        );
        let reserve_terminal = share != TerminalShare::None;
        // The search share gives primary work no grace, so it cannot eat into
        // the terminal share. The finalization share keeps it, since primary
        // work still ends one twentieth before the full hard stop.
        //
        // The terminal searches start no trial after the soft deadline, so
        // the search share also ends primary work earlier by the grace: the
        // terminal stage keeps, inside the allowance, the time it once had
        // with it. A call that holds the rest of a file's grace (a
        // container's last stream, or the last frame of an APNG lane) moves
        // by no more than the grace a stream of its allowance has on its own,
        // and a short timeout's grace takes at most half the primary window.
        let primary = match share {
            // Without a terminal share nothing else bounds a search in flight
            // at the soft deadline, so a Max stream ends its optional
            // searches there and keeps the grace for finishing work.
            TerminalShare::None if options.exhaustive && !options.timeout.is_zero() => {
                Deadline::with_grace(started, options.timeout, grace)
                    .ending_searches_at_soft_deadline()
            }
            TerminalShare::None => Deadline::with_grace(started, options.timeout, grace),
            // The twentieth this share reserves is for linear finalization,
            // so a search in flight ends with the primary window as well. An
            // APNG frame keeps its stage grace, which comes out of its own
            // lane's later frames.
            TerminalShare::Finalization if default_floor != DefaultFloor::ApngMax => {
                Deadline::with_grace(started, options.timeout.saturating_mul(19) / 20, grace)
                    .ending_searches_at_soft_deadline()
            }
            TerminalShare::Finalization => {
                Deadline::with_grace(started, options.timeout.saturating_mul(19) / 20, grace)
            }
            TerminalShare::Search => {
                let primary_share = if default_floor == DefaultFloor::ApngMax {
                    options.timeout.saturating_mul(19) / 20
                } else {
                    initial_bounded_phase_share(options.timeout)
                };
                let moved = grace
                    .min(timeout_grace(options.timeout))
                    .min(primary_share / 2);
                let primary_share = primary_share - moved;
                Deadline::with_grace(started, primary_share, Duration::ZERO)
            }
        };
        Self {
            primary,
            terminal,
            reserve_terminal,
            share,
        }
    }

    /// The deadline governing terminal work and final timeout reporting; a
    /// primary-phase yield does not mark the file timed out.
    fn terminal_work(&self) -> &Deadline {
        if self.reserve_terminal {
            &self.terminal
        } else {
            &self.primary
        }
    }
}

/// Route families eligible for the parsed source and floor policy. Only
/// topology and size count; deadlines are checked when each route starts.
struct RouteEligibility {
    compact_tree: bool,
    compact_proven_feedback: bool,
    deft4j: bool,
    /// D4; Max runs it in its complete Default floor instead.
    default_source_topology: bool,
    narrow_source: bool,
    parallel_routes: bool,
    /// G0t reserves a search share, within which M14 can still finish what a
    /// late route's win replaces.
    terminal_search_share: bool,
}

impl RouteEligibility {
    fn new(context: &RouteContext<'_>, share: TerminalShare) -> Self {
        let RouteContext {
            source,
            options,
            default_floor,
            ..
        } = *context;
        let bounded_png_max = options.exhaustive && default_floor.uses_bounded_png_routes();
        Self {
            compact_tree: bounded_png_max
                && compact_balanced_tree_source_eligible(
                    source.compressed.len(),
                    source.identity.decoded_size,
                    source.blocks,
                ),
            compact_proven_feedback: bounded_png_max
                && source.blocks.len() == 1
                && compact_proven_submatch_route_eligible(
                    &source.blocks[0].tokens,
                    source.blocks[0].plain.len(),
                ),
            // M1 applies under every floor policy, so a longer timeout can
            // always reach the deft4j endpoint.
            deft4j: options.exhaustive && deft4j_source_route_eligible(source.blocks),
            default_source_topology: !options.exhaustive
                && default_source_topology_eligible(
                    source.blocks,
                    source.compressed.len(),
                    source.identity.decoded_size,
                ),
            narrow_source: bounded_png_max
                && narrow_source_route_eligible(source.blocks, source.compressed.len()),
            parallel_routes: options.exhaustive
                && default_floor.is_bounded()
                && parallel_route_is_bounded(source),
            terminal_search_share: share == TerminalShare::Search,
        }
    }
}

/// Complete candidates and scheduling facts carried between route phases.
///
/// Each candidate field is an independently retained lineage. Phases replace
/// a lineage only with a strictly smaller complete candidate unless a comment
/// at the assignment says otherwise.
#[derive(Default)]
struct RouteState {
    /// Default's own endpoints, which Max must never lose.
    default: DefaultEndpoints,
    /// The Default comparison floor, which also seeds Max's routes.
    floor: Option<Candidate>,
    floor_seeded: Option<Candidate>,
    deft4j: Option<Candidate>,
    narrow: Option<Candidate>,
    source_max: Option<Candidate>,
    /// Consumed by [`run_proven_feedback_floor`], which merges it into `floor`.
    proven_feedback: Option<Candidate>,
    compact_split: Option<Candidate>,
    split_seeds: CompactSplitSeeds,
    completed_compact_split_parent: Option<Vec<u8>>,
    /// The direct deft4j route saved less than 2% on a multi-block
    /// single-image PNG, enabling the deft4j floor seed and compact split.
    weak_deft4j: bool,
    integrated_compact_source_max: bool,
    suppress_later_source_max: bool,
    compact_split_attempted: bool,
    deft4j_refinement_completed: bool,
}

/// Default's own endpoints, which Max compares at fixed points so that it
/// never selects a larger stream than Default would. Each field says where it
/// is used.
#[derive(Default)]
struct DefaultEndpoints {
    /// The exact Default endpoint that Max must never lose. It joins the
    /// comparison in [`establish_comparison_floor`], after the bounded Max
    /// routes; under `Complete`, which builds it there, after Max's later
    /// routes and before the terminal searches.
    complete: Option<Candidate>,
    /// Default's exact endpoint (after its final R1c, R13–R18 and, for
    /// [`HeaderFit::AfterTreeFloors`], R2–R5, or with R1b; otherwise a
    /// bytes-only copy taken before R6–R9 strengthen `complete`). It is
    /// closed with R19, R20 and R14 as Default closes it and compared only
    /// after Max's terminal searches, so it never becomes their parent.
    slid: Option<Candidate>,
    /// Under `SharedExact`, a copy of the endpoint Default itself selects,
    /// which the caller receives beside Max's result.
    exact: Option<DefaultEndpoint>,
}

impl DefaultEndpoints {
    /// Retain a complete Default floor's endpoints and return its Max seed.
    fn retain(&mut self, floors: CompleteDefaultFloor) -> Candidate {
        self.complete = Some(floors.complete);
        self.slid = floors.slid;
        self.exact = floors.exact;
        floors.max_seed
    }
}

/// Prepared compact-split parents, one per distinct structural lineage.
#[derive(Default)]
struct CompactSplitSeeds {
    normal: Option<CompactSplitSeed>,
    seeded: Option<CompactSplitSeed>,
    deft4j: Option<CompactSplitSeed>,
}

impl CompactSplitSeeds {
    fn as_refs(&self) -> [Option<&CompactSplitSeed>; 3] {
        [
            self.normal.as_ref(),
            self.seeded.as_ref(),
            self.deft4j.as_ref(),
        ]
    }

    fn any(&self) -> bool {
        self.as_refs().into_iter().any(|seed| seed.is_some())
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    fn build(&self, context: &RouteContext<'_>) -> Result<Option<Candidate>> {
        build_prepared_compact_source_split_floors(
            self.as_refs(),
            context.options,
            context.source.decoded_limit,
            context.source.identity,
            context.deadline,
        )
    }
}

fn nonempty_block_count(blocks: &[ParsedBlock]) -> usize {
    blocks
        .iter()
        .filter(|block| !block.plain.is_empty())
        .count()
}

/// Normalize strict-mode aliases and report source opportunities.
fn prepare_source_blocks(
    options: &Options,
    progress: Progress,
    blocks: &mut [ParsedBlock],
) -> Result<()> {
    if options.strict {
        let normalization_started = progress.enabled().then(Instant::now);
        let normalized_blocks = normalize_258_aliases(blocks)?;
        if let Some(normalization_started) = normalization_started {
            progress.normalization(normalized_blocks, normalization_started.elapsed());
        }
    }
    if progress.enabled() {
        let opportunities = same_distance_opportunities(blocks);
        progress.same_distance_opportunities(SameDistanceProgress {
            runs: opportunities.runs,
            matches: opportunities.matches,
            decoded_bytes: opportunities.decoded_bytes,
            coalescible_runs: opportunities.coalescible_runs,
            repartition_runs: opportunities.repartition_runs,
            tokens_removable: opportunities.tokens_removable,
        });
        let mut tree_opportunities = BalancedTreeOpportunities::default();
        for block in blocks.iter() {
            let Some(seed) = block.original_dynamic.as_ref() else {
                continue;
            };
            if let Some(opportunities) = balanced_tree_opportunities(
                &block.literal_frequencies,
                &block.distance_frequencies,
                seed,
            ) {
                tree_opportunities.add_assign(opportunities);
            }
        }
        progress.balanced_tree_opportunities(BalancedTreeProgress {
            dynamic_blocks: tree_opportunities.dynamic_blocks,
            literal_pair_moves: tree_opportunities.literal_pair_moves,
            literal_quad_moves: tree_opportunities.literal_quad_moves,
            distance_pair_moves: tree_opportunities.distance_pair_moves,
            distance_quad_moves: tree_opportunities.distance_quad_moves,
            paired_prices: tree_opportunities.paired_prices,
        });
    }
    Ok(())
}

/// Default re-plans (M16) on one stream. Neither Max's routes nor its Default
/// floor re-plan the stream they finished; Default run again on its own
/// output does, and M15 does it for Max only while time remains.
///
/// - The Default fixed point: Default's own result is run by Default again
///   while each run makes it strictly smaller, as Default rerun by hand ends,
///   so Max never ends above it.
/// - The re-plan: once the stream's allowance is spent, M15 cannot follow,
///   so Max's candidate is run by Default in the same way, unless it is no
///   smaller than Default's result, which the fixed point already reruns.
///
/// The smallest of the three is kept. Neither starts a Default run after the
/// file's timeout; the file's Max passes end a reserve before it, which leaves
/// them room.
///
/// When Default reruns the whole file beside Max's first pass, the fixed point
/// runs beside Max's search ([`spawn_default_fixed_point`]) and the stream
/// leaves it to the run, which compares it last: a Default fixed point is
/// final, and as the parent of M16's file passes it would end the re-plan of
/// Max's own result, which those passes can take lower.
// Out of line: one cold call per stream.
#[inline(never)]
fn improve_with_default_replans(
    context: &RouteContext<'_>,
    candidate: &mut Candidate,
    default_start: DefaultStart,
    allowance_spent: bool,
    grace: Duration,
) -> Result<()> {
    let DefaultStart {
        candidate: default_result,
        fixed_point,
        alternates,
    } = default_start;
    let replanned = if allowance_spent && candidate.is_strictly_smaller_than(&default_result) {
        let step = context.progress.start("Default re-plan");
        let replanned = repeat_default_runs(context, candidate, grace, "Default re-plan")?;
        step.finish(context.report_optional(replanned.as_ref()));
        replanned
    } else {
        None
    };
    let replan_start = (candidate.data.len(), candidate.bits);
    if let Some(replanned) = replanned {
        candidate.replace_if_smaller(replanned);
    }
    // The re-plan is not monotone in its starting size, so the closed
    // endpoints that lost to the candidate are re-planned as well, smallest
    // first. Each starts only while more than half of M16's reserve is left,
    // which keeps one Default pass's time for the passes over Max's result.
    if allowance_spent {
        for alternate in &alternates {
            if !crate::deflate::current_settled_streams()
                .is_some_and(|settled| settled.runner_up_replans_open())
            {
                break;
            }
            if (alternate.data.len(), alternate.bits) == replan_start
                || !alternate.is_strictly_smaller_than(&default_result)
            {
                continue;
            }
            let step = context.progress.start("Default re-plan");
            let replanned = repeat_default_runs(context, alternate, grace, "Default re-plan")?;
            step.finish(context.report_optional(replanned.as_ref()));
            if let Some(replanned) = replanned {
                candidate.replace_if_smaller(replanned);
            }
        }
    }
    let fixed = match fixed_point {
        // Max installs the file's record for every call, so it is there.
        Some(run) => {
            if let Some(settled) = crate::deflate::current_settled_streams() {
                settled.keep_beside_fixed_point(BesideFixedPoint {
                    content: StreamContent {
                        decoded_size: context.source.identity.decoded_size,
                        crc32: context.source.identity.crc32,
                        adler32: context.source.identity.adler32,
                        strict: context.options.strict,
                    },
                    max_size: (candidate.data.len(), candidate.bits),
                    run,
                });
            }
            context
                .progress
                .skipped("Default fixed point", "runs beside Max, compared last");
            None
        }
        None => {
            let step = context.progress.start("Default fixed point");
            let fixed =
                repeat_default_runs(context, &default_result, grace, "Default fixed point")?;
            step.finish(context.report_optional(fixed.as_ref()));
            fixed
        }
    };
    if let Some(fixed) = fixed {
        candidate.replace_if_smaller(fixed);
    }
    Ok(())
}

/// Run Default on `start` again, under the stream's floor policy and
/// allowance, while each run makes it strictly smaller. `None` when the first
/// run does not.
fn repeat_default_runs(
    context: &RouteContext<'_>,
    start: &Candidate,
    grace: Duration,
    route: &'static str,
) -> Result<Option<Candidate>> {
    repeat_default_runs_on(
        context.options,
        context.source.decoded_limit,
        context.default_floor,
        start,
        grace,
        route,
    )
}

/// [`repeat_default_runs`] without a route context, for another thread.
fn repeat_default_runs_on(
    options: &Options,
    decoded_limit: u64,
    default_floor: DefaultFloor,
    start: &Candidate,
    grace: Duration,
    route: &'static str,
) -> Result<Option<Candidate>> {
    let mut options = options.without_exhaustive();
    // The caller's step reports the result; the runs themselves stay quiet.
    options.verbose = false;
    let mut best: Option<Candidate> = None;
    loop {
        // No Default run starts after the file's timeout.
        if crate::deflate::current_settled_streams()
            .is_some_and(|settled| settled.default_replans_ended())
        {
            return Ok(best);
        }
        let current = best.as_ref().unwrap_or(start);
        let next = optimize_stream(&current.data, &options, decoded_limit, default_floor, grace)?;
        if !is_strictly_better(
            next.data.len(),
            next.info.deflate_bits,
            current.data.len(),
            current.bits,
        ) {
            return Ok(best);
        }
        best = Some(Candidate::from_bytes(
            next.data,
            next.info.deflate_bits,
            route,
        ));
    }
}

/// Where the Default fixed point (M16) starts on one stream, and the thread
/// that already runs it beside Max, if any.
struct DefaultStart {
    /// The smallest form of Default's endpoint that Max holds.
    candidate: Candidate,
    /// The fixed point running beside Max's search: its stream's bytes and
    /// meaningful bits, when it is strictly smaller than its start.
    fixed_point: Option<FixedPointRun>,
    /// Closed endpoints of the terminal stage that lost to Max's candidate.
    alternates: Vec<Candidate>,
}

/// Start the Default fixed point (M16) on its own thread, while Max searches,
/// from the start it would have after Max's search: the smallest of Default's
/// endpoints `complete` and `slid` and their closed forms. The endpoints are
/// final once built, and nothing Max finds later changes the fixed point.
/// Only when Default reruns the whole file beside Max: Max then works on one
/// stream at a time, on a few cores, and the fixed point no longer waits for
/// its deadline. `None` when no thread starts; the stream then runs the fixed
/// point after Max's search.
fn spawn_default_fixed_point(
    context: &RouteContext<'_>,
    complete: Option<&Candidate>,
    slid: Option<&Candidate>,
    grace: Duration,
) -> Option<FixedPointRun> {
    if complete.is_none() && slid.is_none() {
        return None;
    }
    let forms: Vec<Candidate> = complete.into_iter().chain(slid).cloned().collect();
    let options = context.options.clone();
    let decoded_limit = context.source.decoded_limit;
    let identity = context.source.identity;
    let default_floor = context.default_floor;
    let settled = crate::deflate::current_settled_streams();
    thread::Builder::new()
        .name("columbo-default-fixed-point".into())
        .spawn(move || {
            crate::deflate::with_settled_streams(settled, || {
                let mut start = None;
                for form in &forms {
                    // As `select_candidate` notes them: each endpoint, then
                    // its close.
                    let closed =
                        close_finished_candidate(form, &options, decoded_limit, identity).ok()?;
                    note_default_form(&mut start, form);
                    if let Some(closed) = closed.as_ref() {
                        note_default_form(&mut start, closed);
                    }
                }
                let start = start?;
                let fixed = repeat_default_runs_on(
                    &options,
                    decoded_limit,
                    default_floor,
                    &start,
                    grace,
                    "Default fixed point",
                )
                .ok()??;
                Some((fixed.data, fixed.bits))
            })
        })
        .ok()
}

/// Keep the bytes of `contender`, one form of Default's own result, in `best`
/// when it is strictly smaller than the forms seen so far.
fn note_default_form(best: &mut Option<Candidate>, contender: &Candidate) {
    if best
        .as_ref()
        .map_or(true, |best| contender.is_strictly_smaller_than(best))
    {
        *best = Some(Candidate::from_bytes(
            contender.data.clone(),
            contender.bits,
            "Default fixed point",
        ));
    }
}

/// Run every eligible route family and return the selected complete candidate.
///
/// The bounded phases (through [`close_no_split_lineage`]) build independent
/// Max lineages beside the ordinary floor. [`establish_comparison_floor`] then
/// fixes the incumbent, which each later phase may only replace with a
/// strictly smaller complete candidate. Beside it come Default's exact
/// endpoint under `SharedExact`, and Default's own result for the Default
/// fixed point (M16).
fn select_candidate(
    context: &RouteContext<'_>,
    deadlines: &StreamDeadlines,
    grace: Duration,
) -> Result<(Candidate, Option<DefaultEndpoint>, Option<DefaultStart>)> {
    let mut state = RouteState::default();
    // The smallest form of Default's own result, bytes only, for the Default
    // fixed point (M16). Only a standalone stream or a single PNG image has a
    // Default run of its own; frames and members share their file's time, and
    // their files get M16's file part instead.
    let note_default = context.options.exhaustive
        && matches!(
            context.default_floor,
            DefaultFloor::Complete | DefaultFloor::CompleteThenBounded
        );
    let fixed_point_beside = note_default && crate::deflate::default_fixed_point_runs_beside();
    let mut fixed_point = None;
    let guaranteed_floor = build_guaranteed_floor(context, &mut state)?;
    // Under `CompleteThenBounded`, the fixed point starts from the slid
    // endpoint and its close (the complete endpoint joins the comparison floor
    // instead), and the slid endpoint is final once built: by the prebuilt
    // floor, or else by the bounded phase.
    let then_bounded = context.default_floor == DefaultFloor::CompleteThenBounded;
    if fixed_point_beside && then_bounded && state.default.slid.is_some() {
        fixed_point = spawn_default_fixed_point(context, None, state.default.slid.as_ref(), grace);
    }
    let eligibility = RouteEligibility::new(context, deadlines.share);
    run_bounded_phase(context, &eligibility, guaranteed_floor, &mut state)?;
    if fixed_point_beside && then_bounded && fixed_point.is_none() {
        fixed_point = spawn_default_fixed_point(context, None, state.default.slid.as_ref(), grace);
    }
    run_proven_feedback_floor(context, &eligibility, &mut state)?;
    prepare_compact_split_seeds(context, &mut state)?;
    finish_floor_seeded_tree(context, &eligibility, &mut state)?;
    continue_floor_seeded(context, &eligibility, &mut state)?;
    run_bounded_refinement(context, &eligibility, &mut state)?;
    close_no_split_lineage(context, &mut state)?;

    let mut candidate = establish_comparison_floor(context, &mut state)?;
    // `Complete` builds its endpoints here, and retains the complete one for
    // the comparison below.
    if fixed_point_beside && !then_bounded {
        fixed_point = spawn_default_fixed_point(
            context,
            state.default.complete.as_ref(),
            state.default.slid.as_ref(),
            grace,
        );
    }
    merge_independent_topologies(context, &eligibility, &mut state, &mut candidate)?;
    run_fragmented_collection(context, &mut candidate)?;
    let deferred_split_parent = if context.options.exhaustive {
        run_max_source_routes(context, &eligibility, &mut state, &mut candidate)?
    } else {
        None
    };
    run_complementary_no_split(context, &eligibility, &mut candidate)?;
    run_compact_balanced_tree(context, &eligibility, &mut candidate)?;

    // Compare `Complete`'s retained Default endpoint only now, so it cannot
    // redirect the rewritten-seed refinement. The comparison runs whatever the
    // deadline, so no shorter run finishes what it replaces, and Max keeps
    // nothing here.
    // Default's own result has R19, R20 and the closing R14 applied to it, so
    // Max keeps that form of each endpoint as a competitor too.
    let mut closed_default = None;
    let mut default_result = None;
    if let Some(complete_default) = state.default.complete.take() {
        closed_default = close_candidate(context, &complete_default, false)?;
        if note_default {
            note_default_form(&mut default_result, &complete_default);
            if let Some(closed) = closed_default.as_ref() {
                note_default_form(&mut default_result, closed);
            }
        }
        candidate.replace_if_smaller(complete_default);
    }
    if let Some(parent) = deferred_split_parent {
        run_deferred_source_max_split(context, deadlines, &parent, &mut candidate)?;
    }
    let source_topology = build_default_source_topology(context, &eligibility, &candidate)?;
    // Only a stream with a Default re-plan (M16) keeps the stage's losers.
    let mut alternates = note_default.then(Vec::new);
    let mut candidate =
        finish_terminal_searches(context, deadlines, candidate, alternates.as_mut())?;
    if let Some(source_topology) = source_topology {
        let finished =
            finish_terminal_searches(context, deadlines, source_topology, alternates.as_mut())?;
        keep_smaller(&mut candidate, finished, alternates.as_mut());
    }
    let slid_default = state.default.slid.take();
    if note_default {
        if let Some(slid) = slid_default.as_ref() {
            note_default_form(&mut default_result, slid);
        }
    }
    let candidate = close_final_competitors(
        candidate,
        slid_default,
        closed_default,
        |competitor, report| {
            let closed = close_candidate(context, competitor, report)?;
            // Only the slid endpoint is closed without a report.
            if note_default && !report {
                if let Some(closed) = closed.as_ref() {
                    note_default_form(&mut default_result, closed);
                }
            }
            Ok(closed)
        },
    )?;
    let mut exact = state.default.exact;
    if let Some(endpoint) = exact.as_mut() {
        close_stream_bytes(
            &mut endpoint.data,
            &mut endpoint.deflate_bits,
            context.options,
            context.source.decoded_limit,
            context.source.identity,
        )?;
    }
    let default_start = default_result.map(|candidate| DefaultStart {
        candidate,
        fixed_point,
        alternates: alternates.unwrap_or_default(),
    });
    Ok((candidate, exact, default_start))
}

/// Close Max's candidate and Default's slid endpoint each on its own, then keep
/// the smallest of them, their closed forms and the closed complete endpoint.
/// The closing steps are not monotone in their starting size, so the slid
/// endpoint must not replace Max's candidate before that candidate is closed: a
/// larger candidate can close smaller. Each of the two is closed once.
fn close_final_competitors(
    candidate: Candidate,
    slid_default: Option<Candidate>,
    closed_default: Option<Candidate>,
    mut close: impl FnMut(&Candidate, bool) -> Result<Option<Candidate>>,
) -> Result<Candidate> {
    let closed_slid = match slid_default.as_ref() {
        Some(slid_default) => close(slid_default, false)?,
        None => None,
    };
    let mut candidate = match close(&candidate, true)? {
        Some(closed) => closed,
        None => candidate,
    };
    for competitor in [slid_default, closed_default, closed_slid]
        .into_iter()
        .flatten()
    {
        candidate.replace_if_smaller(competitor);
    }
    Ok(candidate)
}

/// R19, the payload/header chain (R20), then the closing smoothed trees (R14
/// once more), on one finished candidate: `None` when none makes it smaller.
/// R19 runs only in relaxed mode.
fn close_candidate(
    context: &RouteContext<'_>,
    candidate: &Candidate,
    report: bool,
) -> Result<Option<Candidate>> {
    if !report {
        return close_finished_candidate(
            candidate,
            context.options,
            context.source.decoded_limit,
            context.source.identity,
        );
    }
    let relaxed = if context.options.strict {
        None
    } else {
        let step = context.progress.start("Relaxed distance code");
        let relaxed = refine_with_relaxed_distance_codes(
            candidate,
            context.options,
            context.source.decoded_limit,
            context.source.identity,
        )?;
        step.finish(context.report_optional(relaxed.as_ref()));
        relaxed
    };
    let step = context.progress.start("Payload/header chain");
    let mut parse_cache = TerminalParseCache::default();
    let chained = refine_with_payload_header_chain(
        relaxed.as_ref().unwrap_or(candidate),
        context.options,
        context.source.decoded_limit,
        context.source.identity,
        &mut parse_cache,
    )?;
    step.finish(context.report_optional(chained.as_ref()));
    let chained = chained.or(relaxed);
    let step = context.progress.start("Closing smoothed trees");
    let smoothed = refine_with_closing_smoothed_trees(
        chained.as_ref().unwrap_or(candidate),
        context.options,
        context.source.decoded_limit,
        context.source.identity,
        &mut parse_cache,
    )?;
    step.finish(context.report_optional(smoothed.as_ref()));
    Ok(smoothed.or(chained))
}

/// [`close_candidate`] without a report or a route context, for another
/// thread.
fn close_finished_candidate(
    candidate: &Candidate,
    options: &Options,
    decoded_limit: u64,
    identity: StreamIdentity,
) -> Result<Option<Candidate>> {
    let relaxed = if options.strict {
        None
    } else {
        refine_with_relaxed_distance_codes(candidate, options, decoded_limit, identity)?
    };
    let mut parse_cache = TerminalParseCache::default();
    let chained = refine_with_payload_header_chain(
        relaxed.as_ref().unwrap_or(candidate),
        options,
        decoded_limit,
        identity,
        &mut parse_cache,
    )?
    .or(relaxed);
    let smoothed = refine_with_closing_smoothed_trees(
        chained.as_ref().unwrap_or(candidate),
        options,
        decoded_limit,
        identity,
        &mut parse_cache,
    )?;
    Ok(smoothed.or(chained))
}

/// Build Default's source topology (D4), returned only when it is already
/// strictly smaller than the selected candidate. The source's own blocks, each
/// searched from the smallest of its ordinary plan, length-family chain and
/// re-spell from literals, can reach a different basin from the planner's,
/// whose match-by-match expansion stops where every remaining match is cheaper
/// than its literals alone. Both endpoints are then finished and the smaller
/// kept, so the planner's endpoint is never lost.
fn build_default_source_topology(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    candidate: &Candidate,
) -> Result<Option<Candidate>> {
    if !(eligibility.default_source_topology && context.deadline.can_start_route()) {
        return Ok(None);
    }
    let step = context.progress.start("Source-layout search");
    let topology = build_source_family_candidate(
        context.source,
        context.options,
        &mut context.deadline.hard_stop(),
    )?;
    step.finish(context.report_optional(topology.as_ref()));
    Ok(topology
        .filter(|topology| topology.is_strictly_smaller_than(candidate))
        .map(|mut topology| {
            topology.plans.clear();
            topology
        }))
}

/// Build the comparison floor that some policies need before the bounded
/// routes (M0). `Established` copies the caller's stream unless strict mode
/// must repair it; for `CompleteThenBounded`, see
/// [`super::PREBUILD_BOUNDED_FLOOR_MAX_DECODED`].
fn build_guaranteed_floor(
    context: &RouteContext<'_>,
    state: &mut RouteState,
) -> Result<Option<Candidate>> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let prebuild_floor_first = options.exhaustive
        && match default_floor {
            DefaultFloor::CompleteThenBounded => {
                prebuild_bounded_floor(
                    nonempty_block_count(source.blocks),
                    source.identity.decoded_size,
                ) || source_run_match_count_exceeds(source.blocks, PROVEN_SUBMATCH_FULL_MATCH_LIMIT)
            }
            DefaultFloor::Shared
            | DefaultFloor::SharedExact
            | DefaultFloor::ApngDefault
            | DefaultFloor::ApngMax => true,
            DefaultFloor::Established => false,
            DefaultFloor::Complete | DefaultFloor::MandatoryComplete => false,
        };
    let step = prebuild_floor_first.then(|| progress.start("Normal comparison floor"));
    let floor = if default_floor == DefaultFloor::Established {
        established_floor_candidate(source, options.strict)?
    } else if prebuild_floor_first {
        Some(match default_floor {
            DefaultFloor::CompleteThenBounded | DefaultFloor::SharedExact => {
                let floors = build_complete_default_floor(
                    source,
                    options,
                    progress,
                    context.timed(),
                    default_floor == DefaultFloor::SharedExact,
                )?;
                state.default.retain(floors)
            }
            // APNG's initial planner and terminal methods define its exact
            // Default endpoint. The replay-bounded seed is a separate lineage:
            // a smaller seed does not dominate its terminal children.
            DefaultFloor::ApngMax => {
                let (complete, slid) = build_complete_apng_default_floor_candidate(
                    source,
                    options,
                    progress,
                    context.timed(),
                )?;
                state.default.complete = Some(complete);
                state.default.slid = slid;
                build_bounded_floor_candidate(source, options, &mut SearchStop::never())?
            }
            _ => build_bounded_floor_candidate(source, options, &mut deadline.hard_stop())?,
        })
    } else {
        None
    };
    if let Some(step) = step {
        let reported_floor = state.default.complete.as_ref().or(floor.as_ref());
        step.finish(context.report_optional(reported_floor));
    }
    Ok(floor)
}

// Out of line: inlined, it keeps `select_candidate` from inlining into its
// one caller, which costs several KiB of code.
#[inline(never)]
fn run_bounded_phase(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    guaranteed_floor: Option<Candidate>,
    state: &mut RouteState,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let png_policy = if default_floor.uses_bounded_png_routes() && eligibility.parallel_routes {
        let floor_exposes_new_states = guaranteed_floor
            .as_ref()
            .is_some_and(|floor| floor_exposes_new_search_states(source.blocks, &floor.plans));
        bounded_png_max_policy(
            nonempty_block_count(source.blocks),
            floor_exposes_new_states,
            eligibility.deft4j,
            eligibility.narrow_source,
        )
    } else {
        BoundedPngMaxPolicy::default()
    };
    let bounded = options.exhaustive && default_floor.is_bounded();
    let step = bounded.then(|| progress.start("Bounded comparison routes"));
    let candidates = if bounded {
        match png_policy {
            BoundedPngMaxPolicy::GenericParallel => build_bounded_generic_max_candidates(
                source,
                options,
                deadline,
                progress,
                guaranteed_floor,
            )?,
            BoundedPngMaxPolicy::Standard | BoundedPngMaxPolicy::FloorExpansion => {
                let run_deft4j = eligibility.deft4j && deadline.can_start_route();
                let floor_expansion = png_policy == BoundedPngMaxPolicy::FloorExpansion;
                // Only the single-image PNG policy above, with parallel routes,
                // chooses floor expansion.
                let run_source_max =
                    floor_expansion && complete_png_parallel_source_max_work_class(source);
                let routes = BoundedRoutes {
                    preserve_complete_default: default_floor == DefaultFloor::CompleteThenBounded,
                    seeded_max: floor_expansion,
                    deft4j: run_deft4j,
                    narrow: eligibility.narrow_source,
                    source_max: run_source_max,
                    proven_feedback: run_source_max && eligibility.compact_proven_feedback,
                    parallel: eligibility.parallel_routes,
                };
                build_bounded_phase_candidates(
                    source,
                    options,
                    routes,
                    deadline,
                    progress,
                    guaranteed_floor,
                )?
            }
        }
    } else {
        // Every policy that prebuilds a floor is bounded.
        debug_assert!(guaranteed_floor.is_none());
        BoundedPhaseCandidates::default()
    };
    state.floor = candidates.floor;
    // The bounded phase builds a slid copy only when no endpoint was prebuilt.
    state.default.slid = candidates.slid_default.or(state.default.slid.take());
    state.floor_seeded = candidates.floor_seeded;
    state.deft4j = candidates.deft4j;
    state.narrow = candidates.narrow;
    state.source_max = candidates.source_max;
    state.proven_feedback = candidates.proven_feedback;
    state.suppress_later_source_max = candidates.suppress_later_source_max;
    state.completed_compact_split_parent = candidates.completed_compact_split_parent;
    if let Some(step) = step {
        step.finish_phase();
        for (name, candidate) in [
            ("Normal floor", state.floor.as_ref()),
            ("Columbo floor-seeded", state.floor_seeded.as_ref()),
            ("deft4j-derived source", state.deft4j.as_ref()),
            ("No-split source", state.narrow.as_ref()),
            ("Columbo source max", state.source_max.as_ref()),
            ("Columbo proven-feedback", state.proven_feedback.as_ref()),
        ] {
            if let Some(candidate) = candidate {
                progress.candidate(name, context.report(candidate));
            }
        }
    }
    Ok(())
}

/// Price the compact proven-feedback candidate (M3) if the bounded phase did
/// not, and merge it into the floor before source max runs.
fn run_proven_feedback_floor(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        deadline,
        progress,
        ..
    } = *context;
    let run = eligibility.compact_proven_feedback
        && state.proven_feedback.is_none()
        && deadline.can_start_route();
    let step = run.then(|| progress.start("Columbo proven-feedback floor"));
    if run {
        state.proven_feedback =
            build_compact_proven_feedback_candidate(source, options, &mut deadline.hard_stop())?;
    }
    if let Some(step) = step {
        step.finish(context.report_optional(state.proven_feedback.as_ref()));
    }
    // S0: only when proven feedback ties the floor's bytes but wins bits does
    // later source max use the integrated proven order to look for the next
    // byte. Larger blocks use that order inside the stream planner.
    state.integrated_compact_source_max = state
        .proven_feedback
        .as_ref()
        .zip(state.floor.as_ref())
        .is_some_and(|(proven, normal)| {
            proven.data.len() == normal.data.len() && proven.bits < normal.bits
        });
    // M3 waits on G0 or the route window, so Max keeps the floor it replaces.
    if let Some(proven_feedback) = state.proven_feedback.take() {
        replace_optional_keeping_parent(&mut state.floor, proven_feedback, options.exhaustive);
    }
    Ok(())
}

/// Decide whether compact split (M10c) applies and prepare its distinct
/// parents. This precedes choosing which route gets the remaining time, since
/// only a prepared parent shows that it meets the split's limits.
fn prepare_compact_split_seeds(context: &RouteContext<'_>, state: &mut RouteState) -> Result<()> {
    let source = context.source;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    state.weak_deft4j = context.default_floor.uses_bounded_png_routes()
        && state.deft4j.as_ref().is_some_and(|deft4j| {
            has_multiple_nonempty_blocks(source.blocks)
                && gain_is_below(
                    source.meaningful_bits,
                    deft4j.bits,
                    WEAK_DEFT4J_GAIN_BASIS_POINTS,
                )
        });
    if state.weak_deft4j {
        // Split pricing is not monotone in the parent's encoded size, so keep
        // each distinct parent.
        let completed = state.completed_compact_split_parent.as_deref();
        let normal_parent = state
            .floor
            .as_ref()
            .filter(|candidate| !compact_split_parent_is_completed(candidate, completed));
        let seeded_parent = state.floor_seeded.as_ref().filter(|seeded| {
            !compact_split_parent_is_completed(seeded, completed)
                && normal_parent.map_or(true, |normal| normal.data != seeded.data)
        });
        let deft4j_parent = state.deft4j.as_ref().filter(|deft4j| {
            !compact_split_parent_is_completed(deft4j, completed)
                && [normal_parent, seeded_parent]
                    .into_iter()
                    .flatten()
                    .all(|seed| seed.data != deft4j.data)
        });
        let prepare = |parent: Option<&Candidate>| {
            parent
                .map(|candidate| {
                    prepare_compact_source_split_seed(candidate, decoded_limit, identity)
                })
                .transpose()
                .map(Option::flatten)
        };
        state.split_seeds = CompactSplitSeeds {
            normal: prepare(normal_parent)?,
            seeded: prepare(seeded_parent)?,
            deft4j: prepare(deft4j_parent)?,
        };
    }
    if let Some(floor) = &mut state.floor {
        // Later phases need only the floor's bytes.
        floor.plans.clear();
    }
    Ok(())
}

/// Run compact split and balanced-tree cleanup (M10c, M4) on the completed
/// floor-seeded Max parent. The cleanup is deterministic, so it may run after
/// the soft deadline.
fn finish_floor_seeded_tree(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        deadline,
        ..
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    if eligibility.compact_tree {
        if let Some(seeded) = &mut state.floor_seeded {
            // A one-block source may have become a multi-block floor, which
            // the compact split can use but the one-block routes cannot.
            if let Some(split) = refine_with_compact_source_split_floor_until(
                seeded,
                options,
                decoded_limit,
                identity,
                &mut deadline.hard_stop(),
            )? {
                seeded.replace_if_smaller(split);
            }
            if let Some(mut tree) =
                refine_with_compact_balanced_tree_floor(seeded, options, decoded_limit, identity)?
            {
                if let Some(feedback) =
                    refine_with_compact_proven_feedback(&tree, options, decoded_limit, identity)?
                {
                    tree.replace_if_smaller(feedback);
                }
                seeded.replace_if_smaller(tree);
            }
        }
    }
    if let Some(seeded) = &mut state.floor_seeded {
        seeded.plans.clear();
    }
    Ok(())
}

/// Continue the floor-seeded lineage before weaker parents when it leads and is
/// not a Max fixed point (M7a).
fn continue_floor_seeded(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    // With parallel routes, run a pending compact split beside this
    // continuation so neither starves the other.
    let compact_split_pending = state.split_seeds.any();
    let overlap_compact_split = compact_split_pending && eligibility.parallel_routes;
    let continue_best = state.floor_seeded.as_ref().is_some_and(|seeded| {
        !seeded.max_planner_is_stable
            && state.floor.as_ref().is_some_and(|floor| {
                seeded.is_strictly_smaller_than(floor)
                    && floor_seeded_priority_with_structural_sibling(
                        floor.bits,
                        seeded.bits,
                        compact_split_pending,
                        overlap_compact_split,
                    )
            })
            && [
                state.deft4j.as_ref(),
                state.narrow.as_ref(),
                state.source_max.as_ref(),
            ]
            .into_iter()
            .flatten()
            .all(|other| !other.is_strictly_smaller_than(seeded))
    }) && deadline.can_start_route();
    // Run the deft4j refinement beside the continuation, which could otherwise
    // use up any longer deadline. This spawns at most two workers beside this
    // thread.
    let overlap_deft4j = independent_deft4j_refinement_can_overlap(
        continue_best,
        default_floor.uses_bounded_png_routes(),
        eligibility.parallel_routes,
        state.weak_deft4j || state.deft4j.is_some(),
    );
    let source_max = continuation_source_max(
        default_floor,
        eligibility.terminal_search_share,
        continue_best
            && eligibility.parallel_routes
            && state.source_max.is_none()
            && !state.suppress_later_source_max
            && deadline.can_start_route(),
    );
    let floor_seeded_step =
        continue_best.then(|| progress.start("Columbo floor-seeded continuation"));
    let split_step = (continue_best && overlap_compact_split)
        .then(|| progress.start("Columbo compact split floor"));
    let deft4j_step = overlap_deft4j.then(|| progress.start("deft4j-derived refinement"));
    let mut floor_seeded_changed = false;
    if continue_best {
        let refined = match source_max {
            ContinuationSourceMax::InsteadOfSiblings => {
                with_source_max_worker(context, state, |state| {
                    Ok(Some(refine_with_max_planner(
                        floor_seeded_parent(state),
                        options,
                        decoded_limit,
                        identity,
                        &mut deadline.hard_stop(),
                    )?))
                })?
            }
            ContinuationSourceMax::BesideSiblings => {
                with_source_max_worker(context, state, |state| {
                    continue_with_siblings(context, state, overlap_deft4j, overlap_compact_split)
                })?
            }
            ContinuationSourceMax::Later => {
                continue_with_siblings(context, state, overlap_deft4j, overlap_compact_split)?
            }
        };
        if let Some(refined) = refined {
            let seeded = state
                .floor_seeded
                .as_mut()
                .expect("continuation requires a floor-seeded candidate");
            floor_seeded_changed = seeded.replace_keeping_parent(refined, options.exhaustive);
        }
    }
    if let Some(step) = floor_seeded_step {
        step.finish(context.report_optional(state.floor_seeded.as_ref()));
    }
    if let Some(step) = split_step {
        step.finish(context.report_optional(state.compact_split.as_ref()));
    }
    if let Some(step) = deft4j_step {
        step.finish(context.report_optional(state.deft4j.as_ref()));
    }
    if floor_seeded_changed && state.weak_deft4j {
        // Prepare the changed parent unless it matches the normal or deft4j
        // seed.
        let seeds = &state.split_seeds;
        let completed = state.completed_compact_split_parent.as_deref();
        let refreshed = state
            .floor_seeded
            .as_ref()
            .filter(|seeded| {
                !compact_split_parent_is_completed(seeded, completed)
                    && [seeds.normal.as_ref(), seeds.deft4j.as_ref()]
                        .into_iter()
                        .flatten()
                        .all(|seed| seed.data != seeded.data)
            })
            .map(|seeded| prepare_compact_source_split_seed(seeded, decoded_limit, identity))
            .transpose()?
            .flatten();
        state.split_seeds.seeded = refreshed;
    }
    Ok(())
}

fn floor_seeded_parent(state: &RouteState) -> &Candidate {
    state
        .floor_seeded
        .as_ref()
        .expect("continuation requires a floor-seeded candidate")
}

/// Continue the floor-seeded parent beside the siblings that can overlap it:
/// the deft4j refinement, with compact split when that can overlap too, or
/// compact split alone; otherwise continue it on this thread.
fn continue_with_siblings(
    context: &RouteContext<'_>,
    state: &mut RouteState,
    overlap_deft4j: bool,
    overlap_compact_split: bool,
) -> Result<Option<Candidate>> {
    if overlap_deft4j {
        return continue_beside_deft4j_refinement(context, state, overlap_compact_split);
    }
    if overlap_compact_split {
        return continue_beside_compact_split(context, state);
    }
    let RouteContext {
        source,
        options,
        deadline,
        ..
    } = *context;
    Ok(Some(refine_with_max_planner(
        floor_seeded_parent(state),
        options,
        source.decoded_limit,
        source.identity,
        &mut deadline.hard_stop(),
    )?))
}

/// Run `continuation` while an original-source Max worker searches beside it,
/// and keep the worker's candidate for M12. Without a worker, source max can
/// still run serially later.
fn with_source_max_worker(
    context: &RouteContext<'_>,
    state: &mut RouteState,
    continuation: impl FnOnce(&mut RouteState) -> Result<Option<Candidate>>,
) -> Result<Option<Candidate>> {
    let RouteContext {
        source,
        options,
        deadline,
        progress,
        ..
    } = *context;
    let integrated_compact_source_max = state.integrated_compact_source_max;
    let (refined, source_max) =
        thread::scope(|scope| -> Result<(Option<Candidate>, Option<Candidate>)> {
            let source_worker =
                spawn_route(scope, "columbo-source-max-continuation", deadline, || {
                    build_source_max_candidate(
                        source,
                        options,
                        progress,
                        deadline,
                        integrated_compact_source_max,
                        &mut deadline.hard_stop(),
                    )
                });
            let refined = continuation(state);
            if refined.is_err() {
                deadline.cancel_routes();
            }
            let source_max = source_worker.map(join_route).transpose()?;
            Ok((refined?, source_max))
        })?;
    if let Some(source_max) = source_max {
        state.source_max = Some(source_max);
        state.suppress_later_source_max = true;
    }
    Ok(refined)
}

/// Continue the floor-seeded parent beside the deft4j-derived refinement,
/// and beside compact split when that sibling can also overlap.
fn continue_beside_deft4j_refinement(
    context: &RouteContext<'_>,
    state: &mut RouteState,
    overlap_compact_split: bool,
) -> Result<Option<Candidate>> {
    let RouteContext {
        source,
        options,
        deadline,
        ..
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    let RouteState {
        floor,
        floor_seeded,
        deft4j,
        narrow,
        split_seeds,
        weak_deft4j,
        ..
    } = state;
    let seeded = floor_seeded
        .as_ref()
        .expect("continuation requires a floor-seeded candidate");
    let (floor, narrow, split_seeds, weak_deft4j) =
        (floor.as_ref(), narrow.as_ref(), &*split_seeds, *weak_deft4j);
    let (refined, split, refinement_completed) = thread::scope(
        |scope| -> Result<(Option<Candidate>, Option<Candidate>, bool)> {
            let refinement_worker =
                spawn_route(scope, "columbo-deft4j-continuation", deadline, || {
                    refine_bounded_deft4j_lineage(
                        source,
                        options,
                        decoded_limit,
                        identity,
                        deadline,
                        floor,
                        narrow,
                        weak_deft4j,
                        false,
                        deft4j,
                    )
                });
            let Some(refinement_worker) = refinement_worker else {
                // The serial phase below runs the refinement.
                return Ok((None, None, false));
            };
            let split_worker = overlap_compact_split
                .then(|| {
                    spawn_route(
                        scope,
                        "columbo-compact-split-continuation",
                        deadline,
                        || split_seeds.build(context),
                    )
                })
                .flatten();
            let refined = refine_with_max_planner(
                seeded,
                options,
                decoded_limit,
                identity,
                &mut deadline.hard_stop(),
            );
            if refined.is_err() {
                deadline.cancel_routes();
            }
            join_route(refinement_worker)?;
            let split = match split_worker {
                Some(worker) => join_route(worker)?,
                None if overlap_compact_split => split_seeds.build(context)?,
                None => None,
            };
            Ok((Some(refined?), split, true))
        },
    )?;
    state.deft4j_refinement_completed = refinement_completed;
    if refinement_completed && overlap_compact_split {
        state.compact_split_attempted = true;
        state.split_seeds.clear();
    }
    if let Some(split) = split {
        replace_optional_if_smaller(&mut state.compact_split, split);
    }
    Ok(refined)
}

/// Continue the floor-seeded parent beside the compact split sibling.
fn continue_beside_compact_split(
    context: &RouteContext<'_>,
    state: &mut RouteState,
) -> Result<Option<Candidate>> {
    let RouteContext {
        source,
        options,
        deadline,
        ..
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    let seeded = floor_seeded_parent(state);
    let split_seeds = &state.split_seeds;
    let (refined, split) =
        thread::scope(|scope| -> Result<(Option<Candidate>, Option<Candidate>)> {
            let split_worker = spawn_route(
                scope,
                "columbo-compact-split-continuation",
                deadline,
                || split_seeds.build(context),
            );
            let Some(split_worker) = split_worker else {
                return split_seeds.build(context).map(|split| (None, split));
            };
            let refined = refine_with_max_planner(
                seeded,
                options,
                decoded_limit,
                identity,
                &mut deadline.hard_stop(),
            );
            if refined.is_err() {
                deadline.cancel_routes();
            }
            let split = join_route(split_worker)?;
            Ok((Some(refined?), split))
        })?;
    state.compact_split_attempted = true;
    state.split_seeds.clear();
    if let Some(split) = split {
        replace_optional_if_smaller(&mut state.compact_split, split);
    }
    Ok(refined)
}

/// Run the bounded follow-up routes (M10b, M2c), then finish compact split
/// serially if no concurrent route attempted it.
fn run_bounded_refinement(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    let run_bounded_refinement = default_floor.is_bounded() && deadline.can_start_route();
    let compact_split_work_possible = run_bounded_refinement
        && (state.split_seeds.any()
            // Refinement can expose an eligible parent even when no early
            // candidate qualifies.
            || (state.weak_deft4j && compact_dependent_deft4j_work_class(source)))
        // The hard-deadline fallback below may still finish one parent.
        || (state.weak_deft4j && !state.compact_split_attempted && !deadline.expired());
    let compact_split_step =
        compact_split_work_possible.then(|| progress.start("Columbo compact split floor"));
    // M2c takes the source-max worker's slot, so the follow-up spawns at most
    // two workers beside this thread; source max remains eligible later.
    let continue_best_narrow = run_bounded_refinement
        && state.narrow.as_ref().is_some_and(|narrow| {
            changed_narrow_parent_should_continue(
                candidate_exposes_new_parent(narrow, source),
                narrow,
                source,
            )
        })
        && deadline.can_start_route();
    let narrow_step = continue_best_narrow.then(|| progress.start("Columbo no-split continuation"));
    // Release the token plans before reparsing, so the models do not overlap
    // at peak memory.
    for candidate in [&mut state.deft4j, &mut state.narrow, &mut state.source_max]
        .into_iter()
        .flatten()
    {
        candidate.plans.clear();
    }
    let refinement_step = (run_bounded_refinement
        && !state.deft4j_refinement_completed
        && (state.weak_deft4j || state.deft4j.is_some()))
    .then(|| progress.start("deft4j-derived refinement"));
    if run_bounded_refinement {
        let routes = FollowUpRoutes {
            source_max: options.exhaustive
                && default_floor.allows_parallel_source_follow_up()
                && eligibility.parallel_routes
                && state.source_max.is_none()
                && !state.suppress_later_source_max
                && !continue_best_narrow
                && deadline.can_start_route(),
            narrow: continue_best_narrow,
            compact_split: state.split_seeds.any(),
        };
        let follow_up = if routes.source_max || routes.narrow || routes.compact_split {
            run_concurrent_follow_up(context, state, routes)?
        } else {
            if !state.deft4j_refinement_completed {
                refine_bounded_deft4j_lineage(
                    source,
                    options,
                    decoded_limit,
                    identity,
                    deadline,
                    state.floor.as_ref(),
                    state.narrow.as_ref(),
                    state.weak_deft4j,
                    false,
                    &mut state.deft4j,
                )?;
            }
            BoundedFollowUpCandidates::default()
        };
        state.compact_split_attempted |= follow_up.attempted_compact_split;
        // A deadline can stop the follow-up, so Max keeps an earlier split
        // that a follow-up split replaces.
        if let Some(compact_split) = follow_up.compact_split {
            replace_optional_keeping_parent(
                &mut state.compact_split,
                compact_split,
                options.exhaustive,
            );
        }
        if let Some(source_max) = follow_up.source_max {
            state.source_max = Some(source_max);
            state.suppress_later_source_max = true;
        }
        if let Some(continued) = follow_up.narrow {
            match state.narrow.as_mut() {
                Some(narrow) => {
                    narrow.replace_keeping_parent(continued, options.exhaustive);
                }
                None => state.narrow = Some(continued),
            }
        }
    }
    if let Some(step) = narrow_step {
        step.finish(context.report_optional(state.narrow.as_ref()));
    }
    if let Some(step) = refinement_step {
        step.finish(context.report_optional(state.deft4j.as_ref()));
    }
    // If no concurrent phase ran compact split, finish it serially before the
    // hard deadline; the `_until` variant keeps the parent if a split trial
    // runs out of grace.
    if state.weak_deft4j && !state.compact_split_attempted && !deadline.expired() {
        let completed = state.completed_compact_split_parent.as_deref();
        state.compact_split = match state.deft4j.as_ref() {
            Some(deft4j) if !compact_split_parent_is_completed(deft4j, completed) => {
                refine_with_compact_source_split_floor_until(
                    deft4j,
                    options,
                    decoded_limit,
                    identity,
                    &mut deadline.hard_stop(),
                )?
            }
            None => None,
            Some(_) => None,
        };
    }
    if let Some(step) = compact_split_step {
        step.finish(context.report_optional(state.compact_split.as_ref()));
    }
    // Max keeps the lineage candidate a winning split replaces: a deadline
    // before the split would have handed it over.
    if let Some(split) = state.compact_split.take() {
        replace_optional_keeping_parent(&mut state.deft4j, split, options.exhaustive);
    }
    Ok(())
}

/// Workers that run beside the deft4j-derived refinement.
#[derive(Clone, Copy)]
struct FollowUpRoutes {
    source_max: bool,
    narrow: bool,
    compact_split: bool,
}

/// Refine the deft4j lineage on this thread while the requested siblings run
/// on scoped workers. Every started worker joins before any error is returned.
fn run_concurrent_follow_up(
    context: &RouteContext<'_>,
    state: &mut RouteState,
    routes: FollowUpRoutes,
) -> Result<BoundedFollowUpCandidates> {
    let RouteContext {
        source,
        options,
        deadline,
        progress,
        ..
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    let RouteState {
        floor,
        deft4j,
        narrow,
        split_seeds,
        completed_compact_split_parent,
        weak_deft4j,
        integrated_compact_source_max,
        deft4j_refinement_completed,
        ..
    } = state;
    let (floor, narrow, split_seeds) = (floor.as_ref(), narrow.as_ref(), &*split_seeds);
    let completed_compact_split_parent = completed_compact_split_parent.as_deref();
    let (weak_deft4j, integrated_compact_source_max, deft4j_refinement_completed) = (
        *weak_deft4j,
        *integrated_compact_source_max,
        *deft4j_refinement_completed,
    );
    thread::scope(|scope| -> Result<BoundedFollowUpCandidates> {
        let source_worker = routes
            .source_max
            .then(|| {
                spawn_route(scope, "columbo-source-max-follow-up", deadline, || {
                    build_source_max_candidate(
                        source,
                        options,
                        progress,
                        deadline,
                        integrated_compact_source_max,
                        &mut deadline.hard_stop(),
                    )
                })
            })
            .flatten();
        let compact_worker = routes
            .compact_split
            .then(|| {
                spawn_route(scope, "columbo-compact-split-lineages", deadline, || {
                    split_seeds.build(context)
                })
            })
            .flatten();
        let narrow_worker = routes
            .narrow
            .then(|| {
                spawn_route(scope, "columbo-no-split-continuation", deadline, || {
                    continue_no_split(context, narrow)
                })
            })
            .flatten();
        let refinement = if deft4j_refinement_completed {
            Ok(())
        } else {
            refine_bounded_deft4j_lineage(
                source,
                options,
                decoded_limit,
                identity,
                deadline,
                floor,
                narrow,
                weak_deft4j,
                routes.compact_split,
                deft4j,
            )
        };
        if refinement.is_err() {
            deadline.cancel_routes();
        }
        // A different refined topology is another split parent. Price it
        // while source max runs, if soft time remains or it strictly beats
        // every early parent.
        let dependent_split = if refinement.is_ok() && weak_deft4j {
            deft4j.as_ref().and_then(|deft4j| {
                let duplicates_early_seed = split_seeds
                    .as_refs()
                    .into_iter()
                    .flatten()
                    .any(|seed| seed.data == deft4j.data)
                    || compact_split_parent_is_completed(deft4j, completed_compact_split_parent);
                let improves_early_seeds =
                    split_seeds.as_refs().into_iter().flatten().all(|seed| {
                        is_strictly_better(
                            deft4j.data.len(),
                            deft4j.bits,
                            seed.data.len(),
                            seed.bits,
                        )
                    });
                (!duplicates_early_seed && (improves_early_seeds || deadline.can_start_route()))
                    .then(|| {
                        refine_with_compact_source_split_floor(
                            deft4j,
                            options,
                            decoded_limit,
                            identity,
                        )
                    })
            })
        } else {
            None
        };
        let source_max = match source_worker {
            Some(worker) => Some(join_route(worker)?),
            None => None,
        };
        let narrow_continuation = match narrow_worker {
            Some(worker) => join_route(worker),
            None if routes.narrow => continue_no_split(context, narrow),
            None => Ok(None),
        }?;
        let attempted_compact_split = routes.compact_split || dependent_split.is_some();
        let early_split = match compact_worker {
            Some(worker) => join_route(worker),
            None => split_seeds.build(context),
        };
        refinement?;
        let mut compact_split = early_split?;
        // Unless it beats every early parent, the dependent split waits on G0,
        // so Max keeps the early split it replaces.
        if let Some(result) = dependent_split {
            if let Some(candidate) = result? {
                replace_optional_keeping_parent(&mut compact_split, candidate, options.exhaustive);
            }
        }
        Ok(BoundedFollowUpCandidates {
            source_max,
            attempted_compact_split,
            compact_split,
            narrow: narrow_continuation,
        })
    })
}

/// Continue a changed no-split parent once with the same no-split route.
fn continue_no_split(
    context: &RouteContext<'_>,
    narrow: Option<&Candidate>,
) -> Result<Option<Candidate>> {
    let narrow = narrow.expect("scheduled no-split continuation");
    let deadline = context.deadline;
    let mut route_stop = deadline.hard_stop();
    let mut refinement_stop = deadline.hard_stop();
    refine_with_no_split_route(
        narrow,
        context.options,
        context.source.decoded_limit,
        context.source.identity,
        &mut route_stop,
        &mut refinement_stop,
    )
}

/// Fold the no-split candidate into the deft4j lineage, first running the
/// terminal tree floors on a changed topology that would otherwise lose. Max
/// keeps the candidate a winner replaces, which a shorter no-split route could
/// have left in place, and a loser's own kept candidates.
fn close_no_split_lineage(context: &RouteContext<'_>, state: &mut RouteState) -> Result<()> {
    let RouteContext {
        source,
        options,
        progress,
        ..
    } = *context;
    if let Some(deft4j) = &mut state.deft4j {
        deft4j.plans.clear();
    }
    if let Some(mut narrow) = state.narrow.take() {
        // A winner gets the tree floors later, at Max's terminal stage.
        let narrow_would_be_retained = [
            state.floor.as_ref(),
            state.floor_seeded.as_ref(),
            state.deft4j.as_ref(),
            state.source_max.as_ref(),
            state.default.complete.as_ref(),
        ]
        .into_iter()
        .flatten()
        .all(|other| narrow.is_strictly_smaller_than(other));
        if candidate_exposes_new_parent(&narrow, source) && !narrow_would_be_retained {
            narrow = improve_with_terminal_tree_floors(
                source,
                options,
                context.timed(),
                progress,
                narrow,
            )?;
        }
        replace_optional_keeping_parent(&mut state.deft4j, narrow, options.exhaustive);
    }
    Ok(())
}

/// Select the incumbent every later route must strictly improve. The complete
/// Default endpoint joins the comparison here, after the bounded Max routes,
/// because seeding them from it can lead to a different local optimum.
fn establish_comparison_floor(
    context: &RouteContext<'_>,
    state: &mut RouteState,
) -> Result<Candidate> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    if let Some(complete_default) = state.default.complete.take() {
        replace_optional_if_smaller(&mut state.floor, complete_default);
    }

    let initial_step = state.floor.is_none().then(|| {
        progress.start(if options.exhaustive {
            "Normal comparison floor"
        } else {
            "Normal route"
        })
    });
    let mut candidate = if let Some(floor) = state.floor.take() {
        floor
    } else if options.exhaustive {
        // Max finishes the Default route first; it stays the floor even when
        // the deadline cuts optional search.
        match default_floor {
            DefaultFloor::Complete => {
                let floors = build_complete_default_floor_candidate(
                    source,
                    options,
                    progress,
                    context.timed(),
                )?;
                state.default.retain(floors)
            }
            DefaultFloor::MandatoryComplete => build_candidate(
                source,
                options,
                DEFAULT_RAW_REPLAY_LIMIT,
                &mut SearchStop::never(),
            )?,
            DefaultFloor::CompleteThenBounded
            | DefaultFloor::Shared
            | DefaultFloor::SharedExact
            | DefaultFloor::ApngDefault
            | DefaultFloor::ApngMax
            | DefaultFloor::Established => {
                build_bounded_floor_candidate(source, options, &mut deadline.hard_stop())?
            }
        }
    } else if default_floor == DefaultFloor::ApngDefault {
        // Leave replay and the endpoint-proven lineage to Max, so APNG
        // Default cost does not grow with every frame's route count.
        build_apng_default_candidate(source, options, &mut deadline.hard_stop())?
    } else if default_floor == DefaultFloor::MandatoryComplete {
        build_candidate(
            source,
            options,
            DEFAULT_RAW_REPLAY_LIMIT,
            &mut SearchStop::never(),
        )?
    } else {
        build_candidate(
            source,
            options,
            DEFAULT_RAW_REPLAY_LIMIT,
            &mut deadline.hard_stop(),
        )?
    };
    if let Some(step) = initial_step {
        step.finish(Some(context.report(&candidate)));
    }
    // Default adds D1–D3 and the terminal tree floors, except for
    // `ApngDefault`, for the same per-frame reason. Max skips D1–D3 for APNG
    // too, but closes its final incumbent with the tree floors.
    if !options.exhaustive && default_floor != DefaultFloor::ApngDefault {
        let floor_work = if default_floor == DefaultFloor::MandatoryComplete {
            DefaultFloorWork::Mandatory
        } else {
            context.timed()
        };
        candidate =
            improve_default_floor_with_feedback(source, options, floor_work, progress, candidate)?;
    }
    Ok(candidate)
}

/// Run the terminal tree floors on a losing contender before comparing it,
/// since a different topology may win only after them. A winner gets the same
/// work at the end of Max.
fn close_losing_topology(
    context: &RouteContext<'_>,
    incumbent: &Candidate,
    contender: Candidate,
) -> Result<Candidate> {
    if contender.is_strictly_smaller_than(incumbent) {
        return Ok(contender);
    }
    improve_with_terminal_tree_floors(
        context.source,
        context.options,
        context.timed(),
        context.progress,
        contender,
    )
}

/// Compare the floor-seeded and deft4j-derived topologies with the incumbent,
/// first building the deft4j candidate (M1) for `Complete`, which has no
/// bounded phase.
fn merge_independent_topologies(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
    candidate: &mut Candidate,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    if eligibility.deft4j && default_floor == DefaultFloor::Complete && deadline.can_start_route() {
        let deft4j_step = progress.start("deft4j-derived source route");
        state.deft4j = build_deft4j_source_candidate(source, options, &mut deadline.hard_stop())?;
        deft4j_step.finish(context.report_optional(state.deft4j.as_ref()));
    }

    if let Some(seeded) = state.floor_seeded.take() {
        let seeded = close_losing_topology(context, candidate, seeded)?;
        candidate.replace_keeping_parent(seeded, options.exhaustive);
    }

    if let Some(mut deft4j) = state.deft4j.take() {
        deft4j.plans.clear();
        let deft4j = close_losing_topology(context, candidate, deft4j)?;
        candidate.replace_keeping_parent(deft4j, options.exhaustive);
    }
    Ok(())
}

/// Run the fragmented collection route (M11). A 4,096-token collection can
/// start slightly larger but reach a better layout after strict replays.
fn run_fragmented_collection(context: &RouteContext<'_>, candidate: &mut Candidate) -> Result<()> {
    let RouteContext {
        source,
        options,
        deadline,
        progress,
        ..
    } = *context;
    let run = options.exhaustive && deadline.can_start_route();
    let step = run.then(|| progress.start("Columbo fragmented collection"));
    let mut fragmented = if run {
        fragmented_collect_seed(source.blocks, source.compressed.len(), 0, options)
            .map(|plans| {
                let replay_options = options.without_exhaustive();
                build_candidate_from_plans(
                    source,
                    plans,
                    &replay_options,
                    MAX_RAW_REPLAY_LIMIT,
                    ReplayPlanner::Fragmented,
                    &mut deadline.hard_stop(),
                )
                .map(|candidate| candidate.named("Columbo fragmented collection"))
            })
            .transpose()?
    } else {
        None
    };
    if let Some(step) = step {
        step.finish(context.report_optional(fragmented.as_ref()));
    }
    if let Some(fragmented) = &mut fragmented {
        fragmented.plans.clear();
    }
    if let Some(fragmented) = fragmented {
        candidate.replace_keeping_parent(fragmented, options.exhaustive);
    }
    Ok(())
}

/// Run original-source Max (M12) and the rewritten-seed refinement (M13).
/// Returns a compact source-max parent whose split (M10d) is deferred.
fn run_max_source_routes(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
    candidate: &mut Candidate,
) -> Result<Option<Candidate>> {
    // Comparison and the replay seed need only the encoded bytes.
    candidate.plans.clear();
    let (deferred_split_parent, source_max_stabilized_incumbent) =
        merge_source_max(context, eligibility, state, candidate)?;
    candidate.plans.clear();
    refine_rewritten_seed(context, candidate, source_max_stabilized_incumbent)?;
    Ok(deferred_split_parent)
}

/// Compare the original-source Max lineage with the incumbent (M12). It runs
/// before a rewritten seed can spend the remaining time on one large merged
/// block. Returns the deferred split parent and whether source max proved the
/// incumbent's exact encoding stable.
fn merge_source_max(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    state: &mut RouteState,
    candidate: &mut Candidate,
) -> Result<(Option<Candidate>, bool)> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let source_max = if let Some(max_candidate) = state.source_max.take() {
        Some(max_candidate)
    } else {
        let run_source_max = !state.suppress_later_source_max && deadline.can_start_route();
        if run_source_max {
            Some(build_source_max_candidate(
                source,
                options,
                progress,
                deadline,
                state.integrated_compact_source_max,
                &mut deadline.hard_stop(),
            )?)
        } else {
            None
        }
    };
    let Some(mut max_candidate) = source_max else {
        return Ok((None, false));
    };
    let replaced_parents = std::mem::take(&mut max_candidate.replaced_parents);
    // M10d: save a compact parent to split after the timed routes, so the
    // split cannot take their time.
    let mut deferred_split_parent = None;
    if default_floor.owns_terminal_stream_time()
        && max_candidate.data.len() <= COMPACT_SPLIT_FLOOR_MAX_COMPRESSED
        && !compact_split_parent_is_completed(
            &max_candidate,
            state.completed_compact_split_parent.as_deref(),
        )
    {
        let mut parent = max_candidate.clone();
        parent.plans.clear();
        parent.block_report = None;
        deferred_split_parent = Some(parent);
    }

    // The incumbent comes from routes that ran in their own time: a deadline
    // that stopped them sooner could have let source max win, and no closed
    // size shows which candidate finishes smallest, so Max keeps whichever
    // loses for its finishing steps (M14).
    let max_candidate = close_source_max_topology(context, eligibility, candidate, max_candidate)?;
    let mut stabilized = candidate.is_encoding_stabilized_by(&max_candidate);
    candidate.replace_keeping_both(max_candidate, options.exhaustive);

    // A deadline can stop source max after any replay and hand over that
    // parent, and a better parent can finish worse. Closing each parent the
    // replays replaced keeps a longer search from ending above a shorter one,
    // and a deadline before a close would have handed over the incumbent a
    // winning parent replaces, so Max keeps that incumbent. A losing parent
    // is kept too, for the same reason as a losing result above. A winning
    // parent is a new encoding, which no Max fixed point covers.
    for parent in replaced_parents {
        if !deadline.can_start_route() {
            break;
        }
        let parent = close_source_max_topology(context, eligibility, candidate, parent)?;
        if candidate.replace_keeping_both(parent, options.exhaustive) {
            stabilized = false;
        }
    }
    Ok((deferred_split_parent, stabilized))
}

/// Close one source-max candidate against the incumbent, after the compact
/// balanced-tree cleanup (M4): a smaller proven-feedback endpoint can hide the
/// balanced-tree win reachable from source max.
fn close_source_max_topology(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    incumbent: &Candidate,
    mut max_candidate: Candidate,
) -> Result<Candidate> {
    let RouteContext {
        source,
        options,
        progress,
        ..
    } = *context;
    let (decoded_limit, identity) = (source.decoded_limit, source.identity);
    if eligibility.compact_tree {
        let tree_step = progress.start("Columbo source-max balanced-tree floor");
        let mut tree = refine_with_compact_balanced_tree_floor(
            &max_candidate,
            options,
            decoded_limit,
            identity,
        )?;
        if let Some(candidate) = tree.as_mut() {
            if let Some(feedback) =
                refine_with_compact_proven_feedback(candidate, options, decoded_limit, identity)?
            {
                candidate.replace_if_smaller(feedback);
            }
        }
        tree_step.finish(context.report_optional(tree.as_ref()));
        if let Some(tree) = tree {
            max_candidate.replace_if_smaller(tree);
        }
    }
    close_losing_topology(context, incumbent, max_candidate)
}

/// Run one Max pass from the selected rewritten seed (M13), whose match choices
/// and boundaries can expose further Max transformations.
fn refine_rewritten_seed(
    context: &RouteContext<'_>,
    candidate: &mut Candidate,
    source_max_stabilized_incumbent: bool,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        deadline,
        progress,
        ..
    } = *context;
    let seed_selected = options.strict || candidate.is_strictly_smaller_than_source(source);
    let max_seed_is_stable = candidate.max_planner_is_stable || source_max_stabilized_incumbent;
    if seed_selected && max_seed_is_stable {
        progress.skipped(
            "Columbo rewritten-seed refinement",
            "exact max-planner fixed point already established",
        );
    }
    let run_seeded = seed_selected && !max_seed_is_stable && deadline.can_start_route();
    if !run_seeded {
        return Ok(());
    }
    let step = progress.start("Columbo rewritten-seed refinement");
    let seeded = refine_with_max_planner(
        candidate,
        options,
        source.decoded_limit,
        source.identity,
        &mut deadline.hard_stop(),
    )?;
    step.finish(Some(context.report(&seeded)));
    candidate.replace_keeping_parent(seeded, options.exhaustive);
    Ok(())
}

/// Price the complementary no-split pruning policy (M2 late; see
/// [`super::CUMULATIVE_NO_SPLIT_MIN_SOURCE_BLOCKS`]) as its own topology.
fn run_complementary_no_split(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    candidate: &mut Candidate,
) -> Result<()> {
    let RouteContext {
        source,
        options,
        default_floor,
        deadline,
        progress,
    } = *context;
    let run = options.exhaustive
        && default_floor.uses_bounded_png_routes()
        && eligibility.narrow_source
        && deadline.can_start_route();
    if !run {
        return Ok(());
    }
    let step = progress.start("Columbo complementary no-split route");
    let mut route_stop = deadline.hard_stop();
    let mut refinement_stop = deadline.hard_stop();
    let complementary = build_complementary_narrow_source_candidate(
        source,
        options,
        &mut route_stop,
        &mut refinement_stop,
    )?;
    let Some(contender) = complementary else {
        step.finish(None);
        return Ok(());
    };
    let contender = close_losing_topology(context, candidate, contender)?;
    step.finish(Some(context.report(&contender)));
    candidate.replace_keeping_parent(contender, options.exhaustive);
    Ok(())
}

/// Run the final balanced-tree cleanup (M4) on the selected candidate. It
/// waits on G0, so a deadline could have handed over the candidate it
/// replaces, which Max keeps.
fn run_compact_balanced_tree(
    context: &RouteContext<'_>,
    eligibility: &RouteEligibility,
    candidate: &mut Candidate,
) -> Result<()> {
    if !(eligibility.compact_tree && context.deadline.can_start_route()) {
        return Ok(());
    }
    let tree_step = context
        .progress
        .start("Columbo compact balanced-tree floor");
    let tree = refine_with_compact_balanced_tree_floor(
        candidate,
        context.options,
        context.source.decoded_limit,
        context.source.identity,
    )?;
    tree_step.finish(context.report_optional(tree.as_ref()));
    if let Some(tree) = tree {
        candidate.replace_keeping_parent(tree, context.options.exhaustive);
    }
    Ok(())
}

/// Price the split of the saved compact source-max parent (M10d) after every
/// ordinary timed route. Source max can end at a different endpoint from the
/// deft4j parent split earlier. The `_until` variant uses any remaining
/// allowance, or its deterministic one-block rescue after the hard stop. A
/// deadline can stop the split, so Max keeps the candidate a split replaces.
fn run_deferred_source_max_split(
    context: &RouteContext<'_>,
    deadlines: &StreamDeadlines,
    parent: &Candidate,
    candidate: &mut Candidate,
) -> Result<()> {
    let deadline = context.deadline;
    let split_step = context
        .progress
        .start("Columbo source-max compact split floor");
    // After a primary-phase yield, allow only the cheap coarse rescue, so
    // exhaustive split pricing cannot spend the terminal share.
    let mut split_stop =
        if deadlines.reserve_terminal && deadline.expired() && deadlines.terminal.can_start_route()
        {
            SearchStop::always()
        } else {
            deadline.hard_stop()
        };
    let split = refine_with_terminal_source_split_floor_until(
        parent,
        context.options,
        context.source.decoded_limit,
        context.source.identity,
        &mut split_stop,
    )?;
    split_step.finish(context.report_optional(split.as_ref()));
    if let Some(split) = split {
        candidate.replace_keeping_parent(split, context.options.exhaustive);
    }
    Ok(())
}

/// Apply the terminal tree floors (Max only), then the terminal methods, then
/// the tree floors once more (R18), then, for `ApngDefault`, R2–R5. Max then
/// finishes the candidates its search replaced the same way, and closes with
/// the tree floors each candidate the terminal sweeps replaced.
fn finish_terminal_searches(
    context: &RouteContext<'_>,
    deadlines: &StreamDeadlines,
    mut candidate: Candidate,
    mut alternates: Option<&mut Vec<Candidate>>,
) -> Result<Candidate> {
    let RouteContext {
        source,
        options,
        progress,
        ..
    } = *context;
    // Default runs these floors inside `improve_default_floor_with_feedback`.
    if !options.exhaustive {
        return finish_closed_candidate(context, deadlines, candidate);
    }
    let terminal_deadline = deadlines.terminal_work();
    let terminal_work = DefaultFloorWork::Timed(terminal_deadline);

    // A deadline could have handed any distinct complete candidate the search
    // replaced to these same steps, and neither the tree floors nor the
    // terminal methods are monotone in their starting size, so no closed size
    // shows which parent finishes smallest. Max therefore finishes its
    // incumbent first, then each parent, newest first, while terminal work may
    // start, keeping the smaller endpoint; a tie keeps the earlier one. This is
    // terminal work, so a G0t share's primary deadline does not stop it.
    let mut parents: Vec<Candidate> = Vec::new();
    for parent in std::mem::take(&mut candidate.replaced_parents) {
        if parent.data != candidate.data && parents.iter().all(|kept| kept.data != parent.data) {
            parents.push(parent);
        }
    }
    let candidate =
        improve_with_terminal_tree_floors(source, options, terminal_work, progress, candidate)?;
    let mut finished = finish_closed_candidate(context, deadlines, candidate)?;
    let mut swept = std::mem::take(&mut finished.replaced_parents);
    let mut unstarted = parents;
    while let Some(parent) = unstarted.pop() {
        if !terminal_deadline.can_start_route() {
            unstarted.push(parent);
            break;
        }
        let parent =
            improve_with_terminal_tree_floors(source, options, terminal_work, progress, parent)?;
        let mut parent = finish_closed_candidate(context, deadlines, parent)?;
        swept.append(&mut parent.replaced_parents);
        keep_smaller(&mut finished, parent, alternates.as_deref_mut());
    }
    // The terminal sweeps keep each candidate a method that needs a route
    // start replaced: a deadline just before that method would have handed it
    // to the finishing steps that need none, R1c and R13–R18, and those are
    // not monotone in their starting size. A stream that finalizes replaced
    // candidates has closed them between its sweeps, so only those a deadline
    // left unclosed reach here. A parent whose finish could not
    // start above is in the same position, since a deadline just before the
    // route that replaced it would have handed it to those steps; the parents
    // come first, as the oldest. Each candidate is closed with the tree floors
    // first; a stream that owns its time, or an APNG Max frame, then also
    // gives each one those steps, newest first, under a deadline that lets no
    // route start, since either close can end lower. The other policies stop
    // at the floors: as for M10d, no container member or metadata stream may
    // use time reserved for later streams. All of this is linear finalization
    // until the hard stop after the endpoints are complete, so it can only
    // make the result smaller; a tie keeps the endpoint. A Max stream reserves
    // part of its file's allowance for Default re-plans, so its own grace can
    // reach past the file's timeout: no close starts after that, and one in
    // flight finishes. An APNG frame's allowance is a slice of its lane's, so
    // its closes keep to the frame's own hard stop.
    let mut distinct: Vec<Candidate> = Vec::new();
    for replaced in unstarted.into_iter().chain(swept) {
        if replaced.data != finished.data && distinct.iter().all(|kept| kept.data != replaced.data)
        {
            distinct.push(replaced);
        }
    }
    for replaced in &distinct {
        if !kept_close_may_start(context.default_floor, terminal_work) {
            break;
        }
        let closed = improve_with_terminal_tree_floors(
            source,
            options,
            terminal_work,
            progress,
            replaced.clone(),
        )?;
        keep_smaller(&mut finished, closed, alternates.as_deref_mut());
    }
    if context.default_floor.finalizes_replaced_candidates() {
        let finalization = terminal_deadline.finalization_only();
        for replaced in distinct.into_iter().rev() {
            if !kept_close_may_start(context.default_floor, terminal_work) {
                break;
            }
            let mut replaced = finish_candidate_by(context, &finalization, replaced)?;
            replaced.replaced_parents.clear();
            keep_smaller(&mut finished, replaced, alternates.as_deref_mut());
        }
    }
    finished.replaced_parents.clear();
    Ok(finished)
}

/// Keep the smaller of `finished` and `contender`, and the other, bytes only,
/// among the `alternates` the Default re-plan (M16) may start from: the four
/// smallest distinct losers, smallest first.
fn keep_smaller(
    finished: &mut Candidate,
    contender: Candidate,
    alternates: Option<&mut Vec<Candidate>>,
) {
    const ALTERNATES: usize = 4;
    let mut loser = if contender.is_strictly_smaller_than(finished) {
        std::mem::replace(finished, contender)
    } else {
        contender
    };
    let Some(alternates) = alternates else {
        return;
    };
    if loser.data == finished.data || alternates.iter().any(|kept| kept.data == loser.data) {
        return;
    }
    loser.replaced_parents.clear();
    loser.plans = Vec::new();
    loser.block_report = None;
    // Smallest first; a tie keeps the earlier one first.
    let position = alternates
        .iter()
        .position(|kept| loser.is_strictly_smaller_than(kept))
        .unwrap_or(alternates.len());
    if position < ALTERNATES {
        alternates.truncate(ALTERNATES - 1);
        alternates.insert(position, loser);
    }
}

/// Whether the final close of another kept candidate may start: linear
/// finalization still may and, outside an APNG frame, the file's timeout has
/// not passed.
fn kept_close_may_start(default_floor: DefaultFloor, terminal_work: DefaultFloorWork<'_>) -> bool {
    terminal_work.can_finalize()
        && (default_floor == DefaultFloor::ApngMax
            || !crate::deflate::current_settled_streams()
                .is_some_and(|settled| settled.default_replans_ended()))
}

/// The terminal methods, then the tree floors once more (R18), then, for
/// `ApngDefault`, R2–R5.
fn finish_closed_candidate(
    context: &RouteContext<'_>,
    deadlines: &StreamDeadlines,
    candidate: Candidate,
) -> Result<Candidate> {
    finish_candidate_by(context, deadlines.terminal_work(), candidate)
}

/// [`finish_closed_candidate`] under the given terminal deadline.
fn finish_candidate_by(
    context: &RouteContext<'_>,
    terminal_deadline: &Deadline,
    candidate: Candidate,
) -> Result<Candidate> {
    let RouteContext {
        source,
        options,
        default_floor,
        progress,
        ..
    } = *context;
    let terminal_work = DefaultFloorWork::Timed(terminal_deadline);
    let restoration_work = if default_floor == DefaultFloor::MandatoryComplete {
        DefaultFloorWork::Mandatory
    } else {
        terminal_work
    };
    let header_fit = if !options.exhaustive && default_floor == DefaultFloor::ApngDefault {
        HeaderFit::AfterTreeFloors
    } else {
        HeaderFit::InSweep
    };
    // Max keeps what the sweeps replace for `finish_terminal_searches`. A
    // stream that finalizes replaced candidates closes them between its
    // sweeps, so only those a deadline leaves unclosed wait for that final
    // close.
    let mut closes = (options.exhaustive && default_floor.finalizes_replaced_candidates())
        .then(|| SweepCloses::new(terminal_deadline));
    let mut fitted = (0, 0);
    let candidate = improve_with_terminal_searches_noting_fit(
        source,
        options,
        restoration_work,
        terminal_work,
        progress,
        header_fit,
        options.exhaustive,
        &mut fitted,
        closes.as_mut(),
        candidate,
    )?;
    // R18: the blocks R13–R17 cut, merged or re-spelled have not had the
    // bounded-depth and compact tree families, nor have APNG Default frames,
    // which skip the first floors.
    let mut candidate =
        improve_with_terminal_tree_floors(source, options, terminal_work, progress, candidate)?;
    // Max repeats its sweeps (R12) and the whole file (M15) instead.
    if options.exhaustive {
        // A closed candidate replaces the endpoint only when strictly
        // smaller, and the endpoint's unclosed candidates stay.
        if let Some(mut closed) = closes.and_then(SweepCloses::into_smallest) {
            if closed.is_strictly_smaller_than(&candidate) {
                closed.replaced_parents = std::mem::take(&mut candidate.replaced_parents);
                candidate = closed;
            }
        }
        return Ok(candidate);
    }
    let mut parse_cache = TerminalParseCache::default();
    if header_fit == HeaderFit::InSweep {
        return improve_with_closing_header_fit(
            source,
            options,
            restoration_work,
            progress,
            &mut parse_cache,
            fitted,
            candidate,
        );
    }
    improve_with_final_header_fit(
        source,
        options,
        restoration_work,
        progress,
        &mut parse_cache,
        candidate,
    )
}

#[cfg(test)]
mod tests;
