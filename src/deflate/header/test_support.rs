// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Header fixtures and cache observations shared by optimizer tests.

use super::plan_cache::HeaderPlanCacheStats;
use super::{best_dynamic_plan_cached, plan_for_explicit_lengths, HeaderPlanCache};
use crate::deflate::huffman::make_lengths;
use crate::deflate::model::{
    count_frequencies, token_extra_bits, DynamicPlan, ParsedBlock, SourceBlockType, Token,
};
use crate::deflate::parse::parse_stream;
use crate::deflate::stop::SearchStop;

impl HeaderPlanCache {
    pub(crate) fn stats(&self) -> HeaderPlanCacheStats {
        self.stats
    }
}

/// A completed Default parent block. Its payload codes need only 269
/// literal/length code lengths, but sending eight more (unused) lengths saves
/// one header bit.
pub(crate) fn literal_span_test_block() -> ParsedBlock {
    let raw = [
        0x65, 0x8e, 0x61, 0x11, 0x40, 0x00, 0x0c, 0x85, 0x1f, 0x0d, 0xd0, 0x00, 0x0d, 0xd0, 0x00,
        0x0d, 0xd0, 0x00, 0x0d, 0xd0, 0x00, 0x0d, 0xd0, 0x00, 0x0d, 0xd0, 0x80, 0x08, 0x44, 0x90,
        0x81, 0x3b, 0xbb, 0x73, 0xbb, 0xfd, 0xd8, 0xbd, 0xbd, 0x6f, 0xbb, 0xbd, 0x41, 0x0d, 0x61,
        0xe7, 0x08, 0x5b, 0xe4, 0x33, 0x8c, 0x04, 0x5e, 0x85, 0x64, 0x40, 0xb5, 0x41, 0x77, 0xe3,
        0x12, 0x6f, 0xf5, 0x78, 0x6b, 0xc5, 0x5b, 0x17, 0x14, 0x2b, 0xc8, 0xbe, 0xc1, 0xdb, 0x34,
        0xdf, 0xf4, 0x6d, 0xa6, 0x6f, 0xe5, 0x6d, 0x8e, 0x6f, 0x0f, 0x9a, 0xe9, 0xf8, 0x51, 0x5a,
        0x80, 0xb4, 0x06, 0x69, 0x07, 0xd2, 0x11, 0xa4, 0x0b, 0x48, 0x77, 0x90, 0x9e, 0x20, 0xbd,
        0xff, 0x3b, 0xf2, 0xa0, 0xbc, 0x2c, 0x23, 0x64, 0x96, 0x0c, 0x95, 0xe9, 0xf2, 0x8d, 0xff,
        0x1f, 0x68, 0x9a, 0x69, 0x3a, 0x8e, 0xef, 0x47, 0x51, 0x9a, 0x16, 0x85, 0x04, 0xdc, 0xd6,
        0xb5, 0x04, 0xdc, 0x76, 0x9d, 0x04, 0xdc, 0x8e, 0xa3, 0x04, 0xdc, 0x2e, 0x8b, 0x04, 0xdc,
        0xee, 0xbb, 0x04, 0xdc, 0x9e, 0xa7, 0x04, 0xdc, 0xde, 0xb7, 0x00, 0x0f,
    ];
    parse_stream(&raw, 1024).unwrap().blocks.remove(0)
}

/// A small literal-only block where spending three payload bits saves four
/// header bits, even after a full header search on the unchanged tree.
pub(crate) fn payload_tradeoff_test_block() -> ParsedBlock {
    literal_count_test_block(&[14, 6, 9, 7, 13, 8, 3, 13, 15, 5, 2, 4, 1, 3, 10, 3])
}

/// A literal-only block in which byte value `i` occurs `counts[i]` times,
/// coded with zlib-style lengths and a two-symbol distance code.
pub(crate) fn literal_count_test_block(counts: &[usize]) -> ParsedBlock {
    let plain: Vec<u8> = counts
        .iter()
        .enumerate()
        .flat_map(|(symbol, &count)| std::iter::repeat(symbol as u8).take(count))
        .collect();
    let tokens: Vec<Token> = plain.iter().copied().map(Token::Literal).collect();
    let (literal_frequencies, distance_frequencies) = count_frequencies(&tokens);
    let literal_lengths = make_lengths(&literal_frequencies, 15, 0);
    let dynamic = plan_for_explicit_lengths(&tokens, &literal_lengths, &[1, 1], true).unwrap();
    ParsedBlock {
        tokens: tokens.into(),
        plain: plain.into(),
        literal_frequencies,
        distance_frequencies,
        original_literal_lengths: None,
        original_distance_lengths: None,
        original_dynamic: Some(dynamic),
        original: None,
        source_splits: Vec::new(),
        source_type: SourceBlockType::Dynamic,
    }
}

/// A completed Default parent block. The exact code-length code and RLE
/// search saves three bits more than a full header search on these data trees.
pub(crate) fn header_tree_test_block() -> ParsedBlock {
    let raw = [
        0xbd, 0xca, 0x1d, 0x17, 0x80, 0x60, 0x10, 0x44, 0xe1, 0xa1, 0x8d, 0x33, 0x0f, 0xbc, 0xca,
        0x3c, 0xf3, 0xfc, 0xa5, 0xe1, 0x6c, 0xcd, 0x33, 0xef, 0xdf, 0x36, 0x7d, 0xef, 0x09, 0xab,
        0xba, 0x78, 0xcf, 0x83, 0x41, 0x75, 0x8a, 0xaa, 0x50, 0x88, 0x03, 0x50, 0xff, 0x88, 0x5c,
        0x8d, 0xea, 0x10, 0x71, 0xfc, 0x28, 0x5a, 0xd5, 0xa8, 0x43, 0xc4, 0xf1, 0x4c, 0x94, 0x0d,
        0x93, 0x45, 0x81, 0x86, 0x96, 0x2e, 0xc2, 0xb0, 0x0a, 0x28, 0xf7, 0xde, 0x89, 0x4d, 0x1c,
        0xc3, 0x12, 0x83, 0x40, 0x66, 0xc9, 0x18, 0x84, 0x3b, 0x49, 0x02, 0x00, 0xe2, 0xb8, 0x29,
        0x26,
    ];
    parse_stream(&raw, 4096).unwrap().blocks.remove(0)
}

/// A generated literal-only parent at a local optimum for fully repriced
/// pair swaps. Rotating lengths at positions 4, 13 and 18 saves one bit.
pub(crate) fn rotation_test_block(distance: &[u8]) -> ParsedBlock {
    use crate::deflate::bitstream::BitWriter;
    use crate::deflate::block::emit_block;
    use crate::deflate::model::{PlannedBlock, Representation};

    let counts = [
        4, 13, 12, 6, 2, 10, 9, 7, 8, 9, 20, 16, 2, 3, 19, 1, 10, 20, 6, 14, 19, 17, 18, 8,
    ];
    let plain: Vec<u8> = counts
        .iter()
        .enumerate()
        .flat_map(|(symbol, &count)| std::iter::repeat(symbol as u8).take(count))
        .collect();
    let tokens: Vec<Token> = plain.iter().copied().map(Token::Literal).collect();
    let mut lengths = [0; 257];
    lengths[..24].copy_from_slice(&[
        6, 4, 4, 5, 7, 5, 5, 5, 5, 5, 4, 4, 7, 6, 4, 7, 4, 4, 5, 4, 4, 4, 4, 5,
    ]);
    lengths[256] = 7;
    let dynamic = plan_for_explicit_lengths(&tokens, &lengths, distance, true).unwrap();
    let plan = PlannedBlock {
        tokens: tokens.into(),
        plain: plain.into(),
        bits: dynamic.bits,
        representation: Representation::Dynamic(dynamic),
        source_type: SourceBlockType::Dynamic,
    };
    let mut writer = BitWriter::default();
    emit_block(&mut writer, &[], &plan, true).unwrap();
    parse_stream(&writer.into_bytes(), 4096)
        .unwrap()
        .blocks
        .remove(0)
}

/// A pair-swap local optimum found by a deterministic synthetic frequency
/// search. One swap in each alphabet, made together, spends eight payload bits
/// to save ten header bits. A stored prefix supplies the match history.
pub(crate) fn coupled_swap_test_stream() -> Vec<u8> {
    use super::plan_header_tree;
    use crate::deflate::bitstream::BitWriter;
    use crate::deflate::block::emit_block;
    use crate::deflate::budget::WorkBudget;
    use crate::deflate::model::{
        canonical_length_encoding, PlannedBlock, Representation, DISTANCE_BASE,
    };
    use crate::deflate::stop::SearchStop;

    let counts = [
        8, 17, 16, 20, 12, 12, 20, 1, 1, 18, 11, 1, 9, 16, 10, 2, 15, 3, 6, 7, 2, 11, 19, 11,
    ];
    let matches = [
        13, 9, 7, 6, 12, 5, 6, 6, 9, 13, 12, 5, 9, 9, 12, 10, 12, 12, 6, 14, 14, 12, 11, 5,
    ];
    let prefix = PlannedBlock {
        tokens: Vec::new().into(),
        plain: vec![0; 4096].into(),
        representation: Representation::Stored,
        bits: 0,
        source_type: SourceBlockType::Stored,
    };
    let mut plain = prefix.plain.to_vec();
    let mut tokens = Vec::new();
    for (symbol, count) in counts.into_iter().enumerate() {
        for _ in 0..count {
            tokens.push(Token::Literal(symbol as u8));
            plain.push(symbol as u8);
        }
    }
    for (symbol, count) in matches.into_iter().enumerate() {
        let distance = DISTANCE_BASE[symbol];
        let length = 3 + ((symbol + 20) % 24) as u16;
        let (length_symbol, _, _) = canonical_length_encoding(length).unwrap();
        for _ in 0..count {
            tokens.push(Token::Match {
                length,
                distance,
                length_symbol,
                distance_symbol: symbol as u8,
            });
            for _ in 0..length {
                plain.push(plain[plain.len() - usize::from(distance)]);
            }
        }
    }
    let mut literal = [0; 271];
    literal[..24].copy_from_slice(&[
        6, 5, 5, 5, 5, 5, 5, 9, 9, 5, 5, 9, 6, 5, 5, 8, 5, 7, 6, 6, 8, 5, 5, 5,
    ]);
    literal[256..].copy_from_slice(&[9, 5, 7, 6, 6, 6, 5, 5, 6, 5, 4, 4, 5, 4, 4]);
    let distance = [
        4, 5, 5, 6, 4, 6, 5, 5, 5, 4, 4, 6, 5, 5, 4, 5, 4, 4, 5, 4, 4, 4, 5, 6,
    ];
    let dynamic = plan_for_explicit_lengths(&tokens, &literal, &distance, true).unwrap();
    let mut plan = PlannedBlock {
        tokens: tokens.into(),
        plain: plain[4096..].to_vec().into(),
        bits: dynamic.bits,
        representation: Representation::Dynamic(dynamic),
        source_type: SourceBlockType::Dynamic,
    };
    let emit = |plan: &PlannedBlock| {
        let mut writer = BitWriter::default();
        emit_block(&mut writer, &[], &prefix, false).unwrap();
        emit_block(&mut writer, &[], plan, true).unwrap();
        writer.into_bytes()
    };
    let raw = emit(&plan);
    let parsed = parse_stream(&raw, 16384).unwrap();
    if let Some(tree) = plan_header_tree(
        &parsed.blocks[1],
        true,
        &mut WorkBudget::header_tree(),
        &mut SearchStop::never(),
    ) {
        plan.bits = tree.bits;
        plan.representation = Representation::Dynamic(tree);
    }
    emit(&plan)
}

/// A generated stream (276 bytes decoded) whose tree and token changes win
/// only together.
pub(crate) fn header_response_test_stream() -> Vec<u8> {
    vec![
        0x65, 0x85, 0x01, 0x12, 0xc0, 0x30, 0x04, 0x04, 0x25, 0xe0, 0xff, 0x3f, 0x6e, 0x2b, 0x1d,
        0xe1, 0x9c, 0xb5, 0x4b, 0x6b, 0xb3, 0xa8, 0xb9, 0x14, 0xc6, 0x3e, 0x4e, 0x91, 0xf7, 0xb9,
        0x67, 0x0b, 0x2e, 0x30, 0x57, 0xc7, 0x0e, 0x51, 0x6a, 0x1c, 0x81, 0xb2, 0xf9, 0x71, 0x7e,
        0x44, 0x1a, 0x5d, 0x97, 0x9a, 0xbb, 0xd6, 0xdf, 0xc6, 0x0f,
    ]
}

/// A stream generated from a deterministic token and byte construction
/// (seed 138), then settled under the fixed-support header response. It
/// contains no corpus bytes.
pub(crate) fn length_exchange_test_stream() -> Vec<u8> {
    vec![
        141, 133, 65, 18, 0, 32, 8, 2, 77, 35, 255, 255, 227, 26, 188, 53, 102, 2, 236, 202, 80,
        155, 88, 174, 6, 164, 230, 218, 172, 30, 61, 117, 52, 90, 99, 72, 228, 178, 60, 249, 15,
        69, 100, 223,
    ]
}

/// A completed Max endpoint recorded for a PngSuite image (`s34n3p04`): one
/// dynamic block that R4 cannot improve under its code-length code, but R21
/// can under proposed ones.
pub(crate) fn code_length_proposal_test_stream() -> Vec<u8> {
    vec![
        0x95, 0xce, 0xb1, 0x0d, 0x00, 0x10, 0x14, 0x04, 0xd0, 0x2b, 0x90, 0xd8, 0x42, 0xa3, 0xd7,
        0x1a, 0xcb, 0x06, 0x7a, 0x4b, 0xa8, 0x4c, 0x62, 0x30, 0x42, 0x21, 0xf9, 0x3f, 0x00, 0xe0,
        0x09, 0x07, 0x00, 0x80, 0x90, 0x8a, 0xb7, 0x75, 0x8e, 0xe0, 0xd2, 0x47, 0x08, 0x22, 0x0e,
        0x95, 0x08, 0x24, 0x91, 0x0c, 0x4b, 0x04, 0x00, 0x15, 0xfe, 0xb2, 0x37, 0x2c, 0xdd, 0xfe,
        0x0b, 0xb8, 0x28, 0xfa, 0x72, 0x04, 0x20, 0x6e, 0x3f, 0x5c, 0xeb, 0x47, 0xc1, 0x5d, 0x32,
        0x17, 0x4d, 0x05, 0x5c, 0x68, 0x56, 0xe4, 0xa2, 0xa8, 0x40, 0x79, 0x10, 0x29, 0x0f, 0x32,
        0xca, 0x59, 0x12, 0xbb, 0xb5, 0x91, 0x06,
    ]
}

/// A completed Max endpoint recorded for a PngSuite image (`s38n3p04`): one
/// dynamic block, 96 bytes, at a fixed point of R1–R21, that R22 improves by
/// restoring source matches under proposed codes.
pub(crate) fn restoration_proposal_test_stream() -> Vec<u8> {
    vec![
        0xcd, 0xce, 0x11, 0x02, 0x80, 0x00, 0x0c, 0x46, 0xe1, 0x07, 0x95, 0xe4, 0x9e, 0xcc, 0xd3,
        0xdd, 0xaa, 0x89, 0xe7, 0x73, 0x8f, 0x3a, 0xc9, 0x0e, 0x96, 0xd6, 0x36, 0x4a, 0x0a, 0xf7,
        0xc1, 0xfe, 0x07, 0x00, 0xe6, 0xa7, 0x4a, 0x98, 0x9f, 0x2a, 0x61, 0x4e, 0x67, 0x7e, 0x2a,
        0x43, 0xb1, 0x95, 0x28, 0xc6, 0x58, 0xec, 0x40, 0x8a, 0x01, 0xd5, 0xba, 0x0d, 0x5d, 0x9a,
        0x16, 0x79, 0x6b, 0x74, 0x36, 0xd5, 0x8d, 0x1d, 0x28, 0x2d, 0x5d, 0xf3, 0xfd, 0xfa, 0xce,
        0x80, 0x6c, 0x2b, 0x30, 0x27, 0x63, 0x8c, 0x8d, 0x6c, 0x12, 0xf6, 0xda, 0x9a, 0x7f, 0xdd,
        0xee, 0x9f, 0x5a, 0x14, 0xf0, 0x0b,
    ]
}

pub(super) fn best_dynamic_plan(
    tokens: &[Token],
    literal_frequencies: &[u32; 286],
    distance_frequencies: &[u32; 30],
    original: Option<&DynamicPlan>,
    strict: bool,
    exhaustive: bool,
    stop: &mut SearchStop<'_>,
) -> Option<DynamicPlan> {
    best_dynamic_plan_cached(
        tokens,
        literal_frequencies,
        distance_frequencies,
        token_extra_bits(tokens),
        original,
        strict,
        exhaustive,
        stop,
        &mut HeaderPlanCache::new(),
    )
}
