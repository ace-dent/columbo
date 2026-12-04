// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::*;
use crate::deflate::block::plan_block;
use crate::deflate::model::{
    alignment_after, count_frequencies, ParsedBlock, Representation, SourceBlockType, Token,
};
use crate::deflate::stop::SearchStop;
use crate::Options;

fn literal_block(bytes: &[u8], source_type: SourceBlockType) -> ParsedBlock {
    let tokens: Vec<Token> = bytes.iter().copied().map(Token::Literal).collect();
    let (literal_frequencies, distance_frequencies) = count_frequencies(&tokens);
    ParsedBlock {
        tokens: tokens.into(),
        plain: bytes.to_vec().into(),
        literal_frequencies,
        distance_frequencies,
        original_literal_lengths: None,
        original_distance_lengths: None,
        original_dynamic: None,
        original: None,
        source_splits: Vec::new(),
        source_type,
    }
}

#[test]
fn runs_emit_the_bytes_the_in_order_emit_does() {
    let text = b"the cat sat on the mat; the cat sat on the hat; ".repeat(6);
    let distinct: Vec<u8> = (0..=255).collect();
    let blocks = [
        literal_block(&text, SourceBlockType::Dynamic),
        literal_block(b"ab", SourceBlockType::Fixed),
        literal_block(&distinct, SourceBlockType::Stored),
        literal_block(b"xyz", SourceBlockType::Fixed),
        literal_block(&text[..50], SourceBlockType::Dynamic),
    ];
    let options = Options::default();
    let mut alignment = 0;
    let plans: Vec<PlannedBlock> = blocks
        .iter()
        .map(|block| {
            let plan = plan_block(block, alignment, &options, &mut SearchStop::never());
            alignment = alignment_after(alignment, plan.bits);
            plan
        })
        .collect();
    assert!(
        plans
            .iter()
            .any(|plan| matches!(plan.representation, Representation::Stored)),
        "a stored block pads to a byte from its run's offset"
    );
    assert!(plans.iter().any(|plan| plan.bits % 8 != 0));
    let expected = super::super::emit_plans_in_order(&[], &plans).unwrap();

    for runs in [
        vec![0..1, 1..5],
        vec![0..2, 2..3, 3..5],
        vec![0..1, 1..2, 2..3, 3..4, 4..5],
    ] {
        assert_eq!(
            emit_runs(&[], &plans, &runs),
            Some(expected.clone()),
            "runs {runs:?}"
        );
    }
}

#[test]
fn a_plan_whose_bits_disagree_fails_the_runs() {
    let options = Options::default();
    let first = plan_block(
        &literal_block(b"abcdef", SourceBlockType::Fixed),
        0,
        &options,
        &mut SearchStop::never(),
    );
    let mut second = plan_block(
        &literal_block(b"ghijkl", SourceBlockType::Fixed),
        alignment_after(0, first.bits),
        &options,
        &mut SearchStop::never(),
    );
    second.bits += 1;
    assert_eq!(emit_runs(&[], &[first, second], &[0..1, 1..2]), None);
}
