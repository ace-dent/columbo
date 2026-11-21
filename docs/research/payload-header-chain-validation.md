<!-- SPDX-License-Identifier: MIT -->

# Payload/header chain: validation

Date: 21 November 2026. Baseline: `05058f8`. Implemented as R20; the
[route catalog](../routes-and-methods.md#payloadheader-chain-r20) describes the
method.

## Why it saves bits

The payload/header tradeoff (R2) swaps the code lengths of two symbols when the
payload grows a little and the header shrinks more. It prices up to 32
proposals per alphabet, each applied alone to the parent, and keeps the
cheapest. The proposals are ranked by tax and by the run transitions a swap
removes, both measured against the parent's lengths, so the winning swap
changes what the next swap would cost. One R2 call therefore stops one swap
short of where a greedy walk would: each further call on its own result finds
another swap until none saves. R20 makes those calls in one, from each winner,
on the candidate every route has finished.

## Origin

[Issue 14](https://github.com/ace-dent/columbo/issues/14) reported that Default
keeps saving bytes when run again on its own output, and asked for a flag to
repeat until a run saves nothing. On 177 corpus files of at most 512 KB
(stratified by fixture folder: 104 PNG, 32 APNG, 15 GZIP, 24 ZIP, 2 zlib), with
the `f921d47` distribution build at the 180-second allowance and each pass a
fresh run on the last output, up to ten passes:

| Pass | Bytes saved | Instructions, relative to pass 1 |
| --- | ---: | ---: |
| 1 | 140,584 | 1.00 |
| 2 | 2,902 | 0.71 |
| 3–10 | 1,264 | 2.56 |

Sixteen files, fifteen of them APNGs, still shrank at pass 10. Attributing each
later pass's meaningful bits to the step that won them:

- Pass 2 is a re-plan: the source-layout search (D4), the boundary slide and
  the smoothed-tree finish win on the blocks the first pass's finish left. On
  `file05-deft4j-t34s.png`, D4 alone saved 940 bytes in 0.1 s.
- From pass 3 on, R2 won 69–100% of each pass's bits on static files and
  93–100% on APNGs. On `sample_32-deft4j-t2s.png`, R2 was the only winner in
  passes 4–10, 4–13 bits each time.
- APNG frames kept changing: in each of passes 3–9, 60–80% of the frames'
  compressed bytes changed, so skipping settled streams in a later pass would
  save little.

A seeded probe of literal-only blocks of 8–31 symbols found an R2 call on R2's
own result winning again on 12 of the first 912 blocks; the unit test's
24-symbol block goes 1,020 → 1,019 → 1,018 → 1,017 bits in three calls.

## Design

- **R20.** On the candidate selected after every route and comparison, after
  R19 in relaxed mode: R2's round on each dynamic block, then, while a round
  wins, another round from the winning lengths with the payload raised by the
  swap's tax. The first round charges R2's 1,024-price budget; later rounds
  charge nothing, since each follows a round that saved at least one bit.
  Kept only if the whole stream is strictly smaller.
- **Max.** Like R19, R20 also runs on Default's complete and slid endpoints, the
  exact Default endpoint and the strict floor, so Max compares with Default's
  finished form and never trails it.
- **R2 unchanged.** The sweep, the closing header fit and the `ApngDefault`
  fit keep R2's single round.

### Rejected: chaining every R2 call

The first prototype made every R2 call chain its swaps. Against the same
baseline, paired, Default:

| Set | Smaller / larger | Bytes saved / lost | CPU |
| --- | --- | ---: | ---: |
| 365 raw streams | 29 / 4 | 74 / 12 | +1.3% |
| 120 APNGs | 103 / 3 | 5,698 / 9 | +4.8% |
| 1,052 PNGs | 75 / 17 | 269 / 20 | +1.0% |

Each growth traced to redirection. On `css-ig-net` raw stream
`c3d878914853c15c` (+9 bytes), the chained R2 in the sweep saved 9 bits more
than R2, but then symbol set removal, the token replay, the compact
payload-tree floor and the closing joint tree/RLE found nothing; the baseline
went through all four and ended 70 bits lower. The three 1-byte raw losses
showed the same pattern in the closing fit (joint tree/RLE) and the finish
(smoothed trees, token replay). As the last step, the chain redirects nothing.

## Measurements

Paired runs alternate the baseline and the candidate per input in four lanes,
with the library built in each crate's release profile (harness in
`work/r2-fixed-point-validation/`). Default at the 180-second allowance:

| Set | Smaller / larger | Bytes saved | CPU |
| --- | --- | ---: | ---: |
| 365 raw streams | 33 / 0 | 101 | +2.3% |
| 1,052 PNGs | 88 / 0 | 326 | +0.0% |
| 120 APNGs | 106 / 0 | 6,149 | +4.9% |
| 202 GZIP, zlib, ZIP and APNG files | 69 / 0 | 2,087 | +2.9% |
| 381 relaxed inputs | 34 / 0 | 118 | +1.3% |

Every candidate output decoded with Python's zlib, gzip and zipfile to its
source's content, PNG CRCs and APNG frames included. Two ZIPs fail with
"unsupported ZIP layout" in both arms.

APNGs gain most because `ApngDefault` runs R2 only once, after R18, on small
frame streams that are all in R2's size class; the same streams carry the
largest relative cost, since each frame's Default work is light. Static PNGs
above 128 KiB are outside R2's class, which is why the PNG set gained little
for no measurable CPU.

## Max

The 25-PNG Max sample at the 60-second allowance, two lanes, every run
deadline-bound: 5 files smaller by 51 bytes and 4 larger by 215 bytes, CPU
+0.05%, and Max no larger than Default on all 25 in both arms. Deadline-bound
Max outputs move between runs, so the four larger files were rerun alone,
twice, alternating the order of the builds:

| File | Paired run | Alone, first | Alone, second |
| --- | ---: | ---: | ---: |
| `floor pattern.png` | +101 | +1 | 0 |
| `floor pattern-deflopt.png` | +9 | −495 | 0 |
| `floor pattern-deft4j-t182s.png` | +26 | 0 | 0 |
| `download_webp__260×280_-deflopt.png` | +79 | 0 | 0 |

Bytes are candidate minus baseline. The baseline alone moved by 802 bytes on
`floor pattern-deflopt.png` across the three runs.

## Repeated passes after the change

The origin sample again, with distribution builds of `05058f8` and of this
change, each pass a fresh run on the last output, up to ten passes. The
baseline reproduced the `f921d47` numbers exactly.

| Measure | `05058f8` | R20 |
| --- | ---: | ---: |
| Saved by one pass | 140,584 | 142,273 |
| Saved by pass 2 | 2,902 | 2,351 |
| Saved by passes 3–10 | 1,264 | 99 |
| Files still shrinking at pass 10 | 16 | 1 |
| Later passes' instructions, relative to pass 1 | 3.27 | 1.79 |

One pass with R20 was smaller on 39 files and larger on none, for 3.25% more
instructions on this APNG-heavy mix. What a second run still finds is now
almost all the re-plan described under Origin, which only a whole second pass
reaches.

## Rejected: skipping R20 after an empty R2

R20 could be skipped when R2's last attempt was on the same candidate, ran to
completion and found nothing: R20's first round would repeat it exactly.
Verbose traces of this build, step times against each stream's own time:

| Set | R20 time | R20 finding nothing | Covered by the skip |
| --- | ---: | ---: | ---: |
| 120 APNGs, 3,617 streams | 5.24% | 1.30% (1,538 calls) | 0.03% (153) |
| 202 containers, 2,198 streams | 2.82% | 1.26% (1,687) | 0.16% (263) |
| 365 raw streams | 2.23% | 0.99% (321) | 0.12% (158) |
| 381 relaxed inputs | 0.34% | 0.14% (335) | 0.02% (171) |

Most of R20's time goes to its wins. When it finds nothing, something after
the last R2 usually changed the codes: joint tree/RLE or symbol set removal won
in the final header fit, or the finish moved the stream. On sampled APNG
frames, an empty R20 took about as long as R2 itself (median 1.59 against
1.49 ms), so its parse is already the kept validated one and only the pricing
remains. Even skipping every empty R20 would save at most 1.3%, and the exact
rule would save less than 0.2%, so it was not built.

## Size

The distribution executable stays at 1,040,928 bytes; `__text` grows by 36
bytes (959,340 → 959,376).

## Tests and reproduction

- `payload_chain_repeats_swaps_from_each_winner_to_a_fixed_point`
  (`src/deflate/header/terminal/tests.rs`): R2 stops at 1,019 bits, R20 reaches
  1,017 from the 1,020-bit parent in one call, the first round alone charges
  the budget, and R20 on its own result finds nothing.
- Harness: `work/r2-fixed-point-validation/run_suite.sh` (paired A/B),
  `compare_ab.py`, `verify_outputs.py`, `max_vs_default.py`; the rejected
  prototype's outputs are in `sweep-chain-run/`. Repeated-pass tools and the
  `f921d47` origin data are in `repeat-passes/`.
