// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use crate::cli::test_support::parsed_command;

use super::*;

#[test]
fn percentage_reporting_handles_the_input_limit_on_32_bit_targets() {
    assert_eq!(
        describe_byte_change(1 << 30, 1 << 29),
        "saved 536870912 bytes (50.00%)"
    );
    assert_eq!(
        describe_byte_change(1 << 30, 0),
        "saved 1073741824 bytes (100.00%)"
    );
}

#[test]
fn verbose_mode_prints_the_detailed_start_summary() {
    let verbose = parsed_command(["--verbose", "--dry-run", "in"]);
    let mut verbose_header = Vec::new();
    let input = InputReport {
        path: Path::new("in"),
        index: 0,
        count: 1,
        bytes: 1_024,
    };
    print_detailed_header(
        &mut verbose_header,
        &verbose,
        &input,
        Duration::from_millis(2),
    )
    .unwrap();

    let verbose_header = String::from_utf8(verbose_header).unwrap();
    assert!(verbose_header.contains("· verbose\n"));
    let mut header_lines = verbose_header.lines();
    assert_eq!(header_lines.next(), Some(""));
    let title = header_lines.next().unwrap();
    let underline = header_lines.next().unwrap();
    assert_eq!(title.chars().count(), underline.chars().count());
    assert!(underline.chars().all(|character| character == '─'));
    assert!(verbose_header.contains("Input    \"in\" · 1024 bytes · read 2.00 ms"));
    assert!(verbose_header.contains("Mode     normal · strict · dry run"));
    assert!(verbose_header.ends_with("Mode     normal · strict · dry run\n"));

    let mut result = Vec::new();
    let optimized = OptimizationReport {
        bytes: 1_000,
        bits_saved: 192,
        removed_data_bytes: 0,
        replaces: true,
        blocked: None,
    };
    print_detailed_result(
        &mut result,
        &input,
        &OutputAction::DryRun,
        &optimized,
        &ExecutionTimings {
            read: Duration::from_millis(2),
            optimize: Duration::from_millis(30),
            write: Duration::ZERO,
            total: Duration::from_millis(32),
        },
        false,
    )
    .unwrap();
    let result = String::from_utf8(result).unwrap();
    assert!(result.contains("Result\n"));
    assert!(result.contains("Output  not written · dry run"));
    assert!(result.contains("Size    1024 → 1000 bytes · saved 24 bytes (2.34%)"));
    assert!(result.contains("Time    32.00 ms total"));
}

#[test]
fn default_result_prefixes_the_quoted_input_filename() {
    let mut result = Vec::new();
    let input = InputReport {
        path: Path::new("directory/abc.file"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let optimized = OptimizationReport {
        bytes: 90,
        bits_saved: 80,
        removed_data_bytes: 0,
        replaces: true,
        blocked: None,
    };
    print_default_result(
        &mut result,
        &input,
        &OutputAction::WrittenOptimized(PathBuf::from("output.file")),
        &optimized,
        false,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(result).unwrap(),
        "\"abc.file\" 100 -> 90 bytes\n"
    );
}

#[test]
fn default_result_describes_equal_sized_wrapper_normalization() {
    let mut result = Vec::new();
    let input = InputReport {
        path: Path::new("input.zip"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let optimized = OptimizationReport {
        bytes: 100,
        bits_saved: 0,
        removed_data_bytes: 0,
        replaces: true,
        blocked: None,
    };
    print_default_result(
        &mut result,
        &input,
        &OutputAction::WrittenOptimized(PathBuf::from("input.zip")),
        &optimized,
        false,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(result).unwrap(),
        "\"input.zip\" 100 -> 100 bytes (representation normalized; no size saving)\n"
    );
}

#[test]
fn a_blocked_file_is_highlighted_as_not_optimized() {
    let input = InputReport {
        path: Path::new("reads.bam"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let optimized = OptimizationReport {
        bytes: 100,
        bits_saved: 0,
        removed_data_bytes: 0,
        replaces: false,
        blocked: Some(BlockingMetadata::Bgzf),
    };
    let timings = ExecutionTimings {
        read: Duration::ZERO,
        optimize: Duration::ZERO,
        write: Duration::ZERO,
        total: Duration::ZERO,
    };
    let report = |mode: ReportMode, color: bool| {
        let mut result = Vec::new();
        let action = OutputAction::Preserved(PathBuf::from("reads.bam"));
        print_result(
            &mut result,
            mode,
            &input,
            &action,
            &optimized,
            &timings,
            color,
        )
        .unwrap();
        String::from_utf8(result).unwrap()
    };

    assert_eq!(
        report(ReportMode::Default, false),
        "\"reads.bam\" 100 -> 100 bytes \
         (not optimized: BGZF extra field; left \"reads.bam\" unchanged)\n"
    );
    assert!(report(ReportMode::Default, true)
        .contains("(\x1b[1;33mnot optimized\x1b[0m: BGZF extra field;"));
    assert!(report(ReportMode::Verbose, false)
        .contains("Size    100 → 100 bytes · not optimized: BGZF extra field\n"));

    let mut notice = Vec::new();
    let png = BlockingMetadata::PngChunk(*b"caBX");
    print_blocked_notice(&mut notice, Path::new("signed.png"), png, true).unwrap();
    assert_eq!(
        String::from_utf8(notice).unwrap(),
        "\x1b[1;33mWarning:\x1b[0m caBX chunk in \"signed.png\" prevents optimization; \
         run again with --strip to remove it\n"
    );
}

#[test]
fn a_rejected_candidate_is_reported_at_the_input_size() {
    // Strict output can be larger than a source that uses codes strict mode
    // must complete. The input is then kept, and is the result.
    let input = InputReport {
        path: Path::new("input.zip"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let default_line = |action: &OutputAction, bytes: usize| {
        let optimized = OptimizationReport {
            bytes,
            bits_saved: 0,
            removed_data_bytes: 0,
            replaces: false,
            blocked: None,
        };
        let mut result = Vec::new();
        print_default_result(&mut result, &input, action, &optimized, false).unwrap();
        String::from_utf8(result).unwrap()
    };

    assert_eq!(
        default_line(&OutputAction::DryRun, 104),
        "\"input.zip\" 100 -> 100 bytes \
         (dry run; no savings; strict output is 4 bytes larger; no output written)\n"
    );
    assert_eq!(
        default_line(&OutputAction::DryRun, 100),
        "\"input.zip\" 100 -> 100 bytes (dry run; no savings; no output written)\n"
    );
    assert_eq!(
        default_line(&OutputAction::Preserved(PathBuf::from("input.zip")), 101),
        "\"input.zip\" 100 -> 100 bytes \
         (no savings; strict output is 1 byte larger; left \"input.zip\" unchanged)\n"
    );
    assert_eq!(
        default_line(&OutputAction::CopiedOriginal(PathBuf::from("out.zip")), 104),
        "\"input.zip\" 100 -> 100 bytes \
         (no savings; strict output is 4 bytes larger; copied original to \"out.zip\")\n"
    );
    assert_eq!(
        default_line(&OutputAction::Preserved(PathBuf::from("input.zip")), 100),
        "\"input.zip\" 100 -> 100 bytes (no savings; left \"input.zip\" unchanged)\n"
    );

    let timings = ExecutionTimings {
        read: Duration::ZERO,
        optimize: Duration::ZERO,
        write: Duration::ZERO,
        total: Duration::ZERO,
    };
    for (bytes, size) in [
        (
            104,
            "Size    100 → 100 bytes · no savings; strict output is 4 bytes larger\n",
        ),
        (100, "Size    100 → 100 bytes · no savings\n"),
    ] {
        let optimized = OptimizationReport {
            bytes,
            bits_saved: 0,
            removed_data_bytes: 0,
            replaces: false,
            blocked: None,
        };
        let mut result = Vec::new();
        print_detailed_result(
            &mut result,
            &input,
            &OutputAction::DryRun,
            &optimized,
            &timings,
            false,
        )
        .unwrap();
        let result = String::from_utf8(result).unwrap();
        assert!(result.contains(size), "{result}");
    }
}

#[test]
fn verbose_mode_uses_the_detailed_result_renderer() {
    let input = InputReport {
        path: Path::new("directory/abc.file"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let optimized = OptimizationReport {
        bytes: 90,
        bits_saved: 80,
        removed_data_bytes: 0,
        replaces: true,
        blocked: None,
    };
    let timings = ExecutionTimings {
        read: Duration::from_millis(1),
        optimize: Duration::from_millis(2),
        write: Duration::ZERO,
        total: Duration::from_millis(3),
    };
    let mut verbose = Vec::new();
    print_result(
        &mut verbose,
        ReportMode::Verbose,
        &input,
        &OutputAction::DryRun,
        &optimized,
        &timings,
        false,
    )
    .unwrap();

    let detailed = String::from_utf8(verbose).unwrap();
    assert!(detailed.starts_with("\nResult\n"));
    assert!(detailed.contains("Size    100 → 90 bytes · saved 10 bytes (10.00%)"));
}

#[test]
fn timeout_notice_describes_the_output_action() {
    let timeout = Duration::from_secs(180);
    for (action, expected) in [
        (OutputAction::DryRun, "reporting best result found so far"),
        (
            OutputAction::WrittenOptimized(PathBuf::from("out")),
            "wrote best output found so far",
        ),
        (
            OutputAction::Preserved(PathBuf::from("out")),
            "no smaller output was written",
        ),
    ] {
        let mut notice = Vec::new();
        print_timeout_notice(&mut notice, &action, timeout).unwrap();
        let notice = String::from_utf8(notice).unwrap();
        assert!(notice.starts_with("Timeout triggered after 180 seconds; "));
        assert!(notice.contains(expected));
    }
}

#[test]
fn verbose_batch_headers_report_the_file_position() {
    let command = parsed_command(["--verbose", "first", "second", "third"]);
    let mut header = Vec::new();
    let input = InputReport {
        path: Path::new("second"),
        index: 1,
        count: 3,
        bytes: 42,
    };

    print_detailed_header(&mut header, &command, &input, Duration::ZERO).unwrap();

    let header = String::from_utf8(header).unwrap();
    assert!(header.contains("· verbose\n"));
    assert!(header.contains("File     2 of 3\n"));
    assert!(header.contains("Input    \"second\" · 42 bytes"));
}

#[test]
fn relaxed_mode_caution_colors_only_its_label() {
    let message = "Caution: strict mode disabled; enabling compact empty/singleton \
                   Huffman alphabets and the non-standard length-258 alias\n";

    let mut plain = Vec::new();
    print_strict_mode_caution(&mut plain, false).unwrap();
    assert_eq!(String::from_utf8(plain).unwrap(), message);

    let mut colored = Vec::new();
    print_strict_mode_caution(&mut colored, true).unwrap();
    assert_eq!(
        String::from_utf8(colored).unwrap(),
        message.replacen("Caution:", "\x1b[33mCaution:\x1b[0m", 1)
    );
}

#[test]
fn report_mode_follows_the_verbose_flag() {
    let strict = parsed_command(["in"]);
    let default = parsed_command(["--strict", "0", "in"]);
    let verbose = parsed_command(["--strict", "0", "--verbose", "in"]);

    assert!(strict.options.strict);
    assert!(!default.options.strict);
    assert!(!verbose.options.strict);

    let default = ReportMode::for_options(&default.options);
    assert_eq!(default, ReportMode::Default);
    assert!(!default.detailed());

    let verbose = ReportMode::for_options(&verbose.options);
    assert_eq!(verbose, ReportMode::Verbose);
    assert!(verbose.detailed());
}

#[test]
fn verbose_measurements_use_readable_units_and_change_wording() {
    assert_eq!(format_elapsed(Duration::ZERO), "0 µs");
    assert_eq!(format_elapsed(Duration::from_micros(999)), "999 µs");
    assert_eq!(format_elapsed(Duration::from_millis(1)), "1.00 ms");
    assert_eq!(format_elapsed(Duration::from_secs(1)), "1.00 s");

    assert_eq!(describe_byte_change(100, 90), "saved 10 bytes (10.00%)");
    assert_eq!(describe_byte_change(100, 99), "saved 1 byte (1.00%)");
    assert_eq!(describe_byte_change(347, 346), "saved 1 byte (0.29%)");
    assert_eq!(describe_byte_change(100, 100), "unchanged");
    assert_eq!(describe_byte_change(100, 101), "added 1 byte");
    assert_eq!(describe_byte_change(100, 111), "added 11 bytes");

    assert_eq!(describe_optimization_change(100, 100, 1), "saved 1 bit");
    assert_eq!(describe_optimization_change(100, 100, 3), "saved 3 bits");
    assert_eq!(
        describe_optimization_change(100, 99, 8),
        "saved 1 byte (1.00%)"
    );
}

#[test]
fn default_result_reports_a_same_size_bit_saving() {
    let mut result = Vec::new();
    let input = InputReport {
        path: Path::new("input.deflate"),
        index: 0,
        count: 1,
        bytes: 100,
    };
    let optimized = OptimizationReport {
        bytes: 100,
        bits_saved: 3,
        removed_data_bytes: 0,
        replaces: true,
        blocked: None,
    };
    print_default_result(
        &mut result,
        &input,
        &OutputAction::WrittenOptimized(PathBuf::from("input.deflate")),
        &optimized,
        false,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(result).unwrap(),
        "\"input.deflate\" 100 -> 100 bytes (saved 3 bits)\n"
    );
}
