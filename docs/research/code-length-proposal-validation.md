<!-- SPDX-License-Identifier: MIT -->

# Code-length code proposals

28 November 2026. Baseline: `6a14857`, with R6–R11 and their search memo.
**Accepted and implemented in Max only** as
[R21](../routes-and-methods.md#code-length-code-proposals-r21), whose entry
gives the current method, gates and budgets.

## Origin

Proposal 4 of [novel Deflate formulations](novel-deflate-formulations.md)
synthesizes short headers first. R10 and R11 are bounded instances of it, so
the question was whether wider header-first moves still find bytes once Max has
finished. The test set was Max's own outputs of the 365 raw validation streams
(`--raw --max -t 60`). The 296 that finished in under 55 seconds at four jobs
have 147 dynamic blocks within R10's class (at most 4,096 decoded bytes and
1,024 tokens) with at least one match. None of the ten header methods R1b, R2,
R3, R4, R7–R11 and R20, each with its production budget, improves any of them.

An exploratory oracle proposed code lengths from declared move families,
re-spelled every match under them with R10's response DP, and priced each block
with the full header search:

| Moves | Blocks improved | Bits |
| --- | ---: | ---: |
| Every swap of two unequal lengths (R10 without its filters) | 0 | 0 |
| Splits, merges, code moves to uncoded symbols, and pairs of the best 32 | 24 | 46 |
| R4 under the parent's code-length code with one length removed | 6 | 26 |

The move wins came in two kinds. In 16 blocks (33 bits) the tokens stayed the
same and the data lengths changed together with the code-length code; 13 of
them gave up a code length entirely, so the code-length code lost a codeword
and HCLEN could shrink. In 8 blocks (13 bits) the matches were re-spelled. R4
never credits giving up a length, because it prices every candidate under the
parent's code-length code; R7 cannot give one up, because it holds the data
lengths. Neither alone wins.

R4 under the parent's code minus a length misses most of the first kind: the
saving comes from the shorter codewords of a code-length code rebuilt without
that length, and R4's target, priced under the old codewords, prunes those
plans. Rebuilding the code-length code instead changed the picture.

## R4 under rebuilt code-length codes

On all 251 dynamic blocks of the 296 finished streams, R4 ran under codes
rebuilt from the parent's run-length counts: the variant-0 Huffman code (at
most 7 bits) of the counts with one length's count removed ("remove"), moved to
the next shorter or longer length ("move"), or with two lengths' counts removed
("pairs"). "Refined" runs R4 again under the code-length code of the plan it
found while that improves:

| Proposals | Blocks improved | Bits |
| --- | ---: | ---: |
| Remove | 54 | 216 |
| Move | 79 | 371 |
| Pairs | 16 | 97 |
| Remove and move | 80 | 374 |
| Remove and move, refined | 81 | 408 |
| All three, refined | 82 | 421 |

Each of the 82 winning blocks, written into its stream with every other block
copied, decodes under zlib to the input's bytes at exactly the predicted size:
421 bits and 47 bytes over 35 streams.

Proposing again from each improved block's own run-length counts, round after
round, as R12 would after a win, raised remove-and-move to 81 blocks and 485
bits. Pairs then added 7 bits for 76% more R4 calls, so R21 proposes no pairs
and repeats rounds itself.

## Why it helps

R4 is exact for one code-length code, the parent's, and R7 is exact for one set
of data lengths. A data length that only another code-length code makes cheap
is a cost R4 never sees, and a code-length code that pays only once the data
lengths use it is one R7 never meets. R21 alternates the two: R4 under a
proposed code, the full header planner on the lengths it finds (which picks the
best code-length code for them), then R4 again under that code. Each step
prices exactly, and each accepted plan is strictly smaller.

The regression fixture is the completed Max endpoint for PngSuite's
`s34n3p04`, one dynamic block of 612 decoded bytes. All ten header methods
leave it at 772 bits. R21's first round moves one length's count to a neighbor
and finds 770 bits; two more rounds, each proposing from the previous round's
counts, reach 755 bits, and the stream falls from 97 to 95 bytes.

## The start bar

A proposal only approximates the code its plan will need, so R4's first plan
under it can cost more than the parent and still refine below it. The bar for
that first plan decides how many proposals start a refinement. On the same 251
blocks, with rounds and the solved-code record below:

| First plan below | Blocks improved | Bits | R4 work units |
| --- | ---: | ---: | ---: |
| The parent's bits | 83 | 490 | 1.42 × 10^10 |
| Parent + a quarter of its header | 114 | 821 | 2.79 × 10^10 |
| Parent + half its header | 115 | 828 | 3.38 × 10^10 |
| Parent + its header | 115 | 828 | 4.11 × 10^10 |
| Any | 115 | 828 | 5.94 × 10^10 |

Holding later rounds' first plans to the current incumbent instead of the
parent found 461 bits. R21 uses the parent's bits plus its header, so a start
may cost up to twice the parent's header; half a header reached the same bits
here, but with no margin.

## Repeated codes

Different proposals, and the refinements of different starts, often reach the
same code-length code: at the one-header bar, 4,586 of 11,819 R4 calls (39%)
repeated a code already solved for the same block. A code that found a plan
finds the same plan again, whose refinements were already tried, and one that
found nothing below a bar finds nothing below a lower one. R21 therefore solves
a code again only after it found nothing and the new bar is higher. That cut
the calls to 7,360 and the work by 32%, and every block ended with the same
bits.

## Re-spelled moves, not implemented

The second kind of move win needs the matches re-spelled. The oracle's code
moves and merges of used length and distance codes, filtered exactly as R11
filters its pairs (a payload lower bound, then the header alone at two spans,
then the response DP in bound order), improve 8 of the 147 blocks by 11 bits,
but only 4 blocks by 6 bits beyond R21. The bound prunes little: the median
block needed 4,316 header prices, about 82 ms per block. That is not worth its
time against R21.

## Outside R10's class

R21 needs no response DP, so it is not limited to R10's small blocks. Of the
251 blocks, the 159 within R10's class gave 78 wins and 602 bits, and the 92
larger ones 37 wins and 226 bits. R21 takes R6–R11's size class: candidates of
at most 1 MiB and 128 blocks.

## Measured

Against `6a14857`, both built for distribution with
`utils/build-distribution.sh`:

| Check | Result |
| --- | --- |
| Default, 1,476 inputs | Identical; instructions +0.11%, within the 0.14% between two runs of one build |
| Max, 836 deft4j rows that complete (`--max -t 60`) | 155 smaller by 185 bytes, none larger, none larger than Default; instructions +14.8%, user CPU +15% and +39% in two runs |
| Max at 10 s, the method audit's 40 files | 14 smaller by 49 bytes, 1 larger by 1 byte; net −48 bytes |

HEAD reproduced the memo build's earlier completing-Max run on all 836 rows,
so the baseline is the one the memo was checked against. Two HEAD runs took
2,910 and 2,950 seconds of user CPU, and two R21 runs 4,038 and 3,362: R21's
heavy, memory-bound searches make its CPU time vary with the host far more
than its instructions, which matched to 0.07%. The largest savings
were 3 bytes, on four PngSuite images. At 10 seconds most of the new sizes
match no earlier run of either build (`sample_52-fs8.png` went from 10,014
bytes in every earlier run to 10,003). The one larger file,
`ODF_textdocument_48x48.png` (2,058 to 2,059 bytes), gave 2,059 and 2,058 bytes
with HEAD and 2,060 and 2,058 with R21 in two more paired runs: host timing.

The cost is R4's search itself. On `146-Moltres-1.png`, which saved nothing,
R21 ran on 7 blocks across Max's candidates and made 225 R4 searches, taking
1.68 of 6.3 seconds of user CPU; allocating and filling R4's tables took 26
ms of that. Nearly every search passes R4's root bound at the one-header bar.
The search is memory-bound, so user CPU grows faster than instructions. Cheaper
settings trade bits for work in proportion, on the 251 isolated blocks:

| Proposals and first-plan bar | Bits | R4 work units |
| --- | ---: | ---: |
| Remove and move, parent + its header (implemented) | 828 | 4.11 × 10^10 |
| Remove and move, parent + half its header | 828 | 3.38 × 10^10 |
| Move only, parent + half its header | 819 | 2.75 × 10^10 |
| Move only, parent + a quarter of its header | 812 | 2.26 × 10^10 |
| Move only, the parent's bits | 488 | 1.11 × 10^10 |
| Remove only, parent + its header | 414 | 1.28 × 10^10 |

**Half a header, moves only: measured, not adopted.** End to end, against
the implemented setting, both built for distribution:

| Check | Result |
| --- | --- |
| Max, 836 completing deft4j rows | Same bytes on every row; instructions +9.2% over `6a14857` instead of +14.8% |
| Max at 10 s, the method audit's 40 files, rotated with HEAD | 4 bytes smaller on one file, the rest equal |
| DeflOpt benchmark's 957 Max rows at their own allowances (10–14 s), alternating, two files at a time | 72 smaller by 313 bytes, 24 larger by 605; net 292 bytes larger |

On the DeflOpt rows the variant won on outputs under 20 KB (net −122 bytes)
and lost on the 81 over 100 KB (net +369 bytes), much of it on three PNGs of
0.5–0.85 MB (+83 to +181 bytes each). Since it is not smaller overall even at the shorter
allowance, R21 keeps the one-header bar and both proposal kinds.

Run two at a time, both settings ended larger than HEAD's own 28 November
benchmark on outputs over 100 KB (by about 2,300 and 2,600 bytes) and smaller
on those under 20 KB. That benchmark ran one file at a time, so each large,
multithreaded Max run had about twice the cores before its deadline.

**Large files under a deadline.** HEAD and R21, alternating, two files at a
time, on the 194 DeflOpt Max rows whose HEAD output is at least 20 KB, at their
own allowances: R21 made 25 smaller by 163 bytes and 31 larger by 470, net 307
bytes larger (81 rows over 100 KB: +33 bytes; 113 rows of 20–100 KB: +274).
HEAD itself ended 3,018 bytes larger there than in its one-at-a-time benchmark,
so the earlier deficit came from running two at a time. Host timing is large on
these rows: R21's two runs differed by 676 bytes in total. One loss
reproduces: `interlaced_palette_8_should_be_grayscale_8.png` (90 KB, 12 blocks)
ends 228 bytes larger in three paired reruns and 168 larger run alone, because
one R21 search of its stream took 1.28 seconds of the 10 and found nothing,
time HEAD spent finishing a better candidate. Without that row, the 193 others
are 79 bytes larger, within host timing.

**Test fixture.** R21 now finds in Max's first pass the saving that the
repeated-pass test (M15) needed a second pass for, so that test uses a new
generated zlib stream on which a second pass still saves a byte.

## Size

`__text` grows by 3,820 bytes: 2,704 for the proposal loop, 476 for the
solved-code record, 536 for the shared R4 wrapper, the rest in the terminal
dispatch. `6a14857` had left 739 bytes before the next 16 KiB page, so the
distribution executable grows by one page, from 1,040,944 to 1,057,360 bytes,
past 1 MiB.
