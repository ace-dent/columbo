// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::*;

#[test]
fn countdown_rounds_positive_fractions_up_and_expiry_to_zero() {
    assert_eq!(countdown_seconds(Duration::ZERO), 0);
    assert_eq!(countdown_seconds(Duration::from_nanos(1)), 1);
    assert_eq!(countdown_seconds(Duration::from_secs(29)), 29);
    assert_eq!(countdown_seconds(Duration::from_millis(29_001)), 30);
}

#[test]
fn spinner_line_is_bold_and_warns_during_the_final_three_seconds() {
    let style = SpinnerStyle::Ansi { color: true };
    let mut ordinary = Vec::new();
    write_spinner_line(&mut ordinary, "⠋", 1, SpinnerTime::Left(4), style, 0).unwrap();
    assert_eq!(
        String::from_utf8(ordinary).unwrap(),
        "\r\x1b[K\x1b[1m\x1b[36m⠋\x1b[39m optimizing · (timeout in 4 s)\x1b[0m"
    );

    let mut warning = Vec::new();
    write_spinner_line(&mut warning, "⠙", 1, SpinnerTime::Left(3), style, 0).unwrap();
    assert_eq!(
        String::from_utf8(warning).unwrap(),
        "\r\x1b[K\x1b[1m\x1b[36m⠙\x1b[39m optimizing · (timeout in \x1b[31m3 s\x1b[39m)\x1b[0m"
    );
}

#[test]
fn spinner_line_has_no_style_when_color_is_disabled() {
    let mut line = Vec::new();
    write_spinner_line(
        &mut line,
        "⠋",
        1,
        SpinnerTime::Left(2),
        SpinnerStyle::Ansi { color: false },
        0,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(line).unwrap(),
        "\r\x1b[K⠋ optimizing · (timeout in 2 s)"
    );
}

#[test]
fn plain_spinner_overwrites_and_clears_without_escape_sequences() {
    let mut first = Vec::new();
    let width = write_spinner_line(
        &mut first,
        "|",
        1,
        SpinnerTime::Left(100),
        SpinnerStyle::Plain,
        0,
    )
    .unwrap();
    let first = String::from_utf8(first).unwrap();
    assert_eq!(first, "\r| optimizing · (timeout in 100 s)");
    assert_eq!(width, first.chars().count() - 1);

    // A shorter countdown and the final status pad over the longer frame.
    let mut shorter = Vec::new();
    let shorter_width = write_spinner_line(
        &mut shorter,
        "/",
        1,
        SpinnerTime::Left(9),
        SpinnerStyle::Plain,
        width,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(shorter).unwrap(),
        "\r/ optimizing · (timeout in 9 s)  "
    );
    assert_eq!(shorter_width, width - 2);
    let mut concluding = Vec::new();
    let concluding_width = write_spinner_line(
        &mut concluding,
        "-",
        1,
        SpinnerTime::Past(0),
        SpinnerStyle::Plain,
        width,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(concluding).unwrap(),
        "\r- optimizing · (concluding work) "
    );
    assert_eq!(concluding_width, width - 1);

    let mut cleared = Vec::new();
    clear_spinner_line(&mut cleared, SpinnerStyle::Plain, width).unwrap();
    assert_eq!(
        String::from_utf8(cleared).unwrap(),
        format!("\r{}\r", " ".repeat(width))
    );
    let mut erased = Vec::new();
    clear_spinner_line(&mut erased, SpinnerStyle::Ansi { color: false }, width).unwrap();
    assert_eq!(String::from_utf8(erased).unwrap(), "\r\x1b[K");
}

#[test]
fn spinner_counts_up_past_the_timeout_and_numbers_later_runs() {
    assert_eq!(
        SpinnerTime::new(Duration::from_millis(1), Duration::ZERO),
        SpinnerTime::Left(1)
    );
    assert_eq!(
        SpinnerTime::new(Duration::ZERO, Duration::from_millis(999)),
        SpinnerTime::Past(0)
    );
    assert_eq!(
        SpinnerTime::new(Duration::ZERO, Duration::from_millis(2_500)),
        SpinnerTime::Past(2)
    );

    let style = SpinnerStyle::Plain;
    let mut past = Vec::new();
    let width = write_spinner_line(&mut past, "|", 1, SpinnerTime::Past(12), style, 0).unwrap();
    let past = String::from_utf8(past).unwrap();
    assert_eq!(past, "\r| optimizing · (concluding work, 12 s)");
    assert_eq!(width, past.chars().count() - 1);

    let mut later = Vec::new();
    let width = write_spinner_line(&mut later, "/", 10, SpinnerTime::Left(7), style, 0).unwrap();
    let later = String::from_utf8(later).unwrap();
    assert_eq!(later, "\r/ optimizing · run 10 · (timeout in 7 s)");
    assert_eq!(width, later.chars().count() - 1);
}

#[test]
fn duration_units_are_stable_at_boundaries() {
    assert_eq!(format_duration(Duration::ZERO), "0 µs");
    assert_eq!(format_duration(Duration::from_micros(999)), "999 µs");
    assert_eq!(format_duration(Duration::from_millis(1)), "1.00 ms");
    assert_eq!(format_duration(Duration::from_millis(999)), "999.00 ms");
    assert_eq!(format_duration(Duration::from_secs(1)), "1.00 s");
    assert_eq!(format_duration(Duration::from_secs(10)), "10.0 s");
}
