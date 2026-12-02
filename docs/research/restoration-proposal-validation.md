<!-- SPDX-License-Identifier: MIT -->

# Proposed-code restoration

2 December 2026. Baseline: `77a5de6`. **Accepted and implemented in Max only**
as [R22](../routes-and-methods.md#proposed-code-restoration-r22), whose entry
gives the current method, gates and budgets.

## Origin

Proposal 1 of [novel Deflate formulations](novel-deflate-formulations.md) keeps
the source's match certificates so later search can restore them; R1 does so
under a block's codes as they stand. Proposal 2 asks how a spelling's cost
responds to other codes. Together they ask whether a restoration that pays
only under different codes is missed: R1 holds the codes, and R2–R21 hold the
tokens. Earlier evidence pointed this way: under fixed codes, source matches
cheaper than the output tokens totalled 299 bits on 16 Default outputs of
20–300 KB, and 134 rare literals lay wholly inside source certificates in 25
of 518 Default PNG outputs, a saving a scan cannot price
([rejected and deferred experiments](future-deflate-methods.md#size-and-search)).

## Oracle

The test set was Max's own outputs of the 365 raw validation streams, made with
HEAD's distribution build (`--raw --max -t 60`, four jobs): 304 finished in
under 55 seconds. Their Huffman blocks with a strictly compatible dynamic
parent, at most 16,384 tokens and at least one eligible interval number 243, in
227 streams. Finishing each parent with 15 per-block terminal searches (R1b–R5,
R7–R11, R13, R14, R17, R20 and R21, each with a fresh allowance, repeated until
none improves) found 7 bits on one block, so the parents are fixed points.

Per block, proposals priced each symbol:

| Group | Prices |
| --- | --- |
| Control | the parent's code lengths |
| Natural | the planner's tree for the parent's own tokens |
| Evacuate | the parent's, with one literal that lies wholly inside certificates (at most 32 times) banned |
| Add | the parent's, with one uncoded length or distance symbol that an interval could use at its alphabet's longest length, or one longer |
| Relax | the parent's, with every such symbol one longer |

Each proposal re-spelled every interval with R1's search under its prices,
planned the tokens with Max's planner, and re-spelled under the planned code
lengths while the planned bits fell. The two best distinct plans per group were
finished like the parents, and a win had to beat the parent's own finish.

| Result | Blocks | Bits |
| --- | ---: | ---: |
| All groups | 43 | 285 |
| Add and relax | 41 | 271 |
| Control and natural | 10 | 37 |
| Only add and relax | 33 | 243 |

All 94 witness streams decode under zlib to the source's bytes; 25 streams end
smaller by 33 bytes in all. 28 wins (218 bits) turn literals back into matches,
and 15 (67 bits) re-spell matches with a newly coded length or distance symbol.
No evacuation was feasible, and no block of more than 1,024 tokens (38 of them)
improved. The largest, `cdhn2c08`, restores 257 literals for 34 bits.

## What the wins need

No candidate beat its parent straight from the planner: each started 2–83 bits
above it (median 36), and header methods made every win, R4 on 37 of 41 and
R21 on 35, then R2 on 11, R5 on 9 and R7 on 5. Finishing with R2–R5 alone
found 12 blocks and 67 bits. Ranking each block's candidates by their R2–R5
finish and finishing only the best fully kept 41 blocks and 259 bits, so R22
fits every candidate with R1b–R5 and finishes only the best with R7 and R21.

Re-spelling and planning took 4.7 seconds over all 243 blocks (566 plans,
median one per block, since most proposals reach the same tokens); the header
methods took the rest.

## Implementation and cost

R22 makes the add and relax proposals, plans and refines each, fits every
distinct candidate with R1b–R5, and tries R7 and then R21 once on the best.
On the 304 settled streams, isolated, it found 195 bits on 30 blocks with R21
given up to R22's whole allowance, in 25 seconds over all blocks. The bits
depend on how much work R21 may spend inside it:

| R21's work inside R22 | Bits | Seconds |
| --- | ---: | ---: |
| Up to R22's allowance | 195 | 25.2 |
| At most 2^28 | 195 | 22.0 |
| At most 2^27 | 181 | 15.9 |
| At most 2^26 | 123 | 11.0 |
| At most 2^24 | 111 | 7.0 |
| Bar at the parent's bits instead of the candidate's | 180 | 20.1 |

These ran R7 and R21 in passes until one kept nothing. Running them once
each found 193 bits uncapped in 22.8 seconds, and 179 at 2^27 in 15.4, the
setting implemented.

End to end, the first version, with R7 and R21 repeated until a pass kept
nothing and R21 uncapped, cost 16.4% more instructions on the 836 completing
deft4j rows for 19 bytes on 18 rows. On the 40 rows where it cost most without
changing the output, 90% of its time went to R7 and R21, and a quarter of all of
it to searches that repeated an identical earlier one, and 79 of the 251
searches won on candidates although every file ended as `77a5de6` left it. R22
therefore keeps the plans it finds in the stream's memo as well as the searches
that found nothing, answering a repeat with the same plan and charge, caps each
R4 and R21 search inside it at 2^27, R4's allowance for a whole pass, and runs
R7 and R21 once.

## Measured

Against `77a5de6`, both built for distribution:

| Check | First version | Implemented |
| --- | --- | --- |
| Default, 1,476 inputs | Identical; instructions +0.19% | Identical; instructions +0.00% and +0.01% in two runs |
| Max, 836 completing deft4j rows | 18 smaller by 19 bytes, none larger; instructions +16.4% | 15 smaller by 16 bytes, none larger or above Default; instructions +8.5% and +8.6%, user CPU +1% and +5% |
| Max, 160 random DeflOpt rows at their allowances, rotated, two at a time | 4 smaller by 8 bytes, 4 larger by 6 | 7 smaller by 78 bytes, 5 larger by 110 |

The 160 rows are within host timing: two runs of `77a5de6` on them differed by
343 bytes. The four rows the implementation left more than a byte larger
(`test-convertir-truecoloralpha-trns.png` +4, `Gingerman.png` +69,
`black817-480x360-3.5.png` +28, `globe-scene-fish-bowl-pngcrush.png` +8), rerun
alone at 10 and 20 seconds, gave sizes `77a5de6` also gave.

The relaxed-mode test fixture (`LITERAL_CLIFF_RAW`) changed: in Max, R22
brings strict mode from 494 to 487 bits, level with relaxed mode, which
reached 488 before.

## Size

`__text` grows by 16,188 bytes, most of it in the proposal and refinement
loop, the fitting, R22's arm of the method dispatch, R1's interval search,
which now runs out of line, and the routing of the source's certificates and
memo keys. `77a5de6` had left 611
bytes before the next 16 KiB page, so the distribution executable grows by one
page, from 1,073,872 to 1,090,320 bytes. Keeping proposed prices as code
lengths rather than optional values, listing found plans instead of hashing
them, and routing the certificates through one call saved about 5 KB and a
second page, with byte-identical output on the 836 completing rows.
