<!-- SPDX-License-Identifier: MIT -->

# Benchmark miss and regression audit

This dated log, newest first, separates three kinds of result: misses against
a reference program, regressions against an earlier Columbo result (a
historical floor), and deadline-limited results. A positive reference delta
means Columbo is larger. A guard failure means only that the build did not
reproduce an older Columbo result; its output can still be much smaller than
DeflOpt's, Defluff's or deft4j's.

The 19 December 2026 entry, the 16 December entry, the 15 December entry, the two 14 December entries, the 13 December entry, the 12 December entry, the 5 December entry, the 2 December entry, the 24 November entry, the 23 November entry, the 20 November entry, the 10 November entry, the 5 November entry, the 3 November entry, the 31 October entry, the 30 October entry, the two 29 October entries, the 27 October entry, the 26 October entry, the two of 25 October and the three of 24 October are the current state. Entries from 30 September keep
their evidence; older ones are summarized under
[Earlier refreshes](#earlier-refreshes), and their full text is in this file's
Git history.

Conventions:

- *Quiet runs* run one executable at a time with no competing load, which
  separates code effects from benchmark-load variance.
- Journal-to-journal deltas span all intervening commits. Runtimes from
  different complete runs are observations, not isolated speedups.
- Overlapping cohorts, benchmarks and modes are never added together.
- Original corpus rows are not replaced by best-of-repeat or longer-time
  results, and guard floors are not lowered to match a result. Public reports
  never relabel rows from an older executable as current results.
- An endpoint reached by any run is reachable. A failed finite run proves
  neither global optimality nor that an endpoint is unreachable.
- *Strict misses* are references with a singleton or empty distance alphabet,
  which strict output must complete, plus the signed PNG
  `oxipng/c2pa-signed.png`. Rewriting its image data would invalidate its
  `caBX` signature chunk, so Columbo returns the file unchanged unless
  `--strip` removes the chunk.
- Defluff comparisons are relaxed on both sides: Defluff uses forms that
  Columbo allows only with `--strict 0`. Ordinary Default use is strict.
- The *hundred-file guard*, `work/regression-guard.json`, keeps historical
  floors for the latest 100 unique `(format, source)` identities; a recurring
  file is deduplicated on insertion.
- Private machine-readable states live under `work/`, which Git ignores.

<a id="runner-up-re-plans-19-december"></a>

## Runner-up re-plans on 19 December 2026

### Starting state

The public benchmarks were refreshed on 18 December with the build of
`4089453` (`ad44ed96…`), the first full run since the Max timing changes of
12–16 December. Against the previous published build (`66f81265…`):

| Benchmark | Rows | Misses | Max bytes / bits | Smaller / larger | Runtime | Past the timeouts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Defluff | 66 | 0 | Identical | 0 / 0 | | |
| DeflOpt, Max at Default + 5 s | 1,914 | 3 | −30 / −151 | 130 / 106 | 7,986 → 6,965 s | 783 → 14 s |
| Timed deft4j | 1,621 | 12 | −744 / −5,855 | 184 / 99 | 12,966 → 11,628 s | 1,025 → 17 s |
| APNG deft4j, Max | 2,431 | 0 | −8,116 / −65,061 | 1,541 / 643 | 53,915 → 49,043 s | 4,918 → 243 s |

All 3,454 Default and Defluff rows are byte-identical, and no Max row ends
above its Default row. The 15 misses are the same rows as before and are by
design: 14 strict misses, which match or beat their references with
`--strict 0`, and `oxipng/c2pa-signed.png`. Seven APNG Max rows
(`4130480_447260…` to `4130540_1536756…`) ran beside other work and are 264
bytes larger in the report than in quiet reruns.

### Rows that grew

The largest losses were rerun alone on a quiet host. At twice their timeouts,
against the earlier build's published rows,
`grayscale_alpha_8_reduce_alpha.png`, `interlaced_grayscale_16…png` and
`interlaced_grayscale_8…png` are equal, `wolf.png`, `4.2.03.PNG` and three
APNGs 5–198 bytes smaller, and `Pay_a_customs_charge…png`, `728880_101087…png`
and `black817…png` 5–40 bytes larger and `2459330_229270…png` 181. At four
times, `IMG_8555.png` is 297 bytes smaller and `2459330_229270…png` 188. These
are searches that the earlier build ran past the timeout, and they return
with the time.

Two rows did not move with time and were run six times per build in turn:

| File | Timeout | Earlier build | This build |
| --- | ---: | --- | --- |
| `IMG_8555.png` | 10 s | 846,115–846,116 bytes in 15.3–16.8 s | 846,273 in 11.2–12.3 s |
| `file06.png` | 25 s | 287,602 in 27.9–28.0 s | 287,757 in 24.4–24.7 s |

`IMG_8555.png` is the file of the earlier entries, which ends at one of two
values with its timing; its smaller one came from 5–7 seconds past the
timeout, and it is back by 40 seconds. `file06.png` stays 135 bytes larger at
50 seconds and 136 at 100.

### Causes

`file06.png` by commit, one run each:

| Build | 25 s | 100 s |
| --- | ---: | ---: |
| `2b3a97f` | 287,602 | 287,602 |
| `de21bf8` | 287,602 | 287,677 |
| `3f08166` (M16 inside the allowance) | 287,775 | 287,748 |
| `4089453` | 287,757 | 287,738 |

The earlier build's own result is 75 bytes worse at 100 seconds than at 25,
so the smaller file was never a matter of time. With `--verbose`, `de21bf8`
ends the image's stream with a Default re-plan of its 285,113-byte winner,
past the timeout, that reaches 284,951 bytes. `3f08166` no longer starts it
there. The current build runs it inside the timeout, but on a winner two
finishing steps further on, 285,106 bytes, which Default leaves unchanged;
Default run by hand on the output saves nothing either. The Default re-plan
is not monotone in its starting size, and M16 re-planned only the winner.

### Accepted change

M16 also re-plans the terminal stage's runners-up: the four smallest distinct
endpoints that lost to Max's candidate, smallest first, each only when it is
strictly smaller than Default's result
([M16](routes-and-methods.md#m16-default-re-plans)). On `file06.png` the
winner's re-plan finds nothing and the runners-up reach 285,015 and 284,951
bytes; the file ends at 287,602 bytes in 24.9 seconds.

The first form started a runner-up re-plan until the file's timeout. On 91
deadline-bound timed deft4j rows it was 232 bytes smaller than the published
rows (15 smaller, 2 larger), and `Nutcracker.png` was 2 bytes larger in each
of three runs per build: two runner-up re-plans took the last 340 ms before its
10-second timeout, and the file pass that saves the 2 bytes did not start. A
runner-up re-plan therefore starts only while more than half of M16's reserve
is left. The reserve is twice the time of Default's own run, so the half kept
is one Default pass's time, for the file passes over Max's result.

That form against the build of `4089453`, each file by both builds in turn,
10 seconds apart on a quiet host: 30 deadline-bound timed deft4j rows, the 12
that differed in the first sample outside the APNG folders, `sample_64-fs8.png`
from the guard and 17 others, 5 of them GZIP files.

| | Before | After |
| --- | ---: | ---: |
| Bytes | | −171 |
| Bits | | −1,359 |
| Rows smaller / larger | | 4 / 2 |
| Runtime | 341.9 s | 344.2 s |
| Past the timeouts | 0.38 s | 0.53 s |

`file06.png` is 155 bytes smaller, `file10.png` 12, `Pay_a_customs_charge…png`
8 and `sucre-d-orge-fs8.png` 1; `Nutcracker.png` is equal. The two larger rows
are not the rule's: `ask_02.png` (+4) gave the earlier build 36,096 bytes here
and 36,108 in three runs before, and gives this one 36,100 in every run;
`dance.png` (+1) is an APNG, whose frames have no stream re-plan. The
executable's size is unchanged at 1,205,808 bytes.

Only a stream with a re-plan keeps runners-up. The measured build collected
them in every stream and dropped them where there is none; the final build
gives the same bytes on six of the rows, `file06.png` and `Nutcracker.png`
among them.

### Guard

The refresh recorded seven new floors and replaced the `RAW1.png` floor with
one a byte looser, which was put back to 41,040 bytes. On the guard as it now
stands, the build of `4089453` fails 18 of 100: the 13 rows of the
[16 December entry](#kept-candidate-closes-16-december), `wolf.png` now 38
bytes above a floor 15 bytes tighter, and five new floors from rows the
earlier build ran past their timeouts,
`grayscale_alpha_8_reduce_alpha.png` (+35), `Pay_a_customs_charge…png` (+79),
`T_Brick_house_islands.png` (+4), `paintbrush.png` (+2) and
`interlaced_grayscale_16…png` (+1).

The final build fails 18 too. Fifteen rows are byte-identical to the earlier
build's, and two fail by less: `dossier-blue-papier-fs8.png` is 20 bytes
smaller, at its floor in bytes and 2 bits above it, and
`Pay_a_customs_charge…png` 10 bytes smaller. `interlaced_grayscale_16…png`
meets its floor, and `contrast.png` fails by 4 bytes, as it did on the
measured build. That is the row's own spread: run alone three times per build
in turn, both builds give 6,565 bytes, the published row's size, where the
guard run of the earlier build had met the 6,561-byte floor.

### Not changed

- The rows that return with more time keep their results: the searches they
  lost ran past the timeout.
- `IMG_8555.png` at 10 seconds is the same 846,273 bytes with the rule.
- The misses, which are by design.

<a id="kept-candidate-closes-16-december"></a>

## Kept-candidate closes at the file's timeout on 16 December 2026

### Starting state

After [finalization-share searches ended at the primary deadline](#finalization-share-searches-15-december)
(`387fb4b`, build `bcc0fa7c…`), the three longest PNGs of that entry still
ended 0.7–1.4 seconds past their timeouts.

### Causes

A build that logs each stage ran the three files once:

| File | Timeout | Searches end | Terminal finishing | Ends |
| --- | ---: | ---: | ---: | ---: |
| `interlaced_odd_width.png` | 37 s | 32.4 s | 32.3–37.9 s | 38.2 s |
| `IMG_8555.PNG` | 68 s | 61.6 s | 61.5–68.0 s | 68.7 s |
| `Partnership_Card___John_Lewis_Finance.png` | 141 s | 126.6 s | 126.4–141.7 s | 142.4 s |

- **No search runs late.** Every route search ends at the primary soft
  deadline.
- **The terminal finishing outruns its time.** A Max stream's allowance ends
  before the file's timeout by the reserve for Default re-plans
  ([M16](routes-and-methods.md#m16-default-re-plans)), and its grace reaches
  past that timeout. On the Partnership PNG the finishing takes 15.4 seconds
  (5.7 on the incumbent, 2.5 on its parents, 6.9 on the final closes of the
  kept candidates, [M14](routes-and-methods.md#m14-replaced-candidate-close)
  step 4) against 14.8 set aside: the last twentieth of the stream's window
  plus the reserve. `interlaced_odd_width.png` started two closes of about
  0.4 seconds after its timeout.
- **A Default re-plan follows.** On two files it is the pass that collects
  the Default fixed points computed beside Max, which runs whatever the
  clock: 0.3 and 0.7 seconds. On `IMG_8555.PNG` it is the stream's own
  re-plan, started 0.04 seconds before the timeout.

### Rejected: the collecting pass inside the timeout

Starting the collecting pass only before the file's timeout cut 1.7 seconds
on 29 rows (7.2 to 5.5 past the timeouts) for 351 bytes. `IMG_8555.PNG`, six
runs per build in turn:

| Build | Bytes | Elapsed |
| --- | --- | --- |
| Committed | 845,781–845,783 in 2 runs, 846,155–846,160 in 4 | 69.1–69.2 s on the smaller runs, 68.7 s on the others |
| Collecting pass held | 846,155–846,161 in all 6 | 68.1–68.8 s |

The pass puts finished work in place, about 375 bytes on this file when it
lands late and 15 on the Partnership PNG, for under a second. It stays as it
is.

### Accepted change

Outside an APNG frame, M14 starts no final close of a kept candidate after
the file's timeout; a close in flight finishes
([M14](routes-and-methods.md#m14-replaced-candidate-close)). Five large PNGs,
two runs per build in turn, 10 seconds apart after a 15-minute cool-down:

| File | Timeout | Elapsed before | Elapsed after | Bytes |
| --- | ---: | ---: | ---: | --- |
| `interlaced_odd_width.png` | 37 s | 38.5–38.6 s | 37.7–37.9 s | Identical |
| `Partnership_Card___John_Lewis_Finance.png` | 141 s | 142.5–144.0 s | 142.6–143.4 s | Identical |
| `IMG_8555.PNG` | 68 s | 69.3–70.3 s | 69.1–69.2 s | 845,781 twice before; 845,795 and 845,781 after |
| `file08.png` | 28 s | 27.7 s | 27.7 s | Identical |
| `sample-boat-400x300.png` | 40 s | 39.9–40.0 s | 39.9–40.5 s | Identical |

The gain is about 0.7 seconds on one file, and no row lost a byte to it. The
executable's size is unchanged.

A form that also ends a close in flight at the timeout saved about 1.1
seconds on `interlaced_odd_width.png` and 0.6–2.1 on the Partnership PNG with
the same bytes on four files, and gave `IMG_8555.PNG` 845,793 and 846,162. It
was not applied: it stops running work, and that last result was not
repeated to tell it from the file's own two values.

### Guard and APNGs

The hundred-file guard on the accepted build (`ac678ab`) fails the same 13
rows by the same bytes as the build before it and no other, as it did on the
in-flight form.

A build with the rule in every stream, APNG frames included, ran ten APNGs
once beside the committed build: 35 bytes larger in all (3 larger, 3 smaller,
the largest `2885870_412485_….png` at +41, inside the 286,375–286,490 that
file gives the committed builds), and 4.8 seconds past the timeouts in both.
With no time to gain there, APNG frames keep their closes as they were.

### Not changed

What is left past the timeout on these files, 0.4–0.9 seconds, is a close in
flight and the collecting pass.

<a id="finalization-share-searches-15-december"></a>

## Finalization-share searches at the primary deadline on 15 December 2026

### Starting state

After [route searches ended at the timeout](#route-searches-14-december)
(`f987c17`, build `1a31d63c…`), large single-image PNGs still finished up to
6 seconds past their timeouts. Their streams lie outside the 1 MiB terminal
class, so they hold a finalization share
([G0t](routes-and-methods.md#g0t-max-terminal-share)), which that entry left
unchanged.

### Causes

A build that logs each stage ran `file08.png` at 28 seconds. It ended at 29.8
seconds:

- **The follow-up routes searched through the grace**: the floor-seeded
  continuation and the deft4j-derived refinement were in flight at the primary
  soft deadline (19/20 of the allowance) and searched 3.6 seconds on, to the
  primary hard stop.
- **Finishing work** then took 0.9 seconds.

The twentieth the share reserves is for linear finalization, and the grace
after the primary window was meant for work that completes a held result.

### Accepted change

A stream with a finalization share ends its primary routes' searches at the
primary soft deadline and returns its best complete candidate; the routes'
finishing work keeps the grace
([Time limits](routes-and-methods.md#time-limits)). An `ApngMax` frame is
excepted, as its stage grace comes out of its own lane's later frames, and
cutting it cost 403 bytes on ten APNGs in the earlier entry.

Ten PNGs with a finalization share, each run once by the committed build and
the new build in turn, 10 seconds apart:

| File | Allowance | Bytes before | Bytes after | Change | Elapsed before | Elapsed after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `Partnership_Card___John_Lewis_Finance.png` | 141 s | 2,676,762 | 2,676,762 | 0 | 147.1 s | 142.4 s |
| `IMG_8555.PNG` | 68 s | 846,273 | 846,160 | −113 | 71.9 s | 68.7 s |
| `sample-boat-400x300.png` | 40 s | 698,602 | 698,599 | −3 | 42.6 s | 39.9 s |
| `interlaced_odd_width.png` | 37 s | 649,079 | 649,079 | 0 | 38.6 s | 38.2 s |
| `file08.png` | 28 s | 412,341 | 412,311 | −30 | 29.8 s | 27.6 s |
| `BNDT_on_X____stack__https___t_co_3VRfGVC7bX____X.png` | 10 s | 828,663 | 828,613 | −50 | 10.3 s | 10.4 s |
| `grayscale_alpha_16_should_be_grayscale_alpha_16.png` | 10 s | 316,407 | 316,407 | 0 | 10.1 s | 10.1 s |
| `rgb_16_should_be_grayscale_8.png` | 10 s | 115,063 | 115,049 | −14 | 11.1 s | 9.8 s |
| `interlaced_0_to_1_other_filter_mode.png` | 10 s | 115,494 | 115,480 | −14 | 11.2 s | 9.9 s |
| `Matrix.png` | 10 s | 96,734 | 96,734 | 0 | 9.6 s | 9.6 s |

In all, 224 bytes smaller, 6 files smaller and none larger, and 18.8 seconds
past the timeouts became 3.8. No file ran past its hard stop in either build,
and none is above Default. The executable's size is unchanged.

These are single runs. The BNDT PNG's 50 bytes are inside its run-to-run
range (828,656–828,666 over twelve runs in the earlier entry). Why the other
five files got smaller was not traced; the time a search no longer takes
past the primary window is left to the terminal finish, which may account
for it.

### Guard

The hundred-file guard fails the same 13 rows as the committed build and no
other. Two of them moved toward their floors:
`rgb_16_should_be_grayscale_8.png` from +26 to +12 bytes and
`interlaced_0_to_1_other_filter_mode.png` from +23 to +9. The 68-file
benchmark sample was not rerun, as the ten files cover the class the change
reaches.

### Not changed

`Partnership_Card___John_Lewis_Finance.png`, `interlaced_odd_width.png` and
`IMG_8555.PNG` still end 1.4, 1.2 and 0.7 seconds past their timeouts. That
remainder was not traced.

<a id="route-searches-14-december"></a>

## Route searches at the timeout on 14 December 2026

### Starting state

After [Default re-plans moved inside the allowance](#m16-inside-the-allowance-14-december)
(`3f08166`, build `d86944b9…`), the 9 single-stream files of that entry's 19
still ran 8.4 seconds past their timeouts in all. That entry put this down
to M15's passes and late closes, which a probe build did not confirm.

### Causes

A build that logs each stage ran the 9 files once at 10 seconds:

- **A route in flight at the deadline searched to the hard stop**: about 7.6
  of the 8.4 seconds. These are streams with no terminal share
  ([G0t](routes-and-methods.md#g0t-max-terminal-share)): the early lineage's
  `Established` refinement in a single-image PNG, and `Shared` or
  `SharedExact` archive and GZIP members. Their routes polled only the hard
  stop.
- **The rest is finishing work**: M14's finishing step 0.5 seconds and the
  fixed-point collection 0.3. M15 never ran, as the deadline cut every first
  pass, and no Default re-plan started late.

Two forms of "start nothing new after the timeout" changed nothing on
`drive-blue-disk-fs8.png` (11.4 seconds, as before): no replay round after the
soft deadline, and no new piece of work in the split planner's 16 loop
checks. The time is inside one planning call whose stages follow one
another, each polling only its stop. Ending every deadline-bound search at
the soft deadline, in every mode, ended that file in 9.8 seconds with the
same bytes, but on the 19 files it also cut APNG frames' stage graces: +430
bytes, +403 of them on the APNGs, whose time did not change.

### Accepted change

A Max stream with no terminal share ends its optional route searches at the
soft deadline and returns its best complete candidate; the timed Default
floor work inside Max, the finishing steps and the rescues keep the grace
([Time limits](routes-and-methods.md#time-limits)). Default, APNG frames and
streams with a terminal share are unchanged.

Each file run by the committed build and the new build in turn, 10 seconds
apart after a 15-minute cool-down:

| Files | Bytes | Larger / smaller | Seconds past the timeouts before | After |
| --- | ---: | ---: | ---: | ---: |
| 9 single-stream | −17 | 1 / 4 | 8.6 | 0.2 |
| 10 APNGs | −9 | 4 / 2 | 0.8 | 0.9 |
| All 19 | −26 | 5 / 6 | 9.4 | 1.2 |

No file ran past its hard stop in either build. The executable's size is
unchanged.

### Rows that grew

| File | Allowance | Bytes | Elapsed before | Elapsed after |
| --- | ---: | ---: | ---: | ---: |
| `2885870_412485_….png` | 10 s | +13 | 10.4 s | 9.5 s |
| `BNDT_on_X____stack__https___t_co_3VRfGVC7bX____X.png` | 10 s | +7 | 9.6 s | 10.1 s |
| `clock.png` | 10 s | +2 | 9.9 s | 9.9 s |
| `2715650_284409_….png` | 56 s | +1 | 56.3 s | 56.2 s |
| `3d2.png` | 29 s | +1 | 28.5 s | 28.4 s |

The four APNGs are run-to-run variation, as the change does not reach APNG
frames: the committed build alone gave `2885870_412485_….png` 286,490 bytes
in one batch and 286,377 in the next. The BNDT PNG, in six runs per build,
gave 828,656–828,663 bytes before and 828,663–828,666 after, both with a
median of 828,663. `animation_icos4d.ref.png`, 315 bytes larger under the
every-mode form, gave 1,467,005–1,467,010 before and 1,467,002–1,467,006
after in six runs each.

### Guard and benchmark samples

Run on the new build after the change, with scratch states and reports.

- **Benchmark sample.** 68 files, each run by the previous and the new build
  in turn, 10 seconds apart: the smallest and the largest file of each format
  and family in the DeflOpt and deft4j benchmarks (62), and six size-spaced
  files of the APNG benchmark. The new build is 103 bytes smaller in all
  (70,072,514), with 5 files larger and 8 smaller, no errors, no file above
  Default and none past its hard stop. Time past the timeouts fell from 30.0
  to 16.7 seconds; what is left is on large single-image PNGs with a terminal
  share, such as `Partnership_Card___John_Lewis_Finance.png` at 147 seconds
  of 141 in both builds. The larger files are `bonemetal_224px.png` +10,
  `findword.zip` +4, `csgoChat_128_hugs.png` +3, `Lines.playdate-pulp.zip` +1
  and one APNG sticker +1; three of them are APNGs, which the change does not
  reach.
- **Defluff.** All 66 pairs complete with no miss, each byte-identical to the
  published row.
- **Hundred-file guard.** 13 of 100 floors fail, all 10-second Max rows on
  single-image PNGs. Rerunning the 13 under the saved builds shows where
  each first fails (bytes over the floor; – holds the floor):

| File | Before `de21bf8` | `de21bf8` | `3f08166` | This change |
| --- | ---: | ---: | ---: | ---: |
| `medium/wolf.png` | – | – | – | +23 |
| `medium/RAW1.png` | +1 | – | +19 | +18 |
| `css-ig-net/art.png` | – | +5 | +5 | +5 |
| `css-ig-net/motorcycle.png` | – | +4 | +4 | +4 |
| `css-ig-net/dossier-blue-papier-fs8.png` | +26 | +20 | +20 | +20 |
| `oxipng/rgb_16_should_be_grayscale_8.png` | +26 | +26 | +26 | +26 |
| `PngSuite/ctzn0g04.png` | +25 | +25 | +25 | +25 |
| `oxipng/interlaced_0_to_1_other_filter_mode.png` | +23 | +23 | +23 | +23 |
| `css-ig-net/sample_69-fs8.png` | +13 | +12 | +12 | +12 |
| `css-ig-net/sample_64-fs8.png` | +12 | +12 | +12 | +12 |
| `css-ig-net/sample_55-fs8.png` | +11 | +11 | +11 | +11 |
| `medium/parachute.png` | +6 | +5 | +5 | +5 |
| `css-ig-net/bomb.png` | +6 | +5 | +5 | +5 |

Twelve fail without this change, and none is a route that stopped being
reached. The oldest saved build is `5a888447…`, of
[12 December](#search-trials-12-december); a failure passes when any of
three attempts does, so a row at the edge of a window can pass one build and
fail the next, as `motorcycle.png` does.

- **Eight are the deadline-bound rows of earlier entries**, which return
  with more time: the two `oxipng` rows of
  [23 November](#benchmark-regressions-23-november), and `motorcycle.png`,
  `parachute.png`, `bomb.png` and the three `sample_…-fs8.png` rows of
  [5 December](#deadline-rows-5-december).
- **`ctzn0g04.png` is a floor no longer offered**: its 25 bytes came from
  the uncompressed text chunk rewrite, which `a3b670c` removed.
- **`art.png` and `RAW1.png` are 10-second windows** that the two earlier
  changes moved inside the allowance. Each repeats on three runs per build
  at 10 seconds and returns at 20 and 40:

| File | 10 s | 20 s | 40 s | Elapsed at 10 s, before → now |
| --- | ---: | ---: | ---: | --- |
| `css-ig-net/art.png` | +5 | 0 | 0 | 10.1 → 9.8 s |
| `medium/RAW1.png` | +18 | −1 | −1 | 12.4 → 9.9 s |

- **`dossier-blue-papier-fs8.png` has a floor its own build does not
  repeat.** Every saved build gives 15,472 bytes at 10, 20 and 40 seconds,
  including `773dd264…` (`05bf9e1`), from before the floor. The floor of
  15,452 came from the 4 December report's build `0b23eab1…` (`611116d`);
  rebuilt from that commit, the executable has the same hash and gives
  15,472 at 10 seconds twice and at 20. The floor was one run's result and
  is kept.

### Accepted loss

`medium/wolf.png` at 10 seconds is 37 bytes larger than the previous build's
result, in every one of six runs per build, and was accepted. Its early
lineage runs one source-max search from 0.2 seconds to its stop, and that
search gains about 40 bytes between 10 and 11 seconds of work; the previous
build crossed that only by searching for 11.6 seconds. The finishing steps
after the search take 11 ms, so no step that keeps the grace holds those
bytes. A longer allowance recovers them:

| Allowance | Previous build | Elapsed | New build | Elapsed |
| --- | ---: | ---: | ---: | ---: |
| 10 s | 11,216 | 11.6 s | 11,253 | 9.9 s |
| 11 s | not run | | 11,211 | 11.0 s |
| 20 s | 11,212–11,213 | 22.4 s | 11,210 | 20.0 s |
| 40 s | 11,211 | 43.9 s | 11,210 | 40.0 s |

The 10-second row is six runs per build, the 20 and 40-second rows three,
and the 11-second row one. Default gives 11,271 bytes. The guard floor of
11,230 bytes is kept.

<a id="m16-inside-the-allowance-14-december"></a>

## Default re-plans inside the allowance on 14 December 2026

### Starting state

After [13 December](#terminal-stage-13-december) (`de21bf8`, build
`02c1625b…`), Max's Default re-plans
([M16](routes-and-methods.md#m16-default-re-plans)) still started whatever
the deadline: on a stream once its allowance was spent, and on the whole file
after a pass the deadline cut, each Default pass with the full allowance. On
APNGs they were most of the time past the timeout.

### Causes

A build with switches ran 19 deadline-bound files (10 APNGs, 5 PNGs, 2 GZIP
and 2 ZIP files; 4.65 MB of output, 346 seconds of allowance) under each
setting, 10 seconds apart after a 15-minute cool-down. The reserve, by which
Max's passes end before the timeout, was passed in from Default's time
measured on the file beforehand:

| Setting | Bytes | Seconds past the timeouts | Files past the hard stop |
| --- | ---: | ---: | ---: |
| As committed | 0 | 30.7 | 4 |
| No Default run starts after the timeout | +765 | 16.4 | 0 |
| The same, reserve of Default's time | +481 | 13.8 | 0 |
| The same, reserve of twice Default's time | +381 | 9.3 | 0 |
| The same, reserve of the grace | +392 | 0.6 | 0 |

- **Dropping the late runs alone loses their bytes.** On the 10 APNGs it cost
  364 bytes, and a reserve of twice Default's time 25.
- **A reserve of the grace gives up search time.** Most files then ended
  0.3–0.7 seconds before the timeout, and `animation_icos4d.ref.png` 6
  seconds before its 73.
- **The single-stream files' overrun is other work.** On the 9 files that are
  not APNGs, dropping the late runs saved 1.5 of 15.6 seconds; the rest is
  M15's passes and late closes.
- **`BNDT_on_X____stack__https___t_co_3VRfGVC7bX____X.png` has two results at
  10 seconds**, near 828,459 and 828,698 bytes. In six runs per setting the
  committed build reached the smaller in four, and the reserve settings
  almost never; at 20 and 40 seconds every setting reached 828,459 or less.

### Accepted change

A Max run starts with Default's own run over the file and times it. Max's
passes then have the allowance that is left less twice that time, at most
half of what is left, and no Default run of M16 starts after the file's
timeout, on a stream or on the file; one that is running finishes. The pass
that collects the fixed points beside the search still runs, as it only
installs finished work. Default's first result is kept as a competitor and
is the first pass of the rerun beside Max
([M16](routes-and-methods.md#m16-default-re-plans)). Default is unchanged.

A run the timeout cuts can now end above `Default --repeat`, which was
accepted: `--repeat` is the way to those bytes.

Each file run by the committed build, the switch build with the reserve
passed in and the new build in turn, 10 seconds apart after a 15-minute
cool-down:

| Build | Bytes | Larger / smaller | Seconds past the timeouts | Files past the hard stop |
| --- | ---: | ---: | ---: | ---: |
| As committed | 0 | – | 26.7 | 4 |
| Reserve passed in, twice Default's time | +18 | 10 / 3 | 9.3 | 0 |
| Measured reserve | +28 | 8 / 2 | 9.5 | 0 |

On the 10 APNGs the measured reserve is 57 bytes larger and the time past
the timeouts fell from 11.3 to 0.8 seconds; on the other 9 files it is 29
bytes smaller, and 15.5 seconds fell to 8.8. Measuring Default's time with a
run of its own, which takes that time from Max's search, cost nothing that
these runs resolve against passing the reserve in. The executable is 16
bytes larger.

### Rows that grew

Each lost a Default re-plan that had started after the timeout; these are
single runs.

| File | Allowance | Bytes | Elapsed before | Elapsed after |
| --- | ---: | ---: | ---: | ---: |
| `1217060_193913_….png` | 11 s | +30 | 13.8 s | 11.1 s |
| `2885870_412485_….png` | 10 s | +23 | 12.3 s | 10.3 s |
| `skinsrc.zip` | 10 s | +19 | 11.8 s | 11.0 s |
| `2715650_284409_….png` | 56 s | +4 | 58.0 s | 56.2 s |
| `2285820_293640_….png` | 10 s | +3 | 10.8 s | 10.1 s |
| `asyoulik-gzip.txt.gz` | 10 s | +3 | 10.3 s | 10.3 s |
| `clock.png` | 10 s | +2 | 10.3 s | 9.8 s |
| `WindowsBatchFileMarkup.tmbundle.zip` | 10 s | +1 | 11.5 s | 11.3 s |

`BNDT_on_X____stack__https___t_co_3VRfGVC7bX____X.png` was 52 bytes smaller
in this batch, where the committed build's run reached its larger result,
and `animation_icos4d.ref.png` 5 bytes smaller.

### Not changed

The hundred-file guard and the published benchmark reports were not rerun.
M15's passes and the late closes still run past the timeout on single-stream
files. With `--repeat`, each Max run starts with a Default run, which was
not measured.

<a id="terminal-stage-13-december"></a>

## Terminal stage inside the allowance on 13 December 2026

### Starting state

Since [12 December](#search-trials-12-december) (`2b3a97f`, build
`5a888447…`) the Max-only searches start nothing after a stream's soft
deadline. Under its search share,
[G0t](routes-and-methods.md#g0t-max-terminal-share) then left a stream's
terminal stage only the allowance after the primary deadline: the last fifth
on a standalone stream and the last twentieth on an APNG frame. Four sample
rows grew for that reason.
[M14](routes-and-methods.md#m14-replaced-candidate-close) still closed every
candidate its sweeps had replaced after the last sweep, running into the
grace.

### Causes

A build with switches ran 14 deadline-bound files (11 APNG and 3 PNG; 3.48 MB
of output, 296 seconds of allowance) under each setting, 10 seconds apart
after a 15-minute cool-down. Together the files ran 18.3 seconds past their
timeouts (19.2 in the first batch, which measured the first setting):

| Setting | Bytes | Seconds past the timeouts |
| --- | ---: | ---: |
| Primary deadline earlier by the grace | −216 | +5.9 |
| Closes between the sweeps, primary deadline unchanged | +334 | −3.9 |
| Both | −179 | −3.9 |
| Both, and no close starting after the soft deadline | −71 | −5.4 |

- **An earlier primary deadline alone lengthens the run.** The longer sweeps
  replace more candidates, and M14 closed each of them after the soft
  deadline. On `animation_icos4d.ref.png` at 73 seconds (8 lanes of 6 frames,
  slices of 11.7 seconds with 1.3 seconds of grace), one frame ran 41 sweeps
  where it had run 9, and its closes took 1.4 seconds after the soft
  deadline where they had taken 0.4. The file ran 3 seconds longer.
- **Closes between the sweeps alone take the sweeps' time.** With the
  primary deadline unchanged they share a frame's last twentieth.
- **The last frame of each APNG lane holds the rest of the file's grace**, 8
  seconds on that file, so a move by the whole grace halved its primary
  window.

### Accepted change

Under the search share the primary deadline moves earlier by the call's
grace, by no more than the grace a stream of its allowance has on its own and
no more than half the primary window. A stream that finalizes replaced
candidates closes each sweep's replaced candidates before the next sweep, and
starts another sweep only while the time left before the soft deadline
exceeds the longest close so far
([M14](routes-and-methods.md#m14-replaced-candidate-close)). The closes owed
at the deadline are then one sweep's. Default is unchanged, and so is a Max
search that ends before its timeout.

On the 14 files the output is 179 bytes smaller and the time past the
timeouts falls from 18.3 to 14.4 seconds. Two small PNGs whose Max run
finishes write the same bytes. The shipped executable stays 1,205,792 bytes;
its code grows by 3,948 bytes.

### Rows that grew

On the 14 files, `animation_icos4d.ref.png` grows by 17 bytes and
`Lotus-buddha-APNG-animation.png` by 1 bit.

The size-spaced sample of [12 December](#search-trials-12-december) then ran
on the change's build `02c1625b…` against that entry's build:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | No misses; identical |
| DeflOpt, 34 files | One miss, the strict-policy floor `sample-green-400x300.png`. Default identical. Max: 32 identical, `parachute.png` 1 byte smaller, `BNDT…png` 4 bytes larger; Max never above Default; 27.3 → 25.5 seconds past the timeouts |
| Timed deft4j, 48 files | No misses. 38 identical, 7 smaller and 3 larger; −52 bytes / −417 bits; 63.7 → 60.3 seconds past the timeouts |

The four rows that grew on 12 December return: `clock.png` 22,996 → 22,985
bytes, `Animated.png` 5,875 → 5,873, `rings1.png` 1 bit and `parachute.png`
7 bits.

The four larger rows were rerun alone, 10 seconds apart after a 15-minute
cool-down, alternating the two builds, three times each; the two that
repeated, also with more time:

| Row | Allowance | Before | With the change | Run time | At 2× | At 4× |
| --- | ---: | --- | --- | --- | --- | --- |
| `apng-large/animation_icos4d.ref.png` | 73 | 1,466,990 bytes | 1,467,006–1,467,009 | 76.1 → 74.7 | 1,466,882 | 1,466,590 |
| `apng-medium/Lotus-buddha-APNG-animation.png` | 14 | 146,215 bytes / 1,161,969 bits | 146,215 / 1,161,970 | 14.1 → 13.5 | 146,213 / 1,161,951 | |
| `8x8-zip/Lines.playdate-pulp.zip` | 19 | 22,547 bytes | 22,546–22,547 | 19.9 → 20.0 | | |
| `medium/BNDT…png` | 10 | 828,458–828,464 bytes | 828,458–828,462 | 12.0 → 12.0 | | |

- **Host variation.** `Lines.playdate-pulp.zip` and `BNDT…png` overlap
  between the builds.
- **The change.** `Lotus-buddha-APNG-animation.png` is 1 bit larger on every
  run and returns at twice the allowance. `animation_icos4d.ref.png` is 16 to
  19 bytes larger (0.0012%) on every run and ends 1.4 seconds sooner: the
  closes that ran in each frame's grace now share the frame's slice with the
  sweeps. At twice the allowance it is 108 bytes below the earlier build's
  result at 73 seconds. The loss is accepted for the shorter run.
- **Six more of the 14 files**, once each: four APNGs are 4 to 93 bytes
  smaller and `drive-blue-disk-fs8.png` 1 byte, and a 286 KB APNG is 1 byte
  larger with 23 fewer Deflate bits and ends 0.6 seconds sooner.

### Not changed

- The reference misses, all strict-policy floors.
- M14's last step, which still closes in the grace the kept candidates it
  could not start and any replaced candidate a deadline left unclosed. With
  no close starting after the soft deadline the 14 files run another 1.5
  seconds shorter and 108 bytes larger, half of that on one APNG.
- M16's Default passes and the routes' use of the grace.
- The APNG lanes and frame slices.
- The hundred-file guard was not rerun, and guard floors are not lowered.

<a id="search-trials-12-december"></a>

## Search trials at the timeout on 12 December 2026

### Starting state

The reports of 11 December come from `66f81265…` (`2541bb1`). Their Max rows
run further past their timeouts than a month earlier. Rows by where they
ended, counting a row within the first twentieth of its grace as at the
timeout:

| Benchmark | Report | Finished early | At the timeout | In the grace | Past the hard stop | Seconds past the timeouts |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| DeflOpt Max, 957 rows | 10 November | 549 | 9 | 395 | 4 | 642 |
| | 11 December | 299 | 99 | 487 | 72 | 783 |
| Timed deft4j, 1,621 rows | 10 November | 1,135 | 36 | 445 | 5 | 826 |
| | 11 December | 861 | 107 | 610 | 43 | 1,027 |
| APNG Max, 2,431 rows | 8 December, a 20 November build | 61 | 2,035 | 335 | 0 | 200 |
| | 11 December | 100 | 121 | 1,749 | 461 | 4,918 |

### Causes

An instrumented `2541bb1` logged every call, schedule stage and step with its
thread and time on eight files. On a 306 KB APNG at 56 seconds, R21 was in
flight at its frames' soft deadlines for 55 seconds of thread time over 54
frame calls, and 47 of the 60 frame calls ended past their own hard stop.

A build with switches then turned four behaviors off, one after another, on
14 deadline-bound files (5 PNG, 2 GZIP, 2 ZIP and 5 APNG; 187 seconds of
allowance), 10 seconds apart. Together the files ran 32.4 seconds past their
timeouts:

| Work after the timeout | Seconds | Bytes it earns |
| --- | ---: | --- |
| R6–R11, R21 and R22 starting blocks and proposals | 7.3 | 84, on three APNGs |
| M16's Default passes | 9.0 | 508, which a Default `--repeat` over the output returns |
| M14's closes of kept candidates | 1.9 | 62 |
| Routes in flight, which poll only the hard stop | 14.2 | Not measured |

The byte column leaves out `BNDT…png`, which ends near 828,465 or 828,700
bytes under every setting.

### Accepted change

R6–R11, R21 and R22 start no block and no proposal after the soft deadline of
the stop they poll, and R22 no finishing search. The trial in flight finishes
under the hard stop, and a block search the soft deadline cut short is not
remembered as empty ([Time limits](routes-and-methods.md#time-limits)).
Default runs none of these searches, and a search that ends before its
timeout is unchanged.

On the 14 files the time past the timeouts falls from 32.4 to 25.0 seconds
and the files past their hard stop from six to four; the 306 KB APNG ends at
57.9 seconds instead of 64.1. Eight small PNGs whose Max run finishes write
the same bytes in the same time. The shipped executable is 1,205,792 bytes,
one page more than 1,189,376, for 504 bytes of code.

### Rows that grew

On the 14 files, three APNGs grow: 3 bytes each on two at 10 seconds, and 78
on the 306 KB one at 56 seconds.

A size-spaced sample of each benchmark, two files per format and family, then
ran on the change's build `5a888447…` against the 11 December reports:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | No misses; identical |
| DeflOpt, 34 files | One miss, the strict-policy floor `sample-green-400x300.png`. Default identical. Max: 32 identical, `BNDT…png` 237 bytes smaller, `parachute.png` 5 bits larger; Max never above Default; 29.4 → 27.3 seconds past the timeouts |
| Timed deft4j, 48 files | No misses. 40 identical, 2 smaller and 6 larger; −19 bytes / −165 bits; 69.7 → 63.7 seconds past the timeouts |

The six larger rows were rerun alone, 10 seconds apart, alternating the build
before the change (`b0d7819c…`, `9917128`) and the change's build, three
times each and twice for `3d2.png`; the four that repeated, also with more
time:

| Row | Allowance | Before | With the change | Run time | At 2× | At 4× |
| --- | ---: | --- | --- | --- | --- | --- |
| `apng-medium/clock.png` | 10 | 22,989–22,991 bytes | 22,995–22,997 | 11.6 → 10.3 | 22,992 | 22,990 |
| `apng-small/Animated.png` | 10 | 5,873 bytes / 41,342 bits | 5,875 / 41,366–41,369 | 11.3 → 10.1 | 5,875 / 41,361 | 5,873 / 41,352 |
| `imageworsener/rings1.png` | 10 | 83,193 bits | 83,194 | 11.4 → 10.4 | 83,193 | |
| `medium/parachute.png` | 10 | 2,474 bytes / 14,905 bits | 2,474 / 14,910 | 11.8 → 11.8 | 2,473 / 14,903 | |
| `8x8-zip/Lines.playdate-pulp.zip` | 19 | 22,546–22,567 bytes | 22,550–22,554 | 19.2 → 19.2 | | |
| `apng-large/3d2.png` | 29 | 363,926–363,934 bytes | 363,926–363,927 | 30.4 → 30.4 | | |

- **Host variation.** `Lines.playdate-pulp.zip` and `3d2.png` overlap between
  the builds.
- **The change.** The first four give the same result on every run: bits the
  searches used to find after the timeout. `rings1.png` and `parachute.png`
  return at twice the allowance. The two APNGs need four times: the build
  before the change gives `clock.png` 22,983 bytes at 20 seconds and
  `Animated.png` 5,873 bytes and 41,342 bits at 20 and 40.
- **Why APNG frames return slowly.** Under its search share,
  [G0t](routes-and-methods.md#g0t-max-terminal-share) gives terminal work the
  allowance after the primary deadline and the grace: the last fifth and the
  grace on a standalone stream, the last twentieth and the grace on an APNG
  frame. The Max-only searches now have only the part inside the allowance,
  which on a frame is the smaller part.

### Not changed

- The reference misses, all strict-policy floors.
- M16's Default passes, M14's closes and the routes' use of the grace, which
  are the other three rows of the table under Causes.
- G0t's shares.
- The hundred-file guard was not rerun, and guard floors are not lowered.

<a id="deadline-rows-5-december"></a>

## Deadline rows after parallel planning on 5 December 2026

### Starting state

The reports of 4 December come from `0b23eab1…` (`611116d`), which runs
planning steps on worker threads after R22 (`9940a90`). Against the DeflOpt
reports from `773dd264…` (`05bf9e1`) and the Defluff and deft4j reports from
`01b1b0cc…` (`3973051`):

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | No misses; identical |
| DeflOpt, 1,914 rows | 3 misses, the strict-policy floors. Default identical, in 152 seconds against 235. Max 39 smaller and 28 larger in bytes, 22 and 6 more in bits only; −24 bytes / −186 bits; time 8,008 → 8,020 seconds; Max never above Default |
| Timed deft4j, 1,621 rows | 12 misses, the same rows. 52 smaller and 41 larger in bytes, 34 and 11 more in bits only; −901 bytes / −7,174 bits; time +0.1% |
| Hundred-file guard | 86 of 100: `rgb_16_should_be_grayscale_8.png` +26 bytes, `interlaced_0_to_1_other_filter_mode.png` +23 and `Mittens.png` +6 from [23 November](#benchmark-regressions-23-november); the eight R21 rows of [2 December](#beside-fixed-points-2-december); and `RAW1.png` +23, `art.png` +5 and `icone_windows-fs8.png` +3 |

The first deft4j stage shared the Mac with other work on a hot CPU, and its
deadline losses did not repeat alone; the deft4j report comes from a second
run of that stage alone, after a 15-minute cool-down. The first stage had also
recorded its losses in the guard and pushed 12 older cases out. The guard was
rebuilt from its copy before the run by recording only the regressions of the
DeflOpt run and of the second deft4j run. That adds `RAW1.png` and `art.png`
and drops the oldest two cases, `Symbols.playdate-pulp.zip` and `compose.png`.

### Causes

- **Reference misses.** Unchanged
  [strict-policy floors](#reference-misses-30-september).
- **Host heat.** The 69 Max rows larger in bytes than their reports, +755
  bytes in the benchmark, were rerun alone after a 15-minute cool-down, 10
  seconds apart, at their allowances, on three builds:

| Build | Rows at or below their reports | Bytes against the reports |
| --- | ---: | ---: |
| `3973051` | 52 | +239 |
| `9940a90`, R22 | 54 | +29 |
| `611116d` | 47 | +67 |

  Two rows carry most of the spread: `interlaced_palette_8_should_be_grayscale_8.png`,
  169 bytes larger on `3973051` alone, and `IMG_8555.png`. Without them the
  builds are +6, +6 and +37 bytes. The 10 Playdate ZIPs are at or below their
  reports on every build.
- **Deadlines.** The 22 rows still larger on `611116d` and the 11 guard rows
  not yet passing were rerun with more time, each beside the build that set
  its floor or report. At twice the allowance 21 reach it on `611116d`,
  together −435 bytes / −3,446 bits. Bytes against the floor for the rest,
  `611116d` / floor build:

| Row | Floor build | 2× | 4× | 8× |
| --- | --- | --- | --- | --- |
| `rgb_16_should_be_grayscale_8.png` | `bf80a75` | +26 / +26 | 0 / 0, 2 bits larger | |
| `interlaced_0_to_1_other_filter_mode.png` | `bf80a75` | +23 / +23 | −2 / −1 | |
| `Mittens.png` | `08515bc` | +6 / +6 | −3 / +1 | |
| `sample_64-fs8.png` | `08515bc` | +12 / +2 | +12 / 0 | −4 / 0 |
| `sample_69-fs8.png` | `08515bc` | +12 / 0 | 0, 6 bits smaller / 0 | |
| `sample_55-fs8.png` | `08515bc` | +11 / 0 | −13 / 0 | |
| `parachute.png` | `08515bc` | +5 / 0 | −1 / 0 | |
| `f03n0g08.png` | `08515bc` | +3 / 0 | 0, 3 bits smaller / 0 | |
| `bomb.png` | `08515bc` | +6 / +6 | +3 / +3 | 0 / 0 |
| `IMG_8555.png` | `05bf9e1` | +255 / −111 | −211 / −211 | |
| `sample_59-fs8.png` | `05bf9e1` | +2 / +2 | −9 / −9 | |
| `grayscale_alpha_8_should_be_grayscale_8.png` | `05bf9e1` | +2 / +2 | +2 / +2 | |
| `sample_60.png` | `3973051` | 0 / +1 | −4 / +1 | |

  The 23 November and R21 rows behave as those entries found: the faster
  search lands elsewhere at 10 and 20 seconds, and more time returns to or
  below the floor. Over the 13 rows at four times the allowance, `611116d`
  ends 226 bytes below the floors and the floor builds 214.
- **`bomb.png`, between 28 and 30 November.** The builds of 22, 24 and 28
  November reach its 3,198-byte floor at 10 seconds; every build from 30
  November (`978f67d0…`), when R21 and M16 landed, gives 3,204, which the
  reports have carried since. At 80 seconds `611116d` completes its search in
  54 seconds at the floor, where `08515bc` takes 74.
- **Older builds overran the deadline on `IMG_8555.png`.** Every build runs
  past the 10-second allowance on this 846 KB image, the older ones further:
  in the reports 21.8 seconds on `05bf9e1` against 19.3 on `611116d`, and alone
  22.4–22.6 seconds on `3973051` and `9940a90` against 16.3. At 20 seconds
  `05bf9e1` ran 34.4 and `611116d` 24.9. With four times the allowance both
  end at 845,803 bytes.
- **`grayscale_alpha_8_should_be_grayscale_8.png`, a basin.** In six runs at
  10 seconds `05bf9e1` gives its floor three times and 4–7 bytes more
  otherwise, 3 bytes larger on average; `611116d` gives +3 every time. Both end
  2 bytes above the floor at 20 and 40 seconds.

### Benchmark change

From the next run each benchmark rests before every Columbo run for as long
as the previous run took, clamped to 1–5 seconds, and its report says so. A
first run rests 5 seconds. A throttled CPU gets less done before a Max
deadline, so runs back to back on a hot CPU land in basins of less work. The
rest lies outside every measured time. From the 4 December states it adds
about 6.9 hours across the five benchmarks, 3.4 of them in APNG Max, whose
runs mostly exceed 5 seconds.

### Measured and not adopted: every placement of R1b's completion

[R1b](routes-and-methods.md#strict-distance-completion-r1b) completes a
strict distance code with a uniform code of depth 1–4 over a run that ends at
the used symbol. Pricing every run of each depth that covers the used symbol
changed none of the 25 miss cases in Default and Max. On
`sample-green-200x200.png` Columbo's block header is 118 bits against the
reference's 116: completing the reference's one-symbol distance code takes
one more code-length entry, and with Columbo's code-length code, already
optimal for that sequence, the entry costs exactly those 2 bits.

### Not changed

- The reference misses, all strict-policy floors.
- R21, R22 and parallel planning. Every row given more time reaches its
  floor, or ends where the floor's own build ends, so no route became
  unreachable. Against the reports before them, DeflOpt Max is 24 bytes
  smaller and deft4j 901, in the same time.
- Guard floors, which are not lowered.

<a id="beside-fixed-points-2-december"></a>

## Fixed points beside the search on 2 December 2026

### Starting state

The reports of 1 December come from `773dd264…` (`05bf9e1`). Against the
reports of 30 November from `978f67d0…` (`965d3f8`):

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | No misses; identical |
| DeflOpt, 1,914 rows | 3 misses, the strict-policy floors: `T_Grass.png` in Default and `sample-green-400x300.png` in both modes. Default identical. Max 30 rows smaller and 15 larger in bytes, 10 and 14 more in bits only; −444 bytes / −3,534 bits; time 8,354 → 8,008 seconds. Every larger row was cut by its 10-second deadline; Max never above Default |
| Hundred-file guard | 89 of 100: the three deadline-bound rows of [23 November](#benchmark-regressions-23-november), `rgb_16_should_be_grayscale_8.png` +26 bytes, `interlaced_0_to_1_other_filter_mode.png` +23 and `Mittens.png` +6, and the eight R21 rows below. `054-Psyduck-1.png` passes again |

### Causes

- **Reference misses.** Unchanged
  [strict-policy floors](#reference-misses-30-september).
- **R21, a path cut elsewhere.** Eight small PNGs that Max takes to the
  deadline fail the guard; seven were already larger in the 30 November
  reports and are unchanged in this state. Reruns of the builds since 28
  November at 10 seconds put seven on R21's code-length code proposals
  (`a175fa8`): `motorcycle.png` went from 5,677 to 5,701 bytes there. On
  `sample_42-fs8.png` R21 is 8 bytes smaller and `d014b72` then 12 larger.
  With more time each returns to or below the 28 November build's result
  (`32f30554…`), so no route became unreachable. Bytes against that build:

| Row | 10 s | 20 s | 40 s | 80 s |
| --- | ---: | ---: | ---: | ---: |
| `motorcycle.png` | +22 | +1 | −1 | |
| `sample_69-fs8.png` | +13 | +12 | 0, 5 bits smaller | |
| `sample_55-fs8.png` | +12 | +12 | −3 | |
| `sample_64-fs8.png` | +12 | +12 | +12 | −4 |
| `parachute.png` | +6 | +6 | −1 | |
| `sample_42-fs8.png` | +4 | −8 | −8 | |
| `f03n0g08.png` | +3 | +3 | 0, 3 bits smaller | |
| `bomb.png` | +1 | 0 | 0 | |

- **The split refinement record (`05bf9e1`), cut elsewhere.** A refinement
  the record skips would have found the bits it records: its key covers the
  block, the cut, the alignment and the options the search depends on. Only
  the deadline lands elsewhere. `interlaced_rgba_16_should_be_rgba_16.png` is
  16 bytes larger at 10 seconds, 51 at 20 and equal at 40, and
  `OwlAlpha-0.5.png` 2, 9 and 4 bytes larger at 10, 20 and 40 seconds and
  equal at 80.
- **The rerun beside Max (`b74c6f4`).** Six rows lost bytes, in all three
  runs alone: `sample_70-fs8.png` 15, `interlaced_rgba_8_should_be_rgb_8.png`
  13, `sample_65-fs8.png` 7, `drive-blue-usb-fs8.png` 5, `basi3p08.png` 3 and
  `trucsenvrac2-fs8.png` 1. Five more lost 2–5 bits. Most stay larger with
  more time: `sample_70-fs8.png` is 9 bytes larger at 20 seconds and 19 at 40,
  and `basi3p08.png` finishes in 19–22 seconds 3 bytes larger; only
  `sample_65-fs8.png` recovers, at 40 seconds.
  `interlaced_rgba_8_should_be_rgb_8.png` is the loss accepted on
  [1 December](routes-and-methods.md#m16-default-re-plans). Before
  `b74c6f4`, each stream ran Default's fixed point from the smallest of Max's
  forms of Default's result, and those can be smaller than Default's own
  result. On `sample_70-fs8.png` Max's closed slid endpoint is a 14,323-byte
  stream against Default's own 14,340, and its fixed point reached 14,301.
  `b74c6f4` left the fixed point to Default rerun by hand from the source,
  which stops at 14,332.
- **Host timing.** The other 16 larger rows were run alone with the builds
  before and after: each gives the same result or spreads that overlap, and
  `Cherry512.png` ends 3 bits smaller.

### Accepted change

When Default reruns the file beside Max, each stream of Max's first pass now
starts its Default fixed point on a thread of its own as soon as its Default
endpoints are final, from the same start as before `b74c6f4`. The run collects
the fixed points after the file passes and the rerun. Each that ended
strictly smaller than the stream Max's search ended with replaces that stream,
matched by content, in Default passes over the result. A Default fixed point
is final, so it is compared last and never becomes a parent, as Default's slid
endpoint already is
([routes and methods](routes-and-methods.md#m16-default-re-plans)).

| Check | Result |
| --- | --- |
| The 11 rows that lost to `b74c6f4`, against `978f67d0…` | The six that lost bytes and `butterfly.png` equal in bytes and bits; `basn6a16.png`, `bgan6a16.png` and `bgyn6a16.png` 4 bits larger, `filmreel.png` 2 |
| Every eighth DeflOpt Max row, 120, against `773dd264…` | 3 smaller, none larger: −29 bytes / −235 bits (`sample_70-fs8.png` −15, `interlaced_rgba_8_should_be_rgb_8.png` −13, and a byte of timing on `clegg.png`). Wall 1,007.1 → 1,006.2 seconds, CPU +1.3% |
| Six large single-image PNGs at 10 seconds, twice each | Bytes within the earlier build's spread; wall 181.0 → 182.4 seconds (+0.8%), user CPU +15.6% |
| Default on the 120 files | Byte-identical |

The second and third rows measured the change before it was trimmed to keep the
executable's pages. The trimmed form gives the same 11 rows and, on the large
images once each, 1.7% more wall time and 15% more CPU. Rust tests passed in
release mode, with formatting and all-target Clippy, and so did the ignored
private-corpus tests; two tests cover the order. The shipped executable is
1,073,872 bytes, 16 more, on the same pages.

### Measured and not adopted: the fixed point joined at the stream

Joining the fixed point at the stream, where it competes with Max's candidate,
recovered all 11 rows, bits included, and took 7.7% less wall time on the
large images. But on `IMG_8555.png` the main lineage's fixed point, a
845,207-byte stream, beat the early lineage's 845,429 at the PNG level. The
file passes leave a Default fixed point unchanged, so they no longer re-planned
the early lineage's result, which they take to 844,965. The file ended 242
bytes larger, in every run.

### Not changed

- The reference misses, all strict-policy floors.
- R21 and the split record. Their losses are deadline-bound and every route
  stays reachable; the 1 December state is 444 bytes smaller over DeflOpt's
  Max rows, in 346 fewer seconds.
- `basn6a16.png`, `bgan6a16.png`, `bgyn6a16.png` and `filmreel.png`, 2–4 bits.
  The fixed point won there only as the parent of later passes, which is what
  cost `IMG_8555.png` its 242 bytes.
- The deadline-bound rows of 23 November.

<a id="d2-and-r3-kept-24-november"></a>

## D2 and R3 kept on 24 November 2026

### Method audit

An audit of `5ffe227` skipped each step that refines a stream in turn on 120
Default rows, every eighth row of the DeflOpt benchmark, and the two weakest
together on all 957:

| Skipped | Rows | Bytes | Rows larger / smaller | Share of Default time |
| --- | ---: | ---: | --- | ---: |
| D2, integrated proven feedback | 120 | −1 | 0 / 2 | 1.1% |
| R3, literal/length span | 120 | 0 | 0 / 0 | 0.2% |
| D2 and R3 | 957 | −9 | 4 / 11 | |

Builds without them ran the benchmarks against the 22 November reports from
`77391176…` (`08515bc`), whose outputs `5ffe227` keeps
([entry below](#benchmark-regressions-23-november)). Both steps stay, and no
source changed.

### R3

Without D2 and R3, `basi4a16.png` and `bgai4a16.png` end at 2,822 bytes (21,940
bits) in Max against 2,821 (21,936), at 10 and at 30 seconds. On their path R3
saves one bit, 21,937 to 21,936, and the steps after it end lower from there.
Without R3, `kskinmkr_src.zip` also ends 2 bits larger in Default.

### D2

Without D2, with R3:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | Identical |
| DeflOpt Default, 957 rows | 11 smaller, 3 larger, none by a byte; −9 bytes / −64 bits |
| DeflOpt Max, 957 rows | 40 changed, all at the deadline; reruns match or overlap |
| deft4j Max, 1,621 rows | 78 changed, −120 bytes / −980 bits; 74 at the deadline. The same 12 strict-policy misses |
| deft4j Default, 1,447 rows | 7 smaller by 1–3 bytes (−11), 4 larger by 1–2 (+5) |

The deft4j Default rows are the 837 that complete in Max and the 610 others
under 64 KB. All four completing deft4j Max rows that changed come from D2, on
two alternating runs of each build:

- **`011-Metapod-0.png`.** D2 takes the ordinary route's 1,425 bits to 1,419,
  and the compact payload-tree floor and original-match restoration then reach
  1,413: 423 bytes. Without it, Default ends at 425 bytes and Max, in under a
  second, at 424.
- **`054-Psyduck-1.png`**, `070-Weepinbell-2.png` and `020-Raticate.png`, at
  equal bytes: 2 bits and 1 bit larger, and 1 bit smaller.

D2's other byte gains are in Default, or at the deadline:

- **`128-Tauros-1.png`.** D2 replans the two-block source as one block of 1,008
  bits, exactly 126 bytes; without it, 1,010 bits and 127 bytes in Default.
- **`Dither.playdate-pulp.zip`.** D2 takes stream 28 of 30 from the ordinary
  route's 1,907 bits to 1,906, and the later steps then reach 1,872 bits,
  exactly 234 bytes, against 1,873. The archive is 10,667 bytes against 10,668
  in Max at its 10-second deadline, on both alternating runs, and 10,668
  against 10,669 in Default.
- **`Lines.playdate-pulp.zip`** is a byte larger without D2 in Default and in
  the benchmark's Max row.

On the seven rows smaller without D2, D2's candidate was also strictly smaller
than the ordinary route's, by 1–5 bits; the later steps, which are not
monotone, end lower from the ordinary stream. Which start ends lower shows only
after those steps, so no acceptance rule for D2 separates the two groups. Ten
deadline-bound deft4j rows that grew, mostly small ones, were rerun twice,
alternating with `5ffe227`: nine give the same bytes from both builds, so their
changes were host timing, and the tenth is `Dither.playdate-pulp.zip`.

### Decision

Without D2, Max ends a byte larger on small streams and no completing Max row
gets a byte smaller, against about 1.1% of Default time and −6 to −9 bytes of
Default churn. D2 stays, and the `5ffe227` reports stand.

<a id="benchmark-regressions-23-november"></a>

## Benchmark regressions on 23 November 2026

### Starting state

The reports of 22 November come from `77391176…` (`08515bc`). Against the
reports of [10 November](#stage-grace-10-november) from `cb4641a1…`
(`bf80a75`):

| Benchmark | Result |
| --- | --- |
| Defluff, 66 rows | No misses; 4 smaller, none larger; −3 bytes / −35 bits |
| DeflOpt, 1,914 rows | 4 misses, the strict-policy floors. Default 373 smaller, none larger, −2,062 bytes. Max 306 smaller, 47 larger, −2,593 bytes; time +9.1%. Against `5fcfc85`, Max 14 smaller, 17 larger, +1,454 bytes; Max never above Default |
| Timed deft4j, 1,621 rows | 12 misses, the same rows and deltas. 390 smaller, 51 larger (+307 bytes), net −8,125 bytes; time +8.4%, +28% on the 989 rows that finish |
| Hundred-file guard | 96 of 100 from the benchmark rows: `054-Psyduck-1.png` 1 bit above its floor, `Mittens.png` 6 bytes, and the two deft4j rows below, which carry their 10 November floors |

### Causes

- **Reference misses.** Unchanged
  [strict-policy floors](#reference-misses-30-september).
- **Host timing.** Of the 31 DeflOpt Max rows that changed against `5fcfc85`,
  two passes of each build overlap. `IMG_8555.png` and `BNDT…png` carry
  +1,434 of the +1,454 bytes and spread 60–230 bytes per build; over the 31
  rows `08515bc` averages 47.5 bytes smaller.
- **A faster search, cut elsewhere.** The deadline-bound deft4j losses step
  between `bf80a75` and `f921d47`, and `bf80a75` given twice its time ends on
  the new values. The 8-byte tokens and the memory changes since then made the
  floor-seeded route (M7) about twice as fast, so at 10 seconds `08515bc`
  takes the path that `bf80a75` took at 20. On
  `rgb_16_should_be_grayscale_8.png`, `bf80a75` cut M7 at 920,469 bits in
  10 seconds and its continuation (M7a) reached 919,951; in 20 seconds M7
  reached 920,213 and M7a was cut at 920,115. `08515bc` reaches 920,213 in
  7.45 seconds. More time reaches the old results or comes close:

| Row | `bf80a75` 10 s | `bf80a75` 20 s | `08515bc` 10 s | 40 s | 80 s |
| --- | --- | --- | --- | --- | --- |
| `rgb_16_should_be_grayscale_8.png` | 115,037 | 115,063 | 115,063 | 115,037 | 115,037 |
| `interlaced_0_to_1_other_filter_mode.png` | 115,471 | 115,494 | 115,494 | 115,470 | 115,470 |
| `grayscale_alpha_16_should_be_grayscale_8.png` | 105,613 | 105,631 | 105,631 | 105,620 | 105,620, finished in 78.7 s |
| `serrano.PNG` | 140,942 | 141,034 | 141,007 | 141,007 | 140,947 |
| `Mittens.png` (DeflOpt) | 78,833 | 78,833 | 78,839 | | 78,834 at 20 s |

- **Better intermediates, other basins.** Two small deadline-bound PNGs stay
  larger at four times the allowance on every build since `f921d47`:
  `sample_29-fs8.png` (+5 bytes) and `circlecompass.png` (+1). On
  `circlecompass.png` the faster source max route covers 2 of 4 blocks
  (11,754 bits, was 1 block and 11,772), which equals the deft4j-derived
  source, so no separate source-max lineage starts, and the continuations
  settle at 11,685 bits against 11,677. On `sample_29-fs8.png` the Default
  closing header fit of `aee420c` ends the comparison floor differently, the
  floor-seeded endpoint is smaller (36,872 bits against 36,901), so a
  different set of lineages continues, and it settles at 36,596 against
  36,556. `swatches.png` and `119-Seaking-2.png` are of the same kind: a
  smaller first pass or Default parent whose continuation ends 1–6 bits
  higher.
- **Repeated passes (M15).** The extra time on rows that finish is M15's.
  Against the same source with M15 off, on 423 Max rows of both benchmarks at
  their benchmark timeouts:

| Rows | With M15 | Wall | CPU |
| --- | --- | --- | --- |
| 353 that finish either way | 10 smaller, none larger; −6 bytes / −30 bits | ×1.29 | ×1.21 |
| 70 that M15 runs on (49 to the deadline) | 52 smaller, 1 larger; −74 bytes / −538 bits | ×1.23 | ×1.18 |
| All 423 | 62 smaller, 1 larger; −80 bytes / −568 bits | ×1.26 | ×1.20 |

### Accepted change

Max closed its candidate with R19 and R20 only after the slid Default endpoint
had been compared with it. When the endpoint was smaller, it replaced the
candidate unclosed and was closed twice, and the candidate was never closed,
though R19 and R20 are not monotone in their starting size. Max now closes its
own candidate first and keeps the smallest of the candidate, the endpoints and
their closed forms. The work is the same, and a pass can no longer end above
the old order's result
([routes and methods](routes-and-methods.md#payloadheader-chain-r20)).

| Check | Result |
| --- | --- |
| 619 probed Max runs: the 423 rows above and 196 DeflOpt rows where Max equals Default | The old order replaced the candidate on 16; closing the candidate changed it on 2, and the endpoint or its close was smaller on all 16. No result changed |
| The same 423 rows against `08515bc` | Rows that finish identical in bytes, bits and time; 3 deadline-bound rows within run-to-run variation |
| 15 of the 16 rows where the old order replaced the candidate, against `08515bc` | Identical in bytes and bits; wall 164.1 seconds against 164.2 |
| Hundred-file guard | 96 of 100, the same four: `rgb_16_should_be_grayscale_8.png` +26 bytes and `interlaced_0_to_1_other_filter_mode.png` +23 at 10 seconds, `Mittens.png` +6 bytes, `054-Psyduck-1.png` +1 bit |

Rust tests passed in release mode, with formatting and all-target Clippy;
the private-corpus test of the 21 November endpoint passes. A unit test covers
the order and fails with the old one. The shipped executable is unchanged at
1,040,928 bytes.

### Not changed

- The reference misses, all strict-policy floors.
- The deadline-bound losses to `bf80a75`: the routes stay reachable, and the
  same speed gave the larger part of the −8,125 bytes.
- The path-dependent small losses above. They follow from better intermediate
  candidates in a search that is not monotone, and no rule from the mechanism
  picks the basin that ends smaller.
- M15. It costs 1.29 times the wall time on rows that finish, mostly its
  confirming last pass, for −6 bytes there and −74 on the rows it extends.
  Max is meant to reach the full savings given time, and no test from the
  mechanism shows that a pass will find nothing before it runs.
- `054-Psyduck-1.png`, as on [10 November](#stage-grace-10-november).

<a id="unstarted-kept-candidates-20-november"></a>

## Unstarted kept candidates on 20 November 2026

### Starting state

The APNG reports of 20 November come from `8e28a1d4…` (`f921d47`). Against
the states of 5 November from `44db3bba…` (`f37b2a9`):

| Benchmark | Result |
| --- | --- |
| APNG Max, 2,431 rows | No misses; 1,051 smaller, 994 larger, 386 identical; net −21,221 bytes / −169,963 bits; time per row +0.8% |
| APNG Default, 2,431 rows | Identical; Columbo time −3% |
| DeflOpt, timed deft4j and Defluff | Not rerun; the reports of [10 November](#stage-grace-10-november) stand, with the same strict-policy floors |

A quiet recheck at the benchmark allowance left eight stickers behind their
5 November sizes. A bracket of five builds from `f37b2a9` to `f921d47`, two
passes each from a quiet start, separated their causes.

### Causes

- **Host state.** Six of the eight overlap on every build:
  `239140_100496…png` gives 883 and 752 bytes below deft4j on `f37b2a9` and
  883 and 800 on `f921d47`, and `3543350_395377…png` gives 478 and 428 on
  every build. The first recheck had started just after a busy spell.
- **Unstarted kept candidates.** From `7bfd336` on, `805940_153603…png` ends
  about 135 bytes larger (2,094 bytes below deft4j on `f37b2a9` and
  `f3c1cce`, 1,954–1,964 on the later builds) and `2640280_257833…png` about
  650 (12,449–12,540 against 11,774–11,818). The first run of each frame is
  the same on both sides. `7bfd336` shares the file's grace across the
  parallel frames instead of reserving one second per frame, which had left
  time to rerun timed-out frames: `f3c1cce` reran 41 of 96 timed-out frames,
  `7bfd336` none. A short rerun can end well below a long first run: one
  frame's 150 ms rerun closes at 74,419 bits, its 3–4 second first run at
  74,765. In the long run source max (M12) replaces the floor lineage, which
  M14 keeps. M14 starts the finish of a kept candidate only under the terminal
  G0, and in an `ApngMax` frame the incumbent's finish uses the whole 1/20
  terminal share, so the floor lineage is never finished and about 0.6
  seconds of the frame's grace goes unused. The short rerun never reaches
  source max and closes the floor lineage as its incumbent.
- **Reference misses.** Unchanged
  [strict-policy floors](#reference-misses-30-september).

### Accepted change

M14 now closes each kept candidate whose finish could not start, as the
oldest, together with those the sweeps replaced: with the tree floors under
every Max policy, then with R1c and R13–R18 under a deadline that lets no
route start, in a stream that owns its time as before and now also in an
`ApngMax` frame. A deadline just before the route that replaced such a
candidate would have handed it to those steps, so a longer run keeps what a
shorter run would reach. The closes are linear finalization after the
endpoints are complete, so they can only lower the result. An `ApngMax`
frame's hard stop is its slice plus its share of the file's grace, so the
closes stay within the file's budget
([routes and methods](routes-and-methods.md#m14-replaced-candidate-close)).

| Check | Result |
| --- | --- |
| `805940…` and `2640280…`, three passes, against `f37b2a9` and `f921d47` | Below `f37b2a9` in every pass: `805940…` 2,113–2,130 bytes below deft4j (`f37b2a9` 2,093–2,094, `f921d47` 1,950–1,972), `2640280…` 12,781–13,123 (12,448–12,449 and 11,752–11,938). Wall 24.8 and 24.3 seconds against `f921d47`'s 24.0 and 22.3, within the hard stops of 27.4 and 25.2 seconds; CPU +3% and +18% |
| 127 APNG rows, every 25th sticker (98) and the 29 deft4j APNGs, against `f921d47` | 80 smaller, 21 larger, 26 identical; net −1,305 bytes / −10,470 bits, of which the stickers −1,031 and the deft4j APNGs −274; wall +1.2%, CPU +2.2%. `animation_icos4d.ref.png` −126 bytes, `MediaWiki-2020-large-icon-spinning.png` −103 |
| The 21 larger APNG rows and `Cookies.png`, two more passes | Net −28 and −37 bytes; no row is larger by more than 2.5 bytes on average, while `f921d47`'s own runs of one row span up to 31 bytes (`crown_anim_225.png`) |
| 75 deadline-bound DeflOpt and timed deft4j rows (71 PNG, 3 ZIP, 1 GZIP) | 7 smaller, 1 larger, 67 identical; net −64 bytes / −523 bits; wall +0.5%. `interlaced_rgba_16_should_be_rgb_8.png` −47 bytes; `Cookies.png` +6 bits at equal bytes, then +1 and 0 bytes in the reruns |
| 92 early-finishing rows (90 PNG, 2 ZIP) | Identical; wall and CPU within 0.1% |
| Hundred-file guard | 99 of 100: Psyduck stays 1 bit above, as before |
| Default | Unchanged: Default keeps no replaced candidates and returns before M14 |

Rust tests, including the private corpus, passed in release and debug modes,
with formatting, all-target Clippy with warnings denied and rustdoc. A unit
test covers which policies finalize replaced candidates. The shipped
executable is unchanged at 1,040,928 bytes.

### The other larger rows

Of the 991 APNG Max rows larger than on 5 November, every one used its whole
allowance: none of the 54 rows that finished early grew, and each allowance
band, from 10 seconds to over 80, is smaller in total. On 21 November the 29
largest of them, 60 to 728 bytes larger in the report, were rerun from a quiet
start with `f37b2a9` and `96ba1df`, which carries this change: 27 smaller,
one identical and one larger; net −2,558 bytes / −20,559 bits, wall +2.7%.

The larger row, `1038300_116096…png` at 27 seconds, is about 50 bytes larger
in three passes (`f37b2a9` 292,136–292,157 bytes, `96ba1df` 292,187–292,188).
The builds up to `aee420c` give 292,135–292,157 bytes and `04614f1`
292,188–292,203, which places the step at the deferred split refinements
([routes and methods](routes-and-methods.md#splitting-blocks)). More time
reaches the same result: at 54 seconds both builds give 292,134 bytes, and at
108 seconds `aee420c` gives 292,091 and `96ba1df` 292,092. A deadline now
cuts the refinements last, which is the trade `04614f1` made for its net gain,
so it was kept.

### Not changed

- The reference misses, all strict-policy floors.
- The six host-state stickers, which overlap on every build.
- `054-Psyduck-1.png`, as on [10 November](#stage-grace-10-november).
- The CPU of the parallel frames. From `7bfd336` each frame's longer share of
  the file's time raised the CPU of the bracket's eight stickers by 15%; the
  wall time stays within the file's allowance.
- A first candidate gave the unstarted kept candidates only the tree floors,
  as for the other shared policies. It left both stickers where `f921d47`
  ends: `805940…` 1,963 bytes below deft4j against 1,972, `2640280…` 11,895
  against 11,858.

Artifacts: `work/benchmark-fix-20261120/`.

<a id="stage-grace-10-november"></a>

## Quick-parent grace on 10 November 2026

### Starting state

The reports of 10 November come from `cb4641a1…` (`bf80a75`, whose source
`a884c1b` re-commits). Against the states of 4 and 5 November from `44db3bba…`
(`f37b2a9`), with rows ordered by bytes, then bits:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 pairs | Byte- and bit-identical; no misses |
| DeflOpt Default, 957 rows | 956 identical; `ctzn0g04.png` 25 bytes smaller from uncompressed text chunks (`f3c1cce`; `a3b670c` removed the rewrite, so these 25 bytes are no longer saved); 233.7 → 230.1 s |
| DeflOpt Max, 957 rows | 35 smaller, 910 identical, 12 larger; net +242 bytes / +1,248 bits; no row worse than Default |
| Timed deft4j, 1,621 rows | 61 smaller, 1,531 identical, 29 larger (one of them 4 bits smaller); net −585 bytes / −5,372 bits |
| Reference misses | DeflOpt's four and timed deft4j's 12 strict-policy floors, the same rows with the same gaps |
| Hundred-file guard | `wolf.png` entered with this refresh; `racingflags.png` (DeflOpt Default) left at the cap |

Every larger row is a Max row, and all but four used their whole allowance.
The timed deft4j run started 20 minutes after a reboot, and 25 of its 29 larger
rows are in `medium/` and `oxipng/`, which ran back to back about two hours in.
Rows were rerun on scratch copies with alternating builds, and a bisect covered
seven builds from `f37b2a9` to `bf80a75`.

### Causes

- **Host state.** The new build reproduces the earlier sizes in three runs each
  of `black817-480x360-3.5.png` (+60 bytes in the report), `filter_0_for_rgb_8.png`
  (+43) and `wolf.png` (+25) from timed deft4j, and `file09.png` (+177) and
  `merge.png` (+2) from DeflOpt Max; `grayscale_alpha_8_should_be_grayscale_8.png`
  lands within 1–4 bytes.
- **The quick parent's grace.** `7bfd336` gave every PNG call its share of the
  file's grace. The single-image early lineage's quick parent is a Default pass
  with 1/5 of the allowance, so at 10 seconds its grace fell from the raw
  optimizer's 1.2 seconds to 0.4, and on large images it lost the finish that
  its refinement starts from. In the bisect `IMG_8555.png` is 100–245 bytes
  larger from `7bfd336` on and `FsqwhPuaIAIlojU.png` 65–75 bytes; the builds
  before it agree.
- **A load-dependent step.** At 10 seconds `BNDT_on_X…png` lands on one of
  several states between 50,373 and 50,845 bytes below DeflOpt on every build,
  depending on host load: `f3c1cce` alone gave 50,828, 50,600 and 50,415 in one
  set of runs. `7bfd336` moves that spread down. From 12 seconds the accepted
  build passes `f3c1cce`, and from 15 seconds every build gives 50,834.
- **Source max beside the continuation.** `a66ce45` makes
  `sample-bumblebee-400x300.png` 31 bytes smaller and
  `sample-clouds2-400x300.png` 2 bytes larger at 10 seconds. The latter
  finishes at 8.6 seconds, and at its 35-second deft4j allowance both builds
  give the same bytes. `trucsenvrac2-fs8.png` stays 2 bytes larger, as on
  [5 November](#source-max-beside-the-continuation-5-november).
- **Reference misses.** Unchanged
  [strict-policy floors](#reference-misses-30-september).

### Accepted change

The quick parent keeps the raw optimizer's grace for its own timeout, capped
at the file's hard stop (`SearchDeadline::grace_for_stage`). The file's scaled
share keeps sibling streams' overruns from adding up past the file's hard
stop. The quick parent's overrun only shortens its own refinement, and the
finish it buys is the refinement's starting point
([routes and methods](routes-and-methods.md#wrapper-and-floor-policy-routing)).

A first candidate also gave this grace to a metadata stream's original-source
branch, which `7bfd336` had cut the same way. On `badsrgb.png` that undid a
6-byte gain of `7bfd336` in both runs. That branch only competes with the
continuation of the cached floor, so its overrun takes time from the
continuation and buys it nothing; it keeps the file's share.

| Check | Result |
| --- | --- |
| The 13 DeflOpt rows whose quick parent is cut at 10 seconds (Default runtime 1.5 seconds or more), two passes, against `bf80a75` | 4 smaller, none larger; net −254.5 bytes / −2,040.5 bits; CPU −0.6%. `IMG_8555.png` −106 bytes in both runs, `FsqwhPuaIAIlojU.png` −65, `BNDT…` −79, `y2rc2_large.png` −4.5 |
| The 41 rows that grew, two passes, against `f37b2a9` | 8 smaller, 7 larger, 23 identical; net +41 bytes, all from `BNDT…`, whose runs overlap (`f37b2a9` 50,599 and 50,410 bytes below DeflOpt, this build 50,448 and 50,446); −16.5 bytes without it. `trucsenvrac2-fs8.png` and `sample-clouds2-400x300.png` +2 each |
| The 18 DeflOpt rows with compressed metadata, two passes, against `bf80a75` | 14 identical; `file01.png`, `file02.png` and `profile_gray_disallow_color.png` 1–19 bytes smaller in one run each; `badsrgb.png` identical (6 bytes larger in both runs of the first candidate). `IMG_8555.png` ran under a host load of 5 on both builds; the next row repeats it |
| `IMG_8555.png` on a quiet host, three passes | `f3c1cce` 14,663, 14,726 and 14,726 bytes below DeflOpt; this build 14,726, 14,663 and 14,726; `bf80a75` 14,557 in every run |
| Hundred-file guard | 99 of 100: Psyduck stays 1 bit above, as before; `wolf.png` reaches its floor |
| Completing Max run (`036-Clefable-0.png`) | Identical bytes; instructions within 0.2% |
| Default, 48 PNGs (every 30th DeflOpt row and the 18 with compressed metadata) | Identical; both changed calls are Max-only |

Rust tests, including the private corpus, passed in release and debug modes,
with formatting, all-target Clippy with warnings denied and rustdoc. A new unit
test covers the stage grace at the start of a file, near its hard stop and at
a zero timeout. The shipped executable is unchanged at 1,024,448 bytes.

### Not changed

- The reference misses, all strict-policy floors.
- `BNDT…` at 10 seconds and the host-state rows above, which more time or a
  quiet host passes.
- `sample-clouds2-400x300.png` and `trucsenvrac2-fs8.png`, the source-max
  trade-off of 5 November.
- `054-Psyduck-1.png`, the early-lineage parent choice. Its Max run completes
  in 0.9 seconds and gives the same 1,564 bits at 10 and 60 seconds, so no
  allowance recovers its 1,563-bit floor.

Artifacts: `work/benchmark-fix-20261110/`.

<a id="source-max-beside-the-continuation-5-november"></a>

## Source max beside the continuation on 5 November 2026

### Starting state

The reports of 4 and 5 November come from `44db3bba…` (`f37b2a9`). Against the
previous states, DeflOpt and timed deft4j from `85bf564` (29 October) and APNG
from `c5294e0` (26 October), with rows ordered by bytes, then bits:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 pairs | Unchanged; no misses |
| DeflOpt Default, 957 rows | Byte- and bit-identical; 290.8 → 233.7 s |
| DeflOpt Max, 957 rows | 348 smaller, 599 identical, 10 larger by 95 bytes in all; net −2,001 bytes / −16,023 bits |
| Timed deft4j, 1,621 rows | 480 smaller, 1,126 identical, 15 larger by 77 bytes; net −2,050 bytes / −16,325 bits |
| APNG Max, 2,431 stickers | 2,264 smaller, 106 identical, 61 larger by 661 bytes; net −92,019 bytes / −735,489 bits |
| APNG Default, 2,431 stickers | 826 smaller, 1,605 identical, none larger; 1,874 → 855 s |
| Reference misses | DeflOpt's four and timed deft4j's 12 strict-policy floors, the same rows with the same gaps |
| Hundred-file guard | 98 of 100: `sample_53.png`, which entered with this refresh (+26 bytes), and Psyduck (+1 bit) |

Every larger row is a Max row that used its whole allowance. Rows were rerun
on scratch copies, alternating builds, with binaries of the intervening
commits; a library driver gave deadlines below the CLI's 10-second minimum.

### Causes

- **Host state.** The DeflOpt run started just after a reboot.
  `Sock.png` gave 815 bytes saved on all eight builds from `85bf564` to
  `f37b2a9` in one set of runs on 5 November and 759–761 in others. The driver
  places its step between 9 and 10 seconds (815 at 6–9 s, 759 at 10–12 s), so
  the effective cut moves with host speed. `logo.png`, `4.2.03.PNG` and
  `2291700_336392…` recover on quiet reruns, and `animation_icos4d.orig.png`
  and `beautiful_anim_225.png` vary by up to 15 bytes on both builds.
- **Early states that a faster build passes.** `1347030_203652…` (433 → 413
  bytes saved) and `1328670_144882…` (270 → 251) change first at `77353bc`,
  which kept five times as many header plans. `6e6a0c4` gives 416 and 251 at
  13 seconds, the new build's 10-second values, so its own 10-second results
  were early states. With more time `f37b2a9` passes the old values: 509 at
  20 seconds and 273 at 40. At twice their allowances it also passes them on
  `807120_103960…` (3,356 against 3,226), `1084600_283291…` (627 against
  588), `2642840_441858…` and `1223590_201839…` (1,873 against 1,852).
  `1492660_115372…` gives 6,680 on `c5294e0` at 10 seconds but 6,613 at 20;
  at 20, 40 and 80 seconds `f37b2a9` is ahead (6,638, 6,692 and 7,006 against
  6,613, 6,656 and 6,702). `268910_80058…` now gives 11,515 on `c5294e0` and
  11,595 on `f37b2a9`: the report's 11,773 was one run. The same holds for
  `lens.png` and `merge.png` from 4 November: the earlier build gives the new
  values at 30 seconds. No route was found unreachable.
- **The continuation starves source max.** `sample_53.png` saves 135 bytes at
  3–7 seconds, 107 at 8 and 109 at 9–10, and needs about 60 seconds (141) to
  pass 135. At 7 seconds the route window cuts the floor's Max descendant
  ([M7](routes-and-methods.md#m7-floor-descendant)) at 21,466 bytes, the
  no-split candidate leads, the continuation has nothing to do, and source max
  ([M12](routes-and-methods.md#m12-later-source-max)) runs for about a second
  and wins: the finish ends at 170,855 bits. At 8 seconds the descendant leads
  by 14 bits, so the floor-seeded continuation
  ([M7a](routes-and-methods.md#m7a-best-first-floor-continuation)) runs beside
  the deft4j refinement until the primary deadline and gains 1 bit, and source
  max never starts: 171,077 bits. `ApngMax` already runs source max beside the
  continuation for this reason.
- **The continuation starves the no-split continuation.** On `Sock.png` the
  9-second winner is M2c's continuation of the no-split candidate (85,795
  bytes), which never starts once the descendant leads at 10 seconds. This is
  the [Mango512 step](#mango512-step-29-october), and source max beside the
  continuation does not change it.

### Accepted change

Under `CompleteThenBounded`, within the
[G0t search share](routes-and-methods.md#g0t-max-terminal-share), M7a starts
original-source Max on one more worker beside whichever sibling arrangement
applies, under the conditions of the `ApngMax` worker, and M12 reuses its
candidate ([M7a](routes-and-methods.md#m7a-best-first-floor-continuation)).
`ApngMax` is unchanged. A first candidate without the share condition
showed why it is needed: when source max wins as a parent, M12 keeps the
continued lineage for M14, which only reserved terminal time lets finish.
Under the finalization share no G0 work remains after the primary routes, so
the win can move the endpoint either way, as M2c beside M7a did on
`Cherry512.png`.

| Check, against `f37b2a9`, alternating builds | Result |
| --- | --- |
| Screen of the 353 deadline-bound PNG Max rows of the DeflOpt report | The worker starts on 132 without the share condition, 24 of them outside the search share; with it, on none of those 24 |
| The 132 rows, one run each, without the share condition | 11 smaller, 12 larger, 109 identical; net −45 bytes / −340 bits; wall time unchanged, CPU +8.1% |
| The 23 that differed, three runs each, without the share condition | Inside the share (19): net −32 bytes / −257 bits. Outside (4): +318 bytes, `IMG_8555.png` 405 bytes larger in two of three runs and `FsqwhPuaIAIlojU.png` about 40 |
| The 19 inside the share, two more runs each, with it | 7 smaller, 6 larger, 6 identical; net −30 bytes / −238 bits; wall time unchanged, CPU +6.6%. `sample_53.png` −26 bytes and `sample_42-fs8.png` −8 in every run; `trucsenvrac2-fs8.png` 2–5 bytes larger |
| Every twentieth deadline-bound (18) and twelfth early-finishing (45) PNG row | Deadline-bound: 2 smaller, none larger. Early-finishing: identical, time unchanged |
| The 13 PNG rows that grew in this refresh | `sample_53.png` 109 → 135 bytes saved; the others identical |
| Hundred-file guard | 99 of 100: `sample_53.png` reaches its floor; Psyduck stays at 1,564 bits |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Identical bytes; instructions within 0.2% |
| `sample_42-fs8.png` and `trucsenvrac2-fs8.png` at 120 seconds | Identical bytes on both builds |
| Peak memory, eight large PNGs at 20 seconds | Identical outputs; peaks 10 MiB lower to 30 MiB higher, within run-to-run spread |
| Default, every ninth DeflOpt row (107: PNG, ZIP, GZIP) | Identical |

On `trucsenvrac2-fs8.png` source max runs beside the continuation and loses by
259 bits; M12 keeps it and its replay parents for M14, which finishes those
first, and the run ends 2–5 bytes larger. With more time both builds give the
same bytes. The cost is CPU time while the worker runs; rows that finish early
are unchanged.

Rust tests, including the private corpus, passed in release and debug modes,
with formatting and all-target Clippy with warnings denied. A new unit test
covers the decision for every floor policy and both shares. The shipped
executable grows by 16 bytes to 991,504, with `__text` 2,040 bytes larger.

<a id="m2c-beside-the-continuation-5-november"></a>

### Measured and not adopted: M2c beside the continuation

On top of the accepted change (`a66ce45`), the no-split continuation
([M2c](routes-and-methods.md#m2c-changed-no-split-continuation)) ran on its
own worker beside M7a under the same condition, `CompleteThenBounded` within
the G0t search share, and the follow-up then skipped it. It started on 123 of
the 147 deadline-bound PNG rows in the share where M7a ran.

| Check, against `a66ce45`, alternating builds | Result |
| --- | --- |
| The 123 rows, one run each | 8 smaller, 5 larger, 110 identical; net −37 bytes / −301 bits; wall time unchanged, CPU +0.9% |
| The 13 that differed, three runs each | 8 smaller, 4 larger, 1 identical; net −40 bytes / −321 bits; CPU +1.6%. Smaller in every run: `Sock.png` −56 bytes, `Gifts.png` −14, `automator.png` −8, `grayscale_alpha_8_should_be_palette_8.png` −8. Larger: `black817-480x360-3.5.png` +36 in every run, `test-conversion-rgb-canalalpha.png` +8 to +18 |
| Hundred-file guard | 99 of 100, as with `a66ce45` |

The losses come from the mechanism of
[29 October](#mango512-step-29-october), which the share condition narrows
but does not remove. On `black817-480x360-3.5.png` the continued no-split
candidate, 1,450,626 bits, beats the deft4j refinement's 1,450,719 and becomes
the parent, and its finish ends at 181,144 bytes, where the replaced deft4j
lineage ends at 181,107. M14 keeps that lineage, but on a stream of this size
the terminal share fits only one full finish. Without `Sock.png` the rows
that repeat smaller save about 33 bytes and those that repeat larger lose
about 48, so the net rests on one file and some small PNGs grow. The change was
not adopted; the patch is in the artifacts.

### Not changed

- `Sock.png`, an instance of the
  [floor-seeded continuation trade-off](#accepted-trade-offs). Running M2c
  beside M7a was rejected on 29 October, and its retry within the search share
  [above](#m2c-beside-the-continuation-5-november) was not adopted.
- The early states and host-state rows above, which more time passes.
- The reference misses, all strict-policy floors.
- `054-Psyduck-1.png`, the early-lineage parent choice.

Artifacts: `work/benchmark-fix-20261105/`.

<a id="kept-source-max-losers-3-november"></a>

## Kept source-max losers on 3 November 2026

### Starting state

At `a38abf7`, the
[2 November efficiency review](research/efficiency-review.md#3860542-2-november-2026)
found `sample_20.png` 3 bytes larger at 10 seconds, 9,695 bytes against
9,692. The earlier build also gives 9,695 bytes at 11, 12, 14 and 30 seconds,
and both end at 9,700 when the search completes, in about 100 seconds: a
complete Max run 8 bytes above a 10-second one.

### Cause

Verbose reports and a traced build at 3 to 300 seconds give three endpoints:

- **3 to 10 seconds.** The route's soft deadline cuts source max's first
  replay during its search of the first block, and the route hands over its
  best state so far, 77,331 bits. The floor-seeded refinement (M7) is at
  77,344 bits, so source max wins, and the finish ends at 77,031 bits (9,692
  bytes). Every allowance from 3 to 10 seconds gives the same state.
- **11 to 30 seconds.** The cut comes later in the same search, at 77,328
  bits, which finishes at 77,049 (9,695 bytes).
- **Complete.** Source max replays four times, 77,345 → 77,305 → 77,295 →
  77,294 bits, while the floor-seeded refinement reaches 77,256 bits and
  finishes at 77,091 (9,700 bytes). M12 closed source max's result and each
  replay parent, all closed above 77,256, and dropped them.

The 77,331-bit state lies inside one replay's search, like the
`crossroads.png` and `g8t.png` states of
[25 October](#replaced-candidates-25-october): no complete run emits it, so no
kept candidate can reach 77,031 bits. The dropped candidates are another
matter. Finished, they end at 77,062 bits (the first replay's parent, 77,345),
77,110 (77,305 and 77,295) and 77,109 (the route's result): the first ends
below the incumbent's endpoint. M12 chose them by closed size against the
final incumbent, the last place where a closed size decided which complete
candidates are finished. That incumbent comes from routes that ran in their
own time, and a shorter run compares source max with the incumbent those
routes had reached by then.

### Accepted change

M12 keeps its route candidate, and each replay parent, that loses to the
incumbent, after their own kept lists, for M14's full finish
([M12](routes-and-methods.md#m12-later-source-max),
[M14 Eligible](routes-and-methods.md#m14-replaced-candidate-close)). A loser
at any other comparison is still not kept, and Default keeps nothing.

| Check, against `a38abf7`, alternating builds | Result |
| --- | --- |
| `sample_20.png`, Max completing its search | 9,700 → 9,696 bytes |
| Every twelfth early-finishing row (92) | 3 smaller by 1 to 3 bits, none larger; wall time +0.8%, CPU +0.9% |
| Every twentieth deadline-bound row (75: PNG, ZIP, GZIP) | 9 smaller, 2 larger; net −34 bytes / −249 bits; wall time +0.8%, CPU +0.3%. In two more runs of the 14 changed rows, `f03n0g08.png` −3 bytes and `globe.png`, `target.png`, `bad-paletted.png`, `compose.png` and `sample_12.png` −1 byte in three of three, and five rows 1 to 3 bits smaller in three of three. `dance.png` gives −28, +1 and +19 bytes, and `test-conversion-rgb-canalalpha.png` 64,905–64,909 bytes against 64,909 |
| Hundred-file guard | 99 of 100; Psyduck stays at 1,564 bits |
| `monarch.PNG` at 16 seconds, twice each | 840,882 bytes on both builds |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Identical bytes; 2.2% and 6.6% more instructions |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |

The cost is the finishes of the kept losers, in the time a run has left.

Rust tests, including the private corpus, passed in release and debug modes,
with the Python tests, formatting and all-feature Clippy with warnings denied.
A new test checks that a loser is kept after its own kept list and a winner
as before.

### Not changed

- `sample_20.png` up to 10 seconds stays 4 bytes below its complete run: a
  state inside one replay, now an accepted trade-off.
- Keeping intermediate states inside a replay's search: each would need the
  other blocks planned to make a complete candidate, and every improvement a
  full finish.

Artifacts: `work/sample20-20261103/`.

<a id="kept-refinements-31-october"></a>

## Kept refinements on 31 October 2026

### Starting state

At `1bc6cbb`, whose Deflate code is that of `d55ceee`, the hundred-file guard
passes 97 of 100 floors: `054-Psyduck-1.png` (1,564 bits against 1,563),
`025-Pikachu-2.png` (2,090 against 2,089) and `062-Poliwrath-1.png` (1,120
against 1,118) fail, as they have since 8 October. All three finish within
about a second. Of the rows that grew in the
[29 October refresh](#refresh-29-october), these were still above their
earlier sizes:

- **Traced and accepted:** `Mango512.png` and `sample-hut-400x300.png`.
- **Timing, or recovering at three times their allowances:** `Sock.png`,
  `sample_66-fs8.png`, the `interlaced_rgba_16` rows, `images.png`,
  `pengbrew_160x160.png` and `rgba_16_should_be_palette_8.png`.
- **The order trade-off:** `profile_srgb_allow_gray.png`
  ([30 October](#kept-replacements-30-october)).
- **Unexplained:** `sample_35-fs8.png`, 3 bytes larger in every run.

### Cause

[M14](routes-and-methods.md#m14-replaced-candidate-close) finished what the
lineage steps and later routes replaced, but six stoppable replacements inside
the bounded routes still kept nothing:

- M10a's Default replay of the direct deft4j candidate, which waits on G0;
- M2's Default refinement, which stops at the route window or the hard stop,
  in M2, M2c and M2 late;
- M3's merge into the phase floor, which waits on G0 or the route window;
- three M10c split comparisons: a later prepared parent's split, which waits
  on G0; a follow-up split; and a dependent split, which waits on G0 unless it
  beats every prepared parent.

A shorter run hands the replaced candidate on, as with the replacements of
[30 October](#kept-replacements-30-october). On `062-Poliwrath-1.png` the
direct deft4j candidate that M10a's replay replaced closes with the tree floors
at 1,118 bits, where every lineage ends at 1,120. On `025-Pikachu-2.png` a
no-split walk that an M2 refinement replaced finishes at 2,089 bits, against
the incumbent's 2,090. On `yahoo.png` M10a's replaced candidate is 1,062 bits
larger than the incumbent after the floors and finishes 21 bits smaller; the
closes of what that finish replaced end 54 bits (7 bytes) smaller.

`sample_35-fs8.png` is not of this kind. Two runs of each build at 10 seconds
give 6,903 bytes with `b23274b` and 6,906 with `9f36bdb`, `c2aa4ba`,
`77353bc` and `1bc6cbb`. M10c's split of the floor-seeded parent is 46,741 bits
with `b23274b` and 46,738 from `9f36bdb` on, and its finish ends at 46,508 and
46,536 bits. The other prepared parent's split, 47,017 bits, loses, so nothing
is discarded: a deterministic change between the two builds gives a 3-bit
smaller split whose finish ends 28 bits larger, and the earlier split is no
longer built.

### Accepted change

Max keeps the candidate that each of the six replaces, with its kept list,
for M14 ([M14 Eligible](routes-and-methods.md#m14-replaced-candidate-close)).
One probe build with each site switchable attributes every changed row: M10a's
replay gives 19 of the 21, including Poliwrath and `yahoo.png`; M2's
refinement gives Pikachu. The split comparisons and M3's merge change none of
them and add no measurable time: on the six slowest rows with unchanged
output, keeping only at the two effective sites takes the same time as keeping
at all of them. The merge of M10a's prebuilt deft4j candidate with the phase's
own is left as it was, since the phase skips its M1 route whenever M10a
prebuilds, so it never compares two candidates.

| Check, against `1bc6cbb`, alternating builds | Result |
| --- | --- |
| Every twelfth early-finishing row (92) | 13 smaller, none larger; net −6 bytes / −48 bits; wall time +0.5%, CPU +0.5% |
| Every twentieth deadline-bound row (75: PNG, ZIP, GZIP) | 6 smaller, 2 larger; net −14 bytes / −114 bits; wall time +0.8%, CPU +1.5%. `yahoo.png` −7 bytes, `compose.png` −5, `paintroller.png` −2, `s39i3p04.png` and `zoomout.png` −1 in three of three runs; `Cookies.png` and `dance.png` overlap on both builds |
| The 42 rows of 29 October that grew | `Lotus-buddha-APNG-animation.png` −3 bits, `sample_36-fs8.png` +1 bit; wall time flat |
| Hundred-file guard | 99 of 100: Pikachu (2,089 bits) and Poliwrath (1,118) reach their floors; Psyduck stays at 1,564. `074-Geodude-1.png` 1,842 → 1,837 bits, 1 byte below its floor |
| `monarch.PNG` at 16 seconds, twice each | 840,882 bytes on both builds |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Clefable 1,956 → 1,953 bits at the same 492 bytes, with 3.0% more instructions; Tangela identical, instructions +0.1% |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |

The cost is leftover time. Rows that finish within their allowances spend it
finishing the kept candidate: `AlphaBall.png` takes 10.3 seconds instead of
9.4, with identical output.

Rust tests, including the private corpus, passed in release and debug modes,
with the Python tests, formatting and all-feature Clippy with warnings denied.
The sites reuse the keep helpers and their tests. The shipped executable keeps
its 958,512 bytes; `__text` is 396 bytes smaller.

### Not changed

- `054-Psyduck-1.png`, the early-lineage parent choice
  ([accepted trade-offs](#accepted-trade-offs)).
- `sample_35-fs8.png`, above, now an accepted trade-off.
- The rows that vary with timing or recover with more time, `Mango512.png`,
  `sample-hut-400x300.png` and the reference misses.

Artifacts: `work/regressions-20261031/`.

<a id="kept-replacements-30-october"></a>

## Kept replacements on 30 October 2026

### Starting state

At `87ed30d` the hundred-file guard passes 97 of 100 floors. Of the rows that
grew in the [29 October refresh](#refresh-29-october), these were still above
their earlier sizes:

- **Traced and accepted:** `Mango512.png` and `sample-hut-400x300.png`.
- **Recover at three times their allowances:** the `interlaced_rgba_16` rows,
  `images.png` and `pengbrew_160x160.png`.
- **The earlier result was a cut:** `rgba_16_should_be_palette_8.png`.
- **Rechecked:**
  - `092-Gastly-1.png`, 1 bit larger, finishing in under 4 seconds;
  - `sample_35-fs8.png` (+3 bytes);
  - `Sock.png` (+56);
  - three DeflOpt rows.

Alternating reruns against `b23274b` put the three DeflOpt rows
(`sample_71.png`, `4_original.png` and `strip_chunks_all.png`) at their
reference sizes. Three alternating runs give `Sock.png` 85,912 bytes on every
build. Gastly is 1 bit larger in every run.

### Cause

On `092-Gastly-1.png` later source max (M12) closes one of its replay parents
to 1,962 bits, which replaces the 1,963-bit incumbent. That replacement kept
nothing and discarded the incumbent's own kept list. Finished, the 1,963-bit
incumbent ends at 1,955 bits with a header-directed match response (R10),
while the replay parent's line ends at 1,956. In `b23274b` source max hands
M12 no replay parent on this file, so the 1,963-bit incumbent stays; from
`9f36bdb` on it hands over one, and the run ends at 1,956.

[M14](routes-and-methods.md#m14-replaced-candidate-close) listed the
replacements that keep nothing:

- a winning M12 replay parent;
- the final compact balanced tree (M4);
- `Complete`'s Default endpoint;
- the M10d split;
- the compact-split and no-split folds into the deft4j lineage.

Except for `Complete`'s Default endpoint, a deadline can stop each of these
before it runs. A shorter run then hands the candidate it would replace to the
finish, so these replacements have the same reason to keep it as the lineage
steps and routes that already kept theirs.

### Accepted change

Every replacement that a deadline could have stopped now keeps the candidate
it replaces, with that candidate's own kept list:

- the M12 replay parents, the final M4 and M10d on the incumbent;
- the compact-split and no-split folds on the deft4j lineage.

`Complete`'s Default endpoint keeps nothing, since it is compared whatever the
deadline. A losing contender's kept list now joins at the oldest end, so M14
finishes those candidates last: each is larger than a contender that already
lost, so it is the least likely start of a shorter run's finish.

Keeping without that order (probe p4) made `sample_65-fs8.png` 10–15 bytes
larger in three of three runs. The deft4j lineage there loses to the
floor-seeded continuation. Its newly kept candidate was then finished first,
ending at 60,803 bits, and the deadline came before the candidate that
finishes at 60,726, the result of the [29 October](#kept-candidates-29-october)
change.

On `sample_55-fs8.png` the compact split (50,657 bits) replaces the refined
deft4j candidate (50,689). Kept and finished, that candidate ends at 50,328
bits, against 50,474.

| Check, against `87ed30d`, alternating builds | Result |
| --- | --- |
| Rows that finish early | `092-Gastly-1.png` 1,956 → 1,955 bits, its floor; Psyduck, Pikachu, Poliwrath, Geodude and Squirtle unchanged |
| The 42 rows of 29 October that grew | 4 smaller, 3 larger, net +1 byte / −2 bits; wall time flat. Reproducible: `road.png` −1 byte and Gastly −1 bit; `profile_srgb_allow_gray.png` +5 bytes, 107,875 against 107,870 in three of three runs each |
| Every twentieth deadline-bound row (75: PNG, ZIP, GZIP) | 5 smaller, 2 larger; net −12 bytes / −131 bits; wall time +0.2%, CPU +0.5%. `sample_55-fs8.png` −18 bytes in three of three runs; `test-conversion-rgb-canalalpha.png`, `Cookies.png` and `dance.png` overlap on both builds over three runs |
| Every twelfth early-finishing row (92) | Identical; wall time +0.1% |
| Hundred-file guard | 97 of 100, the same three failures at their sizes |
| `monarch.PNG` at 16 seconds, twice each | 840,882 bytes on both builds |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Identical bytes; instructions −0.06% and −0.13% |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |

`profile_srgb_allow_gray.png` is the cost of the order. On that row a losing
lineage's kept candidate, finished first, led to the sweep-replaced candidate
whose close gave the 29 October gain of 5 bytes.

Rust tests, including the private corpus, passed in release and debug modes,
with the Python tests, formatting and all-feature Clippy with warnings denied.
Two unit tests cover the new helper and the order. The shipped executable
keeps its 958,512 bytes and its `__text` size.

### Not changed

- `sample_35-fs8.png`: none of the kept candidates reaches the earlier result.
- `Sock.png`, `sample_66-fs8.png` and the grayscale `_should_be_palette_4` row
  vary with timing on every build.
- Psyduck, Pikachu and Poliwrath, whose floors come from earlier paths
  ([accepted trade-offs](#accepted-trade-offs)), and the reference misses.

Artifacts: `work/regressions-20261030/`.

<a id="kept-candidates-29-october"></a>

## Kept candidates finished on 29 October 2026

### Starting state

At `85bf564`, the executable of the [refresh](#refresh-29-october), the
hundred-file guard passes 94 of 100 floors, with the six recorded failures at
their recorded sizes. The reference misses are the strict-policy floors. Of the
29 timed deft4j rows that grew, a group of css-ig-net palette images keeps its
loss at 30 seconds, and the earlier build given 30 seconds ends at the same
larger size: its 10-second results were states that a longer search passes.

### Cause

On `dossier-green-normal-fs8.png` the current build ends the bounded follow-up
sooner, so later source max (M12) starts before the primary deadline and is
cut there. Closed with the tree floors, its candidate (121,716 bits) beats the
incumbent (121,741) and replaces it, and the terminal stage ends at 121,612
bits. The replaced incumbent is kept for
[M14](routes-and-methods.md#m14-replaced-candidate-close); finished, it ends at
121,554, the earlier build's result. M14 did not finish it, for two reasons:

- M14 started its closes only under the primary deadline's G0. With a
  [G0t](routes-and-methods.md#g0t-max-terminal-share) share, a search that is
  cut uses its whole primary window, so the closes never started in exactly
  the runs where a shorter run's endpoint differs, although the terminal share
  still had time.
- M14 finished only a kept candidate whose size after the tree floors beat the
  closed incumbent. This one stays at 121,753 bits after the floors, above the
  incumbent's 121,716, yet finishes 58 bits below the incumbent's endpoint.

### Accepted change

M14 now finishes the incumbent first, then closes and finishes each distinct
kept candidate, newest first, while terminal work may start, and keeps the
smaller endpoint; a tie keeps the earlier one. Terminal work is governed by the
full allowance under a G0t share and by the primary deadline otherwise, so only
streams with a terminal reservation gain time for it. The incumbent's own
finish comes first, so the closes cannot push it past the hard stop, which is
why closing after the deadline failed on 25 October (`monarch.PNG`). Default
keeps no replaced candidates and is unchanged.

| Check | Result |
| --- | --- |
| The 42 rows that grew (28 timed deft4j rows without `Kiwi512.png`, 14 DeflOpt Max rows with unchanged allowances), alternating builds | 10 smaller, none larger: `sample_65-fs8.png` −15 bytes, the Lotus APNG −14, `sample_36-fs8.png` −11, `dossier-green-normal-fs8.png` −4, `sample_39-fs8.png` −3, `PngSuite.png` −2, `Bullfinch.png` −2, `sample_25.png` −2, `icone_windows-fs8.png` −1, `road.png` −6 bits. Four reach the earlier build's size, five pass it, and `sample_39-fs8.png` stays 2 bytes above. `Sock.png` varies with timing on both builds (85,856, 85,906 and 85,912 bytes) |
| Every twentieth deadline-bound row of both reports (75: PNG, ZIP, GZIP) | 5 smaller, 1 larger; net −16 bytes / −115 bits; wall time +0.8%, CPU +1.4%. The larger row, `dance.png` (+1 byte), gives 334,221–334,230 bytes on both builds |
| Every twelfth early-finishing row (92) | 3 smaller by a byte each, none larger; wall time +1.2%, CPU +1.1% |
| Hundred-file guard | 97 of 100: crossroads (2,121 bytes against its 2,123 floor; 8.2 → 9.5 seconds), Squirtle (1,738 bits, completing in under a second) and `test-conversion-truecoloralpha-grayscalealpha.png` (51,857–51,858 bytes against 51,859) now pass; Psyduck, Pikachu and Poliwrath fail at their old sizes |
| `monarch.PNG` at 16 seconds, twice each | 840,882 bytes on both builds |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Identical bytes; instructions within 0.1% |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |

Rust tests, including the private corpus, passed in release and debug modes,
with the Python tests, formatting and all-feature Clippy with warnings denied.
`__text` shrank from 875,640 to 875,236 bytes; the shipped executable keeps its
958,512 bytes.

### Sweep-replaced candidates

Accepted on 30 October. On `sample_70-fs8.png` both builds follow the same
lineages, and the incumbent is the comparison floor (115,353 bits). The faster
build starts a header-directed match response (R10) in a terminal sweep, and
its win leads to 114,646 bits. The earlier build never starts R10: its deadline
hands the candidate R10 would have replaced to the finishing steps that need
no route start, R1c and R13–R17, and then the tree floors (R18), which end at
114,556. M14 kept that candidate but closed it with the tree floors alone.
Giving each sweep-replaced candidate a full finish under the terminal G0
instead changed nothing: the incumbent's sweeps use the whole terminal window,
so no route can start.

M14 now closes each candidate the sweeps replaced with the tree floors, as
before, and then, in a stream that owns its time (`Complete`,
`CompleteThenBounded`), gives each, newest first, R1c, R13–R17 and R18 under a
deadline whose soft deadline is now and whose hard stop is the terminal one:
the finish a run cut just before the replacing method would have given it. It
keeps the smaller endpoint, and a tie keeps the endpoint. Both closes run,
because either can end lower: a version with only the finish took
`007-Squirtle.png` to 1,739 bits, where the floors alone reach its 1,738-bit
floor, since the ladder (R13) moves the candidate to a point the floors no
longer improve. The other
policies keep the floors-only close for the reason
[M10d](routes-and-methods.md#m10d-deferred-source-max-split) leaves them
out: no ZIP member, GZIP member, metadata stream or APNG frame may use time
reserved for later streams. Each finish is linear finalization after the
endpoints are complete, from 4 to 400 milliseconds per candidate.

| Check, against the change above | Result |
| --- | --- |
| The same 42 rows that grew | 5 smaller on the new path, none larger: `OwlAlpha-0.5.png` −20 bytes, `sample_70-fs8.png` −11, `interlaced_grayscale_alpha_16_should_be_grayscale_alpha_8.png` −7, `profile_srgb_allow_gray.png` −5, `text_3.png` −4. `sample_70-fs8.png` reaches the earlier build's size and the other four pass it. Net −49 bytes / −385 bits, including a 2-byte timing difference on the Lotus APNG; wall time +0.3%, CPU +1.9% |
| The same 75 deadline-bound rows | 4 smaller on the new path: the interlaced row −7 bytes, `test-conversion-rgb-canalalpha.png` −4, `sample_68-fs8.png` −2, `slope.png` −1 bit. Net −23 bytes / −164 bits; wall time +0.2%, CPU +0.4%. Of the 3 larger rows, `clegg.PNG` (+3 bytes) and `profile_gray_disallow_color.png` (+1) were identical in two more alternating runs, and `sample_39.png` (+1) gave 16,599–16,601 bytes on both builds over four. `dance.png` (−15) is an APNG, so none of its streams takes the new path; it gives 334,225–334,276 bytes on the first build and 334,228–334,261 on this one |
| The same 92 early-finishing rows | Identical; wall time +1.2%, CPU +0.5%. Most of the wall difference is one 1-second row, `034-Nidoking.png`, whose three reruns show none |
| Hundred-file guard | 97 of 100, as above; Squirtle passes at 1,738 bits |
| `monarch.PNG` at 16 seconds, twice each | 840,882 bytes on both builds |
| Completing Max runs (`036-Clefable-0.png`, `114-Tangela-1.png`) | Identical bytes; instructions −0.1% and +0.03% |
| API comparisons, as above | 104 identical |

The tests passed as above, with a new unit test of the finalization-only
deadline. With both changes `__text` grows from 875,640 to 876,048 bytes; the
shipped executable keeps its 958,512 bytes.

### Not changed

- `sample_35-fs8.png` and the `interlaced_rgba_16` rows: the earlier result of
  `sample_35-fs8.png` is not among the kept candidates, and the interlaced rows
  recover at three times the allowance.
- `sample_66-fs8.png`, which ends at 9,994 or 10,003 bytes depending on
  timing.
- `Mango512.png` and `sample-hut-400x300.png`, traced
  [below](#mango512-step-29-october) and on
  [27 October](#sample-hut-step-27-october).
- Psyduck, Pikachu and Poliwrath, whose floors come from earlier paths
  ([accepted trade-offs](#accepted-trade-offs)), and the reference misses.

Artifacts: `work/regressions-20261029/`.

<a id="refresh-29-october"></a>

## deft4j, DeflOpt and Defluff refresh on 29 October 2026

### Benchmark state

All three reports come from executable `2b08abe4…` (`77353bc`). Since the
timed deft4j state of 24 October (`23035349…`, `b23274b`), this adds the
changes listed on [27 October](#deflopt-defluff-refresh-27-october) after
`b23274b`, then the strict and Max-guarantee closes (`82b540a`), three Default
efficiency rounds (`dbae999`, `46b7c44`, `c2aa4ba`) and three Max efficiency
rounds (`4013a14`, `6e6a0c4`, `77353bc`). The DeflOpt and Defluff states of 27
October (`5153aa02…`, `9f36bdb`) miss only the commits from `82b540a` on.

| Benchmark | Result |
| --- | --- |
| Timed deft4j Max, 1,621 rows | 193 smaller, 1,399 identical, 29 larger (22 in bytes); net −3,586 bytes / −28,669 bits; runtime 13,872.6 → 12,084.1 s |
| By format | PNG −3,512 bytes (173 smaller, 29 larger); ZIP −74 (20 smaller); GZIP and zlib unchanged |
| DeflOpt Default, 957 rows | 956 identical, one iCCP chunk 9 bytes smaller ([below](#default-iccp-29-october)); runtime 346.6 → 290.7 s |
| DeflOpt Max, 951 rows with unchanged allowances | 62 smaller, 875 identical, 14 larger (9 in bytes); net −271 bytes / −2,168 bits; runtime 7,417.6 → 7,259.7 s |
| DeflOpt Max, all 957 rows | 63 smaller, 16 larger (11 in bytes); net −125 bytes / −1,007 bits; six allowances fell by 1 or 2 seconds with the faster Default |
| Defluff, 66 pairs | Unchanged: −109 bytes and −938 bits against Defluff, no misses |

Every DeflOpt Max row is no larger than its Default row. The largest deft4j
gains are `Partnership_Card___John_Lewis_Finance.png` (−685 bytes),
`Home___X.png` (−280) and `MediaWiki-2020-large-icon-spinning.png` (−181).
The laptop slept from 09:12 to 11:10 during the DeflOpt Max pass. Columbo's
deadlines and the benchmark's timers use clocks that stop in sleep, and no
row's time exceeds its usual overshoot past the allowance.

### Reference misses

Unchanged: the same 12 timed deft4j misses, by 0–1 bytes and 2–3 bits, 11 at
parity in the relaxed audit and the twelfth the preserved
`oxipng/c2pa-signed.png`; DeflOpt keeps its four strict-policy floors
(`sample-green-400x300.png` and `T_Grass.png`, both modes), each at parity in
the relaxed audit. The prior-result annotations, crossroads in both reports and
Squirtle, Poliwrath, Pikachu and Psyduck in deft4j, are rows identical to the
earlier states.

<a id="default-iccp-29-october"></a>

### The smaller Default row

`280543107-79bbbda4-b565-493b-9088-d7647e86a1ca.png` went from 5,874 to 5,865
bytes. Only its iCCP chunk differs, 333 against 324 bytes. Default probes small
compressed metadata streams for at most 100 milliseconds, so that chunk depends
on speed and load, as on 24 October. Run quietly, `9f36bdb` and this build each
give 5,865 bytes in 20 of 20 runs; the first two runs of `9f36bdb` gave 5,872
and 5,874. With eight copies running at once, this build gives 5,874 in 24 of
24 runs.

### Rows that grew

Quiet serial reruns of the 29 deft4j rows that grew, at their allowances,
alternating builds of `b23274b` and `77353bc` twice each: 23 repeat, and the
other 6 tie or vary between runs. Of the 23, 22 stop at their deadlines with
both builds. Run once at their allowances, builds of `9f36bdb` and `c2aa4ba`
show where each of those 22 first grew:

| First larger at | Rows | Changes in that range |
| --- | ---: | --- |
| `9f36bdb` | 16 | Replaced-candidate closes and the Default and Max speedups of 25 October |
| `c2aa4ba` | 1 | `Kiwi512.png`: strict and Max-guarantee closes, Default efficiency rounds |
| `77353bc` | 5 | Max efficiency rounds |

Given three times their allowances, this build reaches or beats the earlier
size on nine of the 22, among them `Kiwi512.png` (388,840 bytes at 249
seconds, against 388,872 at 83) and all three `interlaced_rgba_16` rows of the
last range. Of the other 13:

- `rgba_16_should_be_palette_8.png` completes in 18 seconds at 21,765 bytes,
  its size at 10 seconds; the earlier build's 21,764 was a 10-second cut.
- `PngSuite.png` gives 2,117 bytes at 30 seconds against 2,116 at 10, and
  `sample-hut-400x300.png` gives 269,718 against 269,714, the step
  [traced on 27 October](#sample-hut-step-27-october).
- `Mango512.png`, the largest at +93 bytes, gives 140,005 bytes with
  `b23274b` at 16 seconds and `9f36bdb` at 10, but 140,098 with `9f36bdb` at
  16 seconds. Every later build gives 140,098 at 10 and 16 seconds, and this
  build at 48. This is a non-monotonic step that the faster builds pass
  sooner ([traced below](#mango512-step-29-october)).
- The other nine stop at their tripled deadlines, so where their searches
  end is unknown. `Sock.png`, first larger at `77353bc`, gives 85,906 bytes at
  36 seconds against the earlier build's 85,856 at 12.

The 23rd, `092-Gastly-1.png`, is 1 bit larger. The earlier build stops at about
8 of its 10 seconds, Max's closing margin, at 1,955 bits. Given 30 or 60
seconds, it completes in 11.2 seconds at 1,956, the size that `9f36bdb`,
`c2aa4ba` and this build reach by completing within 10 seconds (3.3 seconds
for this build). As with `basi3p04.png` on
[24 October](#deft4j-refresh-24-october), the cut search ended 1 bit below the
complete one.

The 16 DeflOpt Max rows that grew were rerun the same way, alternating `9f36bdb`
and this build twice at the current allowances. Eight repeat: `Mango512.png`
(+93 bytes, first larger at `c2aa4ba`), `sample_66-fs8.png` (+9),
`sample_36-fs8.png` (+7), `sample_39-fs8.png` (+5),
`interlaced_rgba_16_should_be_grayscale_8.png` (+5), `text_3.png` (+2, first
larger at `c2aa4ba`), `interlaced_rgba_16_should_be_rgb_8.png` (+1) and
`medium/Ball.png` (+1 bit). The others tie or are smaller with this build. The
largest growth, `IMG_8555.png` (+152 bytes), and `y2rc2_large.png` (+2) come
from allowances that fell from 11 and 12 seconds to 10. At 10 seconds, this
build is smaller than `9f36bdb` on both: 846,918–846,929 bytes against
847,118–847,141, and 46,707–46,719 against 46,738.

Artifacts: `work/deft4j-refresh-20261028/` and `work/deflopt-refresh-20261029/`.

<a id="mango512-step-29-october"></a>

### The non-monotonic step on `Mango512.png`

Traced on 29 October with the executables of this refresh, one verbose run at
each allowance:

| Build | 140,005 bytes | 140,098 bytes |
| --- | --- | --- |
| `b23274b` | 16 seconds | 20 and 30 seconds |
| `9f36bdb` | 10 seconds | 11–14 and 16 seconds |
| `77353bc` | | 10 and 48 seconds |

The image's IDAT stream decodes to 1,049,088 bytes, just over the 1 MiB class,
so [G0t](routes-and-methods.md#g0t-max-terminal-share) gives it the
finalization share, and every run uses its whole allowance. The bounded phase
ends with the same no-split candidate
([M2](routes-and-methods.md#m2-no-split-source)), 1,105,575 bits, in every
run. Where the route window cuts the floor's Max descendant
([M7](routes-and-methods.md#m7-floor-descendant)) decides the rest:

- Cut early, at 1,112,867 bits, the descendant is larger than the no-split
  candidate, so the floor-seeded continuation
  ([M7a](routes-and-methods.md#m7a-best-first-floor-continuation)) does not
  start. The follow-up continues the no-split candidate
  ([M2c](routes-and-methods.md#m2c-changed-no-split-continuation)) to
  1,097,373 bits beside the deft4j refinement
  ([M10b](routes-and-methods.md#m10b-bounded-deft-refinement), 1,097,755
  bits), and the no-split lineage ends at 1,096,438 bits.
- Cut later, below 1,100,000 bits, the descendant leads, and M7a continues it
  beside M10b until the hard stop. The follow-up can no longer start, so M2c
  never runs, and the deft4j lineage ends at 1,097,177 bits. M7a itself
  reaches only 1,099,925 bits at 10 seconds and 1,098,724 at 48.

A faster build or more time passes the step sooner: `9f36bdb` between 10 and
11 seconds, `b23274b` between 16 and 20, and every build from `c2aa4ba` on
within 10 seconds. Unlike [`sample-hut-400x300.png`](#sample-hut-step-27-october),
the better endpoint is not a state inside one search but a whole lineage that
M7a starves, chosen by a comparison of parents whose size does not predict
the better endpoint.

Measured and rejected: running M2c beside M7a on a second worker, after any
pending compact split, and not again in the follow-up. `Mango512.png` then
gives 140,005 bytes at 10, 16 and 48 seconds, but the same mechanism works the
other way on `Cherry512.png`, an image of the same size. There M2c reaches
1,262,786 bits, below the floor-seeded parent's 1,264,465, so the no-split
lineage becomes the incumbent and ends at 1,261,355 bits instead of 1,258,943:
273 bytes larger at both 10 and 30 seconds. The floor-seeded lineage, now
losing, is not finished: M7a has used the primary time up to the hard stop,
and its close finds nothing. A screen of the 377 deadline-limited
benchmark PNGs whose IDAT stream is in M2's class, one run each at 10
seconds, found M2c beside M7a on 138. Every second of those by name, plus
`Mango512.png`, run alternately on both builds (70 rows): 9 smaller, 7 larger,
net +153 bytes, with 1.8% more CPU time. Over three runs of the 16 that
differed, `Mango512.png` (−93 bytes), `file02.png` (−37),
`black817-480x360-3.5.png` (−26) and `Gifts.png` (−14) repeat smaller, and
`Cherry512.png` (+273), `Mittens.png` (+12),
`interlaced_grayscale_alpha_8_should_be_grayscale_8.png` (+11) and
`test-conversion-rgb-canalalpha.png` (+9) repeat larger: +139 bytes on
average. Under the deadline only the incumbent gets the full terminal stage,
so a sibling that wins as a parent moves the endpoint either way; keeping both
would mean finishing more than one lineage, for which the finalization share
leaves no time. Nothing changes, and the step is an
[accepted trade-off](#accepted-trade-offs). Traces, scripts and the rejected
candidate are in `work/mango512-nonmonotonic/`.

<a id="deflopt-defluff-refresh-27-october"></a>

## DeflOpt and Defluff refresh on 27 October 2026

### Benchmark state

The DeflOpt and Defluff reports come from executable `5153aa02…` (`9f36bdb`),
which adds every change since `f12cf8b`: the method and route changes of
`1f021ca`, the Default and Max speedups (`e79a60a`, `b23274b`, `d96ab5c`,
`2c702f5`, `e25d20d`, `51d1f75`), the replaced-candidate closes (`bab3748`,
`5a40906`), R14 and R17 after a late APNG R5 win (`4f77b01`) and the dead-path
removal (`9f36bdb`). Against the DeflOpt state of 24 October (1,914 rows from
`18ba70c5…`, `f12cf8b`):

| Benchmark | Result |
| --- | --- |
| DeflOpt Default, 957 rows | Byte- and bit-identical; runtime 519.3 → 346.6 s |
| DeflOpt Max, 946 rows with unchanged allowances | 105 smaller, 819 identical, 22 larger (16 in bytes); net −1,428 bytes / −11,375 bits; runtime 8,007.1 → 7,360.0 s |
| DeflOpt Max, all 957 rows | 108 smaller, 22 larger; net −2,441 bytes / −19,473 bits; 11 allowances fell by 1 to 9 seconds with the faster Default |
| Defluff, 66 pairs | Unchanged: −109 bytes and −938 bits against Defluff, no misses |

Every Max row is no larger than its Default row. The largest gains,
`IMG_8555.png` (−987 bytes, allowance 14 → 11 seconds), `Cherry512.png` (−261)
and `nerd.png` (−191), are in the Deflate stream, not metadata. The
`crossroads.png` annotation is carried from `3ceab7ae…`; its row is unchanged,
and the `107-Hitmonchan-2.png` annotation of 24 October is resolved.

### Reference misses

Unchanged: DeflOpt keeps the four strict-policy floors of 23 October
(`sample-green-400x300.png` and `T_Grass.png`, both modes), each at parity in
the relaxed audit.

### Rows that grew

Quiet serial reruns of the 22 DeflOpt Max rows that grew, at their 10-second
allowances, alternating builds of `f12cf8b` and `9f36bdb` twice each: 12
repeat, by 1 to 20 bytes (127 bytes over both rounds of all 22); the other 10
tie or vary between runs. Given 30 seconds, the earlier build reaches or passes
the current build's 10-second sizes on nine of the twelve, so the current
build gets there sooner. On `dossier-green-normal-fs8.png`, for example, the
earlier build gives 16,343 bytes at 10 seconds and 16,347 at 30, the current
build's 10-second size. The three still larger at 30 seconds (`OwlAlpha-0.5.png`
+35, `images.png` +7, `sample-hut-400x300.png` +4) are no larger at 60 seconds
(194,694 against 194,695, 9,299 against 9,307, 269,718 against 269,719). These
are deadline cuts. One is a non-monotonic step in the current build:
`sample-hut-400x300.png` gives 269,714 bytes at 10 seconds and 269,718 at 30
and 60 ([traced below](#sample-hut-step-27-october)). Reruns are in
`work/deflopt-9f36bdb-reruns/`.

<a id="sample-hut-step-27-october"></a>

### The non-monotonic step on `sample-hut-400x300.png`

Traced on 28 October at `ef24dbd`, whose executable gives the same sizes. Each
allowance gave the same bytes twice:

| Allowance | Bytes |
| --- | ---: |
| 10–14 seconds | 269,714 |
| 15 and 20 seconds | 269,719 |
| 30, 45 and 60 seconds | 269,718 |
| 120 seconds | 269,707 |

The winning lineage is the floor-seeded continuation
([M7a](routes-and-methods.md#m7a-best-first-floor-continuation)). It starts
from the floor-seeded candidate at 2,157,539 bits and stops at the primary hard
stop in every run, even at 60 seconds. Its Max plan reaches 2,157,532 bits by
12 seconds and 2,157,522 by 15; from 30 seconds the plan completes at
2,157,517 and its first replay is cut. Near 14 seconds the cut falls either
way: a traced build took the 15-second path there. The terminal stage then
settles completely from each start, but not in the order of the starts:

| Terminal start | Endpoint | Bytes |
| ---: | ---: | ---: |
| 2,157,532 bits | 2,156,886 bits | 269,714 |
| 2,157,522 bits | 2,156,921 bits | 269,719 |
| 2,157,517 bits | 2,156,918 bits | 269,718 |

No candidate is lost. The 2,157,532-bit plan exists only in the shorter run,
cut part way through the planner rather than between replay rounds, so a longer
run never holds it for [M14](routes-and-methods.md#m14-replaced-candidate-close)
to keep. M14's kept list, the continuation's input and an earlier normal-floor
candidate, was not closed in any traced run from 12 to 60 seconds, because
[G0](routes-and-methods.md#g0-timed-route-start) had closed before the
terminal stage; finishing the continuation's input regardless ends at
2,156,939 bits, larger still. Recovering the shorter run's endpoint would mean
finishing several nearby starts with no way to tell which wins, so nothing
changes; with 120 seconds Max ends below every shorter run. Traces are in
`work/sample-hut-nonmonotonic/`.

<a id="apng-refresh-26-october"></a>

## APNG refresh on 26 October 2026

### Benchmark state

The APNG reports come from executable `7c6fbb5b…` (`5a40906`). Against the
reports of `ab9a0cd7…` (`b831d49`, 17 October), with unchanged allowances:

| Benchmark | Result |
| --- | --- |
| APNG Max, 2,431 pairs | 2,215 smaller, 86 larger (73 in bytes); net −158,105 bytes / −1,266,315 bits; no deft4j misses or errors; lead over deft4j 3,649,438 → 3,807,543 bytes; runtime 49,977 → 49,455 s |
| APNG Default, 2,431 files | 1,826 smaller and 254 larger in bytes (262 larger in bits), by 3,717 bytes; net −67,748 bytes / −543,646 bits; runtime 3,899 → 1,874 s; Default-not-faster flags 0; Max no larger than Default on every file |

One APNG Max run fills the machine on its own: 17 threads at about 700% CPU
on eight cores. The load average of 14 to 29 during the Max run came from
the benchmark itself, so every row that grew was rerun with both builds in
the same conditions before attribution.

<a id="rows-that-grew-26-october"></a>

### Rows that grew

APNG Default: run with builds of `b831d49` and `04d63bd`, all 272 rows that
grew in bytes or bits have their current sizes at `04d63bd`, the R5 move
whose full comparison against `b831d49` is recorded in
[R5 follows the fit](research/apng-header-fit-validation.md#r5-follows-the-fit):
1,826 smaller and 254 larger, by 3,717 bytes. Default runs complete well
within their allowance, and later commits saved 33 more bytes and made no row
larger.

APNG Max: one paired rerun of the 86 grown rows at their recorded allowances,
alternating `b831d49` and this build:

- 37 do not grow: 32 reach their earlier size, and five are no larger than
  `b831d49` in the same conditions.
- 49 grow again, by 1,210 bytes in all; 34 of them by at most 15 bytes and
  18 by at most 2. `268910_80058…`, recorded 3 bytes larger, varies by 232
  bytes between runs of one build.
- `1604030_190919…`, the one prior-result annotation (16.7% of its savings),
  is deadline-limited. At its 10 seconds, builds up to `e79a60a` end at
  123,003–123,158 bytes; from `bab3748`, whose M14 closes take part of the
  allowance, runs also end at 123,143–123,340, and from `2c702f5` mostly at
  123,324–123,340. Given more time this build is smaller: 122,948 bytes
  against `b831d49`'s 123,305 at 40 seconds, and 122,899 against 123,172 at
  60. `b831d49` itself ends above its 10-second sizes there.
- The next six largest that grow again, by 40 to 129 bytes, are smaller with
  this build than with `b831d49` when both get three times their allowances;
  `680420_122369…`, `1451190_209704…` and `837470_100787…` also beat their
  recorded earlier sizes (240,033, 294,197 and 247,125 bytes).

The APNG guard (`work/deft4j-apng-regression-guard.json`), created by this
run, keeps `1604030_190919…`'s 10-second floor of 123,097 bytes.

<a id="terminal-sweep-replacements-25-october"></a>

## Terminal sweep replacements on 25 October 2026

### Starting state

The [`2c702f5` efficiency review](research/efficiency-review.md#2c702f5-25-october-2026)
found `css-ig-net/drive-blue-disk-fs8.png` 1 byte larger in a faster build at
10 seconds, 15,699 instead of 15,698. The baseline itself gave 15,698 bytes at
10 seconds, 15,699 at 11 and 15,696 at 12: given one more second, Max ended
larger.

### Cause

Both verbose runs reach the same 117,959-bit state when R17's win lets R12
start another sweep. In the shorter run, the soft deadline stops R3–R5 from
starting; R1c and R13–R17 find nothing, and R18's bounded-depth floor takes
the stream to 117,920 bits. In the longer run R4 (117,957 bits), R5 (117,923)
and R17 (117,922) run first, and R18 then finds nothing. The tree floors are
not monotone in their starting size, and M14 kept only what lineage steps and
routes replace, not what the terminal sweep's own methods replace.

### Accepted change

M14 now also covers the terminal sweeps. In Max, a win by R1, R1b or R2–R11,
the methods that need G0 to start, keeps the candidate it replaced, bytes
only. Once the incumbent's endpoint, and the finished M14 parent's, is
complete, each distinct kept candidate is closed with the tree floors, as
linear finalization until the hard stop, and a strictly smaller result
replaces the endpoint; a tie keeps the endpoint. A deadline just before such a
method would have handed its candidate to the finishing steps, which end with
those floors. M14's rejected variant closed candidates after the deadline
before finishing the incumbent, whose own last floor then met the hard stop;
here the endpoints are complete first, so a close can only lower the result.
It uses the stream's grace period, which every raw optimizer call has (ZIP
members share the file's). The close applies only the floors, not R1c and
R13–R17, which a shorter run would also have given the candidate.

| Check | Result |
| --- | --- |
| `drive-blue-disk-fs8.png`, six runs of each build at 10 and 11 seconds | Before: 15,699 bytes four times and 15,698 twice at 10 seconds; 15,698 twice and 15,696 four times at 11. After: 15,698 every run at 10 seconds and 15,696 every run at 11 |
| Every sixteenth DeflOpt PNG by name (58 files, Max at 10 seconds, alternating builds) | 55 identical; `sample_20.png` 5 bytes smaller; `monarch.png` 2 and `interlaced_rgba_8_should_be_grayscale_alpha_8.png` 12 larger. Four more runs of each: `monarch.png` 840,885–840,887 bytes before and 840,882–840,885 after; the interlaced file 132,264–132,266 before and 132,264 every run after; `sample_20.png` 9,697 three times before and 9,692 three times after |
| `monarch.png` at 16 seconds, three runs of each build | 840,882 bytes every run, 18.1 seconds |
| Completing Max runs (`036-Clefable-0.png` at 150 seconds, `114-Tangela-1.png`) | Identical bytes; instructions within 0.2% |
| Hundred-file guard | 94 of 100, the same six failures at the same sizes |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |

The final build, which deduplicates the kept candidates before closing them,
gave 15,696 bytes in three runs each at 10 and 11 seconds. A new test checks
that the Max sweep keeps exactly the candidates its route-gated methods
replace, in order and strictly decreasing, with no other effect on the sweep,
and that the plain sweep keeps none. Default is unchanged. Rust tests,
including the private corpus, passed in release and debug modes, with
documentation and Python tests, formatting and all-feature Clippy with
warnings denied. `__text` grew from 861,676 to 863,888 bytes; the shipped
executable keeps its 942,064 bytes.

<a id="replaced-candidates-25-october"></a>

## Replaced candidates on 25 October 2026

### Starting state

At `f9011a2` the hundred-file guard passes 94 of 100 floors, with the six
recorded failures: `crossroads.png` (+5 bytes), Psyduck, Squirtle and Pikachu
(1 bit each), Poliwrath (2 bits) and
`test-conversion-truecoloralpha-grayscalealpha.png` (+2 bytes). The reference
misses are the strict-policy floors: DeflOpt's four, and timed deft4j's 12, 11
at parity with `--strict 0` plus the preserved signed PNG; none against
Defluff. The [deft4j refresh](#deft4j-refresh-24-october) left 24 rows that
grew, three of them searches that end above their 10-second cut.

### Complete searches ending above a cut one

- `basi3p04.png`: cut at 10 seconds, `0d87ee8` hands original-source Max's
  1,353-bit result to the closing floors (1,344, then 1,320 bits) and the
  terminal searches end at 1,318. Given time, the rewritten-seed refinement
  (M13) replaces that 1,344-bit incumbent with a 1,321-bit candidate, which the
  floors leave at 1,321, and the search ends at 1,319.
- `108-Lickitung-1.png`: the deft4j-derived refinement (M10b) replaces its
  1,727-bit parent with a 1,720-bit one. Closed as a losing topology, the
  parent reaches 1,714 bits and the refinement only 1,716.
- `g8t.png`: the cut falls inside original-source Max's block search, whose
  1,211-bit state ends at 1,177 bits; the finished search's 1,200-bit result
  ends at 1,180. Like crossroads, this is a state inside one search.

[`1f021ca`](#source-max-replaced-parents-24-october) kept the parents that
original-source Max's replays replace. Every other lineage step, and every
route that displaces the incumbent, still dropped the candidate it replaced,
although neither the tree floors nor the terminal searches are monotone in
their starting size.

### Accepted change

M14, the replaced-candidate close. In Max, each lineage step (M7a, M2c and
M10b's refinements and continuations) and each later route that displaces the
incumbent (the floor-seeded and deft4j topologies, M11, M12, M13 and M2 late)
keeps the candidate it replaced, as bytes only, with that candidate's own
replaced candidates. After the terminal tree floors on the final incumbent,
each distinct one is closed with the same floors while G0 allows. The
incumbent is finished through R1–R18 first; the smallest closed candidate that
beats the closed incumbent is then finished too while G0 allows, and the
smaller endpoint is kept, a tie keeping the incumbent's. A deadline before any
replacement would have handed the replaced candidate to exactly these steps,
so with enough time a longer search no longer ends above a shorter one this
way. Default is unchanged.

| Check | Result |
| --- | --- |
| 369 early-finishing timed deft4j rows (every third of the 1,107 that finish before their deadline) | 2 smaller (`rgba_8_should_be_rgba_8.png` −6 bytes, `063-Abra-0.png` −3 bits), none larger; 1,740.2 → 1,715.7 s |
| `basi3p04.png`, `108-Lickitung-1.png`, `cm9n0g04.png` at 10, 20 and 60 seconds | 1,319 → 1,318 bits at each; 1,715 → 1,714 from 20 seconds (at 10 the search uses its whole allowance); 1,361 unchanged |
| Hundred-file guard | 94 of 100, the same six failures |
| API comparisons, 52 inputs, Default at the 180-second budget and zero-budget Max | 104 identical |
| Completing Max runs (`036-Clefable-0.png` at 150 seconds, `114-Tangela-1.png`) | Identical bytes and instructions retired |
| Peak memory, three files given 60 seconds | Identical outputs; 276 → 261, 104 → 104 and 388 → 379 MiB |

Deadline-bound runs keep HEAD's path: on `monarch.PNG`, whose search uses its
whole 16 seconds, the verbose step sequence and output match HEAD's. `__text`
grew from 850,796 to 853,932 bytes; `__TEXT` had 698 bytes of slack, so the
shipped executable crosses one 16 KiB page (925,632 → 942,048 bytes).

Measured and rejected in the same review:

- **Closing replaced candidates after the route deadline too.** Paired runs
  of every sixteenth timed deft4j row and the 24 that grew (126 rows), each
  difference rerun three times: `Cookies.png` −9 bytes, `sample_40-fs8.png`
  −9, `ask_02.png` −7, `sample_30-fs8.png` −5, and a bit each on `basi3p04`,
  Lickitung and `4.2.03.png`, but `monarch.PNG` grew 2 to 3 bytes in every
  run: closing its three candidates took 170 ms, and the incumbent's final
  bounded-depth floor then met the hard stop. `grayscale_alpha_16` varied by
  up to 300 bytes between runs and was 110 bytes larger on average. Closing
  replaced candidates is optional work, so,
  like M12's parents, it waits on G0.
- **Finishing only the smallest closed candidate.** `cm9n0g04.png` grew
  2 bits: a parent closed smaller than the incumbent, then finished 2 bits
  above the incumbent's endpoint. Finishing both, as D4 does, keeps it.

### Not changed

- `g8t.png` and `crossroads.png`: states inside one search, which no
  lineage-level candidate reaches.
- The guard's other failures, on HEAD at 10 and 60 seconds: crossroads ends
  at 2,128 bytes at both, completing in 48 seconds; Psyduck, Squirtle, Pikachu
  and Poliwrath complete in 1 to 3 seconds at the same sizes, so their floors
  come from earlier paths with recorded causes; `test-conversion` uses its
  whole allowance at 60 and 120 seconds, where `9d5f818` also ends at
  51,861 bytes, so its 51,859-byte floor and the 16 October row of 51,857 were
  deadline cuts.
- Other rows that grew, given 120 seconds on this build and on `9d5f818`:
  `sample_14.png` ends at 7,066 bytes on both (`9d5f818`'s 7,062 was a
  10-second cut); `test-convertir-truecoloralpha-trns.png` regains its
  9,630 bytes on this build (`9d5f818` 9,633); `drive-blue-network-fs8.png`
  (13,100 against 13,099) and `heart2-fs8.png` (2 bits) stay within a byte.
  `sample_68-fs8.png` stays at 9,888 bytes, 10 above `9d5f818`'s 9,878 at both
  10 and 120 seconds. It first grew at `6c81dfa` (R18), which made its Default
  output 23 bytes smaller (9,948 → 9,925), so it is recorded as a path effect.
- The reference misses, all strict-policy floors.

Artifacts: `work/replaced-parents-20261025/`.

<a id="deft4j-refresh-24-october"></a>

## deft4j and Defluff refresh on 24 October 2026

### Benchmark state

The timed deft4j and Defluff reports come from executable `23035349…`:
`e79a60a` with the tree-builder, RLE, bit-reader and plan-key speedups of the
[efficiency review](research/efficiency-review.md#e79a60a-24-october-2026),
whose outputs match `e79a60a` wherever a search completes. The APNG reports
were not refreshed and stay at `ab9a0cd7…` (`b831d49`). Against the timed
deft4j state of 16 October (1,621 rows from `f6ce13ca…`, `9d5f818`), with
unchanged allowances:

| Benchmark | Result |
| --- | --- |
| Timed deft4j Max, 1,621 rows | 328 smaller, 1,269 identical, 24 larger (15 in bytes); net −5,083 bytes / −40,644 bits; runtime 16,313.6 → 13,872.6 s |
| By format | PNG −4,484 bytes (312 smaller, 22 larger); GZIP −570 (all 7 smaller); ZIP −29 (9 smaller, 2 larger); zlib unchanged |
| Defluff, 66 pairs | Unchanged: −109 bytes and −938 bits against Defluff, no misses |

The largest gains are `Partnership_Card___John_Lewis_Finance.png` (−441
bytes) and `kzipmix-20200115-linux-static.tar.gz` (−423). Other applications
loaded the machine in the last half hour of the deft4j run, so every row that
grew was rerun quietly before attribution.

### Reference misses

Unchanged: the same 12 timed deft4j misses, by the same 0–1 bytes and 2–3
bits. The relaxed audit puts 11 at parity with `--strict 0`; the twelfth is
the preserved `oxipng/c2pa-signed.png`. The report's five prior-result
annotations (crossroads, Squirtle, Poliwrath, Pikachu and Psyduck) are rows
identical to the 16 October state, compared with older floors of the
hundred-file guard whose causes are recorded
[below](#source-max-replaced-parents-24-october).

### Rows that grew

All 24 rows repeat their sizes in two quiet serial reruns at their
allowances. Run once at their allowances, builds from `9d5f818` on show where
each first grew:

| First larger at | Rows | Changes in that range |
| --- | ---: | --- |
| `6c81dfa` | 9 | R18, the late terminal tree floor, adds Max work |
| `0d87ee8` | 2 | Block-plan store and code-size changes |
| `f12cf8b` | 12 | Code-length tree and Max header-planning speedups |
| This build | 1 | 1 bit on `rgb_trns_8_should_be_palette_8.png` |

Given three times their allowances, six reach or beat their earlier sizes:
`Apricot512.png` (298,494 bytes, against 298,555), `4.2.07.png` (725,411),
`5.1.09.png` (53,832), `file04.png` (284,020), `frymire.png` (343,180) and
`sample_40-fs8.png` (5,066). Fifteen still use their whole allowance at 30 to
66 seconds, so where their searches end is unknown.

The other three, `basi3p04.png`, `g8t.png` and `108-Lickitung-1.png`, stop at
about 8 of their 10 seconds, but that is Max's closing margin, not a finished
search. Given 60 seconds, `0d87ee8` completes in 20 to 22 seconds and ends at
1,319, 1,180 and 1,715 bits, the sizes `f12cf8b` and this build reach within
10 seconds; its 1,318-, 1,177- and 1,714-bit outputs were deadline cuts. The
speedups moved these rows by completing more of the same search, not by
changing it. Like Hitmonchan [below](#source-max-replaced-parents-24-october),
each search ends 1 to 3 bits above what it returns when cut at 10 seconds,
which Max's first principle rules out; they are left for a separate
investigation.

Artifacts: `work/deft4j-refresh-20261024/`.

<a id="source-max-replaced-parents-24-october"></a>

## Source-max replaced parents on 24 October 2026

### Starting state

At `f12cf8b` the hundred-file guard passes 91 of 100 floors. Seven failures
keep their recorded causes: `crossroads.png` (+5 bytes),
`074-Geodude-1.png` (+6 bits), Psyduck, Squirtle and Pikachu (1 bit each),
Poliwrath (2 bits) and `test-conversion-truecoloralpha-grayscalealpha.png`
(+2 bytes); `041-Zubat-0.png` is now 1 bit above its floor instead of 3. The
ninth, `pkmn-col/107-Hitmonchan-2.png` (+1 byte), joined the guard in the
refresh below. The reference misses are unchanged: DeflOpt's four
strict-policy floors and none against Defluff.

### A complete search ending above a cut one

Hitmonchan's Max search completes, in about 6 seconds with `f12cf8b`, and ends
at 447 bytes (1,584 bits) at every allowance. Its 446-byte floor (1,574 bits)
came from `0d87ee8` cut at 10 seconds; given 20 or 40 seconds, `0d87ee8` also
completes, in about 16 seconds, and ends at 447. A longer search ending above
a shorter one breaks Max's first principle, that more time never costs
savings.

The deadline cut original-source Max (M12) at its first complete parent,
126 tokens and 1,588 bits. Closed as a losing topology, that parent reaches
1,574 bits through the compact payload-tree floor and its balanced closure.
Given time, the route's first replay replaces it with a 127-token parent of
1,587 bits, from which the same floors find nothing (1,584 bits). Capping the
route at no replays restores 1,574 bits. `074-Geodude-1.png` is the case
recorded on [17 October](#guard-17-october): the replay takes the route from
1,854 to 1,852 bits, and the replaced parent finishes at 1,842 bits instead of
1,848. `041-Zubat-0.png` is a third: without replays the current build ends at
1,730 bits instead of 1,734.

### Accepted change

M12 keeps each complete parent its replays replace (moving the bytes, not
copying them) and, after its final candidate, closes each one the same way:
the compact balanced-tree cleanup (M4), then the terminal tree floors, kept
only if strictly smaller. Each close starts only while routes may start (G0),
so a run already at its deadline does no extra work. Any of those parents is
what a deadline would have handed over, so a longer search can no longer end
above a shorter one at a replay boundary. Ties keep the route's final
candidate, so outputs change only where a replaced parent finishes strictly
smaller, and such a parent is a new encoding, so it also clears the
source-max fixed-point claim that would let M13 skip it. The gate is the
mechanism, not a size: unbounded replays let a deadline choose the parent. The
floor-seeded Max refinement, M11 and M13 also replay to a fixed point, but no
guard floor or sample pointed at them, so they are unchanged. See
[routes and methods](routes-and-methods.md).

### Evidence

| Cohort | Result |
| --- | --- |
| Every third DeflOpt PNG whose Max run completes (176 files at their allowances, builds run side by side) | Byte-identical; CPU 1,805.5 → 1,805.0 s |
| Every second hard Pokémon sprite that completes in the timed deft4j corpus (177) | Byte-identical; CPU 956.8 → 956.6 s |
| Every sixteenth DeflOpt PNG, Max at 10 seconds, alternating serial builds (58, most deadline-bound) | Byte-identical; CPU 836.3 → 836.0 s |
| Hundred-file guard, serial at recorded allowances | 94 of 100 floors pass (91 before): Hitmonchan, Geodude and Zubat now pass; the six failures keep their recorded causes |

Hitmonchan (446 bytes, 1,574 bits), Geodude (1,842 bits) and Zubat
(1,730 bits) now meet or beat their floors at 10 and 40 seconds. Hitmonchan
takes 1.3 seconds longer because the rewritten-seed refinement (M13) starts
from the better parent; the closes themselves take about 25 ms. A probe that
capped M12 at no replays was byte-identical on the first two cohorts, so a
replaced parent rarely finishes better; where one does, it is now kept. API
comparisons on the 52 inputs, in Default with the 180-second budget and in
zero-budget Max, matched in all 104 runs, and two completing Max runs
(`036-Clefable-0.png`, `114-Tangela-1.png`) matched byte for byte with
unchanged instructions retired. A new test checks that the route keeps each
replaced parent, valid and in order. `__text` grew from 841,128 to
844,288 bytes, after keeping the bounded phase out of line (inlined, it
pushed the scheduler out of its caller for 7,868 bytes); the shipped
executable keeps its 925,616 bytes.

### Not changed

- `crossroads.png`: no replay-boundary parent reaches its 2,123-byte floor.
  Capped at zero, one or two replays and given 120 seconds, every run ends at
  2,128 bytes. The floor came from a deadline that cut the route mid-search, a
  state no complete search passes through, so it stays recorded.
- The other 18 DeflOpt Max rows that grew in the refresh below use their whole
  allowance (about 11.5 seconds for 10) and are the deadline cuts recorded
  there.
- Psyduck, Squirtle, Pikachu, Poliwrath and
  `test-conversion-truecoloralpha-grayscalealpha.png` keep their recorded
  causes; refining both early-lineage parents was rejected on
  [9 October](#guard-9-october).

Artifacts: `work/source-max-replaced-parents/`.

## DeflOpt and Defluff refresh on 24 October 2026

### Benchmark state

The DeflOpt and Defluff reports come from executable `18ba70c5…` (`f12cf8b`),
which adds the code-length tree and local-rewrite reuse (`c6f01a6`), the Max
header-planning speedups (`d72c937`, `f12cf8b`) and reporting changes. The
deft4j reports were not refreshed. Against the DeflOpt state of 23 October
(1,914 rows from `54df6aab…`):

| Benchmark | Result |
| --- | --- |
| DeflOpt Default, 957 rows | 3 smaller, none larger; net −13 bytes / −103 bits; runtime 738.1 → 519.3 s |
| DeflOpt Max, 939 rows with unchanged allowances | 178 smaller, 742 identical, 19 larger; net −1,526 bytes / −12,251 bits; runtime 8,650.8 → 7,927.4 s |
| Defluff, 66 pairs | Unchanged: −109 bytes and −938 bits against Defluff, no misses |

Every Max row is no larger than its Default row. The three smaller Default
rows (`pokemon pixel art.png` −10 bytes, `IMG_8555.png` −2,
`profile_gray_disallow_color.png` −1) differ only in their iCCP chunk: PNG
metadata probes stop after 100 milliseconds, and the faster header planner
gets further within them. Their image data is identical, and the earlier
build itself varies by a byte on `pokemon pixel art.png` between runs.

### Reference misses

Unchanged: DeflOpt keeps the four strict-policy floors of 23 October
(`sample-green-400x300.png` and `T_Grass.png`, both modes), each at parity in
the relaxed audit.

### Rows that grew

Quiet serial reruns of the 19 DeflOpt Max rows that grew in bytes or bits, at
their 10-second allowances, alternating builds of `0d87ee8` and `f12cf8b`
twice each: ten repeat, by 1 to 8 bytes (about 35 bytes in all); four vary
between runs; five tie in bytes. Given 20 seconds, the earlier build reaches
the current build's 10-second sizes on the three largest
(`grayscale_alpha_8_should_be_grayscale_trns_8.png` 67,053, `ask_02.png`
36,117, `4.2.07.png` 725,430 bytes), and the current build ties or beats it
(67,053, 36,116 and 725,420). These are deadline cuts: the output-preserving
speedups move where a 10-second search stops, as with the block-plan store on
[23 October](#rows-that-grew-23-october).

## DeflOpt and Defluff refresh on 23 October 2026

### Benchmark state

The DeflOpt and Defluff reports come from executable `54df6aab…`
(`0d87ee8`), which adds the block-plan store (`ef91c11`), the APNG R5 move
(`04d63bd`) and the code-size and build changes. The deft4j reports were not
refreshed: timed deft4j is still from `f6ce13ca…` (`9d5f818`) and the APNG
reports from `ab9a0cd7…` (`b831d49`). Against the previous DeflOpt state
(1,693 rows from `f6ce13ca…`, 221 from `ab9a0cd7…`):

| Benchmark | Result |
| --- | --- |
| DeflOpt Default, 957 rows | 172 smaller, none larger; net −2,804 bytes / −22,447 bits; runtime 880.3 → 738.1 s |
| DeflOpt Max, 932 rows with unchanged allowances | 96 smaller, 779 identical, 23 larger (33 in bytes or bits); net −446 bytes / −3,538 bits; runtime 8,694.2 → 8,570.3 s |
| Defluff, 66 pairs | Unchanged: −109 bytes and −938 bits against Defluff, no misses |

Every Max row is no larger than its Default row. Other applications shared
the machine during the DeflOpt run, so its deadline-bound rows were rerun
serially before any loss was attributed.

### Reference misses

DeflOpt keeps the same four strict-policy floors (`sample-green-400x300.png`
and `T_Grass.png`, both modes); this run's relaxed audit shows all four at
parity. Timed deft4j's 12 misses, rerun with the current executable and the
relaxed audit: 11 reach parity with `--strict 0`, ten of them differing only
by 2 or 3 bits at equal bytes, and the twelfth is the preserved signed PNG
`oxipng/c2pa-signed.png`.

<a id="rows-that-grew-23-october"></a>

### Rows that grew

Quiet serial reruns of the 36 DeflOpt Max rows that grew in bytes or bits, at
their earlier allowances, with builds of `9d5f818` and `0d87ee8`, net +31
bytes; 26 tie or favor the current build (`large/nerd.png` −21). Builds of
each commit attribute the ten that repeat:

| File | At 10 s | Cause | Given time |
| --- | ---: | --- | --- |
| `oxipng/grayscale_alpha_8_should_be_grayscale_8.png` | +29 | Block-plan store (`ef91c11`) | 92,679 against 92,689 before the store at 20 s; 92,663 against 92,670 at 60 s |
| `css-ig-net/test-conversion-truecoloralpha-grayscalealpha.png` | +5 | `ef91c11` | 51,861 for both builds at 20 and 60 s |
| `css-ig-net/sample_14.png` | +5 | `ef91c11` | 7,066 for both at 30 s |
| `css-ig-net/sample_68-fs8.png` | +10 | R18 (`6c81dfa`) | +10 at 40 and 120 s |
| `css-ig-net/Bag.png` | +4 | R18 | 70,481 for both at 30 s |
| `apple-fs8.png`, `Craig_Smith.png`, `butterfly.png` | +1 each | R18 | +1 each at 30 s |
| `medium/micropython const.png` | +4 | Deadline-bound: +13 at R18, 0 at `04d63bd` (APNG only), +4 from `ef91c11` | +1 at 30 s |
| `kensilverman-zip/pngout-20230322-mac.zip` | +1 | R18, through ZIP Max's refined Default | +1 at 30 and 60 s |

The block-plan store changes no Default output and favors Max given time; it
makes the search faster, so a 10-second deadline cuts it elsewhere. On
`grayscale_alpha_8` both builds' main-lineage route reports are identical
apart from timings; the difference is the PNG early lineage, whose quick
floor is Default cut at a fifth of the allowance (2 seconds, against this
file's 3.4-second Default) and so ends at a different parent.

The R18 losses come through the same lineage. On `sample_68-fs8.png` the
main lineage selects the same 8,891-byte stream with or without R18 (9,909
bytes as PNG); both results come from the early lineage, whose quick floor
now ends with R18 (Default 9,948 → 9,925 bytes) and whose refinement then
ends 10 bytes larger. ZIP Max's refined Default shows the same effect on
`pngout-20230322-mac.zip`: R18 shrinks the `pngout` member's Default stream
from 118,741 to 118,706 bytes, and Max's refinement of it ends at 118,698
bytes instead of 118,697; the direct Max branch (120,782) is not
competitive in either build.

Rejected: a seed policy for that quick floor which skips R18, since the
refinement ends with R18 anyway and R18 there changes only the parent. It
recovered six of these losses (`sample_68`, `Bag`, `micropython const`,
`apple-fs8`, `Craig_Smith`, `butterfly`; −18 bytes), but on an unbiased
sample, every eighth DeflOpt PNG by name (116 files, Max at 10 seconds,
alternating builds), it was 0 smaller and 2 larger, net +10 bytes, with
unchanged CPU; `css-ig-net/sample_65-fs8.png` is 9 bytes larger at 10 and 30
seconds. As on [8 October](#early-lineage-parent-8-october), the parent does
not predict the endpoint, so the losses are recorded, not fitted.

<a id="guard-23-october"></a>

### Hundred-file guard

`0d87ee8` passes 91 of 100 floors. Eight failures are those of 17 October,
with the same causes; `041-Zubat-0.png` is now 1 bit above its floor instead
of 3. The ninth, `test-conversion-truecoloralpha-grayscalealpha.png` (floor
51,859 bytes, now 51,861), is the deadline cut above: both builds end at
51,861 given 20 or 60 seconds.

## APNG and Defluff refresh on 17 October 2026

### Benchmark state

The reports come from executable `ab9a0cd7…` (`b831d49`), which adds R18 and
the first form of the APNG header fit. The Defluff report is unchanged in
bytes and bits: −109 bytes and −938 bits against Defluff, no misses. Against
the APNG reports of `e3325451…` (22 September):

| Benchmark | Result |
| --- | --- |
| APNG Max, 2,431 pairs | 2,261 smaller, 11 larger; net −577,288 bytes / −4,620,121 bits; no deft4j misses; lead over deft4j 3,072,150 → 3,649,438 bytes; runtime 50,235 → 49,977 s |
| APNG Default, 2,431 files | 2,298 smaller, 99 larger by 996 bytes (109 larger in bits); net −2,047,932 bytes / −16,385,692 bits; runtime 13,686 → 3,899 s; Default-not-faster flags 4 → 0; Max no larger than Default on every file |

Other heavy work shared the machine during the Max run (load average median
16, peak 60), so its deadline-bound rows were rerun serially before any loss
was attributed.

<a id="rows-that-grew-17-october"></a>

### Rows that grew

APNG Default: builds of `357561d`, `c3c6f60`, `9d5f818`, `6c81dfa` and
`b831d49` on the 110 rows that grew in bytes or bits place 103 of them, 1,315
bytes, at `b831d49`. Its late R2–R4 left R5 in the sweep, so R5 compared token
rewrites against an unfitted header and kept rewrites that blocked the late
fit. The accepted change moves R5 with R2–R4
([R5 follows the fit](research/apng-header-fit-validation.md#r5-follows-the-fit)):
on all 2,431 stickers it saves 261,016 bytes against `6c81dfa` with 58 files
larger, and 67,715 bytes against `b831d49`. One more row,
`4162040_4062577…`, carries 152 bytes after `IEND`; Default has preserved
such payloads since `44b26f0`, unless `--strip` is given, and the older report
predates that. Its Deflate data is smaller than before.

APNG Max: serial reruns of the 11 grown rows at their recorded allowances,
with the accepted change:

- Six reach or beat the earlier result: the three `1293230_*` rows besides
  `103418`, `1145350_430383…` (−11), `321360_1896007…` (−29) and
  `3331000_416373…` (−6). Their benchmark losses came from the shared load.
- `1293230_103418…` (+11) and `2666510_360454…` (+21) beat it at twice the
  allowance (−54, −7): deadline-limited.
- `2286780_434610…` reaches its 6,362 bytes on a rerun.
- `230410_370927…` stays at 3,409 bytes against 3,408 with every build from
  `357561d` on, at 10 and 40 seconds; the earlier result does not reproduce.
- `4162040_4062577…` is 116 bytes above, all from its preserved 152-byte
  payload.

<a id="guard-17-october"></a>

### Hundred-file guard

`b831d49` passes 92 of 100 floors, against 88 for `9d5f818`; `Gingerman.png`,
`Death.png`, both `test-conversion-truecoloralpha-*` files and `sample_25.png`
now pass. The guard has no APNG entries, so the accepted change cannot alter
it. Of the eight failures, `crossroads.png` (+5 bytes), Psyduck, Squirtle and
Pikachu (1 bit each) and Poliwrath (2 bits) keep the causes recorded on
16 October. The others:

- `paperplane-fs8.png`, +14 bytes at 10 seconds, beats its floor at 20
  seconds (9,053 bytes, 64,610 bits against 64,611).
- `074-Geodude-1.png`, +6 bits. Its floor came from `c3c6f60` at 10 seconds,
  and `c3c6f60` itself ends 6 bits above it at 20 and 40 seconds. Builds up to
  `dc68b5f` pass; from `2b40fb0`, whose header-plan reuse speeds the
  source-max route, that route has time at 10 seconds for a replay (1,854 →
  1,852 bits), and from the better parent the tree floors and R4 end at 1,848
  bits instead of 1,842. Every later build ends at 1,848 at every allowance
  from 2 to 40 seconds. It is the parent path dependence recorded for
  `crossroads.png`.
- `041-Zubat-0.png`, +3 bits. `c3c6f60`, which set the floor, now misses it by
  3 bits as well; the current build reaches 1,734 bits, 1 above, at 40
  seconds.

## R15–R17 and D4 on 16 October 2026

### Benchmark state

All four reports come from executable `f6ce13ca…` (`9d5f818`), which adds R15
entropy cuts and their header-aware fallback, R16 terminal merges, R17
terminal token replay, and D4 with its length-family chains, narrow search
and re-spell from literals. Against the `3ceab7ae…` reports at the same
allowances:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 pairs | Bytes unchanged: −109 against Defluff, no misses; `047-Parasect.png` 6 bits smaller |
| DeflOpt Default, 957 rows | 337 smaller, 620 identical, none larger; net −191,908 bytes / −1,535,205 bits; runtime 1,286.1 → 876.2 s |
| DeflOpt Max, 904 rows with unchanged allowances | 282 smaller, 609 identical, 13 larger; net −21,485 bytes / −171,813 bits; runtime 8,717.6 → 8,374.4 s |
| Timed deft4j, 1,621 pairs | 390 smaller, 1,213 identical, 18 larger; net −111,035 bytes / −888,259 bits; runtime 17,427.9 → 16,313.6 s |

The largest gains are the Partnership card (−60,156 bytes Default, −57,413
timed deft4j), `floor pattern.png`, `kzipmix-20200115-linux-static.tar.gz`
(−16,888) and `download_webp`. Every Max row is no larger than its Default
row. The runtimes come from separate complete runs and are observations, not
isolated speedups.

### Reference misses

Unchanged: `samplelib-png/sample-green-400x300.png` and `small/T_Grass.png`
in both DeflOpt modes, and `sample-green` and
`pkmn-col-hard/066-Machop-2.png` in timed deft4j, one byte each. All are
strict-policy floors: each reference sends a single one-bit distance code or
an empty distance alphabet, which strict output must complete. With
`--strict 0` the current executable matches or beats every reference in
Default and Max (`sample-green` 360 = 360, `T_Grass` 443 < 444, `Machop-2`
449 = 449 bytes).

### Rows that grew

34 Max rows grew in bytes or bits across DeflOpt Max and timed deft4j. Quiet
serial reruns of both executables at each recorded allowance, two repeats
each, net +27 bytes over both repeats; half the losses do not repeat or
reverse (`sample_39-fs8.png` −11, `284.png` −15, `filter_0_for_rgba_16.png`
−25 at its earlier 19-second allowance). Builds of every intermediate commit
attribute the repeating ones at 10 seconds to the code-length tree speedup
(`dc68b5f`: `sample_60.png` +10, `crossroads.png` +5), the header-plan store
(`2b40fb0`: `paperplane-fs8.png` +16, three oxipng files 1–3) and R15
(`kpic_src.zip` +1). Neither speedup changes an output given time: both are
deadline paths. At 60 seconds every repeating loss ties or reverses
(`sample_60.png` −6, `interlaced_grayscale_16_should_be_grayscale_8.png` −8)
except two:

- `css-ig-net/Apple512.png`, +36 bytes, stable at 60 and 240 seconds, from
  `9d5f818`. Both lineages of single-image PNG Max select the same main
  stream; the loss is the [early-lineage parent effect](#early-lineage-parent-8-october)
  again. The quick Default parent now includes D4's re-spelled endpoint
  (Default 224,375 → 221,438 bytes), and its `Established` refinement ends at
  218,338 bytes of image data instead of 218,302.
- `kensilverman-zip/kpic_src.zip`, +1 byte, stable, from R15 through ZIP
  Max's refined Default.

Rejected alternative: leaving D4 out of the early lineage's quick parent,
which the main lineage's mandatory floor already covers. It restored
Apple512 (221,245 bytes) and was neutral on 116 D4-eligible validation PNGs
in Max at 10 seconds (8 smaller, 10 larger, net 0), but on the 130 benchmark
PNGs whose Default output shrank and that decode to at least 128 KiB it was
11 smaller and 13 larger, net +220 bytes (`Cherry512.png` +113,
`file05.png` +155). The refined D4 parent helps more than it hurts, so the
two losses are accepted against the corpus gains.

<a id="guard-16-october"></a>

### Hundred-file guard

88 of 100 floors pass at their recorded allowances; the two repeating losses
of 13 October (`grayscale_alpha_8`, `skinsrc.zip`) now pass. The previous
benchmark executable (`c3c6f60`) fails 11 of the same 12 floors and is equal
or further from nine of them (`paperplane-fs8.png` +48 against +1 now,
`test-conversion-truecoloralpha-grayscalealpha.png` +10 against +2). Psyduck,
Squirtle and Pikachu keep their one-bit early-lineage cause, and Poliwrath's
2-bit floor is timing-dependent. At four times the recorded allowance, six of
the eight byte failures reach or beat their floors: `paperplane-fs8.png`
9,053 = 9,053, `Gingerman.png` 80,823 < 80,828, `Death.png` 21,056 < 21,057,
`sample_71.png` 52,573 < 52,594, `test-conversion-truecoloralpha-paletted.png`
2,996 < 3,004 and `sample_25.png` 11,798 < 11,806. The others:

- `crossroads.png` (floor 2,123): every build's complete Max search, 48
  seconds, ends at 2,128. At 10 seconds the deadline cuts the source-max
  route at 16,381 bits and the terminal methods take that parent to 16,215;
  given time the route reaches a better parent, 16,358 bits, which finishes
  at 16,221. A better parent finishing worse is the path dependence recorded
  for the early lineage; only refining both parents would recover it.
- `test-conversion-truecoloralpha-grayscalealpha.png` stays 2 bytes above its
  floor at 40 seconds.

## Smoothed-tree finish and Huffman repair on 13 October 2026

### Benchmark state

All three reports come from executable `3ceab7ae…` (`c3c6f60`), which adds
R14, the repeated tree finish and the corrected length repair of the generic
Huffman builder. Against the `2825c48f…` reports at the same allowances:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 pairs | Unchanged: 61 wins and five ties, −109 bytes / −932 bits; no misses |
| DeflOpt Default, 957 rows | 252 smaller, 705 identical, none larger; net −30,170 bytes / −241,370 bits; runtime 1,254.3 → 1,286.1 s (+2.5%) |
| DeflOpt Max, 937 rows with unchanged allowances | 148 smaller, 757 identical, 32 larger; net −1,658 bytes / −13,303 bits; runtime 9,210.2 → 9,226.0 s |
| Timed deft4j, 1,621 pairs | 211 smaller, 1,362 identical, 48 larger; net −6,038 bytes / −48,332 bits; runtime 17,430.6 → 17,427.9 s |

The misses are unchanged: four DeflOpt rows on two files and twelve deft4j
rows. All strict misses reach parity in the relaxed audit; Max `T_Grass.png`
narrows from 2 bits to 1.

### Rows that grew

The 68 Max rows that grew in either benchmark were rerun as quiet pairs, two
repeats per executable. Together they favour the new executable, net
−482 bytes over both repeats; `oxipng/interlaced_odd_width.png` alone is
2,196 smaller. About half the losses do not repeat. Clean builds of each
commit attribute the repeating ones:

| File | Loss at 10 s | Cause |
| --- | ---: | --- |
| `css-ig-net/Peach512.png` | +138 bytes, also at 145 s | Huffman length repair (`8336d3a`) |
| `css-ig-net/Sock.png` | +57 | Huffman length repair; 2 bytes smaller at 30 s |
| `oxipng/grayscale_alpha_8_should_be_grayscale_alpha_8.png` | +200 | Repeated tree finish (+174) and R14 (+26), through the PNG early lineage |
| `medium-zip/skinsrc.zip` | +25 (guard +20) | Repeated tree finish, through ZIP Max's refined Default |
| `large/nerd.png` and smaller rows | mixed | Deadline-bound; vary between repeats |

**Length repair.** When an unlimited Huffman tree exceeded its depth limit,
the generic builder gave the longest repaired codes to the most frequent
symbols. Giving them the shortest codes, as zlib does, is strictly better for
every tree it builds. Default output is identical on all 957 DeflOpt
fixtures. In Max, the builder supplies one of the 7-bit code-length trees
that the exhaustive header search tries, and its feedback passes now settle
elsewhere: on Peach512 the bounded no-split route ends 178 bytes larger.
Paired Max runs of the commit alone, at the recorded allowances:

| Sample | Smaller / larger | Net | CPU |
| --- | --- | ---: | --- |
| 131 deft4j cases | 24 / 24 | −404 bytes / −3,238 bits | 7,389 → 7,315 s |
| 96 DeflOpt every-tenth Max cases | 1 / 3 | +156 bytes / +1,236 bits, of which Peach512 +148 | 1,717 → 1,714 s |

The correction is kept. Peach512's loss is a stable different basin rather
than a timing effect.

**Parent basins.** The repeated finish makes Default endpoints smaller, and
two lineages refine such an endpoint through `Established`: the PNG early
lineage and ZIP Max's refined Default. On `skinsrc.zip`, member 2's Default
falls from 106,980 to 106,975 bytes, but its refinement ends at 106,873
instead of 106,848. This is the effect recorded on 8 and 9 October. Withholding
finishing steps from such a parent, or refining both parents, lost on the
corpus in each form tested, so no change is made.

### Hundred-file guard

89 of 100 floors pass at their recorded allowances. After this refresh the
deft4j runner added five floors. Two are the repeating losses above:
`grayscale_alpha_8` (+200 bytes) and `skinsrc.zip` (+20). Two predate this
range: no build since `c28f1ad` reaches `medium/Gingerman.png`'s 80,828 bytes
(all give 80,831) or `test-convertir-truecoloralpha-trns.png`'s 9,635 bytes
(all give 9,636–9,637). `medium/Death.png` (+6) varies between repeats from
R14 onward. The six earlier failures keep their recorded causes: Psyduck,
Squirtle and Pikachu by one bit through the early lineage, Poliwrath's
timing-dependent floor, and the two timed cases, which reach their floors
with more time.

## Iterated slide and distance ladder on 9 October 2026

### Benchmark state

All three reports come from executable `069e236f…`, which adds the iterated
boundary slide and R13, the distance-alphabet ladder. Against the
`b4c4329b…` reports at the same allowances:

| Benchmark | Result |
| --- | --- |
| DeflOpt Default, 957 rows | 72 smaller, 885 identical, none larger; net −50,966 bytes; runtime 1,214.7 → 1,248.0 s (+2.7%) |
| DeflOpt Max, 943 rows with unchanged allowances | 97 smaller, 832 identical, 14 larger; net −1,536 bytes / −12,345 bits; runtime 9,314.4 → 9,310.2 s |
| Timed deft4j, 1,621 pairs | 158 smaller, 1,424 identical, 39 larger; net −1,207 bytes / −9,598 bits; runtime 17,429.9 → 17,448.2 s |
| Defluff, 66 pairs | Unchanged: 61 wins and five ties, −109 bytes / −932 bits |

Misses are unchanged: four DeflOpt rows on two files and twelve deft4j rows,
all strict misses.

<a id="rows-that-grew-9-october"></a>

### Rows that grew

Quiet runs of both executables at each recorded allowance:

- `oxipng/interlaced_odd_width.png`, the largest deft4j loss (+2,184 bytes at
  37 seconds), is 24 bytes smaller with the new executable.
- The other 38 larger deft4j rows net −1 byte / +7 bits: 7 smaller, 24
  identical and 7 larger. Only two losses repeat: `054-Psyduck-1.png` and
  `007-Squirtle.png`, one bit each.
- Of the four largest DeflOpt Max losses, only `css-ig-net/Apricot512.png`
  repeats: +361 bytes at 10 and 15 seconds. `BNDT…png` is smaller in quiet
  runs; `nerd.png` and `profile_gray_disallow_color.png` vary in both
  executables.

All three repeating losses are the
[early-lineage parent effect](#early-lineage-parent-8-october) of 8 October. R13 also
improves the PNG early lineage's quick floor (Apricot512 300,389 → 300,284
bytes; Psyduck 1,567 → 1,566 bits). The `Established` refinement then ends
worse from that better parent (Apricot512: 296,654 instead of 296,293 bytes of
Deflate). The main lineage differs only by timing and loses to the early
lineage in both executables. At 20 or 30 seconds the new executable is
10 bytes smaller (298,967 against 298,977).

The four early-lineage losses are accepted against the corpus wins. Rejected
alternatives:

- **Skip the quick floor's terminal finish.** Skipping R1c there lost
  3,156 bytes over 131 paired cases on 8 October. Skipping only R13 restored
  all three files, but over the same cases it was 4 smaller and 20 larger, net
  +1,148 bytes (+469 on `grayscale_alpha_8`, +586 on
  `download_webp__260×280_.png`); the DeflOpt every-tenth Max sample was
  neutral. R13's literal spellings lose matches for every descendant (Columbo
  never searches for new matches), but lost matches do not predict the better
  parent, so R13 stays.
- **Refine both parents.** Refining the unfinished quick floor (without R1c
  and R13) concurrently with the finished one recovered Apricot512
  (−637 bytes) and the Psyduck, Squirtle and Pikachu guard floors at unchanged
  wall time. The refinements compete for cores: over the 131 deft4j cases it
  was 12 smaller and 15 larger, net +3,183 bytes with 15% more CPU; on the
  DeflOpt sample, 2 smaller and 11 larger, net +149 bytes with 17% more
  CPU. Time-bound files lose most: `interlaced_odd_width.png`
  +2,338 bytes, `FsqwhPuaIAIlojU.png` +828 and `nerd.png` +127.
- **Refine the unfinished floor only with leftover allowance.** Psyduck,
  Squirtle and Apricot512 refine until the deadline, so only Pikachu recovered
  (2,090 → 2,089 bits), for 2.9 seconds more wall time on that file. One bit
  does not justify extra wall time on every image that finishes early.

<a id="guard-9-october"></a>

### Hundred-file guard

The new executable passes 93 of 100 floors at recorded allowances. Psyduck and
Squirtle fail by one bit each, as above. The two timed cases reach their floors
with more time: `css-ig-net/sample_61-fs8.png` gives 9,731 bytes at 60 seconds
(floor 9,738) and `medium/LevelLoading.png` 222,662 at 250 seconds (floor
222,666). A clean-build bisect of the three `pkmn` floors set on 22 September
corrects the 8 October attribution of all three to R1b:

| File | Floor | HEAD | Cause |
| --- | ---: | ---: | --- |
| `pkmn-bw/000-Logo-2.png` | 1,059 bits | 1,064 | R1b (`344a76a`); the earlier build keeps 1,059 at 60 seconds |
| `pkmn-bw-hard/062-Poliwrath-1.png` | 1,118 | 1,120 | Timing: `85bf3d7` gives 1,118 at 10 seconds but 1,120 at 30, and `b4a8249`, a speed-only change, moves the 10-second result |
| `pkmn-col-hard/025-Pikachu-2.png` | 2,089 | 2,090 | R1c (`bf2fe12`); the earlier build keeps 2,089 at 60 seconds |

### Strict completion as a final competitor

Logo-2 loses in Max's mandatory Default endpoint, which can become Max's
terminal parent. R1b ran there before R2–R5 and Max's R6–R9 strengthening,
and its uniform complete distance tree changed the header those searches start
from. The old path saved 37 bits through R6 and a final literal/length span;
with R1b first, R6 found nothing and the endpoint settled at 32.

**Accepted.** When R1b wins on a mandatory endpoint, R2–R5 and R6–R9 start from
the endpoint without R1b. Default's exact endpoint (R1b, then R2–R5, R1c and
R13) competes only after Max's terminal searches, which apply R1b to Max's own
incumbent, so Max never trails Default. R2–R5 run twice only when R1b wins.
R1c already followed this rule. It applies to the PNG, standalone,
`SharedExact` and `ApngMax` endpoints.

Only streams where R1b wins can change. A Default scan of every PNG in R1b's
128 KiB size class and every GZIP, ZIP and zlib fixture found 37: 12
single-image PNGs, 9 APNG stickers and 16 ZIP archives. Paired Max runs at
10 seconds:

| Cohort | Result |
| --- | --- |
| 12 single-image PNGs, two repeats | 4 smaller, 8 identical, none larger, every repeat identical: `000-Logo-2.png` 461 → 460 bytes (1,064 → 1,055 bits, below its 1,059 floor), both `060-Poliwag-2.png` −2 bits, `T_Grass.png` −1 bit |
| 16 ZIP archives, two repeats | Identical; their Max members do not build this endpoint |
| 9 APNG stickers, three repeats | Mean +0.7 bytes in total; individual files move up to ±8 bytes between repeats of the same executable |

Rejected first: moving R1b to the end of the terminal sweep changed none of the
three files and made `T_Grass.png` Default one byte larger; removing it from
the sweep alone left Logo-2 at 1,064, which located the effect in the
mandatory endpoint. The unit test
`strict_completion_competes_only_after_max_searches_its_parent` checks that
the competitor equals Default's output, that Max's parent keeps the planned
`[1, 1]` completion, and that Max does not trail Default.

The guard then passes 94 of 100; the six failures are Psyduck, Squirtle,
Poliwrath, Pikachu and the two timed cases. Pikachu's is also the early-lineage
parent effect: both executables reach 2,090 bits in the main lineage, while
the early lineage refines a quick floor that R1c slid to 2,092 bits and finds
nothing; the pre-R1c build reached 2,089 from the unslid floor.

All three reports refreshed with the accepted executable, `2825c48f…`, against
the `069e236f…` states:

| Benchmark | Result |
| --- | --- |
| Defluff, 66 pairs | Unchanged: 61 wins and five ties, −109 bytes / −932 bits; no misses |
| DeflOpt Default, 957 rows | Identical; runtime 1,248.0 → 1,254.3 s |
| DeflOpt Max, 939 rows with unchanged allowances | 19 smaller, 892 identical, 28 larger; net −132 bytes / −1,025 bits; runtime 9,267.6 → 9,271.0 s |
| Timed deft4j, 1,621 pairs | 52 smaller, 1,532 identical, 37 larger; net +32 bytes / +232 bits; runtime 17,448.2 → 17,430.6 s |

The 37 R1b files move exactly as in the paired runs: Logo-2 −1 byte / −9 bits,
each Poliwag-2 −2 bits and T_Grass −1 bit in both benchmarks, net −1 byte /
−12 bits per benchmark. Their one other moved row,
`8x8-zip/Architecture.playdate-pulp.zip` (+2 bits), gives 72,567 bits with
both executables in quiet runs at its 13-second allowance. Every other moved
row, mostly APNGs, is a file the change cannot reach. Quiet paired runs of the
37 deft4j rows that grew favor the accepted executable (14 smaller,
15 identical, 8 larger; net −149 bytes / −1,186 bits), so the journal's
+32 bytes is benchmark-load variance. Misses are unchanged: four DeflOpt and
twelve deft4j strict misses, all at parity in the relaxed audit except the
signed PNG.

## Linear finalization share on 8 October 2026

### Starting state

Before this change, the complete DeflOpt journal (`c2678492…`) had 1,914 rows,
four strict misses on two files, no errors, and no Max row worse than Default.
Defluff passed all 66 pairs: 61 wins and five ties, saving 109 bytes /
932 bits. The timed deft4j report dated from 22 September (`64dad99f…`). All
three are refreshed below with the accepted executable, `b4c4329b…`.

### DeflOpt misses are strict-policy floors

Exact header inspection reproduces both references' bit counts. Both gaps are
the cost of strict output, not missed routes; `--strict 0` beats both
references.

- `samplelib-png/sample-green-400x300.png` has identical payloads. The
  reference sends one 1-bit distance code (HDIST 1); strict output must send a
  complete tree, `[1, 1]`, whose extra code-length entry costs 2 bits, the
  least any complete tree can add.
- `small/T_Grass.png` is literal-only. DeflOpt's literal tree is the
  Huffman-optimal tree, 2,513 payload bits; Columbo's trades 7 payload bits for
  a shorter header and, with the empty distance alphabet relaxed output may
  send, totals 2,774 bits, ten fewer than DeflOpt. Strict completion adds
  14 bits (cheapest: the uniform depth-3 tree); the Huffman tree with any
  strict completion needs at least 2,801 bits.

### Regressions against the 29 September journal

No Default row is worse in any format; Default PNG improves 366 rows and ties
559, saving 13,625 bytes. Twenty Max rows are worse, by 336 bytes in total,
against a net Max saving of 2,252 bytes. Serial reruns of the ten largest with
builds of the 29 September source (`ba00f08`) and the current source, two
repeats each at the recorded allowance, tie or favor the current build except
one `Apricot512.png` repeat 9 bytes larger. The journal losses are deadline
variance under benchmark load: the journal's `download_webp__260×280_.png` Max
row is 208,849 bytes, while quiet runs of the same executable give 208,734.

### Hundred-file guard

Both the current and accepted executables pass 98 of 100 floors at recorded
allowances. The two timed cases reach their floors with more time
(`css-ig-net/sample_61-fs8.png` 9,731 bytes at 60 seconds, floor 9,738;
`medium/LevelLoading.png` 222,662 at 250 seconds, floor 222,666), and on both
the current build beats the 29 September build at 10 and 60 seconds.

### Accepted change

Max streams outside the 1 MiB terminal header class reserved no terminal time,
so primary routes ran through their grace to the hard boundary and R1c, which
has no size class, never started on the final incumbent. The PNG early lineage
(an `Established` continuation) had no share at all, and a Max sweep whose last
method changed the candidate skipped R1c even when no further sweep could
start. Default already slides these streams, so Max missed a systematic saving
on the largest files.

- R1c is linear finalization, like the bounded-depth tree floor: it may start
  until the hard stop it polls. In Max it waits for a settled sweep only while
  another sweep could start.
- `Complete` and `CompleteThenBounded` streams and APNG Max children outside
  the class, and `Established` continuations outside it, reserve a
  finalization share: primary routes keep 19/20 of the allowance and their
  phase grace, so they end at least 1/20 before the hard boundary.

Rejected before the full run: copying the search share's zero phase grace cost
about 2.3 seconds of search on a 10-second allowance (`large/nerd.png`
263 bytes larger in three of three runs). It also returned single PNG images
before the file deadline, so an early-lineage timeout started a reclaim pass
whose mandatory floor overran a 14-second allowance to 22 seconds.

| Cohort | Result |
| --- | --- |
| 15 large PNG streams at their DeflOpt Max allowances, two alternating repeats | All 15 improve on average, saving 5,513 bytes; every run stays within its hard boundary |
| DeflOpt Max sample, every tenth case (96 PNG/ZIP/GZIP) | 22 smaller, 73 identical, one 5 bytes larger (`nerd.png`, whose repeats average a 169-byte saving); net −483 bytes / −3,856 bits; wall 954.3 → 953.3 s |
| Hundred-file guard | Identical to the current executable: 98 of 100 at recorded allowances |
| Timed deft4j, 1,621 pairs, against the 22 September journal at the same allowances | 483 smaller, 1,127 identical, 11 larger; net −27,168 bytes / −217,403 bits; runtime 17,721.6 → 17,429.9 s; misses 13 → 12, all strict-policy floors except the preserved signed PNG |
| DeflOpt, 1,914 rows, against the `c2678492…` journal | Default identical on all 957 rows. Max 242 smaller, 701 identical, 14 larger; net −11,602 bytes / −92,826 bits; Max runtime 9,634.1 → 9,596.9 s. The same four strict misses remain; the relaxed audit, included in this run, shows all four reach parity. No Max row is worse than Default |
| Defluff, 66 pairs | Unchanged: 61 wins and five ties, −109 bytes / −932 bits |

<a id="early-lineage-parent-8-october"></a>

### Rows that grew

Ten of the eleven larger deft4j rows are not regressions of this change: quiet
paired runs of HEAD and the accepted build, two repeats each, tie or favor the
accepted build. Three of them, `pkmn` losses of 1, 2 and 5 bits, are
deterministic, finish in about a second, and cost no bytes. They were first
attributed here to R1b; the 9 October bisect traced them to R1b, R1c and a
timing-dependent floor.

`oxipng/grayscale_alpha_8_should_be_grayscale_alpha_8.png` is a real,
deterministic loss at 10 seconds, 80,094 → 80,637 bytes; at 60 seconds HEAD
and the accepted build both reach 80,014. The PNG early lineage's quick floor
ends with R1c, and its `Established` refinement starts from that slid parent.
From the unslid parent the floor-seeded route finds nothing, and the lineage
reaches 80,031 bytes of Deflate through deft4j-derived refinement. From the
slid parent that route finds 46 bytes first, the lineage follows it, and
reaches only 80,574.

A `CompleteParent` policy omitting R1c from that quick floor restored the file
but was rejected. Over 131 paired cases (every larger row, the 40 largest
wins, 40 further wins and 40 unchanged rows) it was 9 smaller and 20 larger,
net +3,156 bytes, losing 2,452 bytes on `oxipng/interlaced_odd_width.png` and
1,013 on `medium/FsqwhPuaIAIlojU.png`. On the first, both parents continue
through deft4j-derived refinement, but the slid parent's deft4j-derived source
starts 6,554 bytes smaller. Parent size does not predict the better endpoint,
so the loss is recorded, not fitted.

The DeflOpt refresh shows the same two kinds. Of its 14 larger Max rows,
`grayscale_alpha_8` (+543 bytes) and `css-ig-net/Apricot512.png` (+64) are
deterministic parent-choice losses: Apricot512's early lineage refines a slid
300,389-byte quick floor instead of the unslid 300,470-byte one and ends
179 bytes larger. Quiet paired runs tie or favor the accepted build on the
other twelve. The deft4j runner then rotated `grayscale_alpha_8` and the three
`pkmn` files into the hundred-file guard at their earlier floors, which the
accepted build misses for these reasons.

## Strict distance completion on 30 September 2026

<a id="reference-misses-30-september"></a>

### Reference misses

The remaining misses are four DeflOpt rows (two files) and 13 timed-deft4j
rows. Apart from the signed PNG, an independent header inspector shows that
every reference uses an RFC 1951 degenerate distance tree that strict mode
completes: a single one-bit code (half the code space) in 13 rows, or an empty
alphabet in the three `small/T_Grass.png` rows (two reference files).

A singleton needs at least one more code-length symbol, which costs 2–4 bits in
each reference's own header (the code-length code for value 1). Columbo's
singleton gaps are 2–3 bits, at or below that floor, so they are the cost of
the strict policy. The empty case had slack: planning always completed it as
`[1, 1]`, whose code-length symbol 1 sits at position 18 of RFC 1951's
code-length order and raised the number of code-length codes (HCLEN + 4) from
14 to 18.

### Accepted change

Terminal step R1b re-prices each finished strict block whose tokens use at
most one distance symbol with four uniform complete distance trees (depths
1–4). Any complete code covering the used symbol decodes the same payload, so
the choice is exact header cost plus the used symbol's payload change. See
[routes and methods](routes-and-methods.md) for its gates. Adding the same
candidates to the central dynamic planner produced the same wins, but that
planner prices every trial block, so median CPU time on affected small files
rose about 2.4× (`T_Grass` 0.086 → 0.207 s). The terminal step prices each
finished degenerate block once.

### Evidence

Paired concurrent runs of the pre-change and candidate executables compare CPU
time rather than wall time; timed Max trials ran only without competing load.

| Cohort | Result |
| --- | --- |
| DeflOpt corpus Default, 957 files | 943 identical; 13 smaller (PNG and ZIP), saving 18 bytes / 141 meaningful bits; one +1-byte row in a time-sliced metadata stream did not reproduce in five paired repeats. CPU 2,142.3 → 2,143.4 s (+0.05%). |
| Hundred-file guard, Max at recorded allowances | 91 identical; 3 ZIPs smaller by 6 bytes / 53 bits; 6 apparent losses. Paired triple repeats make four byte-identical; R1b finds no candidate in the other two, which vary in both binaries. Both binaries pass the same 92 floors. |
| Timed deft4j strict misses, Max | `T_Grass` moves from +4 to −1 meaningful bit against its reference, resolving the miss. The eleven singleton misses are unchanged. |
| DeflOpt `T_Grass`, strict | The gap narrows from 15 to 2 bits; it remains one byte because 2 bits cross a byte boundary. |

### More time and reachability

The eight guard floors missed at normal allowances, and the six DeflOpt Max
rows flagged as losing more than 10% of their earlier lead, were rerun with
the candidate at 60 seconds (300 seconds for the 136-second `BNDT…` case).

| Source | Longer result vs historical floor or published Max |
| --- | --- |
| `medium/BNDT_on_X…png` (300 s) | −91 bytes / −730 bits |
| `oxipng/interlaced_grayscale_16_should_be_grayscale_16.png` | −75 / −593 |
| `oxipng/filter_0_for_grayscale_16.png` | −59 / −467 |
| `css-ig-net/sample_71.png` | −44 / −351 |
| `css-ig-net/sample_53.png` | −25 / −204 |
| `css-ig-net/sample_25.png` | −7 / −56 |
| `css-ig-net/sample_61-fs8.png` | −5 / −39 |
| `small-zip/Alleyway (EMU).zophar.zip` | −4 / −32 |
| `small-zip/kskinmkr_src.zip` | 0 / 0 |
| `kensilverman-gz/pngout-20200115-bsd.tar.gz` | 0 / 0 |
| `medium/LevelLoading.png` | +6 / +43 at 60 s; the earlier 250-second witness reaches its floor |
| `css-ig-net/my-computer-on-fs8.png` | +3 / +26 at 60 and 180 s |

Every route remains reachable. `my-computer-on-fs8.png` is time-nonmonotonic,
not a code regression: the candidate reaches the published 13,658 bytes in
three of three 10-second runs, R1b does not run on it, and the pre-change
executable also gives 13,661 bytes at 180 seconds, where a different lineage
wins an intermediate comparison. It is recorded, not fitted with a
file-specific rule. Private paired records and harness scripts are under
`work/strict-completion-20260930/`.

## Earlier refreshes

Counts are smaller / identical / larger rows against the baseline, or against
the historical floors for the guard; negative deltas mean smaller output.

| Date | Executable (baseline) | Headline result | Accepted change |
| --- | --- | --- | --- |
| 26 September 2026 | `9b0b6fa3…` (`e3325451…`) | Two APNGs recurred as Default speed-gate flags because Default scheduled their 240 and 100 image streams serially. Afterward a 29-file Default holdout kept identical bytes and bits in 80.95 s instead of 279.61 s, and 30 APNG-named deft4j cases saved 494 bytes / 4,057 bits | Bounded multi-image Default work runs on up to eight worker lanes, limited by the CPU count ([multithreading](routes-and-methods.md#multithreading)) |
| 22 September 2026 | `e3325451…` (`64dad99f…`) | Both APNG residuals beat their older targets at 60 seconds | Eligible `ApngMax` children reserve 1/20 of their allowance for terminal methods ([details](#apng-terminal-share-follow-up-on-22-september-2026)) |
| 22 September 2026 | `64dad99f…` (`6c601870…`) | Default identical; DeflOpt Max 147 / 776 / 34, −7,335 bytes / −58,679 bits; timed deft4j 204 / 1,390 / 27, −2,104 / −16,765; seventeen strict misses; every guard floor reached, 96 at normal allowances and four with more time | None; speed-only changes |
| 15 September 2026 | `6c601870…` (`4d4e1586…`; deft4j `e3bd1f72…`) | DeflOpt Max 117 / 766 / 74, +5,416 bytes / +43,326 bits; timed deft4j 613 / 957 / 51, −3,606 / −29,089, with 15.4% less runtime; guard 89 / 7 / 4 | Max allows R2–R5 in its 1 MiB size class (`11f8f7f1…`): 138 static PNGs 116 / 16 / 6, −1,641 bytes / −13,142 bits ([validation](research/terminal-header-work-class-validation.md)) |
| 13 September 2026 | `4d4e1586…` (`c3f63f77…`) | DeflOpt Max 498 / 443 / 16, −6,320 bytes / −50,674 bits, with 15.9% less time at matched allowances; Default identical; guard 89 / 9 / 2 | Terminal reservation extended from the 128 KiB R1–R5 class to the 1 MiB Max size class (`cd2e432f…`): 138 static PNGs 85 / 30 / 23, −1,009 bytes / −8,114 bits, 6.0% less runtime ([validation](research/terminal-closure-validation.md#follow-up-on-13-september-2026-the-larger-max-work-class)) |
| 11 September 2026 | Baseline `a3d5c69d…` | Seventeen strict misses reproduce, sixteen at relaxed parity plus the signed PNG; guard 99 of 100 | Terminal scheduling and closure correction: the guard replay saves 315 bytes / 2,527 bits against the baseline with 8.3% less trial time ([validation](research/terminal-closure-validation.md)) |
| Through 8 September 2026 | `c5036306…`; complete journals `a700a360…` | DeflOpt six strict-policy rows on three files; timed deft4j twelve strict-policy rows plus the signed PNG; APNG doubled-time pass recovers 68 of 70 prior misses; guard 97 of 100 | The [accepted general changes](#accepted-general-changes) |

## APNG terminal-share follow-up on 22 September 2026

A long primary route could finish on a useful parent with no time left for
short terminal header passes. Eligible `ApngMax` children therefore reserve the
last 1/20 of their soft allowance for terminal methods and leave 19/20 for
primary routes. The rule uses the existing Max size class (≤1 MiB
compressed/decoded, ≤128 source blocks), adds no worker or file-wide allowance,
and keeps the complete Default file floor. Candidate `e3325451…` improves both older APNG
targets at their original 60-second allowances against `64dad99f…`. On the 30
APNG-named timed deft4j cases at recorded allowances, 26 improve, two tie and
two lose in file bytes, a net 2,866 bytes / 22,867 bits saved; no other
benchmark or guard source has APNG frames.

| Source prefix | `64dad99f…` bytes / bits | Candidate bytes / bits | Candidate vs older target |
| --- | ---: | ---: | ---: |
| `2313020_361766…` | 65,394 / 517,985 | 65,330 / 517,483 | −60 bytes / −463 bits |
| `657730_102978…` | 172,311 / 1,371,475 | 172,231 / 1,370,827 | −78 bytes / −634 bits |

## Accepted general changes

These rules, accepted through 8 September 2026, derive from search topology,
complete-stream scoring and bounded resource models, with no corpus identity
or expected score. The [route catalog](routes-and-methods.md) describes their
current form.

- **Topology-aware no-split order (M2).** Two or three blocks, with at most
  two adjacent merge boundaries, run individual one-match pruning first; four
  or more nonempty blocks run cumulative pruning first, so work on an early
  block cannot exhaust the route window before later alignment and merge
  states. With enough time, Max prices the complementary policy as an
  independent late route.
- **Independent topology closure.** A slightly larger floor-seeded,
  deft4j-derived, source-max or changed no-split parent can still win once the
  bounded terminal methods change only its Huffman trees. A losing topology is
  therefore closed before it is discarded, and a winning one once, at the
  final Max stage. For the same reason M2c has no completed-sibling score
  gate.
- **Deterministic hard-boundary rescue.** The bounded-depth rescue prices every
  dynamic block, not only the largest, within ≤1 MiB compressed, ≤1 MiB
  decoded and ≤128 source blocks; with frequencies known, the frontier size is
  independent of token count. A deadline crossed a few milliseconds earlier,
  for example with detailed progress enabled, therefore cannot change which
  block is rescued.
- **Deferred source-max structural closure (M10d).** Under `Complete` and
  `CompleteThenBounded`, one compact completed source-max parent is kept even
  when it is not the timed winner, because it can expose a useful split
  topology; the split closure runs on it after the timed siblings (≤16 KiB
  compressed, ≤256 KiB decoded, ≤16 Ki tokens, one to four nonempty non-stored
  blocks). Shared container policies omit it, so no ZIP member, GZIP member,
  metadata stream or APNG frame can use time reserved for later streams.
- **Bounded long-match source scheduling (M8).** On a large one-block PNG, the
  complete-floor beam normally has cache and range-materialization bandwidth
  to itself before source max runs. Two compact graph shapes let them overlap:
  at least one repartition run per 16 source tokens, or ≤4,000 tokens
  averaging ≥224 decoded bytes per token. The second threshold, seven eighths
  of 256 bytes, selects graphs of almost only long matches, which are cheap to
  price within the 16 KiB compressed size class.
- **Fair APNG independent roots.** A frame's proportional time share can be
  used up by a floor continuation or direct-deft refinement, and parent size
  cannot predict which topology reaches the better endpoint. Under bounded
  `ApngMax`, original-source Max therefore runs concurrently beside either, and
  the retained incumbent still gates selection. The bounded single-image PNG
  policy uses the same overlap. At doubled time this recovered
  68 of the 70 prior APNG byte-and-bit floors and was 1,800 bytes /
  14,440 meaningful bits smaller in aggregate than the previous binary.

Retained controls: a complete Default floor before timed Max work; cooperative
finish within timeout + 10% + 1 second; the narrow source route's bound of
1 MiB compressed input and 128 nonempty blocks; overlap of independent deft4j
and floor-seeded topologies within the bounded worker and memory envelope; a
cheap pass over compact split's structural cut set before exact finalization;
and candidate identity and completed-plan caches against replaying equivalent
states.

## Accepted trade-offs

Current:

- **Early-lineage parent choice.** The PNG early lineage's quick floor ends
  with R1c and R13, and its `Established` refinement can end worse from that
  better parent: `grayscale_alpha_8` on 8 October, and Apricot512, Psyduck,
  Squirtle and Pikachu on 9 October. Parent size does not predict the better
  endpoint, and each fix tried cost more bytes or time than it recovered
  ([8 October](#early-lineage-parent-8-october), [9 October](#rows-that-grew-9-october)).
  Squirtle and Pikachu now reach their guard floors through finished kept
  candidates ([29 October](#kept-candidates-29-october),
  [31 October](#kept-refinements-31-october)); Psyduck stays 1 bit above.
- **Replay-internal state.** At 3 to 10 seconds source max's first replay
  on `sample_20.png` is cut inside its search at a state that finishes at
  9,692 bytes; a complete run passes that state without emitting it and ends
  at 9,696 ([3 November](#kept-source-max-losers-3-november)).
- **Split parent.** From `9f36bdb` on, M10c's split of the floor-seeded parent
  of `sample_35-fs8.png` is 3 bits smaller, and its finish ends 28 bits larger,
  3 bytes in all. The earlier split is no longer built, so no kept candidate
  can reach its endpoint ([31 October](#kept-refinements-31-october)).
- **Floor-seeded continuation before the no-split continuation.** Once the
  floor's Max descendant leads, M7a can use the primary time up to the hard
  stop, and M2c never runs: `Mango512.png` is 93 bytes larger once a build
  gets the descendant ahead within its allowance.
  Running M2c beside M7a recovered it but made `Cherry512.png` 273 bytes
  larger, and was larger in total on a sample of the rows it changes
  ([29 October](#mango512-step-29-october)). `Sock.png` saves 815 bytes at
  6–9 seconds and 759 from 10 seconds for the same reason. Source max, which
  M7a starved the same way, now runs beside it within the G0t search share
  ([5 November](#source-max-beside-the-continuation-5-november)). M2c beside
  M7a within that share recovered `Sock.png` but repeated 36 bytes larger on
  `black817-480x360-3.5.png`, and its net gain rested on `Sock.png` alone
  ([5 November](#m2c-beside-the-continuation-5-november)).
- **Kept-candidate order.** M14 finishes a losing contender's kept candidates
  last, since no shorter run is likely to start from them.
  `profile_srgb_allow_gray.png` is 5 bytes larger, because one finished first
  led to its smaller close; finishing them first instead cost
  `sample_65-fs8.png` 10–15 bytes ([30 October](#kept-replacements-30-october)).
- **Default fixed point compared last.** For a file of one stream or image, a
  stream's Default fixed point is compared after Max's passes and is never
  their parent. `basn6a16.png`, `bgan6a16.png` and `bgyn6a16.png` are 4 bits
  larger and `filmreel.png` 2, where the fixed point won only as a parent; as
  a parent it cost `IMG_8555.png` 242 bytes
  ([2 December](#beside-fixed-points-2-december)).
- **Short deadlines after R21 and the split record.** Eight small PNGs end
  1–22 bytes larger at 10 seconds since R21, and two 2 and 16 bytes larger
  since the split record. Each returns to or below its earlier result by
  40–80 seconds ([2 December](#beside-fixed-points-2-december)).
- **Timing.** `sample_61-fs8.png` and `LevelLoading.png` reach their floors
  only with more time ([guard](#guard-9-october)), and `my-computer-on-fs8.png`
  is time-nonmonotonic ([30 September](#more-time-and-reachability)).
  `BNDT_on_X…png` lands on a load-dependent state at 10 seconds and on one
  result from 15 ([10 November](#stage-grace-10-november)). None gets a
  file-specific rule. Poliwrath, listed here until 31 October, now reaches
  its floor through a kept candidate
  ([31 October](#kept-refinements-31-october)).
- **Source-max replay parent.** `074-Geodude-1.png` ends better from a
  source-max parent that the deadline cut short than from the replayed one;
  only refining both parents would recover it
  ([16 October](#guard-16-october), [17 October](#guard-17-october)).
  `crossroads.png`, listed here until 29 October, now ends below its floor at
  10 seconds, since M14 finishes every kept candidate
  ([29 October](#kept-candidates-29-october)).
- **APNG fit order.** With R2–R5 after R18, R5's late rewrites miss the tree
  floors and refit that the sweep order gave them: `apng-medium/ball.png` is
  50 bytes above `6c81dfa`, against 261,016 bytes saved on the sticker corpus;
  a refit after R5 recovered too little for its cost
  ([17 October](#rows-that-grew-17-october)).
- **Strict policy.** The strict misses are the cost of strict output; relaxed
  output reaches parity on all but the signed PNG
  ([DeflOpt](#deflopt-misses-are-strict-policy-floors),
  [deft4j](#reference-misses-30-september)).

Accepted on 8 September 2026 and since superseded:

- Three guard residuals totaling 11 bytes / 84 meaningful bits, the largest
  `medium/LevelLoading.png` at 6 bytes / 49 bits. By 11 September only
  LevelLoading remained.
- Two APNG general-route trade-offs, `2313020_361766…` 4 bytes / 39 bits and
  `657730_102978…` 2 bytes / 14 bits above the previous binary. Restoring them
  by changing general Huffman/tree pricing caused five rolling-guard
  regressions; the
  [22 September terminal share](#apng-terminal-share-follow-up-on-22-september-2026)
  took both below their older targets.
- Two sampled Max endpoints that were not reproduced lie outside the changed
  size class and still pass the reference and Max-over-Default gates: timed
  search variance, not a reason for a corpus-specific rule.

## Verification

Each dated entry records its own checks. The 8 September integrated candidate
passed:

- `cargo test --locked`: 507 tests (448 library, 46 CLI, 13 public API);
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`
  and `git diff --check`.

Tracked source and `Cargo.toml` contain no user, repository or temporary
absolute path. Distribution binaries remain subject to the release path
audit; ordinary developer builds may retain toolchain paths.

Accepted routing and provenance are maintained in
[routes and methods](routes-and-methods.md).
