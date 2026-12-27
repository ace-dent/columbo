# Codebase guide

Columbo has two Cargo targets: a reusable library and a command-line executable.
The public library interface is in `src/lib.rs`, with configuration in
`src/options.rs` and error categories in `src/error.rs`. Implementation modules
remain private to the crate.

## Source layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Start the CLI through the library's hidden `run_cli` and return its exit status. |
| `src/cli/mod.rs` | Process input files sequentially through reading, optimization, and writing. The CLI lives in the library, so it shares one copy of the terminal code with the progress reports. |
| `src/cli/arguments.rs` | Parse OS-native arguments, validate combinations, and render help. |
| `src/cli/files.rs` | Read files or stdin within resource limits, stage atomic file replacements, and write piped output. |
| `src/cli/report.rs` | Render per-file results and select the appropriate output channel. |
| `src/format/` | Detect and validate PNG/APNG, GZIP, ZIP, and zlib wrappers; schedule embedded streams and rebuild containers. |
| `src/format/deadline.rs` | Share file-wide time limits and scale embedded-stream search allowances. |
| `src/format/png/chunks.rs` | Parse, validate, and encode PNG/APNG chunks; calculate decoded image sizes. |
| `src/deflate/` | Parse, price, search, and emit structurally equivalent Deflate streams. |
| `src/checksum.rs` | Incremental CRC-32 and Adler-32 checksums. |
| `src/sort.rs` | Sort off the hot paths through two shared index sorts, instead of one compiled sort per element type and comparator. |
| `src/progress/` | Coordinate physical stream order and render verbose route reports. |
| `src/terminal/` | Share terminal capability checks, the report stream (stderr when stdout carries output data), text formatting, and spinner behavior between the library and CLI. |

The library performs optimization, while the CLI performs filesystem changes.
Shared terminal code is compiled privately into both targets so the library does
not need to expose CLI implementation details as public API.

## Deflate engine

`optimize.rs` holds the floor policies, the shared candidate builders, and
candidate comparison; its child modules hold the route gates and the route
builders, one family each. The child `optimize/schedule.rs` validates one raw
stream, then runs the route phases in a fixed order: each phase reads a shared
route context and updates the complete candidates carried between phases. Max
retains the Default comparison floor. A timeout limits optional search; it
never skips validation or produces partial output.

| Module | Responsibility |
| --- | --- |
| `bitstream` | Read and write least-significant-bit-first Deflate fields. |
| `parse`, `model` | Validate the stream and retain decoded bytes, source symbols, and block metadata. `parse/parallel` validates a stream Columbo emitted in runs of blocks on worker threads. |
| `huffman` | Construct length-limited code lengths, canonical codes, and decoding tables. |
| `header` | Construct dynamic headers and count header and payload bits. The parent runs the header search; `plan_cache` reuses completed header plans per route and per thread, `code_length_tree` builds and caches code-length codes, `rle_seeds`, `rle_rewrite`, and `shortest_rle` seed, rewrite, and spell code-length runs, `payload_trees` and `length_adjustments` build and adjust data trees, `balanced_tree` finds D3 and M4 moves, `deft4j` builds M1's headers, and `terminal` holds R1b, R2, and R3. Max code-length searches are `tree` (R7), `rotate` (R8), `coupled` (R9), `response` (R10), and `response/exchange` (R11); `swap_costs` keeps the header costs of greedy length-swap trials per thread. |
| `block` | Price and emit original, stored, fixed, or dynamic block representations, with a route-local plan cache and completed plans reused per thread. |
| `concat` | Join complete raw streams into one stream, as GZIP member merging does. |
| `plan_store` | Bound the per-thread stores of completed block and header plans: two generations within a byte budget. |
| `minima` | Share range-minimum lookups between searches over match-length families. |
| `chained` | Chain the block and header plan caches' entries by fingerprint. |
| `budget` | Hold the work and exact-price allowances that terminal searches share. |
| `search` | Change token spelling within existing matches. The parent runs the per-block token search and block floor; `same_distance` normalizes same-distance match runs, `proven_submatch` resegments matches into proven submatches (D1, D2) with Max's compositions in `proven_submatch/composition`, `short_bands` prices cumulative short-length bands, `deft4j_prune` holds the deft4j tree floor and D4's length-family chain, `match_groups` holds Max's match groups, and `terminal` replays terminal tokens (R17). |
| `stream` | Plan block merges, splits, and boundary changes. The parent holds the planner's entry points and shared floors; `grouping` builds greedy, bounded, and collected layouts, `sequential_walk` walks source blocks with adjacent merges, `source_split` and `adaptive_split` split source blocks, `entropy_scout` proposes entropy-state cuts, `boundary_graph` runs the source-aligned floor and the global boundary graph, `selected_plan` reseats and cleans up a selected plan, `compact_split` is the compact split floor (M10c, M10d), and `routes` holds the whole-stream routes (M2, D1, D2, M11, and the terminal merge). `alphabet` finds alphabet-support cuts (R6), `entropy_cut` cuts blocks where their symbol statistics change (R15), and `merge` merges neighbors after the finish (R16) and at the boundaries of joined streams. `pool` runs the Normal route's workers, which plan source blocks, boundary-graph edges, and source-aligned floor ranges ahead of the in-order walks. |
| `source_recode` | Run the deft4j-derived source-order recoding and merge route. |
| `restore` | Restore original match choices after other routes settle (R1), and the certified re-spelling under other prices that R22 uses. |
| `joint` | Search payload code lengths and header run-length encoding together under one code-length code (R4), and under code-length codes proposed from the parent's run-length counts (R21). |
| `symbol_set` | Price removal of small sets of payload symbols (R5). |
| `slide` | Slide block boundaries under the transmitted Huffman trees (R1c). |
| `distance_band` | Collapse a block's distance alphabet to a kept set of distance symbols (R13). |
| `stop` | Apply shared deadlines, grace periods, and cooperative cancellation. |
| `workers` | Run a planning call's independent pieces on scoped worker threads, start no more pool workers than the cores the ZIP, GZIP, and PNG workers leave, cap the cores counted and the container workers at `--threads`, keep the container and pool workers at work within that cap, and check worker results in tests and `verify-parallel` builds. |
| `optimize` | Build, schedule, and compare complete candidates, as described above. `schedule` runs the phases, `gates` holds the route gates, `default_floor` builds the complete Default floor, `bounded` runs the bounded phase, `source_routes` builds M1, M2, D4, and source max, `compact_split` holds M10c and M10d, `proven_feedback` holds D1, D2, and M3, `tree_floor` holds the terminal tree floors, `parallel_emit` emits a stream in runs of blocks on worker threads, and `terminal` runs the terminal sweep (R1 to R17), with `terminal/memo` keeping Max's record of the R6–R11, R21 and R22 block searches that found nothing, and `terminal/restoration` holding R22. |

The engine never discovers new LZ77 matches. Keep source-proof checks, fallible
allocation, work limits, exact candidate pricing, and tie order visible when
changing a search. Similar routes can differ in these policies by design;
[routes and methods](routes-and-methods.md) describes each route and its
provenance.

Worker threads never change the output. Where a planning call's steps take
independent pieces, such as blocks, block pairs, or range edges, workers make
them ahead, and the in-order step keeps a worker's result only where it would
have made the same one: at the same alignment, or where no choice depended on
alignment. Workers check a callback stop only through the stop it carries for
them; without one, its steps run in order. Unit tests take every such step to
workers whatever its size and repeat the in-order work for each result kept,
panicking on a difference; a release build with `--features verify-parallel`
does the same and reports each difference on standard error as
`parallel mismatch at …`, for checking a corpus
([parallel Default finishing](research/parallel-default-finish.md)).

Each standard-library sort with a new element type or comparator compiles
another 3–14 KB. Off the hot paths, sort through `src/sort.rs`:
`sort_indices_unstable` for index slices, and `SortShared` for a stable order,
or for an unstable one with no ties between distinct values. Stop and deadline
checks and error constructors stay out of line, since hundreds of call sites
use them ([code size review](research/code-size-review.md)).

## Terms

Code comments and the route documentation rely on these project terms.

- **Route**: one optimization strategy that builds a complete candidate, such
  as the ordinary planner, the deft4j-derived source route, or a terminal method.
- **Candidate**: a complete emitted stream that competes with the incumbent.
  Candidates are ranked by byte length, then meaningful bits; an exact tie
  keeps the incumbent. Containers choose between whole lineages by dominance
  over file bytes and aggregate meaningful bits instead
  ([candidate ordering](routes-and-methods.md#candidate-ordering)).
- **Meaningful bits**: a Deflate stream's bit length through its final block,
  excluding the padding in the last byte.
- **Floor**: a complete candidate retained before optional search, which later
  routes must beat. Max keeps the Default comparison floor so that, given
  enough time, it never returns a worse result than Default.
- **Lineage**: a sequence of candidates derived from one starting candidate.
  Each lineage keeps its own incumbent until the scheduler compares lineages
  at fixed steps of its phase order.
- **Spelling**: the choice of tokens (literals, matches, and how a match is
  split) that encode the same decoded bytes.
- **Proven submatch**: a shorter match at an existing match's distance, inside
  that match's decoded interval; the source match proves those bytes repeat.
- **Sweep**: one ordered pass of the terminal methods over the incumbent: R1,
  R1b in strict mode, R2–R5, R6–R11, R21 and R22 in Max only, the fixed-tree
  boundary slide (R1c), then R13–R15. Max repeats the sweep (R12) while it improves and time
  remains. R16 and R17 follow the settled sweeps, and the late tree floor (R18)
  ends the finish; Default then fits headers once more (R2–R5) if the stream
  changed after the sweep's fit. In relaxed mode the relaxed distance code (R19) then runs
  once on the selected candidate, and in both modes the payload/header chain (R20) after it,
  then the smoothed-tree finish (R14) once more
  ([terminal sweep order](routes-and-methods.md#terminal-sweep-order)).
- **Default / Max**: the two search modes. Max (`--max`, `Options::exhaustive`)
  adds slower routes. Either mode can run the whole file again on its own
  output until a run saves nothing (`--repeat`, `Options::repeat`).
- **Strict mode**: `--strict 1`, the default (`Options::strict`). Output uses
  complete Huffman alphabets and the standard length-258 code, symbol 285.
- **Deadline and grace**: the soft deadline stops new routes from starting;
  active work may continue for a grace of 10% of the timeout plus one second,
  until the hard stop.
- **Route labels**: D1–D4, G0, G0t, M0–M16, R1–R22, S0, and their suffixed
  variants such as R1b, M2c and M10a name gates and routes; the
  [label index](routes-and-methods.md#label-index) lists every label, and the
  [route-gate reference](routes-and-methods.md#route-gate-reference) gives
  their gates.

## Tests, tooling, and documentation

Every unit suite, whatever its size, lives in its module's `tests.rs`, loaded
with `#[cfg(test)] mod tests;`, so tests can reach private items without
test-only exports. A named implementation file keeps its name, and a sibling
directory holds its tests and child modules: for example, `src/format/gzip.rs`
and `src/format/gzip/tests.rs`. Group roots keep `mod.rs`, with tests beside
it: `src/format/mod.rs` and `src/format/tests.rs`. Library-root unit tests live
in `src/tests.rs`. Helpers used by one suite stay in its `tests.rs`. Fixtures,
assertions, and accessors shared by several suites go in the module's
`test_support.rs`, also under `#[cfg(test)]`, and are imported explicitly: for
example, `src/deflate/header/test_support.rs` and `src/cli/test_support.rs`.

Implementation files hold only test-module declarations and the minimal
test-only instrumentation that must observe production code, such as the
parser's trailing-empty-block counter (a `ParsedStream` field) and the file writer's
checkpoints after snapshot comparison and publication, which make the
concurrent-edit, force-kill, and sync-failure tests deterministic.

`tests/public_api.rs` exercises the library as an external consumer.
`tests/cli_output.rs` runs the CLI executable to check report streams,
`--out` validation, and the stdin and stdout pipes. `tests/threads.rs` runs it
with and without `--threads` on generated files and checks that the output
does not change. `tests/local_corpus.rs` holds opt-in public-API regressions
backed by local files. `tests/test_check_binary_paths.py` checks the
distribution path audit, and `tests/test_build_distribution.py` checks
concurrent packaging and failure cleanup with synthetic executables and a fake
compiler in temporary directories; neither requires private fixtures. Build and
packaging scripts live in `utils/`.

See [file safety](file-safety.md) for the write protocol, interruption behavior,
and the limits of the portable filesystem implementation.

Use lowercase `snake_case` for Rust modules and Python test files, and
descriptive hyphenated names for shell scripts and documentation.

`docs/` contains contributor material, design notes, and benchmark summaries;
`docs/research/` contains method analysis and existing reference material.
Private corpus files and exploratory outputs stay outside the tracked project.
See the [contributor guide](CONTRIBUTING.md) for test commands and publication
boundaries.
