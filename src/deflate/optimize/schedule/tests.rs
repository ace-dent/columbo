// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::time::{Duration, Instant};

use super::super::test_support::{comparison_candidate, near_uniform_literal_tokens};
use super::super::{emit_plans, MAX_TERMINAL_HEADER_MAX_BYTES};
use super::*;
use crate::deflate::block::plan_block;
use crate::deflate::model::{SourceBlockType, Token};
use crate::deflate::stop::{timeout_grace, SearchStop};

/// One stored byte followed by an empty final fixed block.
const TWO_BLOCK_RAW: &[u8] = &[0x00, 0x01, 0x00, 0xfe, 0xff, b'x', 0x03, 0x00];

fn parsed_source() -> ParsedStream {
    parse_stream(TWO_BLOCK_RAW, 1 << 20).unwrap()
}

fn max_options(timeout: Duration) -> Options {
    Options {
        exhaustive: true,
        timeout,
        ..Options::default()
    }
}

#[test]
fn reserved_terminal_work_gives_the_primary_window_no_grace() {
    let parsed = parsed_source();
    let started = Instant::now();
    let options = max_options(Duration::from_secs(100));
    let grace = timeout_grace(options.timeout);
    assert_eq!(grace, Duration::from_secs(11));
    // Four fifths, or nineteen twentieths of a frame's slice, less the grace.
    for (floor, primary) in [
        (DefaultFloor::Complete, Duration::from_secs(69)),
        (DefaultFloor::CompleteThenBounded, Duration::from_secs(69)),
        (DefaultFloor::ApngMax, Duration::from_secs(84)),
    ] {
        let deadlines = StreamDeadlines::new(started, grace, &options, floor, &parsed);
        assert!(deadlines.reserve_terminal, "{floor:?}");
        assert_eq!(deadlines.primary.duration, primary, "{floor:?}");
        assert_eq!(deadlines.primary.grace, Duration::ZERO, "{floor:?}");
        assert_eq!(deadlines.terminal.duration, options.timeout, "{floor:?}");
        assert_eq!(deadlines.terminal.grace, grace, "{floor:?}");
        assert!(std::ptr::eq(deadlines.terminal_work(), &deadlines.terminal));
    }
}

#[test]
fn a_finalization_share_ends_route_searches_with_the_primary_window() {
    // One byte past the terminal class leaves only the finalization share.
    let mut parsed = parsed_source();
    parsed.consumed = MAX_TERMINAL_HEADER_MAX_BYTES + 1;
    // The primary window has passed by the time it is read, and the grace
    // has not.
    let options = max_options(Duration::from_nanos(20));
    let grace = Duration::from_secs(60);
    for (floor, searches_end) in [
        (DefaultFloor::Complete, true),
        (DefaultFloor::CompleteThenBounded, true),
        (DefaultFloor::Established, true),
        // An APNG frame keeps its stage grace for a search in flight.
        (DefaultFloor::ApngMax, false),
    ] {
        let deadlines = StreamDeadlines::new(Instant::now(), grace, &options, floor, &parsed);
        assert_eq!(deadlines.share, TerminalShare::Finalization, "{floor:?}");
        assert_eq!(deadlines.primary.duration, Duration::from_nanos(19));
        assert_eq!(deadlines.primary.grace, grace, "{floor:?}");
        assert_eq!(
            deadlines.primary.hard_stop().reached(),
            searches_end,
            "{floor:?}"
        );
        // Finishing work and linear finalization keep the grace.
        assert!(!deadlines.primary.finishing_stop().reached(), "{floor:?}");
        assert!(!deadlines.terminal.hard_stop().reached(), "{floor:?}");
    }
}

#[test]
fn no_kept_close_starts_after_the_file_timeout() {
    // The stream's own deadline has passed and its grace has not, so linear
    // finalization may still start.
    let deadline = Deadline::with_grace(Instant::now(), Duration::ZERO, Duration::from_secs(60));
    let work = DefaultFloorWork::Timed(&deadline);
    let floor = DefaultFloor::CompleteThenBounded;
    assert!(work.can_finalize());
    assert!(kept_close_may_start(floor, work));

    let settled = std::sync::Arc::new(crate::deflate::SettledStreams::default());
    let within_as = |floor, settled: &std::sync::Arc<crate::deflate::SettledStreams>| {
        crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(settled)), || {
            kept_close_may_start(floor, work)
        })
    };
    let within = |settled| within_as(floor, settled);
    // A file with no timeout noted, or one still ahead, starts the close.
    assert!(within(&settled));
    settled.set_default_replans_end(Instant::now() + Duration::from_secs(60), Duration::ZERO);
    assert!(within(&settled));
    // Once the file's timeout has passed, none starts.
    settled.set_default_replans_end(Instant::now(), Duration::ZERO);
    assert!(!within(&settled));
    // An APNG frame keeps to its own hard stop.
    assert!(within_as(DefaultFloor::ApngMax, &settled));
    // Nor once the stream's hard stop has, whatever the file's timeout.
    let spent = Deadline::with_grace(Instant::now(), Duration::ZERO, Duration::ZERO);
    assert!(!kept_close_may_start(
        floor,
        DefaultFloorWork::Timed(&spent)
    ));
}

#[test]
fn a_call_holding_a_file_grace_moves_by_its_own_allowance_grace() {
    let parsed = parsed_source();
    let started = Instant::now();
    let options = max_options(Duration::from_secs(10));
    // A container's last stream, or an APNG lane's last frame, holds the rest
    // of the file's grace, which can be many times its slice. Its primary
    // window moves by the 2 seconds a 10-second stream has on its own.
    let grace = Duration::from_secs(100);
    for (floor, primary) in [
        (DefaultFloor::Complete, Duration::from_secs(6)),
        (DefaultFloor::ApngMax, Duration::from_millis(7_500)),
    ] {
        let deadlines = StreamDeadlines::new(started, grace, &options, floor, &parsed);
        assert_eq!(deadlines.primary.duration, primary, "{floor:?}");
        assert_eq!(deadlines.primary.grace, Duration::ZERO, "{floor:?}");
        assert_eq!(deadlines.terminal.grace, grace, "{floor:?}");
    }
}

#[test]
fn a_short_timeout_grace_takes_at_most_half_the_primary_window() {
    let parsed = parsed_source();
    let started = Instant::now();
    let options = max_options(Duration::from_secs(2));
    let grace = timeout_grace(options.timeout);
    assert_eq!(grace, Duration::from_millis(1_200));
    for (floor, primary) in [
        (DefaultFloor::Complete, Duration::from_millis(800)),
        (DefaultFloor::ApngMax, Duration::from_millis(950)),
    ] {
        let deadlines = StreamDeadlines::new(started, grace, &options, floor, &parsed);
        assert_eq!(deadlines.primary.duration, primary, "{floor:?}");
        assert_eq!(deadlines.primary.grace, Duration::ZERO, "{floor:?}");
        assert_eq!(deadlines.terminal.duration, options.timeout, "{floor:?}");
        assert_eq!(deadlines.terminal.grace, grace, "{floor:?}");
    }
}

#[test]
fn unreserved_streams_use_the_primary_deadline_for_every_phase() {
    let parsed = parsed_source();
    let started = Instant::now();
    let options = max_options(Duration::from_secs(100));
    let grace = timeout_grace(options.timeout);
    for floor in [
        DefaultFloor::Shared,
        DefaultFloor::SharedExact,
        DefaultFloor::ApngDefault,
        DefaultFloor::Established,
        DefaultFloor::MandatoryComplete,
    ] {
        let deadlines = StreamDeadlines::new(started, grace, &options, floor, &parsed);
        assert!(!deadlines.reserve_terminal, "{floor:?}");
        assert_eq!(deadlines.primary.duration, options.timeout, "{floor:?}");
        assert_eq!(deadlines.primary.grace, grace, "{floor:?}");
        assert!(std::ptr::eq(deadlines.terminal_work(), &deadlines.primary));
    }
}

#[test]
fn route_families_require_max_and_a_matching_source_topology() {
    let parsed = parsed_source();
    let started = Instant::now();
    let decoded_limit = 1 << 20;
    let source = CandidateInput {
        compressed: TWO_BLOCK_RAW,
        blocks: &parsed.blocks,
        meaningful_bits: parsed.meaningful_bits,
        decoded_limit,
        identity: StreamIdentity {
            decoded_size: parsed.decoded_size,
            crc32: parsed.crc32,
            adler32: parsed.adler32,
        },
        search_memo: None,
    };
    let deadline = Deadline::with_grace(started, Duration::from_secs(100), Duration::ZERO);
    for exhaustive in [false, true] {
        let options = Options {
            exhaustive,
            ..max_options(Duration::from_secs(100))
        };
        let progress = Progress::begin(
            &options,
            started,
            StreamProgress {
                blocks: parsed.source_block_count,
                compressed_bytes: parsed.consumed,
                decoded_bytes: parsed.decoded_size,
                empty_blocks: parsed.source_empty_block_count,
                meaningful_bits: parsed.meaningful_bits,
                parse_elapsed: Duration::ZERO,
            },
        );
        let context = RouteContext {
            source,
            options: &options,
            default_floor: DefaultFloor::CompleteThenBounded,
            deadline: &deadline,
            progress,
        };
        let share = DefaultFloor::CompleteThenBounded.terminal_share(
            &options,
            parsed.consumed,
            parsed.decoded_size,
            parsed.source_block_count,
        );
        let eligibility = RouteEligibility::new(&context, share);
        // The source is small enough for parallel Max routes and for G0t's
        // search share, but its only nonempty block is stored, so no
        // source-graph family applies.
        assert_eq!(eligibility.parallel_routes, exhaustive);
        assert_eq!(eligibility.terminal_search_share, exhaustive);
        assert!(!eligibility.deft4j);
        assert!(!eligibility.narrow_source);
        assert!(!eligibility.compact_tree);
        assert!(!eligibility.compact_proven_feedback);
    }
}

#[test]
fn max_candidate_is_closed_before_defaults_endpoint_replaces_it() {
    // Default's slid endpoint (310 bits) is smaller than Max's candidate (320
    // bits), but R19 and R20 close Max's candidate to 300 bits and find
    // nothing on the endpoint, so the closed candidate must win.
    let candidate = comparison_candidate(40, 320, 1);
    let slid = comparison_candidate(39, 310, 2);
    let mut closed = Vec::new();
    let selected = close_final_competitors(candidate.clone(), Some(slid.clone()), None, |c, _| {
        closed.push(c.data[0]);
        Ok((c.data[0] == 1).then(|| comparison_candidate(38, 300, 3)))
    })
    .unwrap();
    assert_eq!(selected.data, vec![3; 38]);
    assert_eq!(selected.bits, 300);
    // Each competitor is closed once.
    closed.sort_unstable();
    assert_eq!(closed, [1, 2]);

    // The smallest form still wins when it is one of Default's.
    for (closed_slid, closed_complete, expected) in [
        (Some(comparison_candidate(37, 290, 4)), None, (4, 37, 290)),
        (None, Some(comparison_candidate(37, 291, 5)), (5, 37, 291)),
        (None, None, (2, 39, 310)),
    ] {
        let selected = close_final_competitors(
            candidate.clone(),
            Some(slid.clone()),
            closed_complete,
            |c, _| {
                Ok(match c.data[0] {
                    2 => closed_slid.clone(),
                    _ => None,
                })
            },
        )
        .unwrap();
        assert_eq!(selected.data, vec![expected.0; expected.1], "{expected:?}");
        assert_eq!(selected.bits, expected.2, "{expected:?}");
    }
}

#[test]
fn a_settled_stream_is_copied_as_default_returned_it() {
    let options = Options::default();
    let no_time = Options {
        timeout: Duration::ZERO,
        ..options.clone()
    };
    let limit = 1 << 20;
    let grace = timeout_grace(options.timeout);
    let optimize = |input: &[u8], options: &Options| {
        optimize_stream(input, options, limit, DefaultFloor::Complete, grace).unwrap()
    };
    // Default's own fixed point, which Default returns unchanged.
    let mut input = crate::format::test_support::DEFAULT_RERUN_RAW.to_vec();
    loop {
        let next = optimize(&input, &options);
        if next.data == input {
            break;
        }
        input = next.data;
    }
    // A real run with no time is cut.
    assert!(optimize(&input, &no_time).timed_out);

    let settled = std::sync::Arc::new(crate::deflate::SettledStreams::default());
    let key = SettledKey::for_stream(&input, &options, limit, DefaultFloor::Complete).unwrap();
    let (optimized, copied) =
        crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
            let optimized = optimize(&input, &options);
            assert!(
                settled.contains(key, Duration::ZERO),
                "an unchanged stream settles"
            );
            // Under the record, the settled stream is copied, so even a run
            // with no time returns it uncut, as the full run did.
            (optimized, optimize(&input, &no_time))
        });
    assert_eq!(copied.data, optimized.data);
    assert_eq!(copied.consumed, optimized.consumed);
    assert_eq!(copied.info, optimized.info);
    assert_eq!(copied.output_max_distance, optimized.output_max_distance);
    assert!(!copied.timed_out && copied.default_endpoint.is_none());

    // A stream that changes does not settle, and Max keys nothing.
    let source = crate::format::test_support::DEFAULT_RERUN_RAW;
    crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
        assert_ne!(optimize(source, &options).data, source);
    });
    let changed = SettledKey::for_stream(source, &options, limit, DefaultFloor::Complete).unwrap();
    assert!(!settled.contains(changed, options.timeout));
    let max = max_options(options.timeout);
    assert!(SettledKey::for_stream(&input, &max, limit, DefaultFloor::Complete).is_none());
    assert!(
        SettledKey::for_stream(&input, &options, limit, DefaultFloor::MandatoryComplete).is_none()
    );
}

#[test]
fn a_repeat_max_stream_is_copied_by_later_runs_with_no_more_time() {
    let max = max_options(Duration::from_millis(200));
    let no_time = max_options(Duration::ZERO);
    let limit = 1 << 20;
    let grace = timeout_grace(max.timeout);
    let optimize = |input: &[u8], options: &Options| {
        optimize_stream(input, options, limit, DefaultFloor::Shared, grace).unwrap()
    };
    // "a" in one fixed block, which Max returns unchanged; with no time, a
    // real Max call is cut.
    let input = [0x4b, 0x04, 0x00];
    assert_eq!(optimize(&input, &max).data, input);
    assert!(optimize(&input, &no_time).timed_out);
    let key = SettledKey::for_max_stream(&input, &max, limit, DefaultFloor::Shared);
    let hard_stop = max.timeout + grace;

    // Without --repeat, Max keeps no record.
    let settled = std::sync::Arc::new(crate::deflate::SettledStreams::default());
    crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
        optimize(&input, &max);
    });
    settled.copy_max_streams();
    assert!(!settled.contains(key, Duration::ZERO));

    // A --repeat run records the stream but copies nothing; later runs copy
    // it for a call with no more time than the recorded one had.
    let settled = std::sync::Arc::new(crate::deflate::SettledStreams::new(true));
    let first = crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
        optimize(&input, &max);
        optimize(&input, &no_time)
    });
    assert!(first.timed_out, "the first run copies nothing");
    assert!(!settled.contains(key, Duration::ZERO));
    settled.copy_max_streams();
    assert!(settled.contains(key, hard_stop));
    assert!(!settled.contains(key, hard_stop + Duration::from_millis(1)));
    let copied =
        crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
            optimize(&input, &no_time)
        });
    assert_eq!(copied.data, input);
    assert!(!copied.timed_out && copied.default_endpoint.is_none());

    // A stream that Max changes is not recorded.
    let source = crate::format::test_support::DEFAULT_RERUN_RAW;
    crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
        assert_ne!(optimize(source, &max).data, source);
    });
    let changed = SettledKey::for_max_stream(source, &max, limit, DefaultFloor::Shared);
    assert!(!settled.contains(changed, Duration::ZERO));
}

#[test]
fn a_fixed_point_that_ran_beside_max_replaces_a_larger_stream_in_the_last_pass() {
    let options = Options::default();
    let limit = 1 << 20;
    let grace = timeout_grace(options.timeout);
    let optimize = |input: &[u8]| {
        optimize_stream(input, &options, limit, DefaultFloor::Complete, grace).unwrap()
    };
    let source = crate::format::test_support::DEFAULT_RERUN_RAW;
    // Default's fixed point of the source, which is strictly smaller.
    let mut fixed = source.to_vec();
    let bits = loop {
        let next = optimize(&fixed);
        if next.data == fixed {
            break next.info.deflate_bits;
        }
        fixed = next.data;
    };
    let parsed = parse_stream(source, limit).unwrap();
    assert!(fixed.len() < source.len());
    let content = StreamContent {
        decoded_size: parsed.decoded_size,
        crc32: parsed.crc32,
        adler32: parsed.adler32,
        strict: options.strict,
    };
    let beside = |max_size: (usize, u64)| {
        let data = fixed.clone();
        BesideFixedPoint {
            content,
            max_size,
            run: std::thread::spawn(move || Some((data, bits))),
        }
    };

    let settled = std::sync::Arc::new(crate::deflate::SettledStreams::default());
    settled.keep_beside_fixed_point(beside((source.len(), parsed.meaningful_bits)));
    assert!(settled.finish_beside_fixed_points());
    let replaced =
        crate::deflate::with_settled_streams(Some(std::sync::Arc::clone(&settled)), || {
            optimize(source)
        });
    assert_eq!(replaced.data, fixed);
    assert_eq!(replaced.info.deflate_bits, bits);
    assert_eq!(replaced.info.source_deflate_bits, parsed.meaningful_bits);
    assert_eq!(replaced.consumed, parsed.consumed);
    assert!(!replaced.timed_out);
    // Once its pass has run, the stream is optimized as before.
    settled.clear_final_streams();
    let again = crate::deflate::with_settled_streams(Some(settled), || optimize(source));
    assert_eq!(again.data, optimize(source).data);

    // A fixed point no smaller than the stream Max's search ended with is
    // dropped.
    let settled = crate::deflate::SettledStreams::default();
    settled.keep_beside_fixed_point(beside((fixed.len(), bits)));
    assert!(!settled.finish_beside_fixed_points());
}

#[test]
fn the_terminal_stage_keeps_its_smallest_losers_for_the_default_replan() {
    let sizes = |alternates: &[Candidate]| -> Vec<usize> {
        alternates.iter().map(|kept| kept.data.len()).collect()
    };
    let mut finished = comparison_candidate(50, 400, 0);
    let mut alternates = Vec::new();
    // A larger contender loses and is kept; a smaller one wins, and the
    // candidate it replaces is kept instead.
    keep_smaller(
        &mut finished,
        comparison_candidate(60, 480, 1),
        Some(&mut alternates),
    );
    keep_smaller(
        &mut finished,
        comparison_candidate(40, 320, 2),
        Some(&mut alternates),
    );
    assert_eq!(finished.data.len(), 40);
    assert_eq!(sizes(&alternates), [50, 60]);
    // The same bytes again, as the candidate or as a kept loser, add nothing.
    keep_smaller(
        &mut finished,
        comparison_candidate(40, 320, 2),
        Some(&mut alternates),
    );
    keep_smaller(
        &mut finished,
        comparison_candidate(60, 480, 1),
        Some(&mut alternates),
    );
    assert_eq!(sizes(&alternates), [50, 60]);
    // Only the four smallest stay, smallest first.
    for (bytes, marker) in [(70, 3), (45, 4), (55, 5)] {
        keep_smaller(
            &mut finished,
            comparison_candidate(bytes, 8 * bytes as u64, marker),
            Some(&mut alternates),
        );
    }
    assert_eq!(finished.data.len(), 40);
    assert_eq!(sizes(&alternates), [45, 50, 55, 60]);
    // A stream without the re-plan keeps only the smaller.
    keep_smaller(&mut finished, comparison_candidate(30, 240, 6), None);
    assert_eq!(finished.data.len(), 30);
    assert_eq!(sizes(&alternates), [45, 50, 55, 60]);
}

#[test]
fn runner_up_replans_leave_half_of_the_default_reserve() {
    let settled = crate::deflate::SettledStreams::default();
    // No Max file is running.
    assert!(!settled.runner_up_replans_open());
    let reserve = Duration::from_secs(60);
    settled.set_default_replans_end(Instant::now() + reserve, reserve);
    assert!(settled.runner_up_replans_open());
    // With half of the reserve left, the file's Default passes keep the rest.
    settled.set_default_replans_end(Instant::now() + reserve / 2, reserve);
    assert!(!settled.runner_up_replans_open());
    assert!(!settled.default_replans_ended());
}

#[test]
fn finished_candidates_close_with_smoothed_trees() {
    // Blocks whose smoothed trees are cheaper than their ordinary plan, as R15
    // to R17 can leave them after the finish last prices R14.
    let tokens = near_uniform_literal_tokens();
    let plain: Vec<u8> = tokens
        .iter()
        .map(|token| match token {
            Token::Literal(value) => *value,
            Token::Match { .. } => unreachable!(),
        })
        .collect();
    let block = ParsedBlock::from_tokens(
        tokens.into(),
        plain.into(),
        Vec::new(),
        SourceBlockType::Dynamic,
    );
    let ordinary = plan_block(&block, 0, &Options::default(), &mut SearchStop::never());
    let (data, bits) = emit_plans(&[], &vec![ordinary; 9], true).unwrap();
    let parsed = parse_stream(&data, 1 << 20).unwrap();
    let identity = StreamIdentity {
        decoded_size: parsed.decoded_size,
        crc32: parsed.crc32,
        adler32: parsed.adler32,
    };
    let parent = Candidate::from_bytes(data, bits, "test");

    for strict in [false, true] {
        let options = Options {
            strict,
            ..Options::default()
        };
        let chained = refine_with_payload_header_chain(
            &parent,
            &options,
            1 << 20,
            identity,
            &mut TerminalParseCache::default(),
        )
        .unwrap()
        .unwrap_or_else(|| parent.clone());
        let closed = close_finished_candidate(&parent, &options, 1 << 20, identity)
            .unwrap()
            .unwrap();
        assert!(closed.is_strictly_smaller_than(&chained), "{strict}");
        let reparsed = parse_validated_rewrite(&closed.data, 1 << 20, identity, &[]).unwrap();
        assert_eq!(closed.bits, reparsed.meaningful_bits);

        // The strict floor closes its bytes the same way.
        let (mut data, mut bits) = (parent.data.clone(), parent.bits);
        close_stream_bytes(&mut data, &mut bits, &options, 1 << 20, identity).unwrap();
        assert_eq!((data, bits), (closed.data.clone(), closed.bits));

        // Smoothed trees left as they are find nothing more.
        assert!(refine_with_closing_smoothed_trees(
            &closed,
            &options,
            1 << 20,
            identity,
            &mut TerminalParseCache::default(),
        )
        .unwrap()
        .is_none());
    }
}
