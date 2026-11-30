<!-- SPDX-License-Identifier: MIT -->

# Repeated runs: evaluation

Date: 30 November 2026. Build: `d014b72`, distribution executable. The
evaluation changed no code; its Max finding became
[M16](../routes-and-methods.md#m16-default-re-plans). The question, from
[issue 14](https://github.com/ace-dent/columbo/issues/14): users rerun Columbo
on its own output until a run saves nothing, each run with the full allowance
and the full terminal stage. Would a switch that does this (`--repeat`) add
value to Default and to Max, and should existing methods or routes change to
fit the idea?

Harness: `work/repeat-evaluation` (`repeat_runs.py`, `attribute_runs.py`,
`max_compare.py` and the analysis scripts). Each run is a fresh CLI process on
the previous run's output, writing with `--out` to a copy.

## Default

Default at the 180-second allowance, 4 lanes, on the standard A/B sets, rerun
until a run returns the file unchanged (at most 12 runs). No run came within
150 seconds of the allowance, so no result depends on time. Two ZIPs whose
layout Columbo does not support are left out.

| Set | Inputs | Run 1 saved | Later runs saved | Later / run 1 | Inputs smaller | Later instructions / run 1 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| raw | 365 | 9,411 | 124 | 1.32% | 71 | 1.01 |
| PNG | 1,052 | 2,576,292 | 18,323 | 0.71% | 314 | 1.18 |
| APNG | 120 | 211,586 | 2,982 | 1.41% | 107 | 3.20 |
| containers | 200 | 242,016 | 2,855 | 1.18% | 136 | 1.88 |
| relaxed | 381 | 477,031 | 1,928 | 0.40% | 85 | 1.24 |
| **total** | **2,118** | **3,516,336** | **26,212** | **0.75%** | **713** | **1.86** |

"Later instructions" counts every run after the first, including the last
run, which saves nothing and only confirms the fixed point.

| Runs after the first | Bytes saved | Instructions / run 1 | Bytes per 10⁹ instructions |
| --- | ---: | ---: | ---: |
| run 1 itself | 3,516,336 | 1.00 | 470 |
| run 2, where it saved | 23,669 | 0.59 | 5.3 |
| runs 3–12, where they saved | 2,543 | 0.71 | 0.48 |
| the confirming run | 0 | 0.56 | 0 |

Runs needed, including the confirming run: 1 for 218 inputs (the first run
changed nothing), 2 for 1,001, 3 for 603, 4 for 190, 5–9 for 104. Two inputs
still shrank at run 12. On `cookie2-deft4j-t1s.png` the match-preserving
feedback saves 2–5 bits every run, a byte every two or three runs. On one APNG,
the planner saves 2–6 bits per run.

**Where run 2 saves.** The savings are concentrated: the 5 largest gains are
43% of run 2, the 20 largest 64%, the 100 largest 90%. One 3.2 MB PNG
(`Partnership_Card…-deft4j-t139s.png`) is 6,353 bytes, 27% of run 2.
Crediting each winning step with its meaningful-bit increment over the step
before it:

| Step | Run 2 | Runs 3+ |
| --- | ---: | ---: |
| Normal route (the planner) | 33% | 16% |
| Smoothed-tree finish (R14) | 28% | 16% |
| Source-layout search (D4) | 10% | 4% |
| Joint tree/RLE (R4) | 9% | 23% |
| Entropy cuts (R15) | 7% | 25% |
| Fixed-tree boundary slide (R1c) | 5% | 8% |
| all others | 8% | 8% |

Run 2 is mostly a re-plan. The planner, D4 and the finish see the first run's
finished tokens and blocks as their source and settle in another basin, on the
large streams above all. In a single run that re-plan is a second pass: it
cannot be folded in for less than run 2 costs. R4 is the exception. It is
exact only for a fixed code-length code, and its closing re-price can choose
another code, so R4 on its own output can win again. On
`eca17bf0541bdf18.deflate`, run 2's only win is R4 on the same three blocks
(29 bits), right after run 1's R4. It wins 63% of run 2's bits on APNGs and 62%
on raw streams. But runs whose only winners were the header fits (R2, R4, R5,
R20) saved just 318 bytes in run 2 (241 of 899 changed inputs) and 209 bytes in
runs 3+ (146 of 454).

**Stop rule.** Stopping after the first run that saves no bytes, instead of the
first that returns the file unchanged, keeps 26,165 of the 26,212 bytes for 9%
fewer later-run instructions, and stops the slow bit-ratchets above.

**Settled streams.** Since R20, most frames and members stop changing after a
run or two. Of the streams in a later run's input, these had already come back
unchanged from the run before:

| | APNG frames | APNG frame bytes | ZIP members | ZIP member bytes |
| --- | ---: | ---: | ---: | ---: |
| runs 3+ | 66% | 61% | 74% | 23% |
| the confirming run | 88% | 81% | 82% | 48% |

A Default stream that its own run returned unchanged, without a deadline cut,
is a fixed point, and frames and members are separate jobs whose result depends
only on their own bytes. An in-process repeat could therefore copy them rather
than optimize them again. Before R20, 60–80% of APNG frame bytes still changed
in each of passes 3–9 ([payload/header chain](payload-header-chain-validation.md#origin)).

## Max

Max on the 25-PNG Max sample plus `file05.png` and `file05-deft4j-t34s.png`,
one file at a time on a quiet host: one run of T = 20 seconds, a second run of
T on its output (as a repeat would make it), and one run of 2T. Every first run
used its whole allowance, on the 14 KB files too, so none reached M15.

| | Bytes, 27 files | CPU seconds | Without the 3.2 MB PNG |
| --- | ---: | ---: | ---: |
| Default, run 1 | 10,491,456 | 42 | |
| Default, fixed point | 10,480,910 | 102 | |
| Max, T | 10,486,606 | 1,171 | 7,775,111 |
| Max, two runs of T | 10,483,436 | 2,252 | 7,773,552 |
| Max, 2T | 10,479,337 | 2,183 | 7,773,957 |
| Max, T, then one Default run on its output | 10,484,317 | 1,191 | 7,773,845 |
| the same, or Default's fixed point if smaller | 10,478,981 | 1,251 | 7,773,664 |

- **Two runs of T against one of 2T.** Neither dominates: two runs were
  smaller on 11 files, one run of 2T on 9, and 7 tied. With the
  3.2 MB PNG, 2T is 4,099 bytes smaller; without it, two runs are 405 bytes
  smaller. A repeated Max run is more time in another shape, and its total
  time cannot be bounded in advance, whereas `-t` already buys time.
- **Where a second run beats any single run.**
  - `file05-deft4j-t34s.png`: 247,161 bytes at both T and 2T, 246,078 after
    two runs.
  - `ask_03-deft4j-t2s.png`: 14,863 at both, 14,816 after two runs.

  Default's fixed point is below Max at 2T on both: 246,164 (four runs,
  2.3 CPU seconds) and 14,821. These are the re-plans of the Default section. Max
  runs them only through M15, which needs a first pass that ends inside the
  allowance.
- **One Default run on Max's output** costs 1.7% of Max's CPU at T. It saves
  2,289 bytes, against 3,170 for a second Max run, and brings both files below
  Default's fixed point: 246,081 and 14,820.
- **Default's fixed point as a floor.** On the 3.2 MB PNG, Default's fixed
  point (2,705,317 after four runs, 16 CPU seconds) is 6,178 bytes below Max
  at T and 63 below Max at 2T. A Default run on Max's output there saves
  only 1,023 bytes, where Default's own second run saved 6,353.

Together, Max at T plus these two cheap additions ends below Max at 2T, for 8%
of the CPU that 2T adds. Per file, more Max time still finds more: without the
large PNG, 2T ends below the additions on 13 of 26 files, and two runs of T on
20. The additions catch the re-plan cases; they do not replace time.

**Completing Max runs.** M15 already repeats the file until a pass changes
nothing, so a rerun at the same allowance has nothing left to find
([M15](../routes-and-methods.md#m15-repeated-passes) records this on 70 corpus
files and 600 synthetic streams). Checked again on the 309 raw streams of at
most 2 KB, Max at 10 seconds, 4 lanes: 254 runs ended inside the allowance (186
of them changed the stream), and a second run changed none of them. Of the 55
cut by the deadline, a second run changed 6, by 24 bytes in all.

## Conclusions

1. **Default: `--repeat` adds value as an opt-in.** It gives what users get by
   rerunning: 0.75% more savings on a third of inputs, for 1.86 times the
   first run's instructions, almost all of it in run 2. It should not be
   Default's behavior: from run 3 on, each byte costs a thousand times what
   run 1's did.
2. **Max: `--repeat` is not needed for its own sake.** With full time per
   run, it is more time, which `-t` already gives. What reruns expose is a gap
   in Max: when its first pass is cut, Max never re-plans its finished output,
   and it never iterates Default's endpoint, so a few cheap Default runs can end
   below Max even with twice the time. That belongs inside Max, not behind a switch.
3. **Route changes that fit the repeat concept**, in order of value:
   - Max: one Default run on Max's result when the pass was cut, and Default's
     endpoint repeated to its fixed point as a floor. On this sample they cost
     about 7% of Max's CPU at T and save more than doubling the allowance does.
     Max would then also never end above `Default --repeat`, which the Max
     principle needs once that switch exists. Built as M16, below.
   - One loop for both: implement `--repeat` as M15 with a full allowance per
     pass, enabled in Default too, not as a separate CLI loop. M15 already
     reruns the whole file with every container rule. Its guarantee then
     covers `--repeat`. Built as a loop of whole runs, below.
   - Skip settled streams in later passes, in M15 and `--repeat` alike: a
     stream that the previous pass returned unchanged, with no deadline cut,
     is copied. That is 61–81% of later-pass APNG frame bytes.
   - Not worth a method: an R4/R20 closing fixed point would remove frequent
     but tiny reruns, 527 bytes in all.
   - Stop rule: stop after a run that saves no bytes. It costs 47 bytes,
     saves 9% of later-run work, and bounds the slow bit-ratchets. `--repeat`
     kept M15's rule instead, below.

## Default re-plans in Max (M16)

Built on `d014b72` in
[`src/format/mod.rs`](../../src/format/mod.rs) and
[`src/deflate/optimize/schedule.rs`](../../src/deflate/optimize/schedule.rs);
the [route catalog](../routes-and-methods.md#m16-default-re-plans) describes
the method. Max runs it by default, all of it after the deadline.

- **Default fixed point** (stream level, `Complete` and `CompleteThenBounded`
  only): the smallest form of Default's own result that Max keeps (its
  complete and slid endpoints, open and closed) is run again by Default while
  each run makes it strictly smaller.
- **Default re-plan** (stream level, same policies): when the stream's
  allowance has run out and Max's candidate is strictly smaller than Default's
  result, Default runs on Max's candidate too, while it shrinks. The smallest
  of the three is kept. The first version also re-planned a candidate equal to
  Default's result; on single-image PNGs, whose winner usually comes from the
  early lineage, that repeated the fixed point's work for 5–6 seconds.
- **File level:** when M15 stops after a pass that still changed the file (its
  deadline cut it, or no time remained), Default passes run over the file while
  each makes it smaller. This covers every container and both PNG lineages.

All of it runs after the deadline, like R19 and R20, so it adds to the wall
time. Paired against `d014b72`, distribution builds:

| Sample | Allowance, lanes | Bytes | Smaller / larger | CPU | Wall |
| --- | --- | ---: | ---: | ---: | ---: |
| 27 PNGs (Max sample + file05) | 20 s, 1 | −7,758 | 14 / 0 | +6.0% | +11.2% |
| 6 APNGs, 5 containers | 20 s, 1 | −129 | 9 / 0 | +2.9% | +4.2% |
| 309 raw streams ≤ 2 KB | 10 s, 4 | −26 | 5 / 0 | +0.5% | +0.5% |

On the 27 PNGs the total is 10,478,782 bytes, 555 below Max at 40 seconds.
The largest wins are the cases above: `Partnership_Card…-deft4j-t139s.png`
−6,308 (Default's fixed point), `file05-deft4j-t34s.png` −1,084 (the re-plan,
246,077 against 246,078 for a second Max run), `file05.png` −192,
`ask_03-deft4j-t2s.png` −46. On the 254 raw streams whose Max run finished in
time, the change saved 2 bytes and instructions moved −0.2%. The APNG and
container rows show the file-level passes alone, from the first version.
Default output is byte-identical on 365 raw streams, 300 PNGs and 200
containers.

A generated stream shows the gap without a deadline: zlib's level-9 stream for
299 bytes of 13 values in runs ends at 123 bytes after five Default runs, while
Max's own passes stopped at 124 even with 180 seconds. M16 brings Max to 123;
the unit test `max_never_ends_above_default_rerun_to_its_fixed_point` holds it
there and fails on `d014b72`.

The cost is wall time past the deadline, about one to three Default runs of
the stream: 9.1 s on `floor pattern.png` (a 9-byte gain), 8.2 s on
`FsqwhPuaIAIlojU.png`, 7.1 s on the 3.2 MB PNG, 5 s on `nerd.png`, under 2 s
on most others. It does not grow with `-t`, so at the default 180 seconds it is
a few percent.

**At benchmark timeouts.** On 573 rows of the DeflOpt, timed deft4j and APNG
deft4j benchmarks, run serially at their own timeouts: 120 rows cut by the
deadline 69 smaller, none larger, −1,958 bytes, +2.9% CPU; the 423-row M15
sample 24 smaller, 1 larger, −11 bytes, +0.4% CPU (its 353 rows that finish
changed by 4 bits); 30 APNGs 24 smaller, −463 bytes, +5.7% CPU. The larger row,
`windy.png`, is a byte larger up to 20 seconds and equal at 40: the first
pass's Default fixed point is a byte smaller than Max's own result, and M15's
deadline-cut second pass from it ends a byte higher. Details are in the
[M16 entry](../routes-and-methods.md#m16-default-re-plans).

**Timing.** Two alternatives were weighed. Running the fixed point's Default
runs on a worker beside Max's search would cost a single PNG little wall time,
since Max keeps about 2.5 of 8 cores busy there. But APNG Max already keeps
7–7.6 cores busy, so such a worker would take time from the frames' own
searches, and GZIP's serial members would each have to wait for theirs.
Reserving part of the allowance would shrink Max's own search on exactly the
files where it saves most. Running after the deadline keeps every stream's
slice as it was.

**Not built.** A Default fixed point for APNG frames and archive members would
need each stream's Default result put back together into a whole file and run
by Default again. On the 11 multi-stream files above, Max at 20 seconds already
ended 1–185 bytes below that fixed point, so it would have changed nothing; it
becomes necessary only if `--repeat` makes Default's fixed point a bound Max
must meet.

## `--repeat`

Built after M16, in [`src/format/mod.rs`](../../src/format/mod.rs), and
described in [Repeated runs](../routes-and-methods.md#repeated-runs). It is a
loop of whole runs: each later run starts from the previous output with the
full allowance and the mode's whole pipeline, M15 and M16 included in Max, and
the loop stops at the first run that is not strictly smaller in bytes, then in
meaningful bits.

The bytes-only stop recommended above was not used. On the generated 129-byte
stream of M16's test, Default goes 129 → 125 → 125 with fewer bits → 124 → 124
→ 123 bytes, so stopping at the first run that saves no bytes would end at 125.
M15's rule reaches 123, as rerunning by hand until the file stops changing
does.

On 40 inputs drawn from the five sets, Default with `--repeat` gave the same
bytes as rerunning by hand. The command line writes each run that saves before
the next starts: terminating Columbo during the second run on a 3.2 MB PNG left
the first run's complete 2,711,729-byte output in place.

Settled streams came next: a Default pass copies a stream that an earlier
Default pass over the file returned unchanged before its soft deadline. With
`--repeat`, Default's output stayed byte-identical on the 120 APNGs and 200
containers, for 37% fewer instructions on the APNGs (1,087 to 684 CPU seconds)
and 16% fewer on the containers (428 to 355); a single run was byte-identical
on 485 inputs for 0.01% more instructions. Max's own passes do not copy, since
their results depend on the time they get.

A review of the four mechanisms (M15, M16, `--repeat`, settled streams) then
found three savings, each byte-identical where measured:

- A Max run whose M15 passes settled is the last `--repeat` run: a further run
  changed none of 186 small streams and cost half the first. On 254 small raw
  streams whose Max runs finish at 10 seconds, Max `--repeat` took 22% fewer
  instructions.
- The settled check moved into the stream optimizer, after its parse and keyed
  on the stream's own bytes, so M16's file pass copies the stream that M16's
  stream-level runs just settled: on 7 single-image PNGs cut by the deadline,
  the pass went from 960 to 10 milliseconds in all. A copied stream is also no
  longer parsed twice.
- A single Default run without `--repeat` keeps no record, which it could only
  use for a stream that occurs twice: 0.01–0.03% fewer instructions on 485
  inputs.

Running M16's two stream-level chains side by side would save the shorter
one's time past the deadline, but doubles peak memory while they overlap, and
was left out. M15's confirming pass, which adds about 29% to the wall time of
Max rows that finish (23 November audit), has no safe shortcut: Max's results depend on
its time windows even when no deadline is flagged.

A second review found nothing more worth building:

- M16's stream-level runs add about 0.5 seconds past a 10-second deadline per
  single-image PNG (20 cut benchmark rows, 10.5 seconds in all). The re-plan's
  result was selected on 8 rows; the fixed point beat Default's own result on 15
  but was selected on 1, and took 6.4 of the 10.5 seconds. That is the price of
  never ending above `Default --repeat`, and no gate from the mechanism tells
  in advance when it cannot win.
- Max's terminal header searches (R6–R9, R21, then R20) on an M16 winner, which
  has had none of them: on 29 cut or sampled PNGs they ran on the 18 where M16
  won within their size class and saved 29 bytes on 6, for 7.7 seconds past the
  deadline. Rejected.
- In a later Max `--repeat` run, Max's complete Default floor rebuilds Default's
  result of a stream that the run before showed Default leaves unchanged. The
  floor also seeds Max's routes and the complete lineage that R6–R9 strengthen,
  so skipping it would change Max's search; left alone.
- A first run that changes bytes but saves none, such as a header
  normalization, is followed by a confirming run: 33 inputs, 0.05% of all first
  runs' work. Left alone.
