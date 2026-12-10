// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! End-to-end checks through the public, reusable Rust API.

use std::ops::ControlFlow;
use std::thread;

use columbo::{optimize, optimize_with_runs, ErrorKind, Format, Options, MAX_EXPANSION_RATIO};

const EMPTY_RAW: &[u8] = &[0x03, 0x00];
const EMPTY_ZLIB: &[u8] = &[0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
/// `EMPTY_ZLIB` with the smallest window, 256 bytes, and its FLEVEL 0 kept.
const NORMALIZED_EMPTY_ZLIB: &[u8] = &[0x08, 0x1d, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
/// One stored byte followed by an empty final fixed block. Its 0x78, 0x01
/// prefix is also a valid RFC 1950 header, making byte-only detection
/// ambiguous.
const ZLIB_LIKE_RAW: &[u8] = &[0x78, 0x01, 0x00, 0xfe, 0xff, b'x', 0x03, 0x00];

#[test]
fn auto_detection_and_explicit_modes_agree() {
    let options = Options::default();
    let automatic = optimize(EMPTY_ZLIB, Format::Auto, &options).unwrap();
    let explicit = optimize(EMPTY_ZLIB, Format::Zlib, &options).unwrap();

    assert_eq!(automatic, explicit);
    // Columbo cannot improve the empty stream, so only its window shrinks.
    assert_eq!(automatic.data, NORMALIZED_EMPTY_ZLIB);
    assert!(!automatic.should_replace());
}

#[test]
fn explicit_raw_mode_resolves_an_ambiguous_header() {
    let options = Options::default();

    assert!(optimize(ZLIB_LIKE_RAW, Format::Auto, &options).is_err());
    let explicit = optimize(ZLIB_LIKE_RAW, Format::Raw, &options).unwrap();
    assert!(!explicit.data.is_empty());
}

#[test]
fn run_results_reach_the_caller_only_with_repeat() {
    for repeat in [false, true] {
        let options = Options {
            repeat,
            ..Options::default()
        };
        let mut calls = 0;
        let result = optimize_with_runs(ZLIB_LIKE_RAW, Format::Raw, &options, &mut |_| {
            calls += 1;
            ControlFlow::Continue(())
        })
        .unwrap();
        // The first run re-encodes the stored byte, so with repeat it is
        // handed over; a second run changes nothing more.
        assert_eq!(calls, usize::from(repeat));
        assert!(result.data.len() < ZLIB_LIKE_RAW.len());
        assert_eq!(
            result,
            optimize(ZLIB_LIKE_RAW, Format::Raw, &options).unwrap()
        );
    }
}

#[test]
fn strict_mode_is_the_default() {
    assert!(Options::default().strict);
    assert!(!Options::default().verbose);
    assert_eq!(
        Options::default().max_expansion_ratio,
        Some(MAX_EXPANSION_RATIO)
    );
}

#[test]
fn reporting_modes_do_not_change_optimized_bytes() {
    let quiet = Options {
        exhaustive: true,
        ..Options::default()
    };
    let mut verbose = quiet.clone();
    verbose.verbose = true;

    let quiet_result = optimize(EMPTY_RAW, Format::Raw, &quiet).unwrap();
    let verbose_result = optimize(EMPTY_RAW, Format::Raw, &verbose).unwrap();

    assert_eq!(verbose_result, quiet_result);
}

#[test]
fn relaxed_optimization_never_grows_a_stream() {
    let options = Options {
        strict: false,
        ..Options::default()
    };
    let result = optimize(EMPTY_RAW, Format::Raw, &options).unwrap();

    assert!(result.data.len() <= EMPTY_RAW.len());
}

#[test]
fn reusable_options_are_safe_across_threads() {
    let options = Options::default();
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let options = options.clone();
            thread::spawn(move || optimize(EMPTY_ZLIB, Format::Zlib, &options).unwrap())
        })
        .collect();

    for worker in workers {
        assert_eq!(worker.join().unwrap().data, NORMALIZED_EMPTY_ZLIB);
    }
}

#[test]
fn overlapping_reporting_calls_complete_with_quiet_results() {
    let quiet = optimize(EMPTY_ZLIB, Format::Zlib, &Options::default()).unwrap();
    let verbose = Options {
        verbose: true,
        ..Options::default()
    };
    let workers: Vec<_> = (0..4)
        .map(|index| {
            let options = if index % 2 == 0 {
                verbose.clone()
            } else {
                Options::default()
            };
            thread::spawn(move || optimize(EMPTY_ZLIB, Format::Zlib, &options).unwrap())
        })
        .collect();

    for worker in workers {
        assert_eq!(worker.join().unwrap(), quiet);
    }
}

#[test]
fn errors_expose_stable_machine_readable_kinds() {
    let options = Options::default();

    assert_eq!(
        optimize(&[0x07], Format::Auto, &options)
            .unwrap_err()
            .kind(),
        ErrorKind::UnsupportedFormat
    );

    let mut bad_adler = EMPTY_ZLIB.to_vec();
    *bad_adler.last_mut().unwrap() ^= 1;
    assert_eq!(
        optimize(&bad_adler, Format::Zlib, &options)
            .unwrap_err()
            .kind(),
        ErrorKind::IntegrityMismatch
    );

    assert_eq!(
        optimize(&[0x78, 0x20, 0, 0, 0, 0], Format::Zlib, &options)
            .unwrap_err()
            .kind(),
        ErrorKind::UnsupportedFeature
    );

    let limited = Options {
        max_input_bytes: 1,
        ..options
    };
    assert_eq!(
        optimize(EMPTY_RAW, Format::Raw, &limited)
            .unwrap_err()
            .kind(),
        ErrorKind::ResourceLimit
    );
}

#[test]
fn raw_auto_detection_preserves_resource_limit_errors() {
    // A valid final stored block containing one byte. Auto mode falls back
    // to raw Deflate; reaching the decoded limit is not a detection failure.
    let source = [0x01, 0x01, 0x00, 0xfe, 0xff, b'x'];
    let options = Options {
        max_decoded_bytes: 0,
        ..Options::default()
    };
    for format in [Format::Auto, Format::Raw] {
        assert_eq!(
            optimize(&source, format, &options).unwrap_err().kind(),
            ErrorKind::ResourceLimit
        );
    }
}
