// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

use super::super::{plan_remembering_empty_searches, TerminalSearchMemo};
use super::*;
use crate::deflate::bitstream::BitWriter;
use crate::deflate::block::emit_block;
use crate::deflate::header::test_support::restoration_proposal_test_stream;
use crate::deflate::model::Token;
use crate::deflate::parse::parse_stream;
use crate::deflate::restore::{certificates, plan_original_match_restoration};

fn fixture() -> (Vec<ParsedBlock>, ParsedBlock, RestorationInput) {
    let png = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/png/PngSuite/s38n3p04.png"
    ))
    .unwrap();
    let source = crate::deflate::optimize::test_support::png_raw_deflate(&png);
    let source = parse_stream(&source, 1 << 20).unwrap().blocks;
    let mut parent = parse_stream(&restoration_proposal_test_stream(), 1 << 20)
        .unwrap()
        .blocks;
    assert_eq!(parent.len(), 1);
    let input = RestorationInput {
        certificates: certificates(&source, &mut SearchStop::never()).unwrap(),
        offset: 0,
    };
    (source, parent.remove(0), input)
}

fn max() -> Options {
    Options {
        exhaustive: true,
        ..Options::default()
    }
}

#[test]
fn restoration_proposals_improve_a_completed_max_parent_that_r1_and_r21_cannot() {
    let (source, block, input) = fixture();
    let never = || SearchStop::never();
    assert_eq!(block.original.unwrap().len, 765);
    // R1 under the block's own codes, and R21 under proposed code-length
    // codes, find nothing.
    assert!(plan_original_match_restoration(
        &source,
        std::slice::from_ref(&block),
        true,
        &mut never()
    )
    .is_none());
    let mut lent = TerminalSearchBudget::for_blocks(std::slice::from_ref(&block));
    assert!(TerminalHeaderSearch::CodeLengthProposals
        .plan(&block, 0, &max(), &mut lent, &mut never())
        .is_none());

    let mut budget = JointBudget::restoration_proposals();
    let plan =
        plan_restoration_proposals(&block, 0, &max(), &input, &mut budget, &mut never()).unwrap();
    assert!(plan.bits < 765, "{}", plan.bits);
    let Representation::Dynamic(dynamic) = &plan.representation else {
        panic!("a dynamic plan");
    };
    assert!(dynamic.has_strictly_compatible_huffman_codes());

    // It turns source-certified literals back into matches.
    let mut literal_at = Vec::new();
    for token in block.tokens.iter() {
        let literal = matches!(token, Token::Literal(_));
        literal_at.extend(std::iter::repeat(literal).take(token.decoded_len()));
    }
    let mut at = 0;
    let mut restored = 0;
    for token in plan.tokens.iter() {
        let n = token.decoded_len();
        if matches!(token, Token::Match { .. }) {
            restored += literal_at[at..at + n].iter().filter(|&&l| l).count();
        }
        at += n;
    }
    assert!(restored > 0);

    // It emits in exactly its bits, decodes to the same bytes, and every
    // match lies inside a source match interval at its distance.
    let mut writer = BitWriter::default();
    emit_block(&mut writer, &[], &plan, true).unwrap();
    let improved = parse_stream(&writer.into_bytes(), 1 << 20)
        .unwrap()
        .blocks
        .remove(0);
    assert_eq!(improved.original.unwrap().len, plan.bits);
    assert_eq!(improved.plain, block.plain);
    let mut offset = 0;
    for token in improved.tokens.iter() {
        if let Token::Match {
            length, distance, ..
        } = *token
        {
            let end = offset + usize::from(length);
            assert!(input
                .certificates
                .iter()
                .any(|c| c.start <= offset && end <= c.end && distance_of(c) == distance));
        }
        offset += token.decoded_len();
    }

    // The same search with too little work, or after a stop, finds nothing
    // and leaves the allowance empty.
    let mut small = JointBudget::lent(1 << 20);
    assert!(
        plan_restoration_proposals(&block, 0, &max(), &input, &mut small, &mut never()).is_none()
    );
    assert_eq!(small.work_left(), 0);
}

fn distance_of(certificate: &crate::deflate::restore::Certificate) -> u16 {
    match certificate.seed {
        Token::Match { distance, .. } => distance,
        Token::Literal(_) => unreachable!(),
    }
}

#[test]
fn restoration_wins_are_answered_from_the_memo_with_the_same_plan_and_charge() {
    let (_, block, input) = fixture();
    let memo = TerminalSearchMemo::default();
    let run = || {
        let mut budget = TerminalSearchBudget::for_blocks(std::slice::from_ref(&block));
        budget.restoration = Some(RestorationInput {
            certificates: input.certificates.clone(),
            offset: 0,
        });
        let plans = plan_remembering_empty_searches(
            TerminalHeaderSearch::RestorationProposals,
            &block,
            0,
            &max(),
            &mut budget,
            Some(&memo),
            &mut SearchStop::never(),
        );
        (
            plans.map(|plans| (plans.len(), plans[0].bits, plans[0].tokens.clone())),
            budget.restorations.work_left(),
        )
    };
    let first = run();
    assert!(first
        .0
        .as_ref()
        .is_some_and(|(n, bits, _)| *n == 1 && *bits < 765));
    assert_eq!(memo.found_len(), 1);
    assert_eq!(run(), first);
    assert_eq!(memo.found_len(), 1);
}
