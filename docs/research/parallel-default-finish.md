<!-- SPDX-License-Identifier: MIT -->

# Parallel Default finishing

2–4 December 2026. Baseline: `9940a90`. **Merged**: every step below runs on
worker threads, with no switch, and output is identical to the sequential run
on every input checked. The prototype switched each step on with an environment
variable, as the measurements below name them; the merge made each minimum a
constant and replaced the verify switches with unit tests and the
`verify-parallel` feature ([Merge](#merge)):

| Prototype variable | Runs on worker threads |
| --- | --- |
| `R_PAR=1` | R13 (distance-alphabet ladder), R14 (smoothed-tree finish), R17 (terminal token replay) |
| `R_PAR15=1`, with `R_PAR` | R15 (entropy cuts) |
| `R_SLIDE=1` | R1c (fixed-tree boundary slide): its sweeps and its re-plans of moved blocks |
| `R_SLIDE_WALK=0 R_SLIDE_PLAN=0` | R1c without its minimum work per worker |
| `R_NORMAL=1` | The Normal route's token floor and source-order walk, in every planning call of the route |
| `R_NORMAL_MIN=0` | The Normal route pool on sources of any size |
| `R_VERIFY=1`, `R_VERIFY=2` | Nothing more: the Normal route and D4 re-plan in order each worker plan kept across a change of alignment (1) or every kept plan (2), the boundary program prices again each edge priced ahead (2), the source-aligned floor searches again each range searched ahead (2), the finish tightens again each plan tightened on a worker (2), and each reports any that differ |
| `R_REPARSE=1` | The validated parse of each rewrite Columbo emits, in contiguous runs of blocks |
| `R_REPARSE_MIN=1` | The run parse on rewrites of any size |
| `R_REPARSE_VERIFY=1` | Nothing more: each rewrite parsed in runs is parsed again in order, and any difference and both times are reported |
| `R_D4=1` | D4 (Default's source topology): each source block's search |
| `R_D4_MIN=0` | D4 on workers for sources of any size |
| `R_EMIT=1` | The emit of each stream from its plans, in contiguous runs of blocks |
| `R_EMIT_MIN=1` | The emit in runs on streams of any size |
| `R_EMIT_VERIFY=1` | Nothing more: each stream emitted in runs is emitted again in order, and any difference and both times are reported |
| `R_DP=1`, with `R_NORMAL` | The boundary program's range edges, priced ahead of it on the Normal route's pool |
| `R_DP_MIN=0` | The boundary program's edges ahead for programs of any size |
| `R_SAF=1`, with `R_NORMAL` | The source-aligned Huffman floor's searches, on the Normal route's pool |
| `R_CORES=1` | Nothing more: a pool started inside a ZIP or GZIP member worker or a PNG image worker takes only the cores those workers leave |
| `R_FINISH=1` | Each planning call's finish: the tightening of every plan after the last alignment-dependent one |
| `R_FINISH_MIN=0` | The finish on workers for any number of tokens |

The bounded-depth tree floor's trees, R16's merged pairs, the proven-submatch
route's blocks, the blocks of R2, R5 and R20, and with smaller tables R4's,
followed on 6 December, after the merge, with no prototype switch
([Tree floors](#tree-floors), [Terminal merges](#terminal-merges),
[Proven-submatch route](#proven-submatch-route),
[Terminal header searches](#terminal-header-searches),
[R4 tables](#r4-tables)). On 7 December, the ordinary planner's bounded
grouping, Default's pricing of source split cuts beside the whole-block search,
and the nested split's ranges followed
([Fragmented streams](#fragmented-streams),
[Split base search beside the cuts](#split-base-search-beside-the-cuts),
[Nested split ranges](#nested-split-ranges)).
[Remaining sequential time](#remaining-sequential-time) records what was left
and why it stays.

Measurements use one local macOS arm64 host with eight cores and Columbo's
optimized release builds; timed runs are alone on an awake host unless noted.

## Origin: Max's time on large files

Of the deft4j benchmark's 957 Max rows, 656 reach the 10-second deadline,
among them all 191 rows of at least 20 KB. On 24 of them, stratified by size
(22 PNG, one ZIP, one GZIP; 8.36 MB of output):

| Allowance | Bytes against 10 s | Wall, sum | User CPU, sum |
| --- | ---: | ---: | ---: |
| 3 s | +695 (+0.008%) | 148 s | 370 s |
| 5 s | +585 (+0.007%) | 190 s | 437 s |
| 10 s | 8,356,341 | 310 s | 655 s |
| 20 s | −256 (−0.003%) | 566 s | 1,082 s |
| 40 s | −673 (−0.008%) | 1,079 s | 1,892 s |

- Max is not time-limited on these rows: about 0.003–0.005% per doubling, and
  results are not monotone in time. The median run used 2.2 of 8 cores.
- The rows that gained with time owe it to slow progress in the floor-seeded
  and deft4j lineages, magnified or undone by where M16's Default re-plan of
  Max's candidate lands. Re-planning up to four other closed candidates beside
  it saved 82 bytes on 3 rows for 19% more wall time; not pursued.
- Work that ignores the deadline sets the wall time of the largest rows. On
  `kzipmix-20200115-linux-static.tar.gz` (2.3 MB, one stream of 109 blocks),
  Max took 17.6 s at `-t 10`, as long as Default's fixed point (`--repeat`,
  17.2 s), and ended at the same size at every allowance from 3 to 40 s. Max's
  complete Default floor took 8.9 s against 5.3 s for Default alone.
- Default alone on that file: about a third of its time in the Normal route's
  planner rounds and two thirds in the finish. By leaf, Huffman tree building
  about 29%, header planning 13%, emitting and reparsing the whole stream after
  each finishing step at least 11%, the boundary slide 8%.

Artifacts: `work/max-time-20261202/`.

## Sharing Default's first pass with M16's rerun

Rejected. For a file of one stream or image, M16 reruns Default beside Max, and
its first pass repeats the Default endpoint that Max's complete floor computes.
A prototype published the floor's endpoint for the rerun to use. It was
identical on all 836 completing deft4j Max rows, and saved 18% of CPU on
`kzipmix` and 3.3% over the 24 large rows, but no wall time: the rerun's
later Default passes still end the run. Max's wall time on large single-stream
files follows Default's fixed-point chain, so only a faster Default would
shorten it.

Artifacts: `work/default-share-20261203/`.

## Method

### Alignment

Terminal methods plan each block at the bit alignment the blocks before it
leave. Alignment reaches a block's plan only through a stored block's padding
and the reuse of a stored original. A per-thread flag in `block.rs` is set
whenever a planner compares a Huffman cost with a stored block that could win
at its least padding (`chunks × 35 + 8 × bytes` bits), or meets a stored
original. A plan made with the flag clear is the same at every alignment.

Workers receive a copy of the run's stop (`SharedStop`); a callback stop, as
verbose progress uses, keeps every step in order.

### R13, R14 and R17

These plan each block alone with an allowance per block. Up to eight workers
first plan every block at the alignment the blocks' original bits give it. The
in-order loop keeps a worker's result when the block's actual alignment is the
one it was planned at, or its flag stayed clear, and plans it again otherwise.

### R15

R15 shares one work and price allowance across a pass's blocks, so a block's
search depends on what earlier blocks spent. Each worker plans a block with the
whole allowance (keeping its log table between blocks) and records the work
and prices spent and whether it ran short: a refused charge, or no work or
prices left. The in-order loop keeps the result, under the alignment rule, only when
the worker never ran short and the work and prices left at that point strictly
exceed what it spent; it then charges that spending. In order, the search
would have made the same charges, each within its allowance, and found the
same plan. On `kzipmix`, 1,004 of 1,009 block searches over R15's three passes
were kept; 5 were planned again because their alignment changed and mattered.

### R1c

On `kzipmix`, Default slides ten times; inside the slide, sweeps took 403 ms
and re-plans of moved blocks 177 ms, and the rest of the slide steps' 1 s was
the emit and reparse that every step pays.

- **Sweeps.** A pair's cheapest cut depends only on its two blocks' tokens,
  decoded bytes and trees, and a block's generation counter changes whenever
  any of them does. Before each sweep, workers walk every unsettled pair of
  Huffman blocks and build the moved blocks for any cheaper cut. The in-order
  sweep keeps a worker's result while both blocks have the generations it was
  walked at. Once a boundary moves, the next pair has changed and is walked in
  order, as before.
- **Re-plans.** Workers re-plan every moved block at the alignment the blocks
  would have if no re-plan were adopted. The in-order assembly keeps a worker's
  plan under the alignment rule and plans again otherwise.

On `kzipmix`, 2,187 of 2,679 pair walks and all 737 re-plans came from workers;
sweeps took 212 ms and re-plans 53 ms.

### Minimum work per worker

Starting and joining scoped workers that do nothing takes 23, 52 and 72 µs of
wall time for 2, 4 and 8 workers, about 24 µs of CPU per worker, four-fifths
of it system time. An in-order pair walk costs 6–12.5 ns per walked token (8.8
on average over the 24 large rows); a re-plan 3.5–93 ns per token (13.9 on
average; small blocks cost more per token, as planning has a fixed part).

R1c's speculation therefore gives each worker at least four times its own
start-up CPU in work, about 100 µs: 16,384 walked tokens (both blocks of each
pair) or 8,192 re-planned tokens, rounded up to powers of two. A sweep or
assembly uses one worker per that many tokens, at most eight, and stays in
order below two. On `kzipmix` it leaves 2,171 of 2,187 speculative walks and
735 of 737 re-plans as they were. R13–R15 have no minimum yet.

### Normal route

In Default, the Normal route (`build_candidate`) plans the stream, emits and
reparses it, and plans the result again until a round stops improving. Each
planning call first builds a token floor, planning every source block alone,
then walks the blocks in order, giving each its whole-block and split search
and trying to merge it with the block before. On `kzipmix`, that planning took
1.64 s of the 3.8 s left once the finishing steps ran on workers.

With `R_NORMAL`, a route over at least 16,384 source tokens keeps up to eight
workers for its whole life. Starting eight workers costs about 0.2 ms of CPU,
and planning costs well over 100 ns per token, so the minimum gives the workers
at least eight times their start-up cost in work. At the start of each Default
planning call over two or more blocks, the route asks the workers for every
block's token-floor plan, when the floor will run, and every block's
source-order search, each at the alignment the blocks' original bits give it.
The floor and the walk take them in order under the alignment rule. A block
that the walk has merged with the one before is planned in order.

- **Affinity.** Each block goes to the worker its content selects (a hash of
  its token count, byte count and symbol frequencies). A replay round mostly
  meets the blocks of the round before, so the same worker plans them again,
  with the per-thread block-plan, header-plan and swap-trial stores that
  planned them the first time. Each worker keeps one canonical plan cache per
  planning call, as the caller does.
- **Flag.** Planning paths the finishing steps never reached now also set the
  alignment flag: a stored block priced in source recoding, merging and
  restoring.
- **Queues.** Requests wait in one mutex-guarded queue per worker, and each
  block's reply in a slot of its own. Every request carries a ticket that
  settles its slot exactly once: with the worker's plans, or empty when the
  request is dropped unplanned, as when the route ends, its worker unwinds, or
  the planning call that asked for it has ended. A walk therefore never waits
  on a block that no worker will plan, and workers skip the requests of an
  ended call. The floor's requests end with the floor.
- **Verification.** `R_VERIFY` plans again in order the blocks whose worker
  plans were kept, and reports any difference in bits, block type, tokens,
  bytes or representation.

### Validated reparse

Each step parses the rewrite it emits before using it
(`parse_validated_rewrite`): the parse checks that the stream decodes to the
source's bytes within the decoded and model limits, and gives the next step
its blocks. With every other switch on, it took 820 of the main thread's 1,722
working samples on `kzipmix` in Default (48%), 375 of 1,155 on `IMG_8555.png`
(32%) and 136 of 504 on `Lemon512.png` (27%).

With `R_REPARSE`, a rewrite whose plans hold at least 32,768 tokens is parsed
in up to eight contiguous runs of blocks with about equal tokens, one per
worker, the first on the calling thread. Columbo emitted the stream from its
plans, so each plan's first bit and decoded offset, and the 32 KiB of history
before it, are known before parsing.

- **Runs.** Each run parses its blocks from its first bit, with the history its
  plans' bytes give and the plans to share, as the in-order parse does.
- **Validity.** The runs stand only when each ends exactly at the next one's
  first bit and decoded offset, decodes to its plans' bytes, and only the
  stream's last block is final. Every run then read the bits and history the
  in-order parse would, and parsed them as it would.
- **Limits.** The decoded limit holds exactly, as each run knows its decoded
  offset. The model limit is replayed in order: a block passes when the model
  payload through its end fits the limit at its start, the lowest the in-order
  parse applies to it. Block counts are replayed in order too.
- **Checksums.** Each run's parser checksums its own bytes, as the in-order
  parse does, and the merge combines the runs' CRC-32 and Adler-32 values in
  order. The first version checksummed every block's bytes again in the merge;
  the reparse results below are from it.
- **Fallback.** Anything else parses in order, which then reports exactly what
  it always did.
- **Minimum.** Starting a scoped worker costs about 24 µs of CPU and parsing
  9–27 ns per token, so 16,384 tokens per run gives each worker at least six
  times its start-up cost in work.
- **Verification.** `R_REPARSE_VERIFY` parses each rewrite parsed in runs
  again in order, compares every field the optimizer reads, and reports both
  times.

### D4

Default's source topology (D4) searches each nonempty source block in order,
at the alignment the blocks before it leave: its ordinary plan, then its
length-family chain and its re-spell from literals, then the no-split route's
narrow search from the smallest of them. Building the candidate from those
plans took 3–4% of D4's samples on the two PNGs; the block searches took the
rest.

With `R_D4`, workers make every nonempty block's search at the start of D4,
each at the alignment the blocks' original bits give it, and the walk keeps a
worker's plan under the alignment rule, planning in order a block whose plan it
cannot keep. The walk still checks the stop before each block. Workers are
scoped to the call, at most one per 1,024 source tokens and at most eight: on
the 1,476 Default inputs, D4 ran on 70, with 1,604 to 742,599 source tokens,
and cost at least about 215 ns per token in order, so 1,024 tokens give a
worker at least eight times its start-up cost in work. `R_VERIFY` checks D4's
kept plans as it does the Normal route's.

### Emit

Each candidate is emitted from its plans before its reparse (`emit_plans`).
With every switch on, D4 included, the Normal route's emits took 126 of the
375 main-thread working samples its calls kept on `kzipmix`, and 46 of 207 on
`IMG_8555.png`, at 2.5–4 ns per token.

With `R_EMIT`, a stream whose plans hold at least 131,072 tokens is emitted in
up to eight contiguous runs of blocks with about equal tokens, as the reparse
splits them, the first on the calling thread.

- **Offsets.** A block's bits depend on where it starts only through its
  offset within a byte: a stored block pads to a byte, and copied source bits
  move by whole bytes when their offsets agree. Each run starts at the sum of
  the bits planned before it, so a worker emits its run into a writer whose
  first byte has that offset's bits zero.
- **Joins.** Each run's first byte is joined to the byte the run before it
  ends in, which holds that run's last bits and zeros above them.
- **Validity.** The runs stand only when each emits exactly the bits its plans
  give; anything else is emitted in order. The in-order emit only checks that
  the total does not exceed the plans' bits.
- **Minimum.** At 2.5–4 ns per token, 65,536 tokens per run give each worker
  about six times its start-up cost in work.
- **Verification.** `R_EMIT_VERIFY` emits each stream emitted in runs again in
  order, compares the bytes and bit counts, and reports both times.

### Boundary program

Max, and Default for an encoded stream of 16,000–100,000 bytes, may regroup a
stream's blocks. Each planning call that may regroup runs a shortest-path
program over cut points, with one state per bit alignment (`boundary_dp`). The
program prices each allowed edge, from one cut to a later one, once, as the
price does not depend on alignment. An edge spanning exactly one source block
takes that block's plan. Any other edge spans a range: the program gathers the
range's tokens and bytes and plans them, looking first in the planning call's
plan cache and then in the calling thread's block-plan store. It then compares
the plan with the stored and original-copy costs at each of the eight
alignments.

With every switch on and the emit in runs, the main thread of `5.1.11.png`
worked 709 of its 731 samples, almost all of them in the program. On the 1,476
Default inputs, the program ran 399 times on 98 inputs, for 35.7 s in order
timed four inputs at a time. A program had up to 2,223 edges, at a median of
about 140 µs per edge.

With `R_DP`, the program's range edges are priced ahead of it, in its order,
through the Normal route's pool:

- **Ahead.** Up to 64 range edges, eight per worker, are in flight. Besides
  the first, which is always asked, they hold at most 256 Ki tokens, about the
  largest range the program makes (250,000 tokens), and 2 MiB of bytes. A
  range that the planning call's cache or the calling thread's store holds
  takes its price from there, as the program would. Any other range goes to the
  worker with the fewest outstanding requests, which prices it as the program
  would. The program takes the edges in its order. It skips
  the edges from cuts it never reaches, as before; dropping them lets a worker
  skip any it has not started.
- **Stores.** A worker's price joins the calling thread's block-plan store
  when the program takes it, so later in-order calls find it as they would
  have. A stored price is the complete plan for its key (the range's symbol
  counts, extra bits, policy and source trees), so it equals a fresh plan.
  Without the stores, programs of 15 edges lost up to 2.5 ms on the pool: the
  calling thread had stored the prices of the ranges its route planned before,
  and the workers, started for each candidate, held none.
- **Pool.** With `R_DP`, a route that may regroup starts the pool for its
  programs even below the Normal route's 16,384 tokens, and the pool then
  plans the route's blocks ahead too (see [Regrouping pools](#regrouping-pools)).
  `R_DP` needs `R_NORMAL`.
- **Minimum.** A program asks the pool only with at least 64 range edges. With
  every range asked (`R_DP_MIN=0`), programs of at most 14 range edges lost
  about 0.2 ms each, and edges cost at least about 4.3 µs each in order, so 64
  range edges cost at least about 0.28 ms in order.
- **Verification.** `R_VERIFY=2` prices each edge priced ahead again in order,
  without the calling thread's store, which may hold the price being checked.
  It reports any difference in byte count or block type, or in any alignment's
  bits, block type or representation kind.

### Source-aligned floor

Before its boundary program, a route that may regroup builds a floor from the
stream's Huffman source blocks at their original boundaries
(`source_aligned_huffman_floor_with_limit`), for two to eight blocks. A
shortest-path pass prices every contiguous range of them, up to 36. Each range
is planned as one block from the planning call's cache, and its template is
that plan or, when cheaper, the blocks' shared table. Each range is then
searched for a cheaper spelling:

- A single block: same-distance runs.
- A merged range: same-distance runs, deft4j's tree pruning and the short
  length bands.
- The whole stream, merged, of at least 100,000 bytes: deft4j, the short bands
  and an extended floor pass. Each result within 256 bits of the cheapest is
  then replayed, an extended floor pass and then a table ladder.

The searches are deterministic and take no deadline, and the floor keeps the
first of the cheapest results that is not stored and costs less than the
template.

On the 1,476 Default inputs, with every switch on, `R_DP` included, the floor
ran 358 times on 95 inputs, for 8.2 s in order timed four inputs at a time.
Calls took 0.8–147 ms, with a median of 18 ms; templates took 1–15 ms per
call. Timed on the pool's threads, the short bands took 37% of the search
time, the replays 22%, deft4j 21%, and same-distance runs and the whole-stream
extended pass 10% each. Same-distance searches took a median 73 µs, the
whole-stream ones 3.7 ms.

With `R_SAF`, the floor's searches run on the Normal route's pool:

- **Templates.** The calling thread plans every range's template first, in the
  floor's order and from the planning call's cache.
- **Batch.** Every range's searches, largest range first, then go to one batch
  at the front of every worker's queue. Each worker, and the calling thread,
  takes the next search not yet taken. A second batch replays the whole
  stream's results within the bound. The floor then takes each range's
  template and best search as in order.
- **Early drop.** Except on a whole stream of at least 100,000 bytes, a search
  keeps its result only while it could still be the range's pick: not stored,
  below the template, and no costlier than the cheapest such result so far.
  The floor takes the first of the cheapest, so a result dropped for costing
  more than another could not have been taken. Such a whole stream keeps all
  its results, as its replays choose by them.
- **Fallback.** A range one of whose searches no thread ran is searched in
  order when the floor reaches it. A range whose template could not be made
  ends the floor if the floor reaches it, as in order.
- **Pool.** A route that may regroup starts the pool for the floor too, as for
  `R_DP`. Every floor asks the pool: it searches at least three ranges, and
  calls cost at least 0.8 ms in order, at least 267 µs per range. `R_SAF` needs
  `R_NORMAL`.
- **Verification.** `R_VERIFY=2` plans and searches each range found ahead
  again in order. It reports any difference in the template's bits, block type
  or representation kind, or in the search result's bits, block type, tokens,
  bytes or representation kind.

### Regrouping pools

With the program's edges and the floor's searches on the pool, the program's
calling thread spent much of its time waiting for edge prices. A temporary
build counted the waits on the 98 Default inputs that run the program: 28,821
waits, 6.3 s in all, against 33.3 s of wall time. Only 15 were for an edge no
worker had started. Per wait, the edge had sat 786 µs in its worker's queue
before starting, ran 200 µs before the program asked for it, and took 214 µs
more while the program waited; 4.0 of the 8 workers were busy on average. Each
edge went to the worker its content selected, so it queued behind that
worker's others while half the pool was idle.

- **Balance.** Each edge now goes to the worker with the fewest outstanding
  plan requests, counting from the one its content selects, which wins a tie.
  The program stores each price it takes on its own thread, so an edge gains
  little from its worker's stores. Per wait, the edge then queued 418 µs, 4.8
  workers were busy, and the waits fell to 5.4 s. At a wait, 15.2 edges were
  asked ahead, 12.5 of them on workers. The look-ahead had stopped at its token
  or byte bound about 22,000 times and at its edge bound 560 times, so the rest
  of the idle time comes from the look-ahead's memory bounds, not the routing.
- **Blocks ahead.** A route that may regroup starts the pool whatever its size,
  for the program and the floor, but below the Normal route's 16,384 tokens the
  pool did not plan the route's blocks ahead. That minimum covers starting the
  workers, which such a pool has already done, so the pool now plans the
  route's token-floor and source-order blocks ahead too. On `mail-fs8.png`, the
  token floor in order had taken 143 of the main thread's 712 samples.

### Nested pools

ZIP and GZIP members and APNG frames already run on up to eight container
workers, and each worker's streams start the pools above as if they ran alone.
On an archive of eight large members, about 75 threads ran on the host's eight
cores, each pool with its own buffers.

With `R_CORES`, each ZIP or GZIP member worker and each PNG image worker counts
itself in one process-wide counter for as long as it runs. Every pool that
chooses its worker count takes no more than the cores the counted workers
leave, read once when it starts. These are the Normal route's pool, the slide
and D4 workers, the terminal steps' speculation, the runs of the reparse and
the emit, and the bounded grouping's prices.

- **In order.** The slide, D4 and terminal speculation run in order when fewer
  than two workers are granted: their caller waits, so one worker would only
  repeat the in-order work. The reparse and the emit split into no more runs
  than the granted workers and the caller can take. The Normal route's pool
  starts no workers when none are granted.
- **Not counted.** Max's routes, the Default rerun and fixed point beside Max,
  and the pools' own workers are not counted. On one stream they keep few
  cores busy. Counting them, or holding a pool's cores while its workers
  waited, slowed the Default work that ends a Max run and the large members of
  an archive.
- **Output.** No step's output depends on its worker count, so the limit
  changes only time and memory. Tests run beside each other in one process and
  would limit each other's pools, so under test the limit never applies; the
  counter's own tests check it directly.

### Core gate

`R_CORES` limits each pool, not their sum: every container worker's pool may
take all the cores the counted workers leave. With `--threads 16` on a 64-core
host, eight PNG image workers could each start eight pool workers, and an APNG
kept about 20 cores busy
([issue 16](https://github.com/ace-dent/columbo/issues/16)). A single stream's
caller also worked beside a pool as large as the limit, so `--threads 1` could
use two cores.

Since 27 December 2026, a gate keeps the threads at work within `--threads`. A
container worker holds a core while it runs, and a pool worker waits for one
before each job and frees it after. A container worker lends its core while it
waits for workers: for a reply, for a step's or a run's workers, and for its
pool to end. A pool whose caller is no container worker starts one worker fewer
than the limit.

- **No deadlock.** The gate hands out the limit or a core per container worker
  at work, whichever is more, as the two branches of a ZIP Max race may run
  more of those than the limit. A container worker that waits has lent its
  core, so a job can always run, and no job waits for another.
- **Pool sizes.** A pool still starts as many workers as `R_CORES` grants, so
  more threads than the limit may exist, waiting. The large member of an uneven
  archive thus keeps enough workers for the cores its small siblings free.
- **Not gated.** Max's routes, the Default rerun and fixed point beside Max
  take no core, as `R_CORES` does not count them; their pools' jobs do. Without
  `--threads`, or with a limit at or above the system's cores, the gate is
  open.

[Core gate results](#core-gate-results) has the measurements.

### Planning call's finish

Each planning call ends by tightening every plan after the last one whose bits
depend on its alignment (`finish_plan`, `tighten_terminal_plan`): a feedback
pass from the block's own tree seeds, then DeflOpt's strict replay. Tightening
a plan reads no other plan, no alignment and no deadline. With every switch on,
`R_CORES` included, `sample` profiles put the finish at 136 of the main
thread's 1,023 working samples on `kzipmix` and 73 of 401 on `IMG_8555.png`
(13% and 18%). Timed in order on the 24 large rows and `mail-fs8.png`, its 187
calls took 491 ms, about 9 ns per tightened token (12 on `kzipmix`, 18 on
`IMG_8555.png`), and calls with 16 or more plans took 75% of that time.

With `R_FINISH`, scoped workers (`on_workers`) tighten the plans in place, at
most one worker per 16,384 tightened tokens (`R_FINISH_MIN`): about 150 µs of
work, six times a worker's start. The plans move into one lock each rather
than being copied. Plans that no worker took, as when `R_CORES` grants fewer
than two workers, are tightened in order. `R_VERIFY=2` tightens each plan
again in order and reports any that differ.

### Tree floors

The bounded-depth tree floor (`refine_with_bounded_depth_tree_floor`) walks a
completed stream's blocks in order and prices every feasible bounded-depth
payload tree for each dynamic block, closing its search at the first block
after the stop is reached; Max's rescue after the hard stop prices the same
trees without a stop. A block's trees read only its own tokens and symbol
counts: not its alignment, the other blocks, or the deadline, except to stop.
Timed in order in an instrumented build, Default on the 24 large rows priced
1,443 blocks in 61 calls in 631 ms, about 440 µs a block (280–670 µs per row):
187 ms of `kzipmix`'s 2.04 s and 71 ms of `IMG_8555.png`'s 1.25 s. The parse
before it took 1 ms in all, and the rebuild of an improved stream 115 ms,
already in runs. Over all 1,476 Default inputs the pricing took 1.32 s, 1.14 s
of it in calls with four or more dynamic blocks; the cheapest call averaged
43 µs a block.

Workers (`on_workers`) now price every dynamic block's trees ahead of the walk,
at most one worker per two dynamic blocks, which gives a worker about four
times its start-up cost in the cheapest case. A pricing the stop did not reach
is the walk's own, so the walk takes each block's trees from the workers. Once
the stop is reached, the walk closes its search at the first block no worker
priced, so trees priced before the stop are kept. Unit tests and
`verify-parallel` builds price each whole tree again in order, without a stop,
and report any difference; the feature build notes each as
`parallel kept bounded-depth tree`. The compact payload-tree floor, at most
eight blocks and 4,096 tokens, stays in order.

A worker's header plans stay in its own thread's store, so a later call does
not find them there. In order, a file's second floor call cost about as much a
block as its first (`kzipmix` 413 and 316 µs, `IMG_8555.png` 352 and 338 µs),
so the caller's store answered little of it, and the workers do not send their
plans back.

### Terminal merges

R16's pass (`plan_terminal_merges`) walks a settled stream's blocks left to
right with a pending block. It merges the pending block with its neighbor,
plans the merged block with the bounded planner, takes the cheaper of that
plan and stored padding at the pending block's alignment, and keeps the merge
when it is strictly smaller than the pair as encoded; the merged block then
stays pending and may absorb its next neighbor. Timed in order in an
instrumented build, Default on the 24 large rows ran 39 passes that priced 984
pairs in 373 ms, 234 ms of it planning: 136 ms of `kzipmix`'s 1.88 s (442
pairs, 109 ms planning) and 33 ms of `IMG_8555.png`'s 1.21 s. They kept 139
merges, and priced 134 pairs whose pending block was already merged. Over all
1,476 Default inputs, 2,132 passes priced 3,663 pairs in 1.07 s; neither the
work budget nor the stop ended a pass. Merging a pair copies both blocks'
tokens and bytes, and took most of the rest: on `sample-clouds2-400x300.png`
six pairs of 1.49 million tokens took 8.6 ms, 0.3 ms of it planning.

Workers (`on_workers`) now merge and plan every pair of non-stored neighbors
ahead of the walk, at most one worker per 16,384 merged tokens: every pass
large enough for two workers cost at least 5.8 ns per merged token, so a worker
gets about four times its start-up cost. A merged block's plan reads only its tokens and counts, and a merged
block has no original bits to reuse, so alignment enters only where the walk
chooses between the plan and stored padding, which it does itself, at the
real alignment. The walk takes a pair's plan from its worker while the pair's
left block is unmerged, after charging the pair's work and checking the stop
as before, and merges the two blocks again only for a merge it keeps; it plans
the pairs of a merged pending block itself. A worker that the stop reached
leaves its pair to the walk. Unit tests and `verify-parallel` builds merge and
plan each pair taken again in order, without the plan store, and report any
difference; the feature build notes each as `parallel kept merged pair`.
GZIP member merging's rounds at joined-stream boundaries stay in order; no
Default input ran them.

A block's plan from a worker would otherwise stay in the worker's store, and
later steps plan merged blocks again: R15 re-cuts them after a win, and a
later pass meets the pairs it priced before. Each worker therefore packs its
plan for the store, and the walk stores each plan it takes, as planning it in
order would have. A pair the caller's store already held is planned again on a
worker: in order, 702 of the 3,663 pricings found their plan stored, mostly in
small passes on ZIP members, but only 81 of 2,109 in passes of 16,384 merged
tokens or more.

### Proven-submatch route

The endpoint-proven lineage (`plan_proven_submatch_route`) walks a finished
endpoint's blocks in order, at the alignment the blocks before it leave. It
plans each block, and on an eligible block runs proven-submatch resegmentation
and, when that is smaller, the short-family floor. Timed in order in an
instrumented build, Default on the 24 large rows ran 31 calls over 609 blocks
in 0.63 s, 5% of the rows' 11.8 s: 172 ms of `kzipmix`'s 1.85 s (174 blocks)
and 116 ms of `IMG_8555.png`'s 1.35 s (104 blocks). Resegmentation took
0.49 s of it, the blocks' plans 0.10 s and the short-family floor 0.04 s. Over
all 1,476 Default inputs, 1,966 calls planned 4,290 blocks in 2.21 s, 1.13 s of
it in the 200 calls of four blocks or more, one on each of 200 inputs.

Workers (`on_workers`) now plan every block of a call ahead of the walk, each
at the alignment the original bits of the blocks before it give, at most one
worker per two blocks, so from four blocks: in Default the route cost at least
87 µs a block in any call of four blocks or more, and a median 551 µs, so a
worker gets at least about seven times the 24 µs it takes to start. The walk keeps a worker's block under the alignment
rule ([Alignment](#alignment)) and plans any other block in order. The guessed
alignment was wrong for 315 of the large rows' 609 blocks, but the planning of
only one block depended on alignment (2 of the 4,290 blocks over all inputs),
so the walk keeps nearly every block. Once the stop cuts a block short in the
walk, every later block would be cut short in order too, so the walk keeps no
later worker block; a worker that the stop reached leaves its block to the
walk. Unit tests and `verify-parallel` builds plan each kept block again in
order, without a stop, and report any difference; the feature build notes
each as `parallel kept proven-submatch block`.

Each block's plan is looked up in the plan store, which is per thread, so a
worker plans again a block the caller's store holds. In order on the large
rows, 278 of the route's 1,981 lookups found a plan stored, and the workers do
not send their plans back, as D4's and the tree floors' do not.

### Terminal header searches

Default's terminal header searches that walk the blocks in order, the
payload/header tradeoff (R2), literal/length span (R3), joint tree and RLE
(R4), symbol set removal (R5) and the payload/header chain (R20), run only on
streams of at most 128 KiB and 128 blocks, so the large rows' profiles hardly
show them. At `3020e20`, they took 75 of the main thread's 174 working samples
on `5.1.11.png` and 137 of 304 on `mail-fs8.png`. Timed in order in an
instrumented build over all 1,476 Default inputs, 118.6 s of wall time in all,
R5 took 18.9 s, R4 11.0 s, R2 2.3 s, R20 2.0 s and R3 0.8 s: 10.6, 6.8, 1.5,
1.0 and 0.3 s of it in calls with two or more blocks that the search searches
past its first checks.

Workers now plan R2's, R5's and R20's blocks ahead of the walk, as they do
R13–R15's and R17's, counting only the blocks a search searches past its first
checks: for R5 a block with a dynamic parent whose codes are strictly
compatible, within 8,192 tokens and 128 KiB; for R2 and R20 a block with a
dynamic parent, whose codes must be compatible in strict mode. R5 cost at
least 141 µs a searched block in any call of two such blocks or more, so it
starts one worker per searched block. R2 and R20 cost at least 88 µs a
searched block in any call of four or more, but 12 µs in some calls of two or
three, so they start one per two. R3 cost almost nothing on some blocks of
every size, and stays in order with strict distance completion (R1b), 0.02 s
in all.

R4 cost at least 120 µs a searched block in such calls, but stays in order for
memory. Its cost and trace tables, with the suffix bounds, take up to 24 MiB
for one block, and up to eight workers would each hold a set. With R4 on
workers too, the summed peak memory of all Default inputs grew 18%, from
35.15 to 41.54 GB. On the 165 inputs whose peak grew, timed twice in one run
of four builds:

| Build | Wall | Summed peak memory |
| --- | --- | --- |
| `3020e20` | 36.60, 36.59 s | 9.89, 9.95 GB |
| R4 on up to eight workers | 28.25, 28.21 s | 16.27, 16.22 GB |
| R4 on up to two workers | 28.99, 28.96 s | 13.28, 13.30 GB |
| R4 in order | 30.94, 30.97 s | 10.20, 10.18 GB |

R4 on workers gave a further 2.7 s, against 6 GB more peak memory; in order,
the rest gave 5.7 s for 0.3 GB. R4 moved to workers once its tables were
halved ([R4 tables](#r4-tables)).

These searches share an allowance across a pass's blocks as R15 does: R5 work
and prices, and R2 and R20 the pass's 1,024 header prices. The walk keeps a
worker's block by R15's rule, applied to each allowance. Each of their checks
either charges work it then does, or tests whether anything is left, so a
search that never ran short with the whole allowance makes the same charges
and finds the same plan from any allowance that strictly exceeds what it
spent. Over all Default inputs, R5's allowance refused a charge in 2 of 2,401
passes, and at least 458 of the 1,024 header prices remained, so the walk
keeps nearly every block.

A worker now takes no block once the stop is reached and leaves the walk a
block the stop reached during its search, in R13–R15 and R17 too, as in the
later steps; before, the walk kept a worker's search of R13–R15 or R17 that the
stop had cut short. Unit tests and `verify-parallel` builds plan each kept
block again in order, without a stop, from the allowance the walk has left,
and report any difference in its plans or spending; the feature build notes
each as `parallel kept terminal block`. R13–R15 and R17 had no such check
before. A unit test also checks that a search given exactly one unit of work
and one price more than it spent ends the same way.

### R4 tables

R4's search spends its time relaxing edges, not waiting on memory. Timed in an
instrumented build over all Default inputs, four at a time, the 3,350 searches
that passed its first bound took 1.1 s preparing, 2.2 s filling the cost and
trace tables and 11.1 s searching. On the 60 inputs with the most R4 time,
32-bit costs left the search's time unchanged (3.06 s against 3.10 and
3.03 s), but cut the fill from 0.51 to 0.37 s and the inputs' summed peak
memory 10%, from 4.42 to 3.99 GB. A target of each block's optimum plus one
bit cut the search only 21%, from 8.85 to 6.98 s on the blocks R4 found a
plan for: the parent's bits, its usual target, are within 0.2% of the optimum
at the median, so a better first target is not worth finding.

The tables are now half their size. Every stored cost is below the target, the
parent block's bits, which the terminal searches' size limits keep far below
2^32, so costs take 32 bits; a larger target would be lowered to 2^32 − 1. A
trace held its predecessor's cell index in 32 bits. It now holds, in 16, the
kind of edge that reached the state, the predecessor's previous length and the
run's extra count, from which the predecessor's capacity follows: a single
length or a 16 repeat spends its units, or starts the distance code at full
capacity once the literal/length code is complete, and a zero run spends none,
or crosses with the literal/length code complete. At depth 9 the tables and
suffix bounds take less than 12 MiB, down from 24 MiB. The search, its charges
and the plans it finds are unchanged; a unit test compares them with a
per-edge reference on 2,000 random problems.

With the smaller tables, R4 plans its blocks on workers as R5 does, one worker
per block with a dynamic parent whose codes are strictly compatible, and the
walk keeps a worker's block by the rule above applied to R4's work. R4 skips
relaxing the edges of states that share a group when every edge of the group is
affordable, which gives the same states as relaxing them, so its checks too
either charge work they then do or test whether anything is left.

### Fragmented streams

At `8b8c23f`, on streams of 9–128 source blocks, the comparison floor's planning
call spent most of the main thread's time in two steps that ran in order. Of
`ss1.png`'s 2,460 working main-thread samples, the walk's search of each source
or merged block (`plan_source_with_search`), which the walk's adjacent merge
trials call for each merged pair, took 2,278, and 1,956 of them priced the
source split's cuts (`plan_structural_ranges`). Of `y2rc2_large.png`'s 2,656,
the ordinary planner's bounded grouping took 1,184, pricing its range table in
order, and the walk's searches 1,324. Timed in an instrumented build over all
1,476 Default inputs, the split search priced cuts on the main thread for 7.2 s
on 419 inputs, 2.0 s of it on `ss1.png` and 0.6 s on `y2rc2_large.png`, and
bounded grouping took 3.3 s on 27 inputs, 1.4 s of it on `y2rc2_large.png`.

The ordinary planner's bounded grouping now prices its range table on up to
four workers, as M7's standalone form already did, its rows returning in source
order; they later moved to the Normal route's pool
([Bounded grouping rows](#bounded-grouping-rows)).

Default's split search now prices its cuts ahead of the in-order pricing. A
first version planned each cut's two ranges on fresh scoped workers. It gave the
same output and cut `ss1.png`'s wall time 20% and `y2rc2_large.png`'s 28%, but
a fresh worker starts with empty header and plan stores: on `ss1.png` it planned
12,307 ranges in 4.76 s of CPU, which took 1.87 s on the calling thread, and
44% of the ranges were already in that thread's plan cache or store. The search
now looks each range up in this thread's plan cache and store first, as the
in-order pricing would, and sends the rest as one batch to the Normal route's
pool, ahead of its queued requests. The pool's workers keep their stores
between calls, and the calling thread takes searches from the batch too. A
worker packs each plan for the calling thread's store, which keeps it when the
in-order pricing takes the cut, as planning it there would have. A range's
reusable plan does not depend on alignment, so the pricing takes each cut's
bits at the alignment its left range leaves, and makes the ranges again only
for a cut that beats the best so far. The block's composite view now shares the
block's buffers instead of borrowing them, so that a search can hold it. Max
prices its cuts in order, as does Default without the pool or with a stop that
cannot be shared.

Unit tests and `verify-parallel` builds plan each range priced ahead again
without the store, and compare bounded grouping's range table with the in-order
one; the feature build notes each as `parallel kept cut range` and
`parallel kept bounded range prices`.

### Bounded grouping rows

Bounded grouping's four workers still kept the main thread waiting: on
`y2rc2_large.png`, at `e7a4b57`, it waited 690 of its 1,954 samples for them,
across five calls of 35 to 45 blocks. A row scores each group by planning its
header, through the thread-local header plan store, which a fresh worker starts
empty: the 21 workers took 1,840 samples, against 1,184 for the same rows in
order on the main thread before.

The rows now go as a batch to the Normal route's pool when the planning thread
has one, as the split search's cut ranges do, and that thread takes rows too.
The pool's workers keep their stores between planning calls. Each row reads an
owned summary of each source block, its counts, short-family statistics, extra
bits and floor plan's bits, so that a search can hold them. Without a pool, as
in M7's standalone form, up to four scoped workers each take the next row,
rather than a fixed share. Any row that no worker priced is priced on the
calling thread, and unit tests and `verify-parallel` builds compare the table
with the in-order one, as before.

### Split base search beside the cuts

Default's split search searched the whole block before it made its cuts and
sent their ranges to the pool, so the calling thread then took searches from
the batch and waited for the rest. The cuts do not depend on the whole-block
search, and the in-order pricing compares them with it only afterwards. The
search now makes its cuts and starts the batch first, runs the whole-block
search while the pool's workers price the cuts, and then joins the batch. A stop
reached during the whole-block search drops the batch, and its workers stop
taking from it. Timed in an instrumented build over all 1,476 Default inputs at
`8b8c23f`, the whole-block searches of the split searches on the main thread
took 1.35 s, beside 7.22 s of in-order cut pricing.

### Nested split ranges

When the runner-up cut is within 64 bits of the best, Default splits the
runner-up's larger side again at its midpoint, and on small blocks at the exact
midpoint inside a match too, and prices each as three ranges. The cut pricing
holds the third range, but the calling thread planned the two new ranges of
each inner cut in order, so up to four range searches ran one after another
after the cut batch. At `1658adc`, in `sample` profiles at 1 ms, this pricing
took 273 of `ss1.png`'s 1,103 working main-thread samples (25%), and 33 of
`y2rc2_large.png`'s 1,382, while the pool's eight threads waited in 6,805 and
7,980 samples.

The cut pricing ahead now takes any candidate's boundaries, so the nested
candidates go through it too: this thread looks up each range in its plan cache
and store, the pool's workers and this thread plan the rest as one batch, and
the in-order pricing then takes each candidate's plans, storing a worker's in
this thread's store as planning them here would have, and makes the ranges
again only for a candidate that beats the best so far. A candidate whose range
no thread priced is priced in order as before. Unit tests and `verify-parallel`
builds compare each worker's range plan with the in-order one, as for the cuts.

## Results

Every arm gave byte-identical output to the sequential build on all 1,476
Default inputs and all 836 completing deft4j Max rows (four jobs).
Instructions against the arm before it:

| Arm | Default, 1,476 inputs | Max, 836 completing rows |
| --- | --- | --- |
| R13, R14, R17 | +0.70% | +0.03% |
| R15 too | +1.42% | +0.07% |
| R1c too (no minimum) | +0.96% | −0.03% |

Default on the 24 large rows, each alone, arms rotated per file; two runs of
each comparison:

| Arm | Wall | User CPU |
| --- | --- | --- |
| Sequential | 28.6 s; 28.5, 28.9 s; 29.4, 28.8 s | 28.2 s; 28.1, 28.4 s; 28.8, 28.3 s |
| R13, R14, R17 | 26.1 s (−9.0%) | 30.0 s (+6.6%) |
| R15 too | 24.8, 24.9 s (−13.4%) | 32.2, 32.4 s (+14.4%) |
| R1c too | 25.2, 24.1 s (−15.0%) | 34.3, 33.5 s (+18.6%) |
| R1c with its minimum | 25.57, 24.88 s (no minimum: 25.41, 24.81 s) | 34.04, 33.84 s (no minimum: 34.07, 33.90 s) |

The sequential row lists the baseline of each comparison in turn.

- `kzipmix`, Default: 5.5 s sequential; 4.6 s with R13, R14 and R17; 4.0–4.2 s
  with R15; 3.75–4.1 s with R1c (−29% in the cleaner run). Max at `-t 10`
  with R13, R14 and R17: 18.7 → 14.8 s.
- `IMG_8555.png`, Default: 3.85 → 3.43 s with R13, R14 and R17.
- Max at `-t 10` on the 24 large rows with R13, R14 and R17: 312.8 → 305.9 s
  (−2.2%); 20 identical, 4 changed by deadline timing. Max's wall time falls
  where Default's fixed-point passes end the run, as on the GZIP; on
  deadline-bound PNGs it barely moves.
- Peak memory: up to 25 MB more with R13–R15 and 10 MB more again with R1c.
- R15 costs about 0.8 s of CPU for 0.4 s of wall time on `kzipmix`, roughly
  twice its sequential CPU, as the earlier steps also cost.

R1c's minimum, measured with every arm run on each input in rotated order,
four inputs at a time, CPU from `wait4`, two runs, against R13–R15 alone:

| Output size | Rows | R1c, no minimum | R1c, minimum | System CPU (R13–R15 / no minimum / minimum) |
| --- | ---: | --- | --- | --- |
| Under 4 KB | 1,119 | +0.23%, +0.32% | −0.46%, +0.24% | 4.39/4.42/4.39 s, 4.18/4.22/4.22 s |
| 4–64 KB | 339 | +1.29%, +1.23% | +0.49%, +0.30% | 4.14/4.50/4.20 s, 4.02/4.33/4.05 s |
| 64 KB–1 MB | 16 | +4.26%, +4.22% | +5.97%, +5.49% | 0.38/0.49/0.49 s, 0.46/0.54/0.55 s |
| All | 1,476 | +1.76%, +1.78% | +0.46%, +0.22% | 9.03/9.57/9.25 s, 8.81/9.27/9.00 s |

The minimum removes the speculation's cost on 4–64 KB outputs and changes
nothing measurable on large ones. The larger cost on 64 KB–1 MB outputs comes
from walks that a move made stale, walked again in order, and from the
workers' lower efficiency. Running each arm as its own pass over the inputs was
unusable for CPU: user CPU rose with run order (173, 179 and 186 s). The two
outputs over 1 MB are left out: `Partnership_Card___John_Lewis_Finance.png` ran
its arms in the same order in both runs, and alone, in rotated orders, took
7.27–7.73 s with R13–R15 and 6.89–6.98 s with R1c, with or without the minimum.

### Normal route results

With every switch on, the pool for sources of any size (`R_NORMAL_MIN=0`) and
every kept worker plan planned again in order (`R_VERIFY=2`), output was
identical to the sequential build on all 1,476 Default inputs and all 836
completing deft4j Max rows, with no differing plan. On the 479 Default inputs
that used the pool, 20,197 worker plans were kept, 6,800 of them at another
alignment than the one they were planned at. The mutex queues, which replaced
standard channels, gave the same output as the channels on all 1,476 inputs
under the same check, and ran at their speed: `kzipmix` in 2.79–2.87 s against
2.78–2.81 s, the 24 large rows in 18.10 s against 18.13 s in the steadier of
two runs, for the same user CPU and peak memory.

Default on the 24 large rows, each alone, arms rotated per file, two runs:

| Arm | Wall | User CPU |
| --- | --- | --- |
| Sequential | 29.13, 29.02 s | 28.46, 28.51 s |
| R13–R15, R1c | 24.53, 24.46 s (−15.8%) | 33.82, 33.74 s (+18.6%) |
| Normal route too | 18.96, 19.02 s (−34.7%) | 37.31, 37.53 s (+31.4%) |

- `kzipmix`, Default: 5.55–5.58 s sequential, 3.76–3.82 s with the finishing
  steps on workers, 2.90–3.09 s with the Normal route too (−44 to −48%), for 5.5 →
  7.9 s of user CPU.
- `IMG_8555.png`, Default: 3.85 → 3.29 → 2.00 s; `Lemon512.png` 1.52 → 1.31 →
  1.04 s; `sample-boat.png` 1.41 → 1.18 → 0.98 s.
- Max at `-t 10`, every switch on: `kzipmix` 18.29, 18.83 → 11.89, 11.86 s,
  identical, for 30 → 49.5 s of user CPU; `IMG_8555.png` 23.19, 23.69 →
  20.30, 20.45 s, for 80 → 106–111 s of user CPU, 237 bytes smaller (846,273 →
  846,036 B) as the deadline cuts its lineages at other points. Max gains only where
  it plans as Default does: exhaustive planning calls do not use the pool.
- Peak memory: up to 37 MB more than with the finishing steps alone, and up to
  61 MB more than sequential (17.7 and 33 MB in the second run).

CPU by output size, with both arms run on each input in rotated order, four
inputs at a time, CPU from `wait4`, against the finishing steps on workers:

| Output size | Rows | User and system CPU | System CPU | Wall |
| --- | ---: | --- | --- | --- |
| Under 4 KB | 1,119 | +0.13% | 4.38 → 4.38 s | +0.1% |
| 4–64 KB | 339 | +3.86% | 4.65 → 4.91 s | −4.5% |
| 64 KB–1 MB | 16 | +9.63% | 0.56 → 0.62 s | −19.5% |
| Over 1 MB | 2 | +15.09% | 0.19 → 0.22 s | −26.5% |
| All | 1,476 | +4.60% | 9.78 → 10.13 s | −5.6% |

Under 4 KB, the pool's cost is within noise. Above it, the extra CPU is the
workers' planning that the in-order walk does not use (blocks it merges, and
plans made stale by an alignment that mattered) and the workers' lower
efficiency; each size band still saves wall time.

Full benchmarks with every switch on (build `59d107a2`), against the
published states (DeflOpt from `773dd264`, before `3973051` and `9940a90`;
Defluff from `3973051`):

- Defluff: all 66 rows identical, no misses.
- DeflOpt Default: all 957 rows identical; summed time 234.7 → 190.6 s
  (−19%). Two Max allowances fell as Default got faster (`kzipmix` 11 → 10 s,
  `Partnership_Card___John_Lewis_Finance.png` 14 → 10 s); their Max outputs
  did not change.
- DeflOpt Max: the gates pass (the same three known misses, no Max row larger
  than Default, no errors); 855 rows identical, summed time +0.6%. The 10
  changed rows that complete before the deadline shrank by 3 bytes in all and
  give the same output with the switches off, so the commits after `773dd264`
  made those gains. 92 deadline-bound rows changed: 43 smaller, 49 larger, net
  +400 bytes. Rerun alone at the same allowance, the eight largest losses
  netted −2 bytes with the switches on against off; three repeated their loss
  exactly with the switches off.
- `interlaced_palette_8_should_be_grayscale_8.png` ends in several basins at
  10 s (89,222 to 89,391 bytes). Its worst appeared in 2 of 4 runs with the
  switches on and in none of 3 with them off; at 20 s both reach 89,222.

Executable size, macOS arm64 distribution build: 1,090,320 bytes at
`9940a90`, 1,106,752 with the finishing steps' workers, 1,156,128 with the
Normal route pool on standard channels, and 1,123,504 with its mutex queues.
The channels built each of their three channel kinds for both message types.

A worker still finishes the block it has started when its planning call ends,
and the token floor's plans do not check the stop. Counted later (stop
checks), neither took measurable time.

### Validated reparse results

With every switch on, runs on rewrites of any size (`R_REPARSE_MIN=1`) and
each rewrite parsed in runs parsed again in order (`R_REPARSE_VERIFY=1`),
output was identical to the sequential build on all 1,476 Default inputs and
all 836 completing deft4j Max rows. 5,981 rewrites on 397 Default inputs, and
1,633 on 62 Max rows, were parsed in runs; none differed from the in-order
parse, and none fell back. Summed over each file's parses, Default parsed
`kzipmix` in 263 ms in runs against 895 ms in order, `IMG_8555.png` in 174
against 446 ms, and `Lemon512.png` in 57 against 155 ms.

Default on the 24 large rows, every other switch on, each alone, arms rotated
per file, two runs:

| Parse | Wall | User CPU |
| --- | --- | --- |
| In order | 18.01, 17.99 s | 36.25, 36.15 s |
| In runs | 16.38, 16.35 s (−9.1%) | 37.25, 37.11 s (+2.7%) |

- Against the sequential build's 29.1 s, the 24 rows now take 16.4 s (−44%).
- `kzipmix`, Default: 2.76–2.91 → 2.20–2.30 s (−20%), for 7.3–7.7 → 7.6–8.1 s
  of user CPU; 5.55–5.58 s sequential.
- `IMG_8555.png`: 1.91 → 1.70 s; `Lemon512.png` 0.89 → 0.80 s;
  `sample-boat.png` 0.92 → 0.84–0.86 s.
- Peak memory: within run-to-run variation (the largest, `kzipmix`, 152.8 →
  152.4 MB and 151.0 → 147.3 MB).
- Max at `-t 10`: `kzipmix` 11.87, 11.89 → 11.93, 11.91 s, identical, for the
  same user CPU; `IMG_8555.png` 17.96, 18.94 → 17.81, 18.45 s for about 5% more
  user CPU, 846,035–846,051 bytes in both arms as the deadline cuts its
  lineages at different points. Max's lineages already keep the cores busy, and
  runs within them add threads without adding speed. `R_CORES` (nested pools)
  later held back pools started inside a container's member or image workers,
  but not those inside Max's lineages.

Executable size: 1,139,936 bytes, one 16 KiB page more than with the mutex
queues alone.

### D4 results

With every switch on, D4 on workers for sources of any size (`R_D4_MIN=0`) and
every kept worker plan planned again in order (`R_VERIFY=2`), output was
identical to the sequential build on all 1,476 Default inputs and all 836
completing deft4j Max rows, with no differing plan. On the 70 Default inputs
that ran D4, 405 worker plans were kept, 280 of them at another alignment than
the one they were planned at; on 17 Max rows, 247 and 57.

Each of the 70 inputs alone, every other switch on, arms rotated per file: D4
took 1.17 s in all against 3.48 s in order (−66%), and the files 27.47 s
against 29.41 s (−6.6%), for 2.7% more user CPU and identical output.
`IMG_8555.png`'s D4 fell from 441 to 100 ms, `Lemon512.png`'s from 227 to
55 ms.

Default on the 24 large rows, every other switch on, each alone, arms rotated
per file, two runs:

| D4 | Wall | User CPU |
| --- | --- | --- |
| In order | 16.25, 16.33 s | 37.07, 37.15 s |
| On workers | 14.19, 14.26 s (−12.7%) | 38.08, 38.24 s (+2.8%) |

- Against the sequential build's 29.1 s, the 24 rows now take 14.2 s (−51%).
- `IMG_8555.png`: 1.70 → 1.35 s; `sample-boat.png` 0.84 → 0.60 s;
  `Lemon512.png` 0.80 → 0.63 s; `Kiwi512.png` 0.75 → 0.58 s.
- Peak memory: within run-to-run variation.
- Max at `-t 10` on `IMG_8555.png`: 17.50, 17.60 → 16.13, 16.84 s, for 2–6%
  more user CPU; 846,035 bytes twice in order, 846,132 and 846,116 on workers.
  Rerun alone at 20 s, the order reversed (846,269 in order, 845,908 on
  workers), and at 40 s both reached 845,804: the deadline cuts the lineages at
  other points.

Executable size: 1,139,952 bytes, in the same page as before D4.

### Emit results

With every switch on, the emit in runs on streams of any size
(`R_EMIT_MIN=1`), each stream emitted in runs emitted again in order
(`R_EMIT_VERIFY=1`), and the reparse's checksums combined, output was
identical to the sequential build on all 1,476 Default inputs and all 836
completing deft4j Max rows. 8,475 streams on 397 Default inputs, and 3,420 on
62 Max rows, were emitted in runs; none differed from the in-order emit, and
none fell back. Every reparse in runs still matched the in-order parse.

Summed over each file's streams, Default emitted `kzipmix` in 48 ms in runs
against 156 ms in order, `IMG_8555.png` in 22 against 63 ms and
`Lemon512.png` in 18 against 41 ms. Combining the runs' checksums took the
reparse in runs from 263 to 237 ms on `kzipmix`, 174 to 112 ms on
`IMG_8555.png` and 57 to 48 ms on `Lemon512.png`.

Default on the 24 large rows, every switch on, the D4 build against this one,
each alone, arms rotated per file, two runs:

| Build | Wall | User CPU |
| --- | --- | --- |
| D4 | 14.46, 14.59 s | 38.23, 38.42 s |
| Emit in runs, checksums combined | 13.77, 14.06 s (−4.2%) | 38.11, 38.29 s (−0.3%) |

- Against the sequential build's 29.1 s, the 24 rows now take 13.8–14.1 s
  (−52%).
- `kzipmix`, Default: 2.32–2.35 → 2.13–2.19 s (−7%), for the same user CPU;
  5.55–5.58 s sequential (−61%).
- `IMG_8555.png`: 1.36–1.38 → 1.26–1.29 s; `Lemon512.png` 0.71 → 0.63 s in the
  second run.
- Peak memory: within run-to-run variation.

Executable size: 1,156,384 bytes, one 16 KiB page more than the D4 build.

### Boundary program results

With every switch on, every program's range edges asked ahead
(`R_DP_MIN=0`) and each edge priced ahead priced again in order
(`R_VERIFY=2`), output was identical to the sequential build on all 1,476
Default inputs and all 836 completing deft4j Max rows. 187,790 edges on 98
Default inputs, and 407,532 on 632 Max rows, were priced ahead; none
differed.

Each Default program's time in order and ahead, with every range asked
(`R_DP_MIN=0`), each of the 98 inputs alone, arms alternating per file:

| Edges | Programs | In order | Ahead | Faster ahead |
| --- | --- | --- | --- | --- |
| 15 | 41 | 5.3 ms | 14.0 ms | 1 |
| 39–63 | 59 | 302 ms | 116 ms | 50 |
| 64–127 | 41 | 573 ms | 173 ms | 41 |
| 128–255 | 53 | 1,561 ms | 442 ms | 53 |
| 256–511 | 64 | 2,795 ms | 794 ms | 63 |
| 512–1,023 | 80 | 9,195 ms | 2,546 ms | 80 |
| 1,024–2,223 | 61 | 12,135 ms | 3,523 ms | 61 |

Edges here count every edge the program prices, those spanning one source
block too; the 15-edge programs had 14 range edges each. Before the stores,
the 15-edge programs took 50.8 ms ahead against 5.9 ms in order.

The 98 Default inputs that run the program, every switch on, each alone, arms
alternating per file, two passes:

| Arm | Wall | User CPU |
| --- | --- | --- |
| In order | 51.16, 51.34 s | 58.79, 58.99 s |
| `R_DP` | 33.86, 33.88 s (−34%) | 73.87, 73.86 s (+25%) |

On the eight inputs with the most program time, with a temporary knob for the
pool's size, each alone, arms rotated per file, two passes:

| Arm | Program | Wall | User CPU |
| --- | --- | --- | --- |
| In order | 8.60 s | 12.15 s | 13.35 s |
| Two workers | 4.83 s | 8.37 s | 14.35 s (+7%) |
| Four workers | 2.96 s | 6.46 s | 15.79 s (+18%) |
| Eight workers | 2.37 s | 5.86 s | 19.16 s (+44%) |

Two workers cost 7% more CPU than pricing in order. The rest of the growth
with more workers likely comes from the host's four efficiency cores, which
take longer for the same work, and from each worker's stores seeing fewer of
the ranges. The prototype keeps the Normal route's eight.

The ranges asked ahead, not the pool, raise peak memory: with the pool started
but no edges asked, `Decorations.png` and `5.1.11.png` peaked as in order.
Each of the eight inputs alone, best of two passes, with a temporary knob for
the bounds:

| Bounds ahead | Wall | Peak memory, summed |
| --- | --- | --- |
| In order | 12.27 s | 808 MiB |
| 2 Mi tokens, 16 MiB | 5.95 s | 1,066 MiB (+32%) |
| 256 Ki tokens, 2 MiB | 6.35 s | 916 MiB (+13%) |

On five of the 24 large rows the smaller bounds took 2.04 s against 1.93 s and
peaked at 443 against 572 MiB in all (367 MiB in order); a quarter of them
saved little more memory and was slower.

Default on the 24 large rows, every switch on, the same build with `R_DP` off
and on, each alone, arms alternating per file, two passes, on a host busier
than in the emit's runs:

| Arm | Wall | User CPU | Peak memory, summed |
| --- | --- | --- | --- |
| In order | 14.48, 15.21 s | 38.50, 39.19 s | 1,612, 1,594 MiB |
| `R_DP` | 12.88, 13.05 s (−11%, −14%) | 39.99, 40.25 s (+3.9%, +2.7%) | 1,672, 1,680 MiB |

- `5.1.11.png`: 1.20–1.37 → 0.59–0.73 s; `sample_60.png` 0.74–0.80 →
  0.47–0.48 s; `ks2.zip`, `Decorations.png` and `Bullfinch.png` 0.2–0.3 s
  less each.
- Max at `-t 10` on the same rows: 4 bytes smaller in all, one row differing,
  in the same wall time for 1.2% more user CPU. With the wider bounds, one row
  was 32 bytes larger; alone it gave equal sizes at 10 and 20 s and differed
  by 7 bytes at 40 s, where the in-order arm was the smaller.

Executable size: 1,156,416 bytes, 32 more than the emit build.

### Source-aligned floor results

With every switch on, `R_SAF` included, and each range searched ahead searched
again in order (`R_VERIFY=2`), output was identical to the sequential build on
all 1,476 Default inputs and all 836 completing deft4j Max rows. 4,990 ranges
on 95 Default inputs, and 541 on 57 Max rows, were searched ahead; none
differed.

The 95 Default inputs that run the floor, every switch on, `R_DP` included,
the same build with `R_SAF` off and on and the floor's calls timed, each input
alone, arms alternating per file, two passes:

| Arm | Floor | Wall | User CPU | Peak memory, summed |
| --- | --- | --- | --- | --- |
| In order | 6.51, 6.63 s | 34.89, 35.65 s | 75.33, 76.22 s | 5,578, 5,612 MiB |
| `R_SAF` | 3.52, 3.57 s (−46%) | 32.36, 33.27 s (−7.3%, −6.7%) | 78.55, 79.65 s (+4.3%, +4.5%) | 5,764, 5,788 MiB (+3.3%, +3.1%) |

- The floor was faster on 94 of the 95 inputs, best of two; on `sample_40.png`
  it took 0.1 ms longer, at 2.6 ms.
- `interlaced_grayscale_8_should_be_grayscale_8.png`: floor 300 → 161–171 ms,
  file 0.57–0.58 → 0.42–0.47 s; `text_1.png` 200 → 93–94 ms; `sample_70.png`
  206 → 100–105 ms; `mail-fs8.png` 157–164 → 73–74 ms.
- Default on the 24 large rows, two passes: 13.36 → 13.32 s and 13.32 → 13.06
  s, for −0.2% and +0.5% user CPU and 2.0% and 0.5% more peak memory; few of
  them run the floor.
- Max at `-t 10` on the same rows: 292.46 → 291.32 s for 0.9% less user CPU,
  32 bytes larger in all from one row. Alone, that row's in-order arm gave
  both sizes at 10 s, and the arms gave equal sizes at 20 and 40 s.

A version on scoped threads, one per search, cut the floor by 48% on the
twelve inputs with the most floor time, but raised peak memory 20% there, as
each thread built its own allocator caches and stores; the pool's batch raised
it 4%.

Executable size: 1,172,896 bytes, 16,480 more than the boundary program's
build. A stable sort and two hash maps of the first version took another
16,416; the shared index sort (`SortShared`) and vectors indexed by range
replace them.

### Regrouping pool results

With every switch on, each kept worker plan, edge and range checked again in
order (`R_VERIFY=2`), output was identical to the sequential build on all 1,476
Default inputs and all 836 completing deft4j Max rows, with no differing plan.

The 98 Default inputs that run the boundary program, every switch on, `R_DP`
and `R_SAF` included, the same build with temporary switches for each change,
each input alone, arms rotated per file, two passes:

| Arm | Wall | User CPU | Peak memory, summed |
| --- | --- | --- | --- |
| Content affinity, no blocks ahead | 32.49, 32.52 s | 78.57, 78.98 s | 5,776, 5,785 MiB |
| Edges balanced | 31.39, 31.65 s (−3.4%, −2.7%) | 80.91, 81.93 s (+3.0%, +3.7%) | 5,761, 5,797 MiB |
| Blocks ahead too | 29.90, 29.71 s (−8.0%, −8.6%) | 82.57, 82.55 s (+5.1%, +4.5%) | 5,773, 5,801 MiB |

- Output was identical in every arm.
- Blocks ahead gained most on small sources: `mail-fs8.png` 1.05 → 0.89 s,
  `sims-fs8.png` 0.69 → 0.54 s, `world-fs8.png` 0.67 → 0.56 s, best of two;
  no input lost more than 0.01 s.

Against the source-aligned floor's build, every switch on, each input alone,
arms alternating per file:

- Default on the 24 large rows, two passes: 12.05 → 11.98 s and 12.06 →
  11.98 s, for 0.5% and 1.0% more user CPU and the same peak memory; few of
  them regroup, and `5.1.11.png` gained most, 0.55–0.56 → 0.52 s.
- Max at `-t 10` on the same rows: 289.95 → 289.58 s for the same user CPU, 2
  bytes larger in all from one row. Alone, both builds gave that row's larger
  size at 10 s and equal sizes at 20 and 40 s.

Executable size: 1,172,896 bytes, as the source-aligned floor's build.

### Full benchmarks at `28071e3`

Full benchmarks with every switch on (build `d4f5e1e9`), against the published
states (Defluff and deft4j from `01b1b0cc`, at `3973051`; DeflOpt from
`773dd264`, at `05bf9e1`), all before `9940a90` added R22, and against build
`59d107a2`'s run above. The host stayed awake throughout.

- Defluff: all 66 rows identical, no misses.
- DeflOpt Default: all 957 rows identical; summed time 234.7 → 144.0 s
  (−39%), against 190.6 s at `59d107a2` (−24%). The largest files took 60–65%
  less: `Partnership_Card___John_Lewis_Finance.png` 8.05 → 3.24 s, `kzipmix`
  5.84 → 2.07 s, `IMG_8555.png` 3.69 → 1.28 s.
- DeflOpt Max: the gates pass (the same three known misses, no Max row larger
  than Default, no errors). Against `59d107a2`, 896 rows identical, 51 smaller
  and 10 larger, net −412 bytes; summed time 8,054 → 7,989 s (−0.8%).
  Deadline-bound rows ran past their allowance by 1.15 s on average against
  1.21 s, `IMG_8555.png` by 6.7 s against 12.9 s.
- deft4j: the same 12 misses as published, no errors. The 830 completing rows
  among the 836 checked in order gave the sequential build's output; the 33 of
  them smaller than published come from R22. The 802 completing rows with
  unchanged output took 5.0% longer than published (1,124.7 → 1,181.2 s);
  rerun alone, every tenth of them took the same time with the switches on as
  off (wall −0.4%, user CPU +0.9%, identical output), so the change comes from
  `9940a90`, not the switches. Deadline-bound rows: net −1,051 bytes (41
  smaller, 28 larger), past their allowance by 1.32 s on average against
  1.41 s.

Deadline losses rerun alone, the same binary with the switches on and off, at
the row's allowance and at twice and four times it:

- `RAW1.png`, deft4j's one new prior-result regression (+23 bytes), and
  `Checked.playdate-pulp.zip` (+12) gave equal sizes on and off at every
  allowance: the commits before the branch moved them.
- `text_3.png` (+25) and `BNDT_on_X____stack__https___t_co_3VRfGVC7bX____X.png`
  (+35 in DeflOpt) were smaller with the switches on at 10 s (−25 and −244
  bytes) and equal at 20 and 40 s.
- `Lines.playdate-pulp.zip` (+20): 2 bytes larger with the switches on at
  19 s, equal at 38 and 76 s.
- `IMG_8555.png` (+72 in DeflOpt against `59d107a2`): with the switches on, 28,
  28 and 85 bytes larger at 10 s in three runs (off gave 846,031 bytes each
  time), +105, +357 and −12 at 20 s, and within a byte at 40 s. It also ended
  6–8 s sooner at each allowance (15.8–16.6 s against 22.0–22.1 s at 10 s).
  Diagnosed later as a deadline basin, not a loss of the switches
  (`IMG_8555.png` at short Max allowances, below).

The first reruns ran while the host slept between dark wakes; `IMG_8555.png`
and `Lines.playdate-pulp.zip` were repeated awake and kept the same pattern.

### Nested pool results

With every switch on, `R_CORES` included, and each kept worker plan, edge and
range checked again in order (`R_VERIFY=2`), output was identical to the
sequential build on all 1,476 Default inputs and all 836 completing deft4j Max
rows, with no differing plan.

No input in the corpus has many large members. Two stress inputs do:
`kzipmix`'s decoded tar (4,976,640 bytes) cut into eight parts, each
compressed by zlib at level 6, as an eight-member ZIP (2,383,845 bytes) and
GZIP (2,383,215 bytes). Every switch on, `R_CORES` off and on, each input
alone, arms alternating; the most threads seen in samples every 50 ms:

| Input, mode | Arm | Wall | User CPU | Peak memory | Threads |
| --- | --- | --- | --- | --- | --- |
| ZIP, Default, 3 passes | Off | 1.55–1.63 s | 10.76–10.93 s | 238–240 MiB | 74–76 |
| | `R_CORES` | 1.38–1.43 s (−10%) | 9.43–9.48 s (−13%) | 148–149 MiB (−38%) | 9 |
| GZIP, Default, 3 passes | Off | 1.57–1.58 s | 10.85–10.96 s | 240–250 MiB | 73–79 |
| | `R_CORES` | 1.42–1.44 s (−9%) | 9.53–9.61 s (−12%) | 151–155 MiB (−38%) | 9–11 |
| ZIP, Max `-t 10` | Off | 13.52 s | 55.25 s | 326 MiB | 75 |
| | `R_CORES` | 13.17 s (−2.6%) | 52.18 s (−5.6%) | 241 MiB (−26%) | 20 |
| GZIP, Max `-t 10` | Off | 16.63 s | 53.82 s | 309 MiB | 74 |
| | `R_CORES` | 15.47 s (−7.0%) | 43.71 s (−19%) | 157 MiB (−49%) | 20 |

Each arm gave the same bytes. On the corpus, the same build, each input alone,
arms alternating per file:

- The 61 ZIP, GZIP and APNG Default inputs, two passes: identical output; wall
  8.06 → 7.97 s and 8.09 → 8.20 s (−1.1%, +1.4%), user CPU −1.7% and −1.0%,
  summed peak memory −3.0% and −5.7%.
- The 24 large rows, Default, two passes: identical output; wall 12.80 → 13.29
  s and 13.42 → 14.05 s (+3.8%, +4.7%). `ks2.zip` was slower in both passes,
  0.61 and 0.51 → 0.74 and 0.75 s. Its six members, two large and four small,
  start together, so the large members' first pools start while all six
  workers are counted, with two workers each, and a pool keeps the workers it
  started with after the small members end.
  The rest came from single runs of single-image PNGs, which start no
  container worker and so are not limited:
  `grayscale_alpha_8_should_be_grayscale_alpha_8.png` 0.40 → 0.66 s in one
  pass and 0.32 → 0.33 s in the other, `IMG_8555.png` 1.52 → 1.73 s in one
  and 1.31 s in both arms in the other.
- Max at `-t 10`, 42 deft4j rows of ZIP and APNG inputs: 469.66 → 468.81 s
  (−0.2%), user CPU −0.4%, net +34 bytes from 24 rows that differ both ways
  (−10 to +22 bytes) as the deadline cuts lineages at different points.
- Max at `-t 10`, the 24 large rows: 289.84 → 289.10 s (−0.3%), the same user
  CPU, `kzipmix` and `IMG_8555.png` within 0.4 s; 32 bytes larger in all from
  one single-image PNG. Rerun alone, that row gave equal sizes in both arms at
  10 s (twice), 20 s and 40 s, and moved between 118,979 and 119,011 bytes at
  10 s with `R_CORES` off as well.

Rejected variants, against the same build with `R_CORES` off:

- **Every thread counted.** The first version counted every worker thread,
  Max's routes and pools' workers included, held each pool's cores until it
  ended, and lent the cores of a waiting caller to others. On the stress
  inputs it ran with as few threads and as little memory (9 threads, 145–150
  MiB in Default), but on the corpus `ks2.zip` took 0.55 and 0.53 → 0.92 and
  0.89 s, and at `-t 10` `kzipmix` ran 12.57 → 15.06 s and `IMG_8555.png`
  19.99 → 21.12 s: the counted routes and rerun left Default's closing work
  few cores, and reserved workers that waited kept others out.
- **Caller not counted.** A member worker that starts a pool waits on it, so a
  version counted it out while its pool ran. In one run of the three arms,
  `ks2.zip` took 0.82, 0.68 and 0.68 s against 0.75, 0.72 and 0.76 s for the
  kept version and 0.60–0.62 s off. The stress inputs ran more threads (18–25
  against 9–15) and more user CPU in Default, and the GZIP at Max `-t 10` took
  17.27 s against 16.19 s (17.52 s off).

Executable size: 1,172,896 bytes, unchanged.

### Core gate results

27 December 2026, release builds of `8c8be6c` without and with the gate, on
eight cores, each input alone, arms alternating, medians of five runs (three
for the last two inputs). "Over" is the share of samples, about 1 ms apart, with
more threads running than the limit. `3-frame APNG` is three 2536 × 180 frames
cut from `Partnership_Card___John_Lewis_Finance.png`:

| Input | Limit | Wall | Over |
| --- | ---: | --- | --- |
| `ks2.zip` | 4 | 0.558 → 0.561 s | 0.3 → 0.2% |
| | 6 | 0.760 → 0.766 s | 0% |
| | none | 0.490 → 0.494 s | |
| 3-frame APNG | 4 | 0.868 → 0.870 s | 1.9 → 0% |
| | 6 | 0.764 → 0.768 s | 3.5 → 0.3% |
| | none | 0.750 → 0.752 s | |
| `kzipmix-20200115-linux.tar.gz` | 1 | 0.989 → 1.209 s | 27.7 → 0% |
| | 4 | 0.489 → 0.530 s | 27.5 → 0% |
| | none | 0.448 → 0.447 s | |
| `indycar.png` | 1 | 1.455 → 1.429 s | 0.6 → 0% |
| | 4 | 0.633 → 0.736 s | 1.2 → 0% |
| | none | 0.542 → 0.529 s | |

- Threads starting up or reading their queue hold no core, which leaves the few
  samples still over.
- A single stream is slower under a limit because it used one core more than
  the limit before.
- Output: identical on 54 PNG, APNG, GZIP and ZIP inputs at limits of 1, 2, 3,
  5 and 7 and without one.
- Max at `-t 10`, `ks2.zip` and a 3-frame APNG at limits of 2 and 4, one run
  each: the same bytes, and wall times within 0.07 s.
- The host has eight cores, so the reported case, a limit of 16 on 64 cores,
  was not measured.

Rejected variant:

- **Equal shares.** Each container worker's pools took an equal share of the
  cores left. That kept to the limit, but `ks2.zip` took 0.51 → 0.78 s at
  `--threads 8`: its large members' pools start while the small members are
  still counted, and keep that size.

Executable size: 1,205,808 → 1,205,824 bytes.

### Stop checks

A worker finishes the block it has started when the planning call that asked
for it ends, and the token floor's plans ignore the deadline, on a worker as in
order, as the floor always has. A temporary build counted, in the Normal
route's pool, the workers' planning time after the call that asked for it had
ended, the plans that ended with the stop reached, the replies never taken, and
the time from a route's end to its workers' exit. Every switch on, `R_CORES`
included, each of the 24 large rows alone:

- Default: 17.1 s of worker planning in 25 pools. None of it came after its
  call ended or ended with the stop reached, and every reply was taken. The
  routes waited 2.5 ms in all for their workers to exit, at most 0.3 ms on a
  row.
- Max at `-t 10`: 182.6 s of worker planning in 349 pools, again none after its
  call ended or stopped, and no reply untaken. The routes waited 0.23 s in all
  for their workers to exit, at most 56 ms on a row (`Apple512.png`, 21 pools)
  and 42 ms on `IMG_8555.png`, which ended 7.8 s past its allowance.

Each planning call takes every block's reply before it ends, so no request
outlives its call. Stop checks in the workers would save nothing measurable;
the time past the allowance lies in the Default passes that Max waits for, not
in the pool. No change. The routes' threads waited 3.5 s (Default) and 43.2 s
(Max) for their workers' replies, the pool's main remaining cost.

### Finish results

With every switch on, `R_CORES` and `R_FINISH` included, the finish on workers
for any number of tokens (`R_FINISH_MIN=0`), and each plan tightened on a worker
tightened again in order (`R_VERIFY=2`), output was identical to the sequential
build on all 1,476 Default inputs and all 836 completing deft4j Max rows, with
no differing plan.

Every switch and `R_CORES` on, `R_FINISH` off and on, each input alone, arms
alternating per file:

| Set | Wall | User CPU | Peak memory, summed |
| --- | --- | --- | --- |
| 24 large rows, Default, 2 passes | 12.53 → 12.05 s, 12.24 → 11.95 s (−3.8%, −2.4%) | +0.4%, +1.1% | +4.1%, +4.1% |
| 1,476 Default inputs, 1 pass | 124.80 → 124.44 s (−0.3%) | +0.1% | +0.1% |
| 24 large rows, Max `-t 10` | 291.53 → 291.04 s (−0.2%) | −0.2% | +0.5% |

- Output was identical in Default; at `-t 10` one row was 3 bytes smaller.
- `kzipmix` took 2.24 and 2.12 → 2.03 and 1.99 s (−8%), `IMG_8555.png` 1.33
  and 1.29 → 1.25 and 1.23 s (−5%), `5.1.11.png` 0.65 and 0.55 → 0.56 and
  0.54 s. The largest single peak rose from 140 and 141 MiB to 147 and 150 MiB.
- Over all Default inputs, few calls tighten enough tokens for two workers.
  `Partnership_Card___John_Lewis_Finance.png` gained most, 3.56 → 3.38 s.
  `y2rc2_large.png` lost most, 3.44 → 3.66 s; rerun alone three times per arm
  it took 3.42–3.46 s off and 3.38–3.59 s on.

Executable size: 1,172,896 bytes, unchanged.

### `IMG_8555.png` at short Max allowances

At `-t 10`, Max's first pass searches until the deadline, and M16's Default
passes then run from its output to their fixed point: in a sequential verbose
run, 846,503, 846,050, 846,037, 846,032 and 846,030 bytes, then no change. The
chain is deterministic, but its start is wherever the deadline cut the first
pass, so each run ends at the fixed point of that start. The current build
(`b4f656c`), each run alone:

- At `-t 10`, over three rounds, every switch off gave 846,273 bytes in 5 of
  10 runs, 846,189 in 2, and 846,031, 846,032 and 846,184 once each; every
  switch on gave 846,116 in 8 of 10 and 846,132 in 2. The earlier off runs'
  846,031 was one of several basins of the sequential build.
- Leaving out one switch at a time gave 846,036 to 846,273: no single switch
  decides the size.
- Keeping the Default rerun and fixed point beside Max in order, with every
  other switch on (a temporary switch), gave 846,273 in all 6 runs and ended
  5 s later, as every switch off did in 5 of its 6 runs in that round.
- Allowances of 8 to 16 s, two runs each: the switches' smaller run was
  smaller at 9, 10, 14, 15 and 16 s and larger at 8, 11, 12 and 13 s. With
  them on, 12 and 13 s ended at 846,273 in all four runs against 846,014 to
  846,042 off; 15 and 16 s reached 845,891 against 845,993 at best off. Over
  the sweep, on averaged 42 bytes (0.005%) more than off, and ended 5–8 s
  sooner at every allowance.

The difference is where the deadline cuts Max's first pass, which the faster
steps move; the parallel steps themselves give the sequential output
whenever a run completes. Making the size independent of that cut is a
question for Max's design, not for this branch.

### Merge

The merge removes the switches: every step above runs on workers, and each
minimum is a constant. Two changes came with it:

- **Verbose Max.** A stop that is a callback cannot go to workers, so a step
  under one runs in order. Max's source max route used one to report progress
  under `-v`, so with `-v` Max ran its parallel steps in order. The callback
  now carries the deadline it checks, which workers check instead; `-v` no
  longer changes how Max runs.
- **Checks.** Unit tests, and builds with the `verify-parallel` Cargo feature,
  take every step to workers whatever its size, as the minimums of zero did,
  and repeat the in-order work for each worker result kept, as `R_VERIFY=2`,
  `R_REPARSE_VERIFY` and `R_EMIT_VERIFY` did. A difference panics under test;
  the feature build reports it on standard error as `parallel mismatch at …`,
  and notes each result checked as `parallel kept …`. Release builds compile
  none of it. Under test, pools are not limited by the container workers'
  cores, as tests share one process. The 783 unit tests took 229 s in a debug
  build, against 235 s before.

The `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 405 and 247 D4 blocks, 4,802 and 1,633 reparses, 6,287 and
3,408 emits, 187,790 and 407,532 boundary-program edges and 4,990 and 541
source-aligned ranges checked (Default and Max). Against the finish's run,
the reparse and emit counts moved on 18 multi-member ZIPs and APNGs, up and
down: the runs a reparse or emit gets depend on the cores their container
workers leave at that moment.

Main (`da1b896`, the sequential build) against the merge, both distribution
executables, each input alone, the builds alternating per input; load average
2–4 throughout:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 27.7 → 11.9, 11.8 s (−57%) | 27.2 → 40.0 s (+47%) | 1.11 → 1.80 GB (+62%) |
| 1,476 Default inputs | 161.2 → 120.9 s (−25%) | 144.9 → 183.7 s (+27%) | 29.7 → 34.8 GB (+17%) |
| 24 large rows, Max `-t 10` | 310.8 → 288.4 s (−7.2%) | 662.2 → 839.1 s (+27%) | 8.83 → 9.64 GB (+9.1%) |

- Default gave main's output on every input, as a release build with the
  minimums: `kzipmix` 5.32 → 2.04 s, `IMG_8555.png` 3.66 → 1.22 s, `5.1.11.png`
  and `Lemon512.png` 1.42 → 0.60 s. Peak memory rose by 28 MB on the median
  large row and 43 MB at most (`IMG_8555.png`, 90 → 134 MB): the workers'
  stacks and plan stores.
- Max: 22 of 24 rows identical. `IMG_8555.png` ended at 846,132 bytes against
  846,031, one of the basins above, 6.8 s sooner. `4.2.03.png` ended at
  748,424 against 748,420 bytes in three runs each at 10 s, 0.35 s sooner, and
  equal at 20 s (748,420) and 40 s (748,378); see below.

`4.2.03.png` (one stream of 23 blocks, Default 748,848 bytes) at Max
allowances, each run alone, builds alternating. Allowances below 10 s run as
10 s, so the 6–9 s runs repeat it:

| Allowance | Main | Merge |
| --- | --- | --- |
| 10 s | 748,420 in all 20 runs | 748,424 in 19 of 20, 748,425 once |
| 11 s | 748,425, 748,425 | 748,416, 748,416 |
| 12, 13 s | 748,416 | 748,416 |
| 14 s | 748,420 in all 5 runs | 748,472–748,487 in 4 of 5, 748,420 once |
| 15 s | 748,423, 748,423 | 748,423, 748,423 |
| 16 s | 748,423, 748,423 | 748,423, 748,419 |
| 20 s | 748,420, 748,420 | 748,420, 748,420 |
| 28 s | 748,379, 748,378 | 748,378, 748,378 |
| 40, 56 s | 748,378 | 748,378 |

With `-v` at 10 s, the runs first differ at Max's floor-seeded refinement,
749,738 bytes on main against 749,732 on the merge. It runs in the bounded
phase's window, which closes after four fifths of the time left once the
Default floor is built; the merge's faster planning gets further before it
closes. The floor-seeded continuation, the terminal sweeps (748,389 against
748,387 bytes after R17) and the payload/header chain follow from there, and
M16's Default re-plan ends 4 bytes larger. Each build's speed is steady, so
each reaches the same point of the window, and the same basin, run after run.
The merge was smaller at 11 and 16 s, larger at 10 and 14 s, and equal from
20 s; every result is below Default.

Executable size: 1,172,896 bytes, as before the merge; `__text` 1,090,396
bytes.

### Tree floor results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 3,524 and 1,991 trees checked (Default on 267 inputs, Max on 15
rows). A unit test checks that the trees workers price are the in-order ones.

Main (`3625589`) against the change, both distribution executables, each input
alone, the builds alternating per input, after a 15-minute rest; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 13.00 → 12.44 s, 12.63 → 12.19 s (−4.4%, −3.5%) | +1.2%, +1.0% | 1.82 → 1.83 GB, 1.81 → 1.80 GB |
| 1,476 Default inputs | 121.89 → 121.66 s (−0.2%) | +0.6% | 34.98 → 35.17 GB (+0.5%) |
| 24 large rows, Max `-t 10` | 289.91 → 289.96 s (+0.0%) | +2.3% | 9.63 → 9.67 GB (+0.4%) |

- Default gave main's output on every input: `kzipmix` 2.03 and 2.06 →
  1.87 and 1.86 s (−9%), `IMG_8555.png` 1.29 and 1.24 → 1.23 and 1.21 s.
- Max: 22 of 24 rows identical. `4.2.03.png` ended 1 byte smaller (748,426 →
  748,425) and `IMG_8555.png` 72 bytes larger (846,044 → 846,116). Rerun
  alone after a 15-minute rest, the builds alternating with 10 s between runs,
  `IMG_8555.png` at 10 s gave 846,034–846,225 bytes on main in six runs
  (846,059 in three) and 846,116, the switches-on basin above, in all six on
  the change; both gave 846,269 twice at 20 s and 845,804 twice at 40 s. The
  change's result lies within main's own range and equals it at twice and four
  times the time: a deadline basin. Its runs at 10 s took 16.3 s on average
  against 16.1 s.

Executable size: 1,172,912 bytes, unchanged; `__text` 1,092,104 → 1,096,504
bytes, on the same pages.

### Terminal merge results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 2,754 and 684 merged pairs checked (Default on 331 inputs, Max
on 22 rows). A unit test checks that the pairs workers plan are the in-order
ones and that the pass stores them.

Main (`a4ab3d5`) against the change, both distribution executables, each input
alone, the builds alternating per input, after a 15-minute rest; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 12.70 → 12.45 s, 12.61 → 12.25 s (−2.0%, −2.9%) | +0.3%, +0.0% | 1.83 → 1.84 GB, 1.82 → 1.81 GB |
| 1,476 Default inputs | 122.14 → 121.94 s (−0.2%) | −0.2% | 35.08 → 35.16 GB (+0.2%) |
| 24 large rows, Max `-t 10` | 291.50 → 290.36 s (−0.4%) | −0.1% | 9.53 → 9.57 GB (+0.4%) |

- Default gave main's output on every input: `kzipmix` 1.94 and 1.98 →
  1.87 and 1.85 s (−5%), `IMG_8555.png` 1.26 and 1.28 → 1.23 and 1.21 s.
- Max: 22 of 24 rows identical. The other two ended smaller:
  `interlaced_grayscale_alpha_16_should_be_grayscale_alpha_8.png` 119,011 →
  118,979 bytes and `4.2.03.png` 748,425 → 748,424, where the deadline cut
  them.

Executable size: 1,172,912 → 1,189,344 bytes, one 16 KiB page more; `__text`
1,096,504 → 1,101,912 bytes (+5,408), about 750 bytes past the room left on
main's last page. In unstripped builds, the pass as inlined into the terminal
header search grew 2,824 bytes, the workers' job took 1,304, and the merge,
now called from three places, 472 out of line. A variant that priced both
paths in one place and stored a worker's plan only for a merge it kept, from
the walk's own merge, grew `__text` by 4,588 bytes and stayed on main's pages
with 63 bytes to spare; later steps would then plan a rejected pair again
where planning it in order would have stored it.

### Proven-submatch route results

A `verify-parallel` build, which starts workers from two blocks, gave the
sequential build's output on all 1,476 Default inputs and all 836 completing
deft4j Max rows at `-t 60`, with no mismatch among 2,366 and 2,699 blocks
checked: Default on 460 inputs, 484 of the blocks at a moved alignment, and Max
on 127 rows, 30 moved. A unit test checks that the blocks workers plan are the
in-order ones, in Default and in exhaustive mode.

Main (`33a2975`) against the change, both distribution executables, each input
alone, the builds alternating per input, after a 15-minute rest; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 12.39 → 11.94 s, 12.09 → 11.66 s (−3.6%, −3.6%) | +0.9%, +0.9% | 1.81 → 1.82 GB, 1.84 → 1.83 GB |
| 1,476 Default inputs | 120.55 → 120.50 s (−0.0%) | +0.7% | 35.18 → 34.99 GB (−0.5%) |
| 24 large rows, Max `-t 10` | 291.38 → 289.04 s (−0.8%) | +0.9% | 9.53 → 9.62 GB (+0.9%) |

- Default gave main's output on every input: `kzipmix` 1.81 and 1.83 →
  1.70 and 1.65 s (−6%, −10%), `IMG_8555.png` 1.21 and 1.19 → 1.15 and
  1.09 s (−5%, −8%).
- Max: 21 of 24 rows identical. `4.2.03.png` ended 2 bytes smaller (748,424 →
  748,422), and `Mango512.png` 16 bytes larger (139,974 → 139,990) and
  `IMG_8555.png` 22 bytes larger (846,110 → 846,132), all three cut by the
  deadline. Rerun alone after a 15-minute rest, the builds alternating with
  10 s between runs, `Mango512.png` at 10 s gave 139,990 once in six runs on
  main and twice on the change, and 139,974 otherwise; both gave 139,974 twice
  at 20 s and twice at 40 s. `IMG_8555.png` at 10 s gave 846,059–846,225 bytes
  on main (846,059 in four runs) and 846,116–846,273 on the change (846,273 in
  four), whose runs took 14.4 s on average against 15.7 s; both gave 846,269
  twice at 20 s and 845,803 twice at 40 s. The change's usual result at 10 s
  is about what both builds reach at twice the time, and they agree at four
  times: deadline basins.

Executable size: 1,189,344 → 1,189,360 bytes, on the same pages; `__text`
1,101,912 → 1,106,592 bytes (+4,680), leaving 10,943 bytes of room on the
last page.

### Terminal header search results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 28,159 and 29,753 terminal blocks checked, on 484 inputs and
138 rows: R5's 2,547 and 3,869, R2's 2,532 and 4,001, R20's 1,654 and 2,220,
and the rest R13–R15's and R17's. A unit test checks that the blocks workers
plan, with what they spend, are the in-order ones.

Main (`3020e20`) against the change, both distribution executables, each input
alone, the builds alternating per input, after a 15-minute rest; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 11.61 → 11.71 s, 11.87 → 12.02 s (+0.8%, +1.3%) | −0.0%, +0.5% | 1.82 → 1.85 GB, 1.84 → 1.84 GB |
| 1,476 Default inputs, two passes | 122.11 → 115.99 s, 121.55 → 115.74 s (−5.0%, −4.8%) | +1.1%, +1.3% | 35.06 → 35.64 GB, 35.12 → 35.66 GB (+1.7%, +1.5%) |
| 24 large rows, Max `-t 10` | 288.10 → 288.20 s (+0.0%) | +0.8% | 9.51 → 9.64 GB (+1.4%) |

- Default gave main's output on every input. The small streams these searches
  walk gained most, as means of the two passes: `drive-blue-usb-fs8.png`
  0.34 → 0.22 s, `world-fs8.png` 0.39 → 0.28 s, `mail-fs8.png` 0.88 →
  0.79 s.
- The large rows' rise came from single runs: `5.1.11.png` 0.76 s once,
  `kzipmix` 1.87 s once, `Apple512.png` and `sample-boat-400x300.png` 0.59
  and 0.60 s once. Rerun alone after a 15-minute rest, five runs each with
  10 s between, `5.1.11.png` took 0.54 → 0.50 s (medians) and the other three
  main's time.
- Peak memory varies from run to run on some inputs: `Blueball.png` took
  103–131 MB on main and 119–147 MB on the change over four runs each.
- Max: 19 of 24 rows identical, and `file06.png` the same size. Four ended
  smaller: `Gifts.png` 60,932 → 60,925, `Mango512.png` 139,990 → 139,974,
  `interlaced_grayscale_alpha_16_should_be_grayscale_alpha_8.png` 119,011 →
  118,979 and `4.2.03.png` 748,424 → 748,422 bytes, all cut by the deadline.
  In an earlier run with R4 on workers too, main gave 139,974 and 118,979 bytes
  on the second and third, and that change 139,990 and 119,011: each build
  reaches both values, so these are deadline basins.

Executable size: unchanged at 1,189,360 bytes; `__text` 1,106,592 →
1,108,204 bytes (+1,612), leaving 9,327 bytes of room on the last page.

### R4 table results

Three distribution builds timed twice on all 1,476 Default inputs, rotating per
input after a 15-minute rest, gave the same output: `14972f6`, the 32-bit
costs and 16-bit traces with R4 still in order, and the change, with R4 on
workers too. In order, the smaller tables gave wall −1.2% and −0.8%, user CPU
−0.3% and −0.2%, and summed peak memory −22.6% and −22.2%, from 35.63 to
27.59 GB and 35.56 to 27.65 GB; on the 165 inputs whose peak memory grew with
R4 on workers, it fell 30%, from 10.20 to 7.16 GB. With R4 on workers, those
165 inputs ran 9.9% and 10.0% faster than on `14972f6`, 31.41 → 28.31 s and
31.10 → 27.98 s, with summed peak memory 10.20 → 10.20 GB and 10.18 →
10.21 GB.

A `verify-parallel` build of the change, R4 on workers too, gave the sequential
build's output on all 1,476 Default inputs and all 836 completing deft4j Max
rows at `-t 60`, with no mismatch among 30,854 and 33,745 terminal blocks
checked, R4's 2,569 and 3,987 of them.

Main (`14972f6`) against the change, both distribution executables, each input
alone, the builds alternating per input, after a 15-minute rest; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 11.52 → 11.68 s, 11.54 → 11.45 s (+1.5%, −0.8%) | +0.0%, +0.0% | 1.84 → 1.84 GB, 1.87 → 1.83 GB |
| 1,476 Default inputs, two passes | 117.75 → 113.56 s, 116.36 → 112.45 s (−3.6%, −3.4%) | +0.1%, +0.1% | 35.72 → 30.93 GB, 35.56 → 30.86 GB (−13.4%, −13.2%) |
| 24 large rows, Max `-t 10` | 290.26 → 291.32 s (+0.4%) | +0.3% | 9.50 → 9.58 GB (+0.8%) |

- Default gave main's output on every input. The large rows' first pass rose
  with one run: `5.1.11.png` took 0.72 s once, as it did in the previous
  step's first pass. Rerun alone after a 15-minute rest, five runs each with
  10 s between, it took 0.51 → 0.50 s (medians).
- Max: 22 of 24 rows identical. `Gifts.png` ended 1 byte smaller (60,925 →
  60,924) and `4.2.03.png` 2 bytes larger (748,418 → 748,420), both cut by the
  deadline. Rerun alone after that rest, the builds alternating with 10 s
  between runs, `4.2.03.png` at 10 s gave 748,422–748,425 bytes on main
  (748,422 in three of six runs) and 748,422–748,423 on the change (748,422 in
  five); both gave 748,420 twice at 20 s and 748,378 twice at 40 s: a
  deadline basin.

Executable size: unchanged at 1,189,360 bytes; `__text` 1,108,204 →
1,108,880 bytes (+676), leaving 8,671 bytes of room on the last page.

### Fragmented stream results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 60,006 and 18,682 cut ranges checked, on 417 inputs and 56 rows,
and 72 and 181 bounded grouping tables, on 26 inputs and 112 rows. A unit test
checks that the cuts priced on the pool give the in-order plans, with and
without the calling thread's store.

`ss1.png` and `y2rc2_large.png` in Default, five runs each on main
(`8b8c23f`), the first version on fresh workers and the change, the builds
rotating per run with 10 s between, after a 15-minute rest; medians, all three
builds giving the same output:

| Input | Build | Wall | User CPU | Peak memory |
| --- | --- | ---: | ---: | ---: |
| `ss1.png` | `8b8c23f` | 3.01 s | 3.84 s | 117 MB |
| | Fresh workers | 2.15 s | 6.60 s | 107 MB |
| | Route pool | 1.92 s | 5.91 s | 124 MB |
| `y2rc2_large.png` | `8b8c23f` | 3.23 s | 4.58 s | 111 MB |
| | Fresh workers | 2.34 s | 5.62 s | 103 MB |
| | Route pool | 2.32 s | 5.62 s | 99 MB |

On `y2rc2_large.png`, most of the gain is bounded grouping's, which both
versions run on workers. On `ss1.png`, the pool still spends 2.1 s more CPU
than the in-order pricing, 0.7 s less than fresh workers.

Main (`8b8c23f`) against the change, both distribution executables, each input
alone, the builds alternating per input, after the runs above; Default rested
for the previous run's length, 1–5 s, before each run of the large rows, and
Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| 24 large rows, Default, two passes | 11.39 → 11.39 s, 11.34 → 11.38 s (−0.0%, +0.4%) | +0.5%, +0.3% | 1.84 → 1.83 GB, 1.84 → 1.83 GB |
| 1,476 Default inputs, two passes | 109.93 → 106.78 s, 109.61 → 106.61 s (−2.9%, −2.7%) | +2.6%, +2.5% | 30.80 → 30.87 GB, 30.79 → 30.92 GB (+0.2%, +0.4%) |
| 24 large rows, Max `-t 10` | 289.28 → 290.23 s (+0.3%) | +0.4% | 9.67 → 9.68 GB (+0.1%) |

- Default gave main's output on every input. `ss1.png` and `y2rc2_large.png`
  gave 2.0 s of each pass's 3.1 and 3.0 s.
- Max: 23 of 24 rows identical. `IMG_8555.png` ended 17 bytes smaller,
  846,132 → 846,115, cut by the deadline.

Executable size: 1,189,360 → 1,189,376 bytes (+16); `__text` 1,108,880 →
1,116,368 bytes (+7,488), 4,300 of them in the cut pricing and 2,512 in the
walk's block search, into which the split search is inlined, leaving 1,183
bytes of room on the last page.

### Bounded grouping row results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 72 and 181 bounded grouping tables checked, on 26 inputs and
112 rows. A unit test checks the table on the pool and on scoped workers, with
blocks whose rows differ.

Main (`e7a4b57`) against the change, both distribution executables, after a
15-minute rest: `ss1.png` and `y2rc2_large.png` five runs each, the builds
alternating with 10 s between (medians), then each set alone, the builds
alternating per input; Default rested for the previous run's length, 1–5 s,
before each run of the large rows, and Max 10 s:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| `y2rc2_large.png`, Default | 2.32 → 1.94 s (−16%) | 5.64 → 6.25 s (+11%) | 98 → 102 MB |
| `ss1.png`, Default | 1.93 → 1.91 s | 5.94 → 5.92 s | 123 → 119 MB |
| 24 large rows, Default, two passes | 11.41 → 11.39 s, 11.35 → 11.25 s (−0.1%, −0.9%) | −0.4%, −0.2% | 1.83 → 1.84 GB, 1.81 → 1.83 GB |
| 1,476 Default inputs, two passes | 106.73 → 105.49 s, 106.49 → 105.31 s (−1.2%, −1.1%) | +0.4%, +0.4% | 30.92 → 31.15 GB, 30.87 → 31.09 GB (+0.7%, +0.7%) |
| 24 large rows, Max `-t 10` | 290.08 → 288.30 s (−0.6%) | +0.4% | 9.51 → 9.67 GB (+1.7%) |

- Default gave main's output on every input.
- On `y2rc2_large.png`, the main thread waited 53 samples for the rows instead
  of 690, but the pool's workers spent more CPU on them than the four fresh
  workers had: with nine threads at work instead of four, some rows run on the
  host's four efficiency cores.
- Max: 22 of 24 rows identical. `Mango512.png` ended 16 bytes larger, 139,974 →
  139,990, and
  `interlaced_grayscale_alpha_16_should_be_grayscale_alpha_8.png` 32 bytes
  smaller, 119,011 → 118,979, both cut by the deadline; the same two values
  each appeared on both builds in earlier steps
  ([Terminal header search results](#terminal-header-search-results)).
  Rerun alone after a 15-minute rest, the builds alternating with 10 s
  between runs, `Mango512.png` at 10 s gave 139,974 bytes in six runs of
  main and five of six of the change, which gave 139,990 once, in a run that
  ended 0.8 s sooner than the others; both gave 139,974 twice at 20 s and
  twice at 40 s: a deadline basin.

Executable size: unchanged at 1,189,376 bytes; `__text` 1,116,368 →
1,116,932 bytes (+564), leaving 607 bytes of room on the last page.

### Split base search results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 60,006 and 18,666 cut ranges checked.

Main (`21c0171`) against the change, both distribution executables, after a
15-minute rest, as before:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| `ss1.png`, Default | 1.91 → 1.67 s (−13%) | 5.95 → 6.12 s (+3%) | 124 → 128 MB |
| `y2rc2_large.png`, Default | 1.91 → 1.84 s (−4%) | 6.25 → 6.28 s | 101 → 102 MB |
| 24 large rows, Default, two passes | 11.18 → 11.18 s, 11.18 → 11.16 s (+0.1%, −0.2%) | +0.0%, −0.1% | 1.84 → 1.85 GB, 1.83 → 1.85 GB |
| 1,476 Default inputs, two passes | 104.45 → 104.02 s, 104.80 → 104.33 s (−0.4%, −0.4%) | +0.1%, +0.2% | 31.13 → 31.10 GB, 31.15 → 31.16 GB |
| 24 large rows, Max `-t 10` | 289.47 → 288.08 s (−0.5%) | −1.0% | 9.70 → 9.71 GB |

- Default gave main's output on every input.
- Max: 23 of 24 rows identical. `IMG_8555.png` ended 157 bytes larger,
  846,116 → 846,273, cut by the deadline. Rerun alone after a 15-minute rest,
  the builds alternating with 10 s between runs, at 10 s main gave 846,115,
  846,116 or 846,273 bytes (median 846,116) and the change the same three
  (median 846,116); both gave 846,269 twice at 20 s and 845,803 twice at
  40 s: a deadline basin.

Executable size: 1,189,376 → 1,205,792 bytes (+16,416, one page); `__text`
1,116,932 → 1,118,348 bytes (+1,416), leaving 15,567 bytes of room on the last
page.

### Nested split range results

A `verify-parallel` build gave the sequential build's output on all 1,476
Default inputs and all 836 completing deft4j Max rows at `-t 60`, with no
mismatch among 66,400 and 20,777 split ranges checked.

Main (`1658adc`) against the change, both distribution executables, after a
15-minute rest, as before:

| Set | Wall | User CPU | Summed peak memory |
| --- | --- | --- | --- |
| `ss1.png`, Default | 1.69 → 1.61 s (−5%) | 6.09 → 6.27 s (+3%) | 127 → 124 MB |
| `y2rc2_large.png`, Default | 1.85 → 1.84 s | 6.29 → 6.29 s | 101 → 102 MB |
| 24 large rows, Default, two passes | 11.33 → 11.30 s, 11.30 → 11.28 s (−0.3%, −0.1%) | −0.2%, +0.2% | 1.85 → 1.83 GB, 1.84 → 1.85 GB |
| 1,476 Default inputs, two passes | 104.13 → 103.73 s, 104.57 → 104.18 s (−0.4%, −0.4%) | +0.2%, +0.0% | 31.03 → 31.04 GB, 31.04 → 31.01 GB |
| 24 large rows, Max `-t 10` | 289.47 → 288.30 s (−0.4%) | −0.9% | 9.74 → 9.58 GB |

- Default gave main's output on every input.
- Max: 23 of 24 rows identical. `IMG_8555.png` ended 158 bytes larger,
  846,115 → 846,273, cut by the deadline. Rerun alone after a 15-minute rest,
  the builds alternating with 10 s between runs, at 10 s main gave 846,115
  twice and 846,273 four times, and the change 846,115 once, 846,116 twice and
  846,273 three times; both gave 846,269 twice at 20 s and 845,803 twice at
  40 s: a deadline basin.

Executable size: unchanged at 1,205,792 bytes; `__text` 1,118,348 → 1,119,244
bytes (+896), leaving 14,671 bytes of room on the last page.

## Remaining sequential time

Before the Normal route pool, `kzipmix`'s largest remaining sequential costs in
Default were the Normal route's planning (1.64 s), the walks a moved boundary
makes stale, R16 (0.17 s), the tree floors, and the emit and reparse after each
step (about 40 ms per slide step). The pool leaves the walk's merge trials and
the planning call's grouped layouts in order.

With every switch on before `R_REPARSE`, `sample` profiles of the main thread,
counting its working samples and not its waits on workers, put the validated
reparse at 820 of `kzipmix`'s 1,722 (48%), 375 of `IMG_8555.png`'s 1,155 (32%)
and 136 of `Lemon512.png`'s 504 (27%). On the two PNGs, Default's source
topology (D4, `build_source_family_candidate`) took 417 (36%) and 210 (42%):
it searches each of the source's blocks from its own seed, in order, at the
alignment the blocks before it leave, as the token floor did before the pool.
With the reparse in runs, D4 is the largest in-order cost left on these PNGs.

With every switch on, D4 included and before the emit in runs, the main thread
worked 1,015 of `kzipmix`'s 1,802 samples, 423 of `IMG_8555.png`'s 1,008 and
173 of `Lemon512.png`'s 410. The Normal route's calls, in the comparison floor
and after each terminal step, hold the largest share: 375 on `kzipmix` and 207
on `IMG_8555.png` (37% and 49%), in what the pool leaves in order, the planning
call's finish (124 and 52), and each round's emit and parse. The terminal
steps' merge passes (109 and 27) and slide rounds (99 and 28) follow. The emit
in runs cuts the emit's part by about two thirds, and combining the runs'
checksums removes the parse's in-order checksums.

With every switch on, `R_DP` included, the boundary program's calling thread
mostly waits for its edges: in the streams of `5.1.11.png` and `mail-fs8.png`,
the main thread waited for edge prices in 181 of 400 and 396 of 799 samples,
and worked in 203 and 403. Asking for edges (gathering ranges and looking up
their prices) took 35 and 61 of the working samples. The source-aligned
Huffman floor that a regrouping route builds before its program
(`source_aligned_huffman_floor_with_limit`) took 88 and 100. On `mail-fs8.png`,
whose source is below the Normal route's minimum, the token floor, planned in
order, took 154.

With `R_SAF` too, the floor took 52 and 46 of the main thread's samples on the
same two files: 20 and 18 planning templates in order, and 26 and 21 running
searches from the batch alongside the workers. The program's calling thread
waited for edge prices in about 200 and 390 samples, its largest share on both
files. On `mail-fs8.png`, the token floor, still in order, took 143, the
largest work left in order there; the regrouping pool now plans it ahead.

With every switch on, `R_CORES` included and before `R_FINISH`, the main thread
worked 1,023 of `kzipmix`'s 1,939 samples, 401 of `IMG_8555.png`'s 1,066, 180
of `Lemon512.png`'s 451, 196 of `5.1.11.png`'s 365, 327 of `mail-fs8.png`'s
620 and 228 of `sample-boat-400x300.png`'s 416. Counting what each function
calls, on `kzipmix` and `IMG_8555.png`: the terminal steps' merge passes took
182 and 50, the terminal tree floors (`improve_with_terminal_tree_floors`) 181
and 68, the proven-submatch floors 140 and 61, the planning call's finish 136
and 73, the validated reparse 127 and 67 (the caller's own run included), the
slide rounds 108 and 29, and the Default floor's feedback 71 and 35, most of it
in the tree floors. These overlap where one calls another. The boundary program
took 52 and 94 on `5.1.11.png` and `mail-fs8.png`, the two of the six that run
it. Pricing bounded-depth trees took 168 and 62, counting every caller; the
tree floors' share of it now runs on workers ([Tree floors](#tree-floors)).
Of the merge passes, R16's pricing of merged pairs (`merge_if_smaller`) took
122 and 29; it now runs on workers too ([Terminal merges](#terminal-merges)).

At `33a2975`, with those on workers, the main thread worked 819 of `kzipmix`'s
2,475 samples and 243 of `IMG_8555.png`'s 976. Proven-submatch resegmentation
(`consider_proven_submatches`) took 175 and 61 of them; the endpoint-proven
lineage's blocks now run on workers
([Proven-submatch route](#proven-submatch-route)).

At `3020e20`, the terminal header searches took 75 of `5.1.11.png`'s 174
working main-thread samples and 137 of `mail-fs8.png`'s 304; R2's, R5's and
R20's blocks now run on workers
([Terminal header searches](#terminal-header-searches)), and with smaller
tables R4's too ([R4 tables](#r4-tables)).

At `8b8c23f`, on fragmented streams such as `ss1.png` and `y2rc2_large.png`,
the walk's split search and the ordinary planner's bounded grouping took most of
the main thread's working samples; the split search's cut pricing now runs on
the Normal route's pool, and the grouping's range pricing on workers
([Fragmented streams](#fragmented-streams)).

At `1658adc`, the nested split's in-order range pricing took 273 of `ss1.png`'s
1,103 working main-thread samples; its new ranges now run on the Normal route's
pool ([Nested split ranges](#nested-split-ranges)).

After that step, most of the main thread's remaining waits are bounded by the
work on the workers rather than by its order. On this host, four of whose eight
cores are efficiency cores, three trials at `9a375e0` found no further step
worth taking:

- Terminal header searches. In the profiles at `1658adc`, the main thread waited
  for the terminal steps' workers in 545 of `kzipmix`'s 1,514 samples, 91 of
  `sample-boat-400x300.png`'s 235 and 167 of `IMG_8555.png`'s 798. The workers'
  load is even: in R15's call on `kzipmix`'s first 175 blocks, the longest block
  took 27.5 ms, against 88 ms of blocks per worker. Over all of `kzipmix`'s
  calls, the walk rejected 5 of R15's 1,009 worker blocks, and none of the other
  searches'. Planned in order, the searches retired 4.9 G fewer instructions on
  `kzipmix` (7% of the run), but one fresh worker in place of eight already
  retired 4.1 G of them, so the extra cost is not the number of threads. It is
  what the calling thread keeps between calls: each call's fresh workers price
  again the range edges for R15 that the calling thread had stored from earlier
  calls on mostly the same blocks, 250 more samples of `EdgeCache::get` when one
  worker planned them. A pool kept across the terminal steps, sending each block
  to the worker that planned it before, might recover about 2% of `kzipmix`'s
  wall time.
- Speculated source blocks. The Normal route pool sends each block to the
  worker its content selects, which leaves the queues uneven: in
  `IMG_8555.png`'s first planning call, one worker planned for 70.8 ms of the
  call's 72 ms and another for 8.2 ms, and perfectly balanced queues would
  shorten its seven calls from 551 to 344 ms. The main thread's waits were
  nearly all for a block a worker had started, 442 of 448 ms on `IMG_8555.png`,
  so taking a queued block on the waiting thread would not help. A prototype in
  which an idle worker took the last plan request of the busiest queue gave
  identical output and shortened `IMG_8555.png`'s calls by 20%, but over two
  runs each, wall time changed by −5% on `IMG_8555.png`, −3% on
  `Lemon512.png` and −1% on `sample-boat-400x300.png`, and within noise on
  `kzipmix` (1.80 and 1.64 s against 1.69 and 1.68 s), for 3–12% more user CPU
  and 1–7% more instructions. A source block taken from another queue planned
  at 740 ns a token, against 454 for the blocks planned on their own worker,
  and the cores the uneven queues left idle were running the other routes.
- Fragmented streams. The source-order walk's merge trials, each planning the
  pending block merged with the next, took 921 of `ss1.png`'s 1,102 working
  main-thread samples and 829 of `y2rc2_large.png`'s 1,382. Each trial depends
  on the last: a merged block that wins as one block keeps the tokens its
  search chose, so the next trial's block is known only after that search. In
  `ss1.png`, 730 of 744 trials won, and after 649 of them the next block was
  known in advance, the winner having kept the tokens or won split; in
  `y2rc2_large.png`, only 286 of 615 single-block winners kept them. Trials
  planned ahead on workers would also lose the pool's help with their cuts, so
  each would cost several times the calling thread's. Starting the cut batch's
  longest ranges first changed `ss1.png`'s wall time by 0 to +14% and
  `y2rc2_large.png`'s by −3% to +5% over three runs each: a range's cost does
  not follow its length.

Further gains in Default's wall time on this host would come from less work
rather than more threads.

Artifacts: `work/default-par-20261203/`, `work/normal-par-20261203/`,
`work/benchmark-build-parallel-20261203/`, `work/next-par-20261203/`,
`work/d4-par-20261203/`, `work/emit-par-20261203/`, `work/next2-par-20261203/`,
`work/dp-par-20261203/`, `work/saf-par-20261204/`, `work/wait-par-20261204/`,
`work/benchmark-parallel-20261204/`, `work/cores-par-20261204/`,
`work/stop-par-20261204/`, `work/img8555-20261204/`, `work/merge-20261204/`,
`work/profile5-20261207/`, `work/term-20261207/`, `work/steal-20261207/`,
`work/chain-20261207/`, `work/lpt-20261207/`.
