# Query

`rivora::Query<I>` composes typed operations over any `Iterator`, including
borrowed iterators. It is a consuming builder: each stage takes ownership and
returns the next statically-dispatched iterator pipeline. `.boxed()` is an
optional type-erasure boundary, not part of ordinary operator composition.

```rust
use rivora::Query;

let values = Query::from(vec![1, 2, 3, 4])
    .where_(|value| value % 2 == 0)
    .select(|value| value * 10)
    .execute();

assert_eq!(values, vec![20, 40]);
```

## API at a Glance

| Category | Operations |
|---|---|
| Construct and execute | `Query::from`, `execute`, `execute_into`, `execute_lazy`, `boxed`, `explain`, `profile` |
| Filter and project | `where_`, `filter`, `select`, `project`, `pluck`, `filter_map`, `flat_map` |
| Match keys and ranges | `where_in`, `where_not_in`, `where_in_values`, `where_not_in_values`, `bounds`, `where_between` |
| Bound and inspect items | `take`, `limit`, `drop`, `offset`, `take_while`, `skip_while`, `distinct`, `distinct_by`, `tap` |
| Join sources | `JoinIndex`, `inner_join` (`join` alias), `inner_join_index`, `left_join`, `right_join`, `full_join`, `semi_join`, `anti_join`, `cross_join`; `_with` variants accept a combiner |
| Group and aggregate | `group_by`, `group_by_sorted`, `group_fold`, `aggregate_by`, `aggregate_by_fold`, `count_by`, `sum_by`, `aggregate`, `fold`, `fold_while`, `scan` |
| Order | `order_by`, `order_by_desc`, `then_by`, `then_by_desc`, `sort_by`, `sort_unstable` |
| Set operations | `union`, `union_all`, `intersect`, `except` |
| Pair and batch | `zip`, `zip_with`, `window`, `Query::slice_windows`, `Query::slice_chunks` |
| Terminal results | `exists`, `first`, `last`, `count`, `sum`, `mean`, `average`, `min`, `max`, `min_by`, `max_by`, `partition` |

Core public types include `Query<I>` (the consuming builder over `Iterator`),
`Sorted<I, C>` (a sorted query with a typed comparator), `JoinIndex<K, T>`
(a reusable right-side index), `Group<K, T>`
and `Grouped<K, T>` (ordered group results), `Either<L, R>` (heterogeneous
union items), `QueryError` (invalid operation parameters),
`QueryExplanation` (a lightweight plan), and `Profile<T>` (a materialized
result with a final-output count and elapsed time).

`GroupWorkspace` and `SortWorkspace` retain capacity across executions.
`group_fold_with_workspace` writes into reusable keyed accumulation storage;
`Sorted::execute_with_workspace` reuses cached-key storage and appends sorted
items into a caller-owned vector. `JoinIndex::clear` and `reserve` support
rebuilding a reusable index. `JoinIndex::with_hasher` and
`GroupWorkspace::with_hasher` accept custom `BuildHasher` implementations.

The [Pipeline guide](pipeline.md) covers reusable `pipe` stages, fallible
`Result` processing, validation, tracing, lazy chunks, chaining, and sinks.

## Filtering and Projection

- `where_(predicate)` and `filter(predicate)` keep matching items. `where_` is
  used because `where` is a Rust keyword.
- `where_in(values, selector)` and `where_not_in(values, selector)` use
  `Eq + Hash` keys. Use `where_in_values(values)` or
  `where_not_in_values(values)` for identity-key membership.
- `bounds(min, max, selector)` and `where_between(...)` keep keys in the
  inclusive range.
- `select(projection)`, `project(projection)`, and `pluck(selector)` transform
  items to any output type.
- `distinct()` and `distinct_by(selector)` preserve the first item for each
  distinct value or hashable key. `distinct()` requires `Clone + Eq + Hash`
  for the query item; for a borrowed source, it clones the reference rather
  than the referenced record.
- `take`, `limit`, `drop`, and `offset` control item bounds. `take_while` and
  `skip_while` apply predicate bounds.

Filtering and projection are lazy and can short-circuit. Predicates and key
selectors receive references; projection callbacks receive owned values.
Sources, items, and closures may borrow data; no `'static` bound is imposed
unless the caller explicitly boxes a pipeline.

For example, membership can be combined with a range and projection without
collecting an intermediate result:

```rust
use rivora::Query;

let labels = Query::from(vec![("Ada", 18), ("Bo", 12), ("Cy", 25)])
    .where_in(vec![18, 25], |person| person.1)
    .where_between(18, 21, |person| person.1)
    .select(|(name, age)| format!("{name}: {age}"))
    .execute();

assert_eq!(labels, vec!["Ada: 18".to_owned()]);
```

## Joins

Equi-joins use `Eq + Hash` keys. Duplicate keys produce every matching pair in
stable input order.

- `inner_join(other, left_key, right_key)` and its alias `join(...)` return
  `(left, right)` pairs. `inner_join_with(...)` accepts a combiner.
- `left_join(...)` returns `(left, Option<right>)`.
- `right_join(...)` returns `(Option<left>, right)`.
- `full_join(...)` returns `(Option<left>, Option<right>)`.
- The outer join methods have `_with` variants that accept a combiner.
- `semi_join(...)` keeps left items with a matching right key;
  `anti_join(...)` keeps left items without one.
- `cross_join(other)` returns the cartesian product;
  `cross_join_with(other, combine)` accepts a combiner.

Joins defer work until the returned iterator is consumed. The right side of an
equi-join is indexed in full, while the left side is streamed and matching
pairs are yielded as needed. `inner_join_index` accepts a reusable
`JoinIndex<K, R>` and returns references to indexed rows. Probes allocate
nothing; `write_matches` does not allocate when the supplied output vector has
enough capacity. The index stores rows in one flat node vector rather than one
vector per key. Owned join APIs keep their owned outputs and may require
`Clone`; passing borrowed iterators makes these clones cheap references, so
non-`Clone` records can be joined through borrowed iterators.
Cross join buffers its right side and streams output. Full join buffers the
right rows and match state but streams joined output.

An equi-join returns every matching pair. Duplicate keys therefore produce a
cartesian product for that key, with left input order first and right input
order within each left item:

```rust
use rivora::Query;

let result = Query::from(vec![("tea", 2), ("tea", 3), ("cake", 1)])
    .inner_join(
        vec![("tea", "hot"), ("tea", "iced")],
        |order| order.0,
        |drink| drink.0,
    )
    .select(|((_, quantity), (_, style))| (quantity, style))
    .execute();

assert_eq!(result, vec![(2, "hot"), (2, "iced"), (3, "hot"), (3, "iced")]);
```

## Grouping and Aggregation

`group_by(selector)` materializes the input and returns `Grouped<K, T>`.
Groups retain the first-seen key order and store their items in input order.
`Grouped` provides:

- `having(predicate)`, where the callback receives `(&key, &[items])`.
- `map_values(projection)` / `project(projection)` to produce ordered
  `(key, value)` pairs.
- `fold_groups(initial, reducer)` / `reduce(...)` for per-group reductions.

`group_fold(key_selector, initializer, reducer)` performs a one-pass reduction
without keeping group members. The initializer creates an accumulator for
each new key, and the reducer updates it in place, so accumulators need not
implement `Clone`. `group_fold_with` is an alias. `aggregate_by_fold` provides
an aggregation-oriented API with a by-value reducer.
`aggregate_by(key_selector, aggregate)` passes each complete group to its
aggregation callback and therefore retains group members. `group_by_sorted`
accepts already sorted input and groups adjacent equal keys without a hash
table. `count_by` and `sum_by`
provide grouped counts and sums. These APIs return `Vec<(K, V)>` to preserve
first-seen key ordering rather than returning a hash map.

Use `group_fold` when only a per-key accumulator is needed; it does not keep
all group members:

```rust
use rivora::Query;

let totals = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_fold(|item| item.0, |_| 0, |total, item| *total += item.1);

assert_eq!(totals, vec![("red", 5), ("blue", 4)]);
```

Other accumulation methods:

- `aggregate(initial, reducer)` / `fold(...)` reduce to one value.
- `fold_while(initial, continue, reducer)` stops before the first rejected
  item.
- `scan(initial, reducer)` emits the initial accumulator, then one accumulated
  value per source item, cloning the accumulator once per emitted value.
  `scan_in_place(initial, reducer)` updates the accumulator by mutable
  reference and likewise clones once per output.
- `partition(predicate)` returns `(matching, non_matching)` vectors.
- `tap(effect)` runs an effect for each item without changing it.

## Ordering and Set Operations

`order_by(selector)` and `order_by_desc(selector)` return the separate
`Sorted<I, C>` type. Adjacent `then_by(selector)` / `then_by_desc(selector)`
calls add stable secondary keys. Each key is computed once per item and all
criteria are compared by one typed comparator in one stable sort. Sorting is
deferred until consumption and materializes the sequence. `sort_unstable()`
opts out of stability. `order_by(...).take(k)` uses selection plus a stable
sort of the selected prefix instead of sorting the entire input; `first()`
uses the same top-1 path.

Set operations accept selectors for the left and right item types:

- `union(other, left_key, right_key)` removes duplicate keys and returns
  `Either<T, U>` values so both Rust item types remain representable.
- `intersect(...)` and `except(...)` return matching or non-matching unique
  left items.
- `union_all(other)` concatenates both inputs without deduplicating, also as
  `Either<T, U>`.

`intersect` and `except` materialize the right-side key set when consumed.
Set comparisons use Rust's `Eq + Hash` semantics; custom equality callbacks
are not supported.

`union` returns `Either<T, U>` because the left and right item types may
differ. `union_all` also returns `Either<T, U>`, but keeps all values and
concatenates the right input after the left input. `intersect` and `except`
return unique left-side items in their original order.

## Transforms and Terminals

- `zip(other)` / `zip_with(other, combine)` stop when either input ends.
- `flat_map(mapper)` flattens mapped iterables.
- `filter_map(mapper)` retains only `Some` results.
- `window(size, step)` produces full-size windows. Both values must be
  positive; invalid sizes return `QueryError::InvalidWindowSize`.
- `exists`, `first`, and `last` return `bool` / `Option<T>` and consume the
  query. `count` returns the number of results.
- `sum` returns `Option<T>` for `T: Copy + Add + Default`; an empty query
  returns `None`. `mean` / `average` return `Option<f64>`.
- `min`, `max`, `min_by`, and `max_by` return `Option<T>`.
- `execute()` collects to `Vec<T>` using the source size hint.
  `execute_into(&mut Vec<T>)` appends to a caller-owned buffer. `execute_lazy()`
  returns the concrete iterator type. `.boxed()` explicitly returns a boxed
  iterator and requires a `'static` source and item.

Queries are single-use because they own their source iterator. Iterator and
callback errors or panics are not swallowed.

`window(size, step)` returns an error immediately if either value is zero. Its
output iterator is deferred, but the complete input is collected on its first
pull to build owned windows. `Query::slice_windows(slice, size, step)` and
`Query::slice_chunks(slice, size)` yield borrowed slices without copying.
Unlike `window`, the pipeline extension `chunk(size)` produces bounded batches
as they are requested and retains a final partial batch.

## Inspection

`explain()` returns a lightweight `QueryExplanation` with the current mode and
number of sort criteria. `profile()` is a debug/instrumentation helper, not a
calibrated benchmark. It consumes the query and returns a `Profile<T>`
containing the result, duration, and `traversed_elements` count.
That count is the number of items yielded by the final pipeline; it does not
count raw source reads or report per-stage statistics. Use `trace` from the
Pipeline guide to add named observation points and count items at individual
stages.

## Execution and Materialization

Most filtering and mapping operations compose lazy iterators. The following
operations are important boundaries:

| Operation | Behavior when consumed |
|---|---|
| `order_by` / `then_by` | Collects `(item, cached keys)` and stably sorts once; O(n log n) comparisons, O(n) materialization |
| `order_by(...).take(k)` / `first()` | Collects and selects top-k, then stably sorts the prefix; expected O(n + k log k), O(n) materialization |
| Equi-join | Builds a flat right-side hash index; streams left and matching output; O(L + R + matches), O(R) index |
| `inner_join_index` | Reuses a caller-built flat index and yields borrowed matches; O(L + matches), no per-probe heap allocation |
| Cross join | Buffers right rows, streams L×R results; O(R) buffering, output-sized only if caller collects |
| Full/right join | Materializes the indexed side and match tracking; emits results lazily |
| `group_by` | Immediately consumes the query and returns ordered `Grouped<K, T>` |
| `group_fold`, `aggregate_by_fold`, `count_by`, `sum_by` | One pass; O(unique keys) lookup/result storage |
| `window` | Collects the complete source and allocates copied windows on first output pull |
| Slice windows/chunks | Borrowed slice views; no per-window item copies |
| `partition`, terminals | Consume input; `partition` allocates result vectors |
| `filter` / `map` / `take` / `flat_map` | Lazy, no pipeline allocation; allocated output only when collected |
| `bounds` / `where_between` | Lazy predicate pass; O(n), no pipeline allocation |
| `where_in` / `where_not_in` | Lazy after first pull; materializes key set; expected O(n + m), O(m) keys |
| `take_while` / `skip_while` / `drop` / `offset` | Lazy; O(n) worst case, no pipeline allocation |
| `tap` / `trace` | Lazy observation; trace additionally updates shared debug counters |
| `zip` / `zip_with` / `filter_map` | Lazy; O(min(n, m)) for zip, no pipeline allocation |
| `distinct` / `distinct_by` | Lazy output plus O(unique keys) hash-set storage |
| `union` | Lazy left-first output plus O(unique keys) hash-set storage |
| `union_all` | Lazy concatenation; no pipeline allocation |
| `semi_join` / `anti_join` | Lazy left output after materializing right keys; expected O(L + R), O(unique right keys) |
| `intersect` / `except` | Materialize right-side key set; expected O(L + R), O(right and unique-left keys) |

Allocations refer to pipeline overhead; caller-owned sources and collected
outputs are excluded where appropriate. Filtering/mapping have an allocation
test that traverses `execute_lazy()` directly. Criterion benchmarks compare
the operations with hand-written iterator baselines and are calibration
reports, not absolute latency gates or pass/fail performance assertions.

Sorting is deferred until the sorted query is consumed. Thus
`order_by(...).take(3)` performs top-k selection, while
`take(3).order_by(...)` sorts only the first three items. If an operation is an
early-exit terminal such as `first` or `exists`, it can stop pulling a lazy
source once its answer is known.

## Type and Error Constraints

- Hash-based keys for joins, membership, grouping, and set operations require
  `Eq + Hash`; ordering keys require `Ord`.
- Some joins clone matched items to produce every pair; consult the compiler
  errors for the exact bounds of the selected join method.
- Sources and closures need not be `'static`; `.boxed()` is the explicit
  exception.
- Invalid `window` and `chunk` dimensions return `QueryError`; they do not
  panic. `QueryError` is an exhaustive public enum, so downstream exhaustive
  matches must handle both variants.

