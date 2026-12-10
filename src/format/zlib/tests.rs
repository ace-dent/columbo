// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::time::Duration;

use super::*;
use crate::format::test_support::same_byte_bit_win_zlib;

fn feedback_zlib() -> Vec<u8> {
    let raw = [
        0x25, 0xc0, 0x01, 0x01, 0xc0, 0x30, 0x0c, 0xc3, 0x30, 0x6c, 0xb5, 0x9b, 0xf0, 0x87, 0xf4,
        0x7d, 0xd3, 0xcc, 0xcc, 0xcc, 0xcc, 0x01, 0x00, 0x00, 0xc0, 0x71, 0x5d, 0xaa, 0xaa, 0xaa,
        0xfe, 0x76, 0x77, 0x93, 0x24, 0x49, 0x9e, 0xa7, 0x6d, 0xdb, 0xf6, 0x03,
    ];
    let (_, info) = crate::deflate::inspect_raw_prefix(&raw, 86).unwrap();
    let mut stream = vec![0x78, 0x01];
    stream.extend_from_slice(&raw);
    stream.extend_from_slice(&info.adler32.to_be_bytes());
    stream
}

fn deflate_bits(input: &[u8]) -> u64 {
    crate::deflate::inspect_raw_prefix(&input[2..input.len() - 4], u64::MAX)
        .unwrap()
        .1
        .source_deflate_bits
}

#[test]
fn same_byte_deflate_win_reports_bits_saved() {
    let input = same_byte_bit_win_zlib();
    let optimized = optimize(&input, &Options::default()).unwrap();

    assert_eq!(optimized.data.len(), input.len());
    assert_eq!(optimized.bits_saved, 1);
}

#[test]
fn zero_budget_zlib_max_retains_default_in_bytes_and_bits() {
    let input = feedback_zlib();
    for strict in [true, false] {
        let default_options = Options {
            strict,
            timeout: Duration::from_secs(1),
            ..Options::default()
        };
        let default = optimize(&input, &default_options).unwrap();
        let maximum = optimize(
            &input,
            &Options {
                exhaustive: true,
                timeout: Duration::ZERO,
                ..default_options
            },
        )
        .unwrap();

        assert!(maximum.data.len() <= default.data.len(), "strict={strict}");
        assert!(
            deflate_bits(&maximum.data) <= deflate_bits(&default.data),
            "strict={strict}"
        );
    }
}

#[test]
fn rejects_preset_dictionary_header() {
    // 0x78 0x20 has FDICT set and a valid FCHECK value.
    let error = optimize(&[0x78, 0x20, 0, 0, 0, 0], &Options::default()).unwrap_err();
    assert_eq!(
        error.message(),
        "preset zlib dictionaries are not supported"
    );
}

#[test]
fn rejects_a_window_exponent_reserved_by_rfc_1950() {
    // 0x88 0x1c has CM=8 and a valid FCHECK, but RFC 1950 forbids CINFO=8.
    let input = [0x88, 0x1c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "invalid zlib header");
}

#[test]
fn output_window_normalization_does_not_hide_an_invalid_source_window() {
    // A stored block supplies 257 zero bytes of history. The following
    // fixed block copies three bytes from distance 257, just beyond a
    // 256-byte advertised window.
    let mut input = vec![0x78, 0x01, 0x00, 0x01, 0x01, 0xfe, 0xfe];
    input.resize(input.len() + 257, 0);
    input.extend_from_slice(&[0x03, 0x06, 0x00, 0x00]);
    input.extend_from_slice(&crate::checksum::test_support::adler32(&[0; 260]).to_be_bytes());
    assert!(optimize(&input, &Options::default()).is_ok());
    let header = zlib_header(0, input[1]);
    input[..2].copy_from_slice(&header);
    let error = optimize(
        &input,
        &Options {
            timeout: Duration::ZERO,
            ..Options::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        error.message(),
        "zlib Deflate distance exceeds advertised window"
    );
}

#[test]
fn rejects_too_short_stream() {
    let error = optimize(&[0x78, 0x9c], &Options::default()).unwrap_err();
    assert_eq!(error.message(), "zlib stream too small");
}

#[test]
fn an_unchanged_stream_gets_the_smallest_window_and_keeps_its_flevel() {
    // Empty fixed-Huffman Deflate stream followed by Adler-32(""), which
    // Columbo cannot improve: the 32 KiB window shrinks to 256 bytes, and
    // FLEVEL 0 (fastest) stays, since the source's encoder made the stream.
    let input = [0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    let result = optimize(&input, &Options::default()).unwrap();
    assert_eq!(
        result.data,
        [0x08, 0x1d, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]
    );
    assert!(!result.timed_out);
}

#[test]
fn a_changed_stream_gets_the_smallest_window_and_keeps_its_flevel() {
    // A stored block of 1,000 bytes, which a Huffman block makes far smaller.
    let decoded = [b'a'; 1_000];
    for flevel in 0..4 {
        let unchecked = 0x7800_u16 | (flevel << 6);
        let flg = (flevel << 6) as u8 | ((31 - unchecked % 31) % 31) as u8;
        let mut input = vec![0x78, flg, 0x01, 0xe8, 0x03, 0x17, 0xfc];
        input.extend_from_slice(&decoded);
        input.extend_from_slice(&crate::checksum::test_support::adler32(&decoded).to_be_bytes());
        let result = optimize(&input, &Options::default()).unwrap();
        assert!(result.data.len() < input.len());
        assert!(has_rfc1950_header(&result.data));
        // The stored literals stay literals, so the 256-byte minimum window
        // is enough. Columbo keeps the source's matches, so FLEVEL stays.
        assert_eq!(result.data[0], 0x08, "source FLEVEL {flevel}");
        assert_eq!(
            u16::from(result.data[1] >> 6),
            flevel,
            "source FLEVEL {flevel}"
        );
    }
}

#[test]
fn window_header_tracks_every_distance_boundary() {
    for (distance, expected_cinfo) in [
        (0, 0),
        (1, 0),
        (256, 0),
        (257, 1),
        (512, 1),
        (513, 2),
        (16_384, 6),
        (16_385, 7),
        (32_768, 7),
    ] {
        let header = zlib_header(distance, 0xda);
        assert_eq!(header[0] >> 4, expected_cinfo, "distance={distance}");
        assert_eq!(header[0] & 0x0f, 8, "distance={distance}");
        assert_eq!(header[1] >> 6, 3, "distance={distance}");
        assert_eq!(u16::from_be_bytes(header) % 31, 0, "distance={distance}");
    }
}

#[test]
fn validates_adler32() {
    let input = [0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02];
    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "zlib Adler-32 mismatch");
}

#[test]
fn preserves_or_strips_trailing_data_after_a_complete_stream() {
    let mut input = vec![0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    input.extend_from_slice(b"junk");

    let preserved = optimize(&input, &Options::default()).unwrap();
    assert!(preserved.data.ends_with(b"junk"));
    let stripped = optimize(
        &input,
        &Options {
            strip_metadata: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(stripped.data.len(), 8);
    assert_eq!(stripped.removed_data_bytes, 4);
    assert_eq!(&stripped.data[4..], &1_u32.to_be_bytes());
}

#[test]
fn lenient_metadata_preserves_zlib_lookalikes_with_trailing_data() {
    let mut input = vec![0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    input.extend_from_slice(b"junk");

    let result = optimize_embedded(
        &input,
        &Options::default(),
        1024,
        true,
        DefaultFloor::Shared,
        Duration::ZERO,
    )
    .unwrap();
    assert_eq!(result.data, input);
    // It is returned before any search, with no stream information.
    assert!(result.info.is_none());
    assert_eq!(result.lenient_decoded_bytes, 0);
}

#[test]
fn lenient_metadata_returns_damaged_streams_unchanged() {
    // One final stored block holding "hello".
    let mut stored = vec![0x78, 0x01, 0x01, 0x05, 0x00, 0xfa, 0xff];
    stored.extend_from_slice(b"hello");
    let mut wrong_adler = stored.clone();
    wrong_adler.extend_from_slice(&crate::checksum::adler32_update(1, b"hello").to_be_bytes());
    *wrong_adler.last_mut().unwrap() ^= 1;
    let reserved_block_type = vec![0x78, 0x01, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00];
    let truncated_stored = stored[..stored.len() - 2].to_vec();
    // A fixed Huffman block of the eight literals "abcdefgh", cut after the
    // seventh.
    let truncated_fixed = vec![0x78, 0x01, 0x4b, 0x4c, 0x4a, 0x4e, 0x49, 0x4d, 0x4b, 0xcf];

    // (input, bytes decoded before it was found damaged, error without
    // leniency)
    let cases = [
        (&reserved_block_type, 0, "invalid Deflate block type"),
        (&truncated_stored, 0, "truncated Deflate stream"),
        (&truncated_fixed, 7, "truncated Deflate stream"),
        (&stored, 5, "missing zlib Adler-32"),
        (&wrong_adler, 5, "zlib Adler-32 mismatch"),
    ];
    for (input, decoded, message) in cases {
        let run = |lenient_header| {
            optimize_embedded(
                input,
                &Options::default(),
                1024,
                lenient_header,
                DefaultFloor::Shared,
                Duration::ZERO,
            )
        };
        let result = run(true).unwrap();
        assert_eq!(&result.data, input);
        assert!(result.info.is_none());
        assert_eq!(result.lenient_decoded_bytes, decoded, "{message}");
        assert_eq!(run(false).unwrap_err().message(), message);
    }

    // Limits still fail a lenient stream.
    let error = optimize_embedded(
        &wrong_adler,
        &Options::default(),
        1,
        true,
        DefaultFloor::Shared,
        Duration::ZERO,
    )
    .unwrap_err();
    assert_eq!(error.kind(), crate::ErrorKind::ResourceLimit);
}

#[test]
fn suffix_does_not_change_the_location_or_validation_of_adler32() {
    let mut input = vec![0x78, 0x01, 0x03, 0x00, 0, 0, 0, 2];
    // A correct checksum at EOF must not disguise the incorrect real trailer.
    input.extend_from_slice(&[0, 0, 0, 1]);
    for strip_metadata in [false, true] {
        let error = optimize(
            &input,
            &Options {
                strip_metadata,
                ..Options::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), crate::ErrorKind::IntegrityMismatch);
    }
}
