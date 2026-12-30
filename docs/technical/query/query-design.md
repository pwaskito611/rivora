# Query Module Design

`Query<I: Iterator>` is a consuming, statically-dispatched in-memory pipeline.
The item type is `I::Item`; source iterators, values, and closures may borrow
data. `.boxed()` is an explicit, optional type-erasure boundary.

## Architecture

The public library entry point is `src/lib.rs`. Core operations are split
across `src/query/`: `core.rs` defines `Query`, `Sorted`, and common result
types; filtering, limiting, sorting, joining, grouping, aggregation, set,
pairing, and terminal operations live in focused modules. `src/pipeline/`
contains reusable stages, validation, fallible operations, trace, and sinks.
All runtime code uses the standard library.

Ordinary operators compose concrete iterator adaptors and return
`Query<impl Iterator<...>>`; they do not allocate or box pipeline stages.
`Sorted<I, C>` is separate from `Query<I>` so unsorted queries carry no sort
state. Exported `SortStrategy::{Direct, CachedKey}` controls the sorted
execution strategy. `CachedKey` uses a stable std cached-key sort for a simple
single-key `order_by`/`order_by_desc`; secondary keys, custom comparators,
and unstable mode use `Direct`. Eligible key selectors are invoked once per
item, including singleton inputs.

## Laziness, materialization, and costs

The source is single-use. Filter, projection, bounds, take/drop, flat-map,
filter-map, zip, tap, membership predicates, distinct, union, and semi/anti
joins are lazy. Ordinary filter/map/take composition adds no heap allocation;
collecting output necessarily allocates unless the caller reuses storage with
`execute_into`.

| Operation | Execution behavior | Typical complexity and extra storage |
|---|---|---|
| Filter/map/flat-map/zip/take | Lazy iterator composition | O(n) traversal; no pipeline allocation |
| `execute` / `execute_into` | Consumes source | O(n); output vector; `execute` reserves from size hint |
| Stable sorting | Deferred materialization; strategy-selected cached-key or direct stable sort | O(n log n), O(n) items and keys |
| `order_by(...).take(k)` | Deferred bounded top-k selection, then prefix sort | For k > 0, expected O(n log k + k log k), O(k) retained selection storage |
| `Sorted::first()` | Deferred linear scan for best item | O(n) comparisons, O(1) retained item storage |
| `.unstable()` on `Sorted` | Deferred full materialization with unstable sort | O(n log n), O(n) records |
| `inner_join` / `left_join` | Index right input, stream left and results | Expected O(L + R + matches), O(R) flat index |
| `inner_join_index` | Probe reusable borrowed index | Expected O(L + matches), no per-probe allocation |
| `cross_join` | Buffer right, stream results | O(R) retained input; result count L×R |
| `right_join` / `full_join` | Index/materialize one side and match state; yield lazily | Expected O(L + R + matches), O(indexed side) storage |
| `group_by` | Returns deferred `GroupQuery`; a terminal consumes the source | Depends on terminal; grouping is expected O(n) |
| `GroupQuery::collect` | Materializes groups and their members on terminal call | Expected O(n), O(n) items plus key lookup |
| `GroupQuery::{count, sum, fold}` | One-pass ordered keyed reduction on terminal call | Expected O(n), O(unique keys) lookup/result storage |
| GroupQuery workspace terminals | One-pass reduction into reusable workspace; returns borrowed ordered results | Expected O(n), workspace capacity retained between calls |
| `group_dense` | Immediate checked grouping of observed integer keys | O(n + groups), O(groups + observed keys/items) |
| `group_by_sorted` | Immediate adjacent-key grouping | O(n), O(n) result storage; no hash lookup |
| `distinct` / `distinct_by` | Lazy output; retains seen keys | Expected O(n), O(unique keys) |
| `union` | Left-first lazy output; retains seen keys | Expected O(L + R), O(unique keys) |
| `intersect` / `except` | Materialize right key set on first pull | Expected O(L + R), O(right keys + seen left keys) |
| Owned `window` | Collect source and copy each window on first pull | O(n + output window items), copied output |
| `slice_windows` / `slice_chunks` | Borrow sub-slices | O(number of slices), no item copies |
| `chunk` | Pull at most one bounded batch per request | O(n) total; O(size) current batch |
| `partition` | Consume and split output | O(n), result vectors |

Allocation descriptions exclude caller-owned input and returned output buffers.
`execute_into` appends to a caller buffer; reusing capacity avoids output
reallocation. The allocation integration test traverses a borrowed filter/map
pipeline without collecting and verifies zero allocations. It also checks
index probes and `inner_join_index` with a pre-sized output buffer.

## Ordering and joins

`order_by`, `order_by_desc`, `order_with`, `then_by`, `then_by_desc`, and
`then_with` produce a deferred `Sorted` pipeline. Ordering is stable by
default; equal comparisons retain input order. `order_with` and `then_with`
compare item references directly, while key-based criteria cache each selected
key once. `.unstable()` selects an unstable full sort or top-k prefix sort when
equal-key order is irrelevant.

`Sorted::with_strategy` accepts exported `SortStrategy::Direct` or
`SortStrategy::CachedKey`. `CachedKey` provides a stable std cached-key sort
for simple single-key `order_by`/`order_by_desc`; secondary criteria, custom
comparators, and unstable mode fall back to `Direct`. In the cached-key path,
the key selector is called once per item, including singleton inputs.

`take(k)` on `Sorted` uses a bounded selection heap, retaining at most `k`
items and their cached keys before sorting the selected prefix. `first()` on
`Sorted` scans once for the best item rather than invoking top-k or sorting.

`JoinIndex<K, T>` stores values in one flat node vector and uses key-to-linked
node heads/tails. Repeated matches are traversed in insertion order. Its
`probe` iterator borrows rows; `write_matches` appends those references to a
caller vector without allocating when capacity suffices. `with_hasher` allows
a caller-supplied `BuildHasher`; the index can be cleared and reused.
`GroupWorkspace` and `SortWorkspace` retain allocation capacity for repeated
keyed reductions and sorted materializations.

Dense grouping remains an existing specialized API; `group_dense` and
`group_by_sorted`, plus grouping workspaces, cover concrete integer-range,
sorted-adjacent, and reusable-result cases. There is no additional grouping
strategy API. No join strategy is exposed: experimental bucketed candidates
did not improve the join path, while `inner_join_index` remains available for
reusable in-memory index probes.

The ordinary join methods preserve their owned output shape and clone matched
items when needed for multiple matches. If an iterator yields references, the
`Clone` bound applies to those references, not the referenced record.
`inner_join_index` yields references to indexed rows and does not require the
indexed row to be `Clone`. Cross joins buffer only the right input and yield
the cartesian product incrementally. Full/right joins store their indexed
side and match state, not the complete joined output.

## Grouping and aggregation

Hash-based groups and sets preserve first-seen ordering through a vector plus
key-to-position lookup. `group_by` returns a deferred `GroupQuery` whose
`collect`, `count`, `sum`, and `fold` terminals consume the source.
All owned-result terminals preserve first-seen key order. `expected_groups`
controls the reservation hint; `with_hasher` selects the hasher for
owned-result terminals. Workspace terminals borrow their ordered results and
use the workspace's hasher; `count_with_workspace`, `sum_with_workspace`, and
`fold_with_workspace` are methods on `GroupQuery`. `group_dense` validates
integer keys, includes only observed keys, and retains first-seen order.
`group_by_sorted` avoids hashing when callers guarantee that equal keys are
adjacent, and does not sort its input. Use `GroupQuery::fold` for an
incremental per-key reducer without retaining members, or `collect` and
`Grouped` when aggregation needs each group's complete item slice. `scan`
emits the initial accumulator and then clones only the value required for each
owned output.

## Errors and inspection

Invalid window and chunk dimensions return `QueryError`. Iterator and callback
panics propagate. `trace` and `profile` are debug/instrumentation tools, not
calibrated benchmarks. Criterion benchmarks compare hot paths with
hand-written iterators; reports are calibration-only and intentionally have
no pass/fail assertion or absolute latency threshold.

## Scope decisions

- No SQL, persistence, reflection, or unrelated runtime dependencies.
- No dynamic field selection; selectors remain typed closures.
- Runtime dependencies remain standard-library-only.
- Workspace reuse is explicit: `JoinIndex`, `GroupWorkspace`, and
  `SortWorkspace` each retain their domain-specific storage.
