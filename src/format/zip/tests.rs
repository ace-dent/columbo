// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use std::time::Duration;

use super::*;
use crate::deflate::raw_stream_decodes_to;
use crate::deflate::test_support::counting_stream;
use crate::format::test_support::SAME_BYTE_BIT_WIN_RAW;
use crate::Format;

fn optimize(input: &[u8], options: &Options) -> Result<Optimization> {
    let parsed = preflight(input, options.strip_metadata, options.max_decoded_bytes)?;
    optimize_preflight(input, options, &parsed)
}

fn ordering_entry(method: u16, compressed_size: u32, offset: usize) -> Entry {
    Entry {
        local: Vec::new(),
        local_size_before: 0,
        central_offset: 0,
        central_size: 0,
        local_offset_before: offset,
        local_offset_after: 0,
        crc32: 0,
        compressed_size_before: compressed_size,
        compressed_size_after: compressed_size,
        uncompressed_size: if method == 8 {
            compressed_size.max(ALWAYS_STORE_MAX_BYTES + 1)
        } else {
            0
        },
        method,
        flags: 0,
        deflate_level: 0,
        skip: false,
        extra_policy: ExtraPolicy::Keep,
        source_deflate_bits: 0,
        output_deflate_bits: 0,
    }
}

fn single_entry_archive(
    method: u16,
    payload: &[u8],
    crc: u32,
    uncompressed_size: u32,
    descriptor: bool,
    metadata: bool,
) -> Vec<u8> {
    let name = b"a";
    let extra: &[u8] = if metadata { &[0xca, 0xfe] } else { &[] };
    let file_comment: &[u8] = if metadata { b"note" } else { b"" };
    let archive_comment: &[u8] = if metadata { b"archive" } else { b"" };
    let flags = if descriptor { FLAG_DATA_DESCRIPTOR } else { 0 };
    let compressed_size = payload.len() as u32;

    let mut output = Vec::new();
    output.extend_from_slice(&LOCAL_FILE_HEADER.to_le_bytes());
    output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    output.extend_from_slice(&flags.to_le_bytes());
    output.extend_from_slice(&method.to_le_bytes());
    output.extend_from_slice(&[0; 4]); // time and date
    output.extend_from_slice(&(if descriptor { 0 } else { crc }).to_le_bytes());
    output.extend_from_slice(&(if descriptor { 0 } else { compressed_size }).to_le_bytes());
    output.extend_from_slice(&(if descriptor { 0 } else { uncompressed_size }).to_le_bytes());
    output.extend_from_slice(&(name.len() as u16).to_le_bytes());
    output.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    output.extend_from_slice(name);
    output.extend_from_slice(extra);
    output.extend_from_slice(payload);
    if descriptor {
        output.extend_from_slice(&DATA_DESCRIPTOR.to_le_bytes());
        output.extend_from_slice(&crc.to_le_bytes());
        output.extend_from_slice(&compressed_size.to_le_bytes());
        output.extend_from_slice(&uncompressed_size.to_le_bytes());
    }

    let central_offset = output.len() as u32;
    output.extend_from_slice(&CENTRAL_DIRECTORY_HEADER.to_le_bytes());
    output.extend_from_slice(&20_u16.to_le_bytes()); // version made by
    output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    output.extend_from_slice(&flags.to_le_bytes());
    output.extend_from_slice(&method.to_le_bytes());
    output.extend_from_slice(&[0; 4]);
    output.extend_from_slice(&crc.to_le_bytes());
    output.extend_from_slice(&compressed_size.to_le_bytes());
    output.extend_from_slice(&uncompressed_size.to_le_bytes());
    output.extend_from_slice(&(name.len() as u16).to_le_bytes());
    output.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    output.extend_from_slice(&(file_comment.len() as u16).to_le_bytes());
    output.extend_from_slice(&[0; 8]); // disk, attributes
    output.extend_from_slice(&0_u32.to_le_bytes()); // local offset
    output.extend_from_slice(name);
    output.extend_from_slice(extra);
    output.extend_from_slice(file_comment);
    let central_size = output.len() as u32 - central_offset;

    output.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    output.extend_from_slice(&[0; 4]);
    output.extend_from_slice(&1_u16.to_le_bytes());
    output.extend_from_slice(&1_u16.to_le_bytes());
    output.extend_from_slice(&central_size.to_le_bytes());
    output.extend_from_slice(&central_offset.to_le_bytes());
    output.extend_from_slice(&(archive_comment.len() as u16).to_le_bytes());
    output.extend_from_slice(archive_comment);
    output
}

fn archive_with_reverse_central_order(decoded_entries: &[&[u8]]) -> Vec<u8> {
    assert!(decoded_entries.len() <= u16::MAX as usize);
    let mut output = Vec::new();
    let mut names = Vec::new();
    let mut local_offsets = Vec::new();
    let mut crcs = Vec::new();
    let mut compressed_sizes = Vec::new();

    for (index, &decoded) in decoded_entries.iter().enumerate() {
        let decoded_size = u16::try_from(decoded.len()).unwrap();
        let mut payload = vec![0x01]; // Final stored Deflate block.
        payload.extend_from_slice(&decoded_size.to_le_bytes());
        payload.extend_from_slice(&(!decoded_size).to_le_bytes());
        payload.extend_from_slice(decoded);
        let crc = crc32_update(0, decoded);
        let name = format!("member-{index}").into_bytes();
        local_offsets.push(output.len() as u32);
        output.extend_from_slice(&LOCAL_FILE_HEADER.to_le_bytes());
        output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        output.extend_from_slice(&0_u16.to_le_bytes()); // flags
        output.extend_from_slice(&8_u16.to_le_bytes()); // Deflate
        output.extend_from_slice(&[0; 4]); // time and date
        output.extend_from_slice(&crc.to_le_bytes());
        output.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        output.extend_from_slice(&(decoded.len() as u32).to_le_bytes());
        output.extend_from_slice(&(name.len() as u16).to_le_bytes());
        output.extend_from_slice(&0_u16.to_le_bytes()); // extra length
        output.extend_from_slice(&name);
        output.extend_from_slice(payload.as_slice());
        names.push(name);
        crcs.push(crc);
        compressed_sizes.push(payload.len() as u32);
    }

    let central_offset = output.len() as u32;
    for index in (0..decoded_entries.len()).rev() {
        let name = &names[index];
        output.extend_from_slice(&CENTRAL_DIRECTORY_HEADER.to_le_bytes());
        output.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        output.extend_from_slice(&0_u16.to_le_bytes()); // flags
        output.extend_from_slice(&8_u16.to_le_bytes()); // Deflate
        output.extend_from_slice(&[0; 4]); // time and date
        output.extend_from_slice(&crcs[index].to_le_bytes());
        output.extend_from_slice(&compressed_sizes[index].to_le_bytes());
        output.extend_from_slice(&(decoded_entries[index].len() as u32).to_le_bytes());
        output.extend_from_slice(&(name.len() as u16).to_le_bytes());
        output.extend_from_slice(&0_u16.to_le_bytes()); // extra length
        output.extend_from_slice(&0_u16.to_le_bytes()); // comment length
        output.extend_from_slice(&[0; 8]); // disk and attributes
        output.extend_from_slice(&local_offsets[index].to_le_bytes());
        output.extend_from_slice(name);
    }
    let central_size = output.len() as u32 - central_offset;

    output.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    output.extend_from_slice(&[0; 4]); // disk numbers
    output.extend_from_slice(&(decoded_entries.len() as u16).to_le_bytes());
    output.extend_from_slice(&(decoded_entries.len() as u16).to_le_bytes());
    output.extend_from_slice(&central_size.to_le_bytes());
    output.extend_from_slice(&central_offset.to_le_bytes());
    output.extend_from_slice(&0_u16.to_le_bytes()); // comment length
    output
}

fn uniform_archive_with_reverse_central_order(entry_count: usize) -> Vec<u8> {
    archive_with_reverse_central_order(&vec![b"xxxxxx".as_slice(); entry_count])
}

fn archive_entry_names(input: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let eocd_offset = find_end_of_central_directory(input).unwrap();
    let eocd = &input[eocd_offset..];
    let central_offset = le32(eocd, 16) as usize;
    let mut entries =
        parse_central_entries(input, central_offset, eocd_offset, le16(eocd, 10), false).unwrap();
    let physical_order = preflight_local_entries(input, central_offset, &mut entries).unwrap();

    let physical = physical_order
        .into_iter()
        .map(|index| {
            let offset = entries[index].local_offset_before;
            let name_length = le16(&input[offset..], 26) as usize;
            input[offset + 30..offset + 30 + name_length].to_vec()
        })
        .collect();
    let central = entries
        .iter()
        .map(|entry| {
            let offset = entry.central_offset;
            let name_length = le16(&input[offset..], 28) as usize;
            input[offset + 46..offset + 46 + name_length].to_vec()
        })
        .collect();
    (physical, central)
}

#[test]
fn accepts_an_empty_classic_archive() {
    let input = [
        0x50, 0x4b, 0x05, 0x06, // EOCD
        0, 0, 0, 0, // disk numbers
        0, 0, 0, 0, // entry counts
        0, 0, 0, 0, // central size
        0, 0, 0, 0, // central offset
        0, 0, // comment length
    ];
    let result = optimize(&input, &Options::default()).unwrap();
    assert_eq!(result.data, input);
}

#[test]
fn optimization_order_is_separate_from_archive_order() {
    let entries = [
        ordering_entry(8, 100, 0),
        ordering_entry(0, 500, 1),
        ordering_entry(8, 1_000, 2),
    ];

    assert_eq!(optimization_order(&entries, false).unwrap(), [2, 0, 1]);
    assert_eq!(optimization_order(&entries, true).unwrap(), [0, 2, 1]);
}

#[test]
fn tiny_deflate_streams_are_counted_but_not_optimization_jobs() {
    for decoded_size in 0..=ALWAYS_STORE_MAX_BYTES {
        let mut entry = ordering_entry(8, 8, decoded_size as usize);
        entry.uncompressed_size = decoded_size;
        assert!(entry_is_deflate_stream(&entry));
        assert!(!entry_is_optimizable(&entry));
    }

    let mut entry = ordering_entry(8, 8, 5);
    entry.uncompressed_size = ALWAYS_STORE_MAX_BYTES + 1;
    assert!(entry_is_optimizable(&entry));
}

#[test]
fn parallel_optimization_preserves_local_and_central_order() {
    let input = uniform_archive_with_reverse_central_order(8);
    let parsed = preflight(&input, false, u64::MAX).unwrap();
    let middle = parsed.entries[parsed.physical_order[4]].local_offset_before;
    let mut input = insert_unowned_bytes(&input, middle, b"unreferenced gap");
    input.extend_from_slice(b"archive suffix");
    let source_order = archive_entry_names(&input);
    assert_ne!(source_order.0, source_order.1);

    for strip_metadata in [false, true] {
        for exhaustive in [false, true] {
            let result = optimize(
                &input,
                &Options {
                    exhaustive,
                    strip_metadata,
                    timeout: Duration::from_millis(200),
                    ..Options::default()
                },
            )
            .unwrap();
            assert_eq!(archive_entry_names(&result.data), source_order);
            assert_eq!(
                result.removed_data_bytes,
                if strip_metadata { 30 } else { 0 }
            );
        }
    }
}

#[test]
fn detailed_reporting_keeps_parallel_member_optimization_enabled() {
    let input = uniform_archive_with_reverse_central_order(8);
    let quiet_options = Options {
        exhaustive: true,
        timeout: Duration::from_millis(200),
        ..Options::default()
    };
    let quiet = optimize(&input, &quiet_options).unwrap();

    let mut verbose_options = quiet_options;
    verbose_options.verbose = true;
    let verbose = optimize(&input, &verbose_options).unwrap();

    assert_eq!(verbose.data, quiet.data);
    assert_eq!(verbose.bits_saved, quiet.bits_saved);
}

#[test]
fn detailed_reporting_keeps_bounded_default_floor_parallelism_enabled() {
    let input = archive_with_reverse_central_order(&[b"several", b"a longer independent member"]);
    let parsed = preflight(&input, false, u64::MAX).unwrap();
    assert!(parallel_max_archive_is_bounded(&input, &parsed));

    let quiet_options = Options {
        exhaustive: true,
        timeout: Duration::from_millis(200),
        ..Options::default()
    };
    let quiet = optimize(&input, &quiet_options).unwrap();

    let mut verbose_options = quiet_options;
    verbose_options.verbose = true;
    let verbose = optimize(&input, &verbose_options).unwrap();

    assert_eq!(verbose.data, quiet.data);
    assert_eq!(verbose.bits_saved, quiet.bits_saved);
}

#[test]
fn max_schedule_reserves_the_remainder_for_one_largest_member() {
    let mut small = ordering_entry(8, 100, 0);
    small.uncompressed_size = 300;
    let mut largest = ordering_entry(8, 1_000, 1);
    largest.uncompressed_size = 2_000;
    let entries = [small, largest];
    let schedule = ZipSchedule::new(&entries);

    assert_eq!(
        schedule.timeout_for(Duration::from_secs(10), Duration::from_secs(8), &entries[0]),
        Duration::from_secs_f64(10.0 * 300.0 / 2_300.0)
    );
    assert_eq!(
        schedule.timeout_for(Duration::from_secs(10), Duration::from_secs(8), &entries[1]),
        Duration::from_millis(7_840)
    );
}

#[test]
fn max_schedule_uses_the_final_member_when_largest_sizes_tie() {
    let mut first = ordering_entry(8, 1_000, 0);
    first.uncompressed_size = 2_000;
    let mut final_tie = ordering_entry(8, 1_000, 1);
    final_tie.uncompressed_size = 2_000;
    let entries = [first, final_tie];
    let schedule = ZipSchedule::new(&entries);

    assert_eq!(
        schedule.timeout_for(
            Duration::from_secs(10),
            Duration::from_secs(10),
            &entries[0]
        ),
        Duration::from_secs(5)
    );
    assert_eq!(
        schedule.timeout_for(Duration::from_secs(10), Duration::from_secs(6), &entries[1]),
        Duration::from_millis(5_880)
    );
}

#[test]
fn rejects_eocd_with_a_truncated_comment() {
    let mut input = vec![0; 22];
    input[..4].copy_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    input[20..22].copy_from_slice(&1_u16.to_le_bytes());
    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "ZIP end of central directory not found");
}

#[test]
fn rejects_a_central_entry_on_another_disk() {
    let mut input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let central = input
        .windows(4)
        .position(|bytes| bytes == CENTRAL_DIRECTORY_HEADER.to_le_bytes())
        .unwrap();
    put_le16(&mut input, central + 34, 1);

    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "spanned ZIP archives are not supported");
}

#[test]
fn rejects_mismatched_local_and_central_methods() {
    let deflate = [0x01, 0x01, 0x00, 0xfe, 0xff, b'x'];
    let mut input = single_entry_archive(8, &deflate, crc32_update(0, b"x"), 1, false, false);
    put_le16(&mut input, 8, 0); // Only the local method is changed.

    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "mismatched ZIP local and central headers");
}

#[test]
fn rejects_a_zero_byte_deflate_member() {
    let input = single_entry_archive(8, &[], 0, 0, false, false);
    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "invalid ZIP deflate member");
}

#[test]
fn rejects_mismatched_local_crc_without_a_data_descriptor() {
    let mut input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    put_le32(&mut input, 14, 0);

    let error = optimize(&input, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "mismatched ZIP local and central headers");
}

#[test]
fn rejects_duplicate_local_ranges_before_member_work() {
    let input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let eocd_offset = find_end_of_central_directory(&input).unwrap();
    let central_offset = le32(&input[eocd_offset..], 16) as usize;
    let central_record = input[central_offset..eocd_offset].to_vec();
    let mut eocd = input[eocd_offset..].to_vec();
    put_le16(&mut eocd, 8, 2);
    put_le16(&mut eocd, 10, 2);
    put_le32(&mut eocd, 12, (central_record.len() * 2) as u32);

    let mut duplicated = input[..eocd_offset].to_vec();
    duplicated.extend_from_slice(&central_record);
    duplicated.extend_from_slice(&eocd);

    let error = optimize(&duplicated, &Options::default()).unwrap_err();
    assert_eq!(error.message(), "overlapping ZIP local entries");
}

#[test]
fn accepts_signatureless_descriptor_whose_crc_looks_like_a_signature() {
    let entry = Entry {
        local: Vec::new(),
        local_size_before: 0,
        central_offset: 0,
        central_size: 0,
        local_offset_before: 0,
        local_offset_after: 0,
        crc32: DATA_DESCRIPTOR,
        compressed_size_before: 9,
        compressed_size_after: 9,
        uncompressed_size: 12,
        method: 8,
        flags: FLAG_DATA_DESCRIPTOR,
        deflate_level: 0,
        skip: false,
        extra_policy: ExtraPolicy::Keep,
        source_deflate_bits: 0,
        output_deflate_bits: 0,
    };
    let mut descriptor = Vec::new();
    descriptor.extend_from_slice(&DATA_DESCRIPTOR.to_le_bytes());
    descriptor.extend_from_slice(&9_u32.to_le_bytes());
    descriptor.extend_from_slice(&12_u32.to_le_bytes());

    assert_eq!(
        descriptor_length(&descriptor, 0, descriptor.len(), &entry).unwrap(),
        12
    );
}

#[test]
fn removes_a_classic_data_descriptor_and_preserves_the_member() {
    let crc = crc32_update(0, b"x");
    let input = single_entry_archive(0, b"x", crc, 1, true, false);
    let result = optimize(&input, &Options::default()).unwrap();

    assert!(result.data.len() < input.len());
    assert_eq!(le16(&result.data, 6) & FLAG_DATA_DESCRIPTOR, 0);
    assert_eq!(le32(&result.data, 14), crc);
    assert_eq!(le32(&result.data, 18), 1);
    // The rewritten directory offsets and sizes are self-consistent.
    let second = optimize(&result.data, &Options::default()).unwrap();
    assert_eq!(second.data, result.data);
}

#[test]
fn preserves_encrypted_entries_that_use_data_descriptors() {
    // The payload is arbitrary: encrypted entries are not parsed without a
    // password. Bit 3 selects ZipCrypto's password-check byte, so it is part
    // of the encrypted representation.
    let payload = [0x5a; 24];
    let mut input = single_entry_archive(8, &payload, 0x1234_5678, 100, true, false);
    put_le16(&mut input, 6, FLAG_ENCRYPTED | FLAG_DATA_DESCRIPTOR);
    let central = input
        .windows(4)
        .position(|bytes| bytes == CENTRAL_DIRECTORY_HEADER.to_le_bytes())
        .unwrap();
    put_le16(
        &mut input,
        central + 8,
        FLAG_ENCRYPTED | FLAG_DATA_DESCRIPTOR,
    );

    let result = optimize(&input, &Options::default()).unwrap();
    assert_eq!(result.data, input);
    assert_eq!(deflate_stream_count(&input, false).unwrap(), 0);
}

#[test]
fn default_always_stores_a_tiny_deflate_member() {
    // One-byte stored Deflate block containing "x".
    let deflate = [0x01, 0x01, 0x00, 0xfe, 0xff, b'x'];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"x"), 1, false, false);
    assert_eq!(deflate_stream_count(&input, false).unwrap(), 1);
    let result = optimize(&input, &Options::default()).unwrap();

    assert_eq!(result.data.len(), input.len() - 5);
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();
    assert_eq!(parsed.entries[0].method, 0);
    assert_eq!(parsed.entries[0].compressed_size_before, 1);
    assert!(result.should_replace());
}

#[test]
fn default_preserves_larger_deflate_members() {
    let decoded = b"abcde";
    let deflate = [0x01, 0x05, 0x00, 0xfa, 0xff, b'a', b'b', b'c', b'd', b'e'];
    let input = single_entry_archive(
        8,
        &deflate,
        crc32_update(0, decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let result = optimize(&input, &Options::default()).unwrap();
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();

    assert_eq!(parsed.entries[0].method, 8);
}

#[test]
fn zero_through_four_byte_members_always_use_store_in_both_modes() {
    for decoded_size in 0..=ALWAYS_STORE_MAX_BYTES as usize {
        let decoded = &b"abcd"[..decoded_size];
        let length = decoded_size as u16;
        let mut deflate = vec![0x01];
        deflate.extend_from_slice(&length.to_le_bytes());
        deflate.extend_from_slice(&(!length).to_le_bytes());
        deflate.extend_from_slice(decoded);
        let input = single_entry_archive(
            8,
            &deflate,
            crc32_update(0, decoded),
            decoded_size as u32,
            false,
            false,
        );

        for exhaustive in [false, true] {
            let result = optimize(
                &input,
                &Options {
                    exhaustive,
                    timeout: Duration::ZERO,
                    ..Options::default()
                },
            )
            .unwrap();
            let parsed = preflight(&result.data, false, u64::MAX).unwrap();
            assert_eq!(parsed.entries[0].method, 0, "size={decoded_size}");
            assert_eq!(
                parsed.entries[0].compressed_size_before, decoded_size as u32,
                "size={decoded_size}"
            );
        }
    }
}

#[test]
fn equal_sized_four_byte_store_normalization_is_recommended() {
    // One literal plus an overlapping three-byte match encodes "AAAA" in
    // 30 meaningful bits and four Deflate bytes. Storing ties the payload
    // size, so the always-store rule, not a saving, forces this rewrite.
    let deflate = [0x73, 0x04, 0x02, 0x00];
    let decoded = b"AAAA";
    let input = single_entry_archive(
        8,
        &deflate,
        crc32_update(0, decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let result = optimize(&input, &Options::default()).unwrap();
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();

    assert_eq!(result.data.len(), input.len());
    assert_eq!(result.bits_saved, 0);
    assert!(result.should_replace());
    assert_eq!(parsed.entries[0].method, 0);
}

#[test]
fn terminal_store_keeps_unchanged_records_in_physical_order() {
    let input = archive_with_reverse_central_order(&[b"x", b"unchanged member", b"yz"]);
    let parsed = preflight(&input, false, u64::MAX).unwrap();
    let retained = &parsed.entries[1];
    let retained_local = input
        [retained.local_offset_before..retained.local_offset_before + retained.local_size_before]
        .to_vec();
    let source_bits = parsed
        .entries
        .iter()
        .map(|entry| {
            let layout = local_entry_layout(&input, parsed.central_offset, entry).unwrap();
            decoded_bytes_for_storage(
                &input[layout.data_offset..layout.data_end],
                u64::from(entry.uncompressed_size),
            )
            .unwrap()
            .1
        })
        .sum();
    let optimized = finalize_store_fallback(
        ZipOptimization {
            data: input.clone(),
            source_deflate_bits: source_bits,
            output_deflate_bits: source_bits,
            store_changes: Vec::new(),
            forced_store_change: false,
            timed_out: false,
        },
        &Options::default(),
    )
    .unwrap();
    let rebuilt = preflight(&optimized.data, false, u64::MAX).unwrap();
    assert_eq!(
        archive_entry_names(&optimized.data),
        archive_entry_names(&input)
    );
    assert_eq!(
        rebuilt
            .entries
            .iter()
            .map(|entry| entry.method)
            .collect::<Vec<_>>(),
        [0, 8, 0]
    );
    let retained = &rebuilt.entries[1];
    assert_eq!(
        &optimized.data[retained.local_offset_before
            ..retained.local_offset_before + retained.local_size_before],
        retained_local,
    );

    // The second pass has no eligible Deflate members and returns the
    // existing archive buffer, including its completed Store results.
    let pointer = optimized.data.as_ptr();
    let again = finalize_store_fallback(optimized, &Options::default()).unwrap();
    assert_eq!(again.data.as_ptr(), pointer);
}

#[test]
fn terminal_store_runs_after_a_zero_budget_max_floor() {
    let deflate = [0x01, 0x01, 0x00, 0xfe, 0xff, b'x'];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"x"), 1, true, false);
    let result = optimize(
        &input,
        &Options {
            exhaustive: true,
            timeout: Duration::ZERO,
            ..Options::default()
        },
    )
    .unwrap();

    assert!(result.timed_out);
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();
    let entry = &parsed.entries[0];
    assert_eq!(entry.method, 0);
    assert_eq!(entry.flags & FLAG_DATA_DESCRIPTOR, 0);
    assert_eq!(entry.compressed_size_before, 1);
    let layout = local_entry_layout(&result.data, parsed.central_offset, entry).unwrap();
    assert_eq!(&result.data[layout.data_offset..layout.data_end], b"x");
}

#[test]
fn terminal_store_does_not_replace_a_smaller_deflate_payload() {
    // Raw Deflate for one hundred "A" bytes. Its match remains much
    // smaller than the one-hundred-byte Store representation.
    let deflate = [0x73, 0x74, 0xa4, 0x3d, 0x00, 0x00];
    let decoded = [b'A'; 100];
    let input = single_entry_archive(
        8,
        &deflate,
        crc32_update(0, &decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let result = optimize(
        &input,
        &Options {
            exhaustive: true,
            timeout: Duration::ZERO,
            ..Options::default()
        },
    )
    .unwrap();
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();

    assert_eq!(parsed.entries[0].method, 8);
    assert!(parsed.entries[0].compressed_size_before < decoded.len() as u32);
}

#[test]
fn store_requires_at_least_ten_percent_of_payload_bytes_saved() {
    assert!(store_saves_at_least_ten_percent(90, 100));
    assert!(store_saves_at_least_ten_percent(9, 10));
    assert!(!store_saves_at_least_ten_percent(91, 100));
    assert!(!store_saves_at_least_ten_percent(10, 10));
    assert!(!store_saves_at_least_ten_percent(10, 9));
}

#[test]
fn max_preserves_deflate_below_the_store_threshold() {
    let decoded: Vec<u8> = (0..46).collect();
    let length = decoded.len() as u16;
    let mut deflate = vec![0x01];
    deflate.extend_from_slice(&length.to_le_bytes());
    deflate.extend_from_slice(&(!length).to_le_bytes());
    deflate.extend_from_slice(&decoded);
    let input = single_entry_archive(
        8,
        &deflate,
        crc32_update(0, &decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let result = optimize(
        &input,
        &Options {
            exhaustive: true,
            timeout: Duration::ZERO,
            ..Options::default()
        },
    )
    .unwrap();
    let parsed = preflight(&result.data, false, u64::MAX).unwrap();

    assert_eq!(parsed.entries[0].method, 8);
}

#[test]
fn deflated_member_reports_same_byte_bit_savings() {
    let decoded = [b'A'; 168];
    let input = single_entry_archive(
        8,
        SAME_BYTE_BIT_WIN_RAW,
        crc32_update(0, &decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let optimized = optimize(&input, &Options::default()).unwrap();

    assert_eq!(optimized.data.len(), input.len());
    assert_eq!(optimized.bits_saved, 1);
}

#[test]
#[ignore = "slow: optimizes a generated 69 MB stream; run with --release"]
fn optimizes_a_zip_like_the_reported_one_beyond_the_base_model_limit() {
    // A reported 9.9 MB ZIP of the integers 0..10,000,000 (68.9 MB decoded)
    // failed with "Deflate structure exceeds internal memory safety limit":
    // its 334 MiB parsed model was over the old fixed 256 MiB limit. This
    // member holds the same data in the same token shape. Release builds
    // finish Default well within the timeout, which bounds debug builds.
    let (stream, decoded) = counting_stream(10_000_000);
    let input = single_entry_archive(
        8,
        &stream,
        crc32_update(0, &decoded),
        decoded.len() as u32,
        false,
        false,
    );
    let options = Options {
        timeout: Duration::from_secs(60),
        ..Options::default()
    };
    let optimized = crate::optimize(&input, Format::Zip, &options).unwrap();

    assert!(cfg!(debug_assertions) || !optimized.timed_out);
    assert!(optimized.data.len() <= input.len());
    let rebuilt = preflight(&optimized.data, false, u64::MAX).unwrap();
    let entry = &rebuilt.entries[0];
    assert_eq!(entry.method, 8);
    let layout = local_entry_layout(&optimized.data, rebuilt.central_offset, entry).unwrap();
    assert!(raw_stream_decodes_to(
        &optimized.data[layout.data_offset..layout.data_end],
        decoded.len() as u64,
        &decoded,
    ));
}

#[test]
fn bounded_max_deadline_still_returns_a_valid_zip() {
    // Two one-byte stored blocks can be joined without Huffman or token
    // search, even when the file-wide optional-search deadline is zero.
    let deflate = [
        0x00, 0x01, 0x00, 0xfe, 0xff, b'x', 0x01, 0x01, 0x00, 0xfe, 0xff, b'y',
    ];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"xy"), 2, false, false);
    let options = Options {
        exhaustive: true,
        timeout: Duration::ZERO,
        ..Options::default()
    };

    let result = optimize(&input, &options).unwrap();
    assert!(result.timed_out);
    assert!(result.data.len() < input.len());
    optimize(&result.data, &Options::default()).unwrap();
}

#[test]
fn local_member_slice_is_reclaimed_without_a_file_timeout() {
    let deflate = [
        0x00, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c', 0x01, 0x03, 0x00, 0xfc, 0xff, b'd', b'e',
        b'f',
    ];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"abcdef"), 6, false, false);
    let eocd_offset = find_end_of_central_directory(&input).unwrap();
    let eocd = &input[eocd_offset..eocd_offset + 22];
    let central_offset = le32(eocd, 16) as usize;
    let mut entries = parse_central_entries(&input, central_offset, eocd_offset, 1, false)
        .expect("synthetic archive should parse");
    preflight_local_entries(&input, central_offset, &mut entries).unwrap();

    let options = Options {
        exhaustive: true,
        timeout: Duration::from_secs(1),
        ..Options::default()
    };
    let deadline = SearchDeadline::new(&options);
    let deliberately_tiny_slice = ZipSchedule {
        largest_size: u32::MAX,
        reserved_largest_offset: usize::MAX,
        total_weight: f64::MAX,
        use_effective_weights: false,
    };
    let local_timed_out = build_scheduled_entry(
        &input,
        central_offset,
        &mut entries[0],
        None,
        &options,
        DefaultFloor::Shared,
        &deadline,
        Some(deliberately_tiny_slice),
        ZIP_NORMAL_PRODUCER,
    )
    .unwrap();
    assert!(local_timed_out);
    assert!(!deadline.is_expired());

    reclaim_timed_out_entries(
        &input,
        central_offset,
        &mut entries,
        &[None],
        vec![0],
        &options,
        DefaultFloor::Shared,
        &deadline,
        Some(deliberately_tiny_slice),
        ZIP_NORMAL_PRODUCER,
    )
    .unwrap();
    assert!(!deadline.is_expired());
}

#[test]
fn max_retains_the_complete_default_archive() {
    let deflate = [0x01, 0x02, 0x00, 0xfd, 0xff, b'x', b'y'];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"xy"), 2, false, false);
    let parsed = preflight(&input, false, u64::MAX).unwrap();
    let default = optimize_once(
        &input,
        &Options {
            timeout: Duration::from_secs(1),
            ..Options::default()
        },
        DefaultFloor::Complete,
        ParallelMemberPolicy::UniformWorkOnly,
        ZIP_NORMAL_PRODUCER,
        &parsed,
    )
    .unwrap();
    let max = optimize_max_parallel(
        &input,
        &Options {
            exhaustive: true,
            timeout: Duration::ZERO,
            ..Options::default()
        },
        &parsed,
    )
    .unwrap();

    assert!(max.data.len() <= default.data.len());
    assert!(max.output_deflate_bits <= default.output_deflate_bits);
}

#[test]
fn parallel_max_selection_requires_byte_and_bit_dominance() {
    let floor = ZipOptimization {
        data: vec![0; 10],
        source_deflate_bits: 120,
        output_deflate_bits: 100,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    let bit_winner = ZipOptimization {
        data: vec![1; 10],
        source_deflate_bits: 120,
        output_deflate_bits: 99,
        store_changes: vec![ZipStoreProgress {
            stream_id: 1,
            deflate_bytes: 10,
            stored_bytes: 8,
        }],
        forced_store_change: false,
        timed_out: true,
    };
    let selected = best_complete_optimization(
        ZipOptimization {
            data: floor.data.clone(),
            source_deflate_bits: floor.source_deflate_bits,
            output_deflate_bits: floor.output_deflate_bits,
            store_changes: floor.store_changes.clone(),
            forced_store_change: floor.forced_store_change,
            timed_out: floor.timed_out,
        },
        bit_winner,
    );
    assert_eq!(selected.data, vec![1; 10]);
    assert_eq!(selected.store_changes.len(), 1);
    assert!(selected.timed_out);

    let byte_only_winner = ZipOptimization {
        data: vec![2; 9],
        source_deflate_bits: 120,
        output_deflate_bits: 101,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    let selected = best_complete_optimization(floor, byte_only_winner);
    assert_eq!(selected.data, vec![0; 10]);

    let floor = ZipOptimization {
        data: vec![0; 10],
        source_deflate_bits: 120,
        output_deflate_bits: 100,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    let dominating = ZipOptimization {
        data: vec![2; 9],
        source_deflate_bits: 120,
        output_deflate_bits: 90,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    let selected = best_complete_optimization(floor, dominating);
    assert_eq!(selected.data, vec![2; 9]);
}

#[test]
fn parallel_max_archive_requires_bounded_work() {
    let deflate = [0x01, 0x05, 0x00, 0xfa, 0xff, b'a', b'b', b'c', b'd', b'e'];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"abcde"), 5, false, false);
    let parsed = preflight(&input, false, u64::MAX).unwrap();
    assert!(parallel_max_archive_is_bounded(&input, &parsed));

    let oversized = single_entry_archive(
        8,
        &deflate,
        crc32_update(0, b"x"),
        u32::try_from(PARALLEL_MAX_ARCHIVE_DECODED + 1).unwrap(),
        false,
        false,
    );
    let parsed = preflight(&oversized, false, u64::MAX).unwrap();
    assert!(!parallel_max_archive_is_bounded(&oversized, &parsed));
}

#[test]
fn parallel_max_archive_avoids_duplicate_work_on_uniform_member_sets() {
    let stored_only: Vec<_> = (0..8).map(|index| ordering_entry(0, 100, index)).collect();
    assert!(!parallel_max_entry_work_is_bounded(&stored_only));

    let uniform: Vec<_> = (0..8)
        .map(|index| {
            let mut entry = ordering_entry(8, 100, index);
            entry.uncompressed_size = 200;
            entry
        })
        .collect();
    assert!(!parallel_max_entry_work_is_bounded(&uniform));

    // A dominant member gives the independent archive branches useful,
    // different work even when the archive also contains many tiny files.
    let mut skewed = uniform;
    skewed[0].compressed_size_before = 101;
    assert!(parallel_max_entry_work_is_bounded(&skewed));
}

#[test]
fn bounded_default_floor_parallelizes_independent_members() {
    let entries = [ordering_entry(8, 100, 0), ordering_entry(8, 1_000, 1)];
    let expanded_size = entries
        .iter()
        .map(|entry| u64::from(entry.uncompressed_size))
        .sum();

    assert!(!should_parallelize_members(
        2_000,
        expanded_size,
        &entries,
        entries.len(),
        ParallelMemberPolicy::UniformWorkOnly,
    ));
    assert!(should_parallelize_members(
        2_000,
        expanded_size,
        &entries,
        entries.len(),
        ParallelMemberPolicy::AnyIndependentWork,
    ));

    // `AnyIndependentWork` still respects the input and total decoded size
    // limits.
    assert!(!should_parallelize_members(
        PARALLEL_MAX_ARCHIVE_INPUT + 1,
        expanded_size,
        &entries,
        entries.len(),
        ParallelMemberPolicy::AnyIndependentWork,
    ));
    assert!(!should_parallelize_members(
        2_000,
        PARALLEL_MEMBER_ARCHIVE_DECODED + 1,
        &entries,
        entries.len(),
        ParallelMemberPolicy::AnyIndependentWork,
    ));
}

#[test]
fn internal_zip_metrics_convert_relative_to_the_original_archive() {
    let shorter = ZipOptimization {
        data: vec![0; 8],
        source_deflate_bits: 100,
        output_deflate_bits: 90,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    assert_eq!(shorter.into_public(10).bits_saved, 16);

    let equal = ZipOptimization {
        data: vec![0; 10],
        source_deflate_bits: 100,
        output_deflate_bits: 92,
        store_changes: Vec::new(),
        forced_store_change: false,
        timed_out: false,
    };
    assert_eq!(equal.into_public(10).bits_saved, 8);
}

#[test]
fn strip_removes_classic_zip_comments_and_supported_extras() {
    let input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, true);
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };
    let result = optimize(&input, &options).unwrap();

    assert!(result.data.len() < input.len());
    assert_eq!(le16(&result.data, 28), 0); // local extra length
    let eocd = find_end_of_central_directory(&result.data).unwrap();
    assert_eq!(le16(&result.data[eocd..], 20), 0);
    optimize(&result.data, &Options::default()).unwrap();
}

fn extra_field(id: u16, data: &[u8]) -> Vec<u8> {
    let mut field = id.to_le_bytes().to_vec();
    field.extend_from_slice(&(data.len() as u16).to_le_bytes());
    field.extend_from_slice(data);
    field
}

/// One member of `archive_with_extras`. Its payload is interpreted only for
/// Stored and Deflate.
struct ExtraMember<'a> {
    name: &'a [u8],
    method: u16,
    flags: u16,
    payload: &'a [u8],
    crc: u32,
    uncompressed_size: u32,
    local_extra: &'a [u8],
    central_extra: &'a [u8],
}

/// Build an archive of members, each with the file comment "note".
fn archive_with_extras(members: &[ExtraMember]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut local_offsets = Vec::new();
    for member in members {
        local_offsets.push(output.len() as u32);
        output.extend_from_slice(&LOCAL_FILE_HEADER.to_le_bytes());
        output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        output.extend_from_slice(&member.flags.to_le_bytes());
        output.extend_from_slice(&member.method.to_le_bytes());
        output.extend_from_slice(&[0; 4]); // time and date
        output.extend_from_slice(&member.crc.to_le_bytes());
        output.extend_from_slice(&(member.payload.len() as u32).to_le_bytes());
        output.extend_from_slice(&member.uncompressed_size.to_le_bytes());
        output.extend_from_slice(&(member.name.len() as u16).to_le_bytes());
        output.extend_from_slice(&(member.local_extra.len() as u16).to_le_bytes());
        output.extend_from_slice(member.name);
        output.extend_from_slice(member.local_extra);
        output.extend_from_slice(member.payload);
    }

    let central_offset = output.len() as u32;
    for (index, member) in members.iter().enumerate() {
        output.extend_from_slice(&CENTRAL_DIRECTORY_HEADER.to_le_bytes());
        output.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        output.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        output.extend_from_slice(&member.flags.to_le_bytes());
        output.extend_from_slice(&member.method.to_le_bytes());
        output.extend_from_slice(&[0; 4]); // time and date
        output.extend_from_slice(&member.crc.to_le_bytes());
        output.extend_from_slice(&(member.payload.len() as u32).to_le_bytes());
        output.extend_from_slice(&member.uncompressed_size.to_le_bytes());
        output.extend_from_slice(&(member.name.len() as u16).to_le_bytes());
        output.extend_from_slice(&(member.central_extra.len() as u16).to_le_bytes());
        output.extend_from_slice(&4_u16.to_le_bytes()); // comment length
        output.extend_from_slice(&[0; 8]); // disk and attributes
        output.extend_from_slice(&local_offsets[index].to_le_bytes());
        output.extend_from_slice(member.name);
        output.extend_from_slice(member.central_extra);
        output.extend_from_slice(b"note");
    }
    let central_size = output.len() as u32 - central_offset;

    output.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    output.extend_from_slice(&[0; 4]); // disk numbers
    output.extend_from_slice(&(members.len() as u16).to_le_bytes());
    output.extend_from_slice(&(members.len() as u16).to_le_bytes());
    output.extend_from_slice(&central_size.to_le_bytes());
    output.extend_from_slice(&central_offset.to_le_bytes());
    output.extend_from_slice(&0_u16.to_le_bytes()); // comment length
    output
}

/// Each member's local extra field, central extra field and file comment, in
/// central order.
fn member_extras(input: &[u8]) -> Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let parsed = preflight(input, false, u64::MAX).unwrap();
    parsed
        .entries
        .iter()
        .map(|entry| {
            let local = entry.local_offset_before;
            let local_extra_start = local + 30 + le16(input, local + 26) as usize;
            let local_extra_length = le16(input, local + 28) as usize;
            let central = entry.central_offset;
            let extra_start = central + 46 + le16(input, central + 28) as usize;
            let extra_length = le16(input, central + 30) as usize;
            let comment_length = le16(input, central + 32) as usize;
            (
                input[local_extra_start..][..local_extra_length].to_vec(),
                input[extra_start..][..extra_length].to_vec(),
                input[extra_start + extra_length..][..comment_length].to_vec(),
            )
        })
        .collect()
}

#[test]
fn strip_removes_only_metadata_extras_from_members_it_cannot_decode() {
    let ntfs = extra_field(0x000a, &[0; 32]);
    let timestamp = extra_field(0x5455, &[1, 0, 0, 0, 0]);
    let owner = extra_field(0x7875, &[1, 4, 0xe8, 3, 0, 0, 4, 0xe8, 3, 0, 0]);
    let security_descriptor = extra_field(0x4453, &[0x40, 0, 0, 0]);
    let unicode_comment = extra_field(0x6375, &[1, 0, 0, 0, 0, b'n', b'o', b't', b'e']);
    let padding = [
        extra_field(0x1986, &[0; 6]),
        extra_field(0xa11e, &[4, 0, 0]),
        extra_field(0xa220, &[0x28, 0xa0, 2, 0, 0, 0]),
        extra_field(0xd935, &[4, 0, 0, 0]),
    ]
    .concat();
    let jar = extra_field(0xcafe, &[]);
    let lzma_payload = b"opaque LZMA payload";
    let lzma_local = [timestamp.clone(), jar.clone(), padding].concat();
    let lzma_central = [
        ntfs.clone(),
        jar.clone(),
        owner,
        security_descriptor,
        unicode_comment,
    ]
    .concat();
    let input = archive_with_extras(&[
        ExtraMember {
            name: b"a",
            method: 14,
            flags: 0,
            payload: lzma_payload,
            crc: 0x1234_5678,
            uncompressed_size: 64,
            local_extra: &lzma_local,
            central_extra: &lzma_central,
        },
        ExtraMember {
            name: b"b",
            method: 0,
            flags: 0,
            payload: b"columbo",
            crc: crc32_update(0, b"columbo"),
            uncompressed_size: 7,
            local_extra: &[],
            central_extra: &ntfs,
        },
    ]);
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };

    let kept = optimize(&input, &Options::default()).unwrap();
    assert_eq!(member_extras(&kept.data), member_extras(&input));

    let stripped = optimize(&input, &options).unwrap();
    assert_eq!(
        member_extras(&stripped.data),
        [
            (jar.clone(), jar, Vec::new()),
            (Vec::new(), Vec::new(), Vec::new())
        ]
    );
    assert!(stripped
        .data
        .windows(lzma_payload.len())
        .any(|bytes| bytes == lzma_payload));
    assert_eq!(
        optimize(&stripped.data, &options).unwrap().data,
        stripped.data
    );
}

#[test]
fn strip_keeps_the_unicode_path_of_a_name_not_flagged_utf8() {
    // "\x82" is "\u{e9}" in code page 437; the field carries its UTF-8 form.
    let name = b"r\x82sum\x82.txt";
    let unicode_path = extra_field(
        UNICODE_PATH_EXTRA_ID,
        &[
            &[1][..],
            &crc32_update(0, name).to_le_bytes(),
            "r\u{e9}sum\u{e9}.txt".as_bytes(),
        ]
        .concat(),
    );
    let extra = [extra_field(0x000a, &[0; 32]), unicode_path.clone()].concat();
    let member = |flags| ExtraMember {
        name,
        method: 0,
        flags,
        payload: b"columbo",
        crc: crc32_update(0, b"columbo"),
        uncompressed_size: 7,
        local_extra: &extra,
        central_extra: &extra,
    };
    let input = archive_with_extras(&[member(0), member(FLAG_UTF8_NAME)]);
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };

    let stripped = optimize(&input, &options).unwrap();
    // A name flagged UTF-8 needs no Unicode Path.
    assert_eq!(
        member_extras(&stripped.data),
        [
            (unicode_path.clone(), unicode_path, Vec::new()),
            (Vec::new(), Vec::new(), Vec::new())
        ]
    );
    assert_eq!(
        optimize(&stripped.data, &options).unwrap().data,
        stripped.data
    );
}

#[test]
fn strip_keeps_directory_entries_that_hold_no_other_entry() {
    let directory = |name| ExtraMember {
        name,
        method: 0,
        flags: 0,
        payload: b"",
        crc: 0,
        uncompressed_size: 0,
        local_extra: &[],
        central_extra: &[],
    };
    let file = |name| ExtraMember {
        payload: b"hi",
        crc: crc32_update(0, b"hi"),
        uncompressed_size: 2,
        ..directory(name)
    };
    let input = archive_with_extras(&[
        directory(b"full/"),
        directory(b"full/empty/"),
        file(b"full/file"),
        directory(b"empty/"),
        directory(b"empty/"),
        // Sorts right after "empty/" but lies outside it.
        file(b"empty0"),
    ]);
    let names = |data: &[u8]| -> Vec<Vec<u8>> {
        preflight(data, false, u64::MAX)
            .unwrap()
            .entries
            .iter()
            .map(|entry| entry_name(data, entry).to_vec())
            .collect()
    };
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };

    let stripped = optimize(&input, &options).unwrap();
    // Only "full/" goes: extracting "full/empty/" and "full/file" creates it.
    assert_eq!(
        names(&stripped.data),
        [
            &b"full/empty/"[..],
            b"full/file",
            b"empty/",
            b"empty/",
            b"empty0"
        ]
    );
    assert_eq!(
        optimize(&stripped.data, &options).unwrap().data,
        stripped.data
    );
}

#[test]
fn stream_numbers_leave_out_entries_that_strip_drops() {
    let deflate = |name, payload, decoded: &[u8]| ExtraMember {
        name,
        method: 8,
        flags: 0,
        payload,
        crc: crc32_update(0, decoded),
        uncompressed_size: decoded.len() as u32,
        local_extra: &[],
        central_extra: &[],
    };
    // An empty Deflate block, and a fixed block holding "a".
    let (empty, a) = (&[0x03, 0x00][..], &[0x4b, 0x04, 0x00][..]);
    let members = [
        deflate(b"java/", empty, b""),
        deflate(b"java/a", a, b"a"),
        deflate(b"lone/", empty, b""),
        deflate(b"b", a, b"a"),
    ];
    let input = archive_with_extras(&members);
    let ids = |data: &[u8], strip_metadata| {
        stream_ids(&preflight(data, strip_metadata, u64::MAX).unwrap().entries)
    };

    assert_eq!(deflate_stream_count(&input, false).unwrap(), 4);
    assert_eq!(ids(&input, false), [Some(1), Some(2), Some(3), Some(4)]);
    // --strip drops "java/", so it gets no number, and the rebuilt archive,
    // without it, numbers each kept member as the source did.
    assert_eq!(deflate_stream_count(&input, true).unwrap(), 3);
    assert_eq!(ids(&input, true), [None, Some(1), Some(2), Some(3)]);
    let rebuilt = archive_with_extras(&members[1..]);
    assert_eq!(ids(&rebuilt, false), [Some(1), Some(2), Some(3)]);
}

#[test]
fn strip_drops_deflate_directory_entries_in_one_pass() {
    // Java tools write a directory entry as an empty Deflate block.
    let directory = |name, payload| ExtraMember {
        name,
        method: 8,
        flags: 0,
        payload,
        crc: 0,
        uncompressed_size: 0,
        local_extra: &[],
        central_extra: &[],
    };
    let file = |name| ExtraMember {
        method: 0,
        payload: b"hi",
        crc: crc32_update(0, b"hi"),
        uncompressed_size: 2,
        ..directory(name, b"")
    };
    let empty_block = [0x03, 0x00];
    let input = archive_with_extras(&[
        directory(b"java/", &empty_block),
        file(b"java/file"),
        directory(b"lone/", &empty_block),
        // An encrypted payload cannot be checked, so its entry stays.
        ExtraMember {
            flags: FLAG_ENCRYPTED,
            payload: &[0; 12],
            ..directory(b"locked/", b"")
        },
        file(b"locked/file"),
    ]);
    let names = |data: &[u8]| -> Vec<Vec<u8>> {
        preflight(data, false, u64::MAX)
            .unwrap()
            .entries
            .iter()
            .map(|entry| entry_name(data, entry).to_vec())
            .collect()
    };

    for exhaustive in [false, true] {
        let options = Options {
            strip_metadata: true,
            exhaustive,
            ..Options::default()
        };
        let stripped = optimize(&input, &options).unwrap();
        assert_eq!(
            names(&stripped.data),
            [&b"java/file"[..], b"lone/", b"locked/", b"locked/file"]
        );
        assert_eq!(
            optimize(&stripped.data, &options).unwrap().data,
            stripped.data
        );
    }

    // A directory entry whose stream holds data still fails the archive.
    let damaged =
        archive_with_extras(&[directory(b"java/", &[0x4b, 0x04, 0x00]), file(b"java/file")]);
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };
    assert_eq!(
        optimize(&damaged, &options).unwrap_err().message(),
        "ZIP member expands beyond its declared size"
    );
}

#[test]
fn strip_keeps_every_extra_on_encrypted_members() {
    // WinZip AES keeps the real method in its extra field.
    let aes = extra_field(0x9901, &[2, 0, b'A', b'E', 3, 8, 0]);
    let extra = [aes, extra_field(0x000a, &[0; 32])].concat();
    let input = archive_with_extras(&[ExtraMember {
        name: b"a",
        method: 99,
        flags: FLAG_ENCRYPTED,
        payload: &[0x5a; 24],
        crc: 0,
        uncompressed_size: 100,
        local_extra: &extra,
        central_extra: &extra,
    }]);
    let options = Options {
        strip_metadata: true,
        ..Options::default()
    };

    let stripped = optimize(&input, &options).unwrap();
    assert_eq!(
        member_extras(&stripped.data),
        [(extra.clone(), extra, Vec::new())]
    );
}

#[test]
fn unicode_path_filter_keeps_only_whole_unicode_path_fields() {
    let ntfs = extra_field(0x000a, &[0; 32]);
    let unicode_path = extra_field(UNICODE_PATH_EXTRA_ID, &[1, 0, 0, 0, 0, b'a']);
    let filter = |extra: &[u8]| {
        kept_extra(extra, ExtraPolicy::KeepUnicodePath, "test extra")
            .unwrap()
            .into_owned()
    };

    assert_eq!(filter(&[]), b"");
    assert_eq!(filter(&ntfs), b"");
    assert_eq!(filter(&unicode_path), unicode_path);
    assert_eq!(
        filter(&[ntfs.clone(), unicode_path.clone(), ntfs].concat()),
        unicode_path
    );
    // A tail that does not parse as fields goes.
    assert_eq!(filter(&[0xca, 0xfe]), b"");
    assert_eq!(
        filter(&[unicode_path.clone(), vec![0xca, 0xfe]].concat()),
        unicode_path
    );
}

#[test]
fn metadata_filter_keeps_blocks_that_are_not_whole_fields() {
    let ntfs = extra_field(0x000a, &[0; 32]);
    let jar = extra_field(0xcafe, &[]);
    let filter = |extra: &[u8]| {
        kept_extra(extra, ExtraPolicy::RemoveMetadata, "test extra")
            .unwrap()
            .into_owned()
    };

    assert_eq!(filter(&[]), b"");
    assert_eq!(filter(&ntfs), b"");
    assert_eq!(
        filter(&[jar.clone(), ntfs.clone(), jar.clone()].concat()),
        [jar.clone(), jar.clone()].concat()
    );
    // A partial field header or an overlong size leaves the block as it is.
    let partial = [ntfs.clone(), vec![0xfe, 0xca]].concat();
    assert_eq!(filter(&partial), partial);
    let overlong = ntfs[..ntfs.len() - 1].to_vec();
    assert_eq!(filter(&overlong), overlong);
}

/// Insert unreferenced bytes at `offset`, before the central directory, and
/// update the local header and central directory offsets to match.
fn insert_unowned_bytes(input: &[u8], offset: usize, bytes: &[u8]) -> Vec<u8> {
    let parsed = preflight(input, false, u64::MAX).unwrap();
    assert!(offset <= parsed.central_offset);
    let mut output = input[..offset].to_vec();
    output.extend_from_slice(bytes);
    output.extend_from_slice(&input[offset..]);
    for entry in &parsed.entries {
        let local = entry.local_offset_before;
        put_le32(
            &mut output,
            entry.central_offset + bytes.len() + 42,
            (local + if local >= offset { bytes.len() } else { 0 }) as u32,
        );
    }
    put_le32(
        &mut output,
        parsed.eocd_offset + bytes.len() + 16,
        (parsed.central_offset + bytes.len()) as u32,
    );
    output
}

#[test]
fn strip_removes_orphan_local_records_and_opaque_gaps_only_when_requested() {
    let mimetype = b"application/x-krita";
    let orphan_source = single_entry_archive(
        0,
        mimetype,
        crc32_update(0, mimetype),
        mimetype.len() as u32,
        false,
        false,
    );
    let mut orphan = orphan_source[..30].to_vec();
    put_le16(&mut orphan, 26, 8);
    orphan.extend_from_slice(b"mimetype");
    orphan.extend_from_slice(mimetype);
    assert_eq!(orphan.len(), 57);

    let base = archive_with_reverse_central_order(&[b"first", b"second"]);
    let parsed = preflight(&base, false, u64::MAX).unwrap();
    let middle = parsed.entries[parsed.physical_order[1]].local_offset_before;
    let input = insert_unowned_bytes(&base, middle, b"interstitial");
    let central = preflight(&input, false, u64::MAX).unwrap().central_offset;
    let input = insert_unowned_bytes(&input, central, b"before directory");
    let mut input = insert_unowned_bytes(&input, 0, &orphan);
    input.extend_from_slice(b"after archive");

    for strip_metadata in [false, true] {
        for exhaustive in [false, true] {
            let options = Options {
                strip_metadata,
                exhaustive,
                timeout: Duration::ZERO,
                ..Options::default()
            };
            let result = optimize(&input, &options).unwrap();
            assert_eq!(
                archive_entry_names(&result.data),
                archive_entry_names(&base)
            );
            let output = preflight(&result.data, false, u64::MAX).unwrap();
            assert_eq!(output.entries.len(), 2);
            if strip_metadata {
                assert_eq!(
                    output.entries[output.physical_order[0]].local_offset_before,
                    0
                );
                assert_eq!(result.removed_data_bytes, (57 + 12 + 16 + 13) as u64);
                assert_eq!(result.data, optimize(&base, &options).unwrap().data);
            } else {
                assert!(result.data.starts_with(&orphan));
                assert!(result
                    .data
                    .windows(12)
                    .any(|window| window == b"interstitial"));
                assert!(result.data.ends_with(b"after archive"));
                assert_eq!(result.removed_data_bytes, 0);
            }
        }
    }
}

#[test]
fn zip_suffix_can_exceed_the_eocd_comment_search_window() {
    let mut input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let archive_len = input.len();
    input.resize(input.len() + 70_000, b'z');
    let result = crate::optimize(
        &input,
        crate::Format::Auto,
        &Options {
            strip_metadata: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(result.data, input[..archive_len]);
    assert_eq!(result.removed_data_bytes, 70_000);
}

#[test]
fn strip_keeps_a_self_extractor_stub_and_drops_other_prefixes() {
    let base = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let strip = Options {
        strip_metadata: true,
        ..Options::default()
    };
    let stripped_base = optimize(&base, &strip).unwrap().data;
    for stub in [
        b"MZ executable".as_slice(),
        b"\x7fELF executable",
        b"\xcf\xfa\xed\xfe Mach-O executable",
        b"#!/bin/sh\n",
    ] {
        let input = insert_unowned_bytes(&base, 0, stub);
        let kept = optimize(&input, &Options::default()).unwrap();
        assert!(kept.data.starts_with(stub));
        // The file still runs as the stub, so --strip keeps it in front of the
        // stripped archive, with offsets that count it.
        let stripped = optimize(&input, &strip).unwrap();
        assert_eq!(stripped.data, insert_unowned_bytes(&stripped_base, 0, stub));
        assert_eq!(stripped.removed_data_bytes, 0);
    }

    let notes = insert_unowned_bytes(&base, 0, b"notes");
    let stripped = optimize(&notes, &strip).unwrap();
    assert_eq!(stripped.data, stripped_base);
    assert_eq!(stripped.removed_data_bytes, 5);
}

#[test]
fn signed_archives_are_kept_unless_stripped() {
    // A stored block of 1,000 bytes, which a Huffman block makes far smaller.
    let decoded = [b'a'; 1_000];
    let mut deflate = vec![0x01, 0xe8, 0x03, 0x17, 0xfc];
    deflate.extend_from_slice(&decoded);
    let crc = crc32_update(0, &decoded);
    let base = single_entry_archive(8, &deflate, crc, 1_000, false, false);
    let central = preflight(&base, false, u64::MAX).unwrap().central_offset;
    let mut apk_block = 24_u64.to_le_bytes().to_vec();
    apk_block.extend_from_slice(&24_u64.to_le_bytes());
    apk_block.extend_from_slice(b"APK Sig Block 42");
    let mut crx_header = b"Cr24".to_vec();
    crx_header.extend_from_slice(&3_u32.to_le_bytes());
    crx_header.extend_from_slice(&2_u32.to_le_bytes());
    crx_header.extend_from_slice(&[0x12, 0x00]);
    let cases = [
        (
            insert_unowned_bytes(&base, central, &apk_block),
            BlockingMetadata::ApkSigningBlock,
            "APK signing block",
        ),
        (
            insert_unowned_bytes(&base, 0, &crx_header),
            BlockingMetadata::CrxHeader,
            "CRX header",
        ),
    ];
    for (input, signature, name) in cases {
        assert_eq!(signature.to_string(), name);
        for exhaustive in [false, true] {
            let options = Options {
                exhaustive,
                timeout: Duration::ZERO,
                ..Options::default()
            };
            let kept = optimize(&input, &options).unwrap();
            assert_eq!(kept.data, input);
            assert_eq!(kept.bits_saved, 0);
            assert!(!kept.should_replace());
            assert_eq!(kept.blocking_metadata(), Some(signature));

            let strip = Options {
                strip_metadata: true,
                ..options
            };
            let stripped = optimize(&input, &strip).unwrap();
            assert_eq!(stripped.blocking_metadata(), None);
            assert!(stripped.data.len() < base.len());
            let parsed = preflight(&stripped.data, false, u64::MAX).unwrap();
            assert_eq!(parsed.signature, None);
            assert_eq!(parsed.entries.len(), 1);
            assert_eq!(parsed.entries[0].local_offset_before, 0);
        }
    }
}

/// A minimal PE32+ header: `MZ`, `e_lfanew`, `PE\0\0`, a 240-byte optional
/// header with 16 data directories, and the Certificate Table entry
/// (directory 4) set to `certificate`, a file offset and size.
fn pe_stub(certificate: (u32, u32)) -> Vec<u8> {
    const PE: usize = 0x40;
    const OPTIONAL: usize = PE + 24;
    let mut stub = vec![0_u8; OPTIONAL + 240];
    stub[..2].copy_from_slice(b"MZ");
    stub[0x3c..0x40].copy_from_slice(&(PE as u32).to_le_bytes());
    stub[PE..PE + 4].copy_from_slice(b"PE\0\0");
    stub[PE + 20..PE + 22].copy_from_slice(&240_u16.to_le_bytes());
    stub[OPTIONAL..OPTIONAL + 2].copy_from_slice(&0x20b_u16.to_le_bytes());
    stub[OPTIONAL + 108..OPTIONAL + 112].copy_from_slice(&16_u32.to_le_bytes());
    let entry = OPTIONAL + 112 + 4 * 8;
    stub[entry..entry + 4].copy_from_slice(&certificate.0.to_le_bytes());
    stub[entry + 4..entry + 8].copy_from_slice(&certificate.1.to_le_bytes());
    stub
}

#[test]
fn signed_self_extractors_are_kept_unless_stripped() {
    // A stored block of 1,000 bytes, which a Huffman block makes far smaller.
    let decoded = [b'a'; 1_000];
    let mut deflate = vec![0x01, 0xe8, 0x03, 0x17, 0xfc];
    deflate.extend_from_slice(&decoded);
    let crc = crc32_update(0, &decoded);
    let base = single_entry_archive(8, &deflate, crc, 1_000, false, false);
    let unsigned_stub = pe_stub((0, 0));
    // Signing appends the certificate table after the archive and points the
    // stub's Certificate Table entry at it.
    let archive_end = (unsigned_stub.len() + base.len()) as u32;
    let mut input = insert_unowned_bytes(&base, 0, &pe_stub((archive_end, 16)));
    input.extend_from_slice(&16_u32.to_le_bytes());
    input.extend_from_slice(&[0x00, 0x02, 0x02, 0x00]); // Revision 2, PKCS#7.
    input.extend_from_slice(&[0x30, 0x82, 0, 0, 0, 0, 0, 0]);
    let signature = BlockingMetadata::AuthenticodeSignature;
    assert_eq!(signature.to_string(), "Authenticode signature");

    for exhaustive in [false, true] {
        let options = Options {
            exhaustive,
            timeout: Duration::ZERO,
            ..Options::default()
        };
        let kept = optimize(&input, &options).unwrap();
        assert_eq!(kept.data, input);
        assert!(!kept.should_replace());
        assert_eq!(kept.blocking_metadata(), Some(signature));
        let unsigned = insert_unowned_bytes(&base, 0, &unsigned_stub);
        let rewritten = optimize(&unsigned, &options).unwrap();
        assert_eq!(rewritten.blocking_metadata(), None);
        assert!(rewritten.data.len() < unsigned.len());

        // --strip drops the certificate table after the archive and clears
        // the entry that pointed to it, leaving an unsigned executable.
        let strip = Options {
            strip_metadata: true,
            ..options
        };
        let stripped = optimize(&input, &strip).unwrap();
        assert_eq!(stripped.blocking_metadata(), None);
        let stripped_base = optimize(&base, &strip).unwrap().data;
        assert_eq!(
            stripped.data,
            insert_unowned_bytes(&stripped_base, 0, &unsigned_stub)
        );
        assert_eq!(stripped.removed_data_bytes, 16);
        assert_eq!(
            preflight(&stripped.data, false, u64::MAX)
                .unwrap()
                .signature,
            None
        );
    }
}

#[test]
fn deflate_level_bits_stay_the_sources_and_stored_members_lose_them() {
    // Bits 1–2 set to 0b10 (fast) in both headers of a member.
    let with_level = |mut archive: Vec<u8>| {
        let parsed = preflight(&archive, false, u64::MAX).unwrap();
        let entry = &parsed.entries[0];
        for offset in [entry.local_offset_before + 6, entry.central_offset + 8] {
            let flags = le16(&archive, offset) | 0x0004;
            put_le16(&mut archive, offset, flags);
        }
        archive
    };
    let level_bits = |archive: &[u8]| {
        let parsed = preflight(archive, false, u64::MAX).unwrap();
        let entry = &parsed.entries[0];
        let local = le16(archive, entry.local_offset_before + 6) & FLAG_DEFLATE_LEVEL;
        assert_eq!(
            le16(archive, entry.central_offset + 8) & FLAG_DEFLATE_LEVEL,
            local
        );
        (entry.method, local)
    };

    // A stored block of 1,000 bytes, which a Huffman block makes far smaller.
    let decoded = [b'a'; 1_000];
    let mut deflate = vec![0x01, 0xe8, 0x03, 0x17, 0xfc];
    deflate.extend_from_slice(&decoded);
    let changed = with_level(single_entry_archive(
        8,
        &deflate,
        crc32_update(0, &decoded),
        1_000,
        false,
        false,
    ));
    // zlib's stream for eight `x` bytes, which Columbo cannot shorten.
    let unchanged_raw = [0xab, 0xa8, 0x80, 0x00, 0x00];
    let unchanged = with_level(single_entry_archive(
        8,
        &unchanged_raw,
        crc32_update(0, b"xxxxxxxx"),
        8,
        false,
        false,
    ));
    // Members of at most four bytes are always stored.
    let stored = with_level(single_entry_archive(
        8,
        &[0x01, 0x01, 0x00, 0xfe, 0xff, b'x'],
        crc32_update(0, b"x"),
        1,
        false,
        false,
    ));
    for exhaustive in [false, true] {
        let options = Options {
            exhaustive,
            timeout: Duration::ZERO,
            ..Options::default()
        };
        let result = optimize(&changed, &options).unwrap();
        assert!(result.data.len() < changed.len());
        assert_eq!(level_bits(&result.data), (8, 0x0004));
        let result = optimize(&unchanged, &options).unwrap();
        assert_eq!(result.data, unchanged);
        let result = optimize(&stored, &options).unwrap();
        assert_eq!(level_bits(&result.data), (0, 0));
    }
}

#[test]
fn rejects_competing_zip_directories_even_with_strip() {
    let mut input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let offset = input.len();
    input.extend_from_slice(&END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    input.extend_from_slice(&[0; 18]);
    put_le32(&mut input, offset + 16, offset as u32);
    for strip_metadata in [false, true] {
        let error = optimize(
            &input,
            &Options {
                strip_metadata,
                ..Options::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.message(), "ambiguous ZIP end of central directory");
    }
}

#[test]
fn enforces_the_archive_wide_declared_expansion_limit() {
    let deflate = [0x01, 0x01, 0x00, 0xfe, 0xff, b'x'];
    let input = single_entry_archive(8, &deflate, crc32_update(0, b"x"), 1, false, false);
    let options = Options {
        max_decoded_bytes: 0,
        ..Options::default()
    };
    let error = optimize(&input, &options).unwrap_err();
    assert_eq!(
        error.message(),
        "ZIP expanded data exceeds configured safety limit"
    );
}

#[test]
fn stored_members_count_toward_the_archive_expansion_limit() {
    let input = single_entry_archive(0, b"x", crc32_update(0, b"x"), 1, false, false);
    let options = Options {
        max_decoded_bytes: 0,
        ..Options::default()
    };

    let error = optimize(&input, &options).unwrap_err();
    assert_eq!(
        error.message(),
        "ZIP expanded data exceeds configured safety limit"
    );
}
