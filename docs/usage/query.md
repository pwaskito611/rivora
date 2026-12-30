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
| Group and aggregate | Deferred `group_by` → `GroupQuery::{collect, count, sum, fold}`, `expected_groups`, `with_hasher`, workspace terminals; `group_dense`, `group_by_sorted` |
| Order | `order_by`, `order_by_desc`, `order_with`, `then_by`, `then_by_desc`, `then_with`, `Sorted::with_strategy`, `SortStrategy::{Direct, CachedKey}`, `.unstable()` |
| Set operations | `union`, `union_all`, `intersect`, `except` |
| Pair and batch | `zip`, `zip_with`, `window`, `Query::slice_windows`, `Query::slice_chunks` |
| Terminal results | `exists`, `first`, `last`, `count`, `sum`, `mean`, `average`, `min`, `max`, `min_by`, `max_by`, `partition` |

Core public types include `Query<I>` (the consuming builder over `Iterator`),
`GroupQuery<I, K, F, S>` (deferred grouping and terminal selection),
`Sorted<I, C>` (a sorted query with a typed comparator), `JoinIndex<K, T>`
(a reusable right-side index), `Group<K, T>`
and `Grouped<K, T>` (ordered group results), `Either<L, R>` (heterogeneous
union items), `QueryError` (invalid operation parameters),
`QueryExplanation` (a lightweight plan), and `Profile<T>` (a materialized
result with a final-output count and elapsed time).

`GroupWorkspace` and `SortWorkspace` retain capacity across executions.
`GroupQuery` supports `expected_groups(n)` for a reservation hint and
`with_hasher(builder)` for its owned-result terminals. Its
`count_with_workspace`, `sum_with_workspace`, and `fold_with_workspace`
terminals reuse a `GroupWorkspace` and return a borrowed, first-seen-ordered
slice; workspace-backed operations use the workspace's hasher.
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

No join strategy is exposed. A bucketed candidate was slower experimentally;
use `inner_join_index` when the indexed rows should be reused across probes.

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

`group_by(selector)` returns a deferred `GroupQuery`; it does not consume the
input until a terminal is called. The grouping terminals are:

- `collect()` materializes a `Grouped<K, T>` with each group's items in input
  order.
- `count()` returns ordered `(key, item_count)` pairs.
- `sum(value_fn)` returns ordered `(key, sum)` pairs. The selected value type
  implements `AddAssign`; values are projected from borrowed input items.
- `fold(initializer, reducer)` returns ordered `(key, accumulator)` pairs.
  `initializer` receives `&key` once for each observed key, and `reducer`
  receives `&mut accumulator` plus each owned item.

All these terminals preserve first-seen key order. `expected_groups(n)` supplies
a capacity hint, and `with_hasher(builder)` selects the `BuildHasher` for
owned-result terminals. For example:

```rust
use rivora::Query;

let counts = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_by(|item| item.0)
    .expected_groups(2)
    .count();
assert_eq!(counts, vec![("red", 2), ("blue", 1)]);

let totals = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_by(|item| item.0)
    .sum(|item| item.1);
assert_eq!(totals, vec![("red", 5), ("blue", 4)]);

let folded = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_by(|item| item.0)
    .fold(|_key| 0, |total, item| *total += item.1);
assert_eq!(folded, vec![("red", 5), ("blue", 4)]);
```

For custom hash builders or repeated aggregations, configure the owned
terminal's hasher or reuse a workspace:

```rust
use rivora::{GroupWorkspace, Query};
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;

type CustomBuildHasher = BuildHasherDefault<DefaultHasher>;

let counts = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_by(|item| item.0)
    .with_hasher(CustomBuildHasher::default())
    .count();
assert_eq!(counts, vec![("red", 2), ("blue", 1)]);

let mut workspace = GroupWorkspace::<&str, usize, CustomBuildHasher>::with_hasher(
    CustomBuildHasher::default(),
);
let borrowed = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_by(|item| item.0)
    .count_with_workspace(&mut workspace);
assert_eq!(borrowed, &[("red", 2), ("blue", 1)]);
```

`Grouped` provides:

- `having(predicate)`, where the callback receives `(&key, &[items])`.
- `map_values(projection)` / `project(projection)` to produce ordered
  `(key, value)` pairs.
- `fold_groups(initial, reducer)` / `reduce(...)` for per-group reductions.

`group_by_sorted` accepts input already sorted by the selected key and groups
adjacent equal keys without a hash table. It returns `Vec<(K, Vec<T>)>` in
adjacent/first-seen order; it does not sort the input itself.

Grouping has no separate strategy selector. The existing `group_dense`,
`group_by_sorted`, and grouping workspace APIs cover specialized dense,
adjacent-key, and reusable-result cases; measured grouping results are not
consistently faster across workloads, so no new grouping strategy is exposed.

The former `count_by` and `sum_by` terminals migrate to
`group_by(selector).count()` and `group_by(selector).sum(value_selector)`.
Use `group_by(selector).fold(initializer, reducer)` for an in-place per-key
accumulator; it updates each accumulator by mutable reference and does not
retain group members. For an aggregation that needs every item in a group,
call `.collect()` to obtain `Grouped`, then use `Grouped::map_values` (or
`project`) with a callback over each group's item slice. The former
`aggregate_by` therefore maps to `.collect().map_values(...)`. The removed
`aggregate_by_fold` reducer took and returned an accumulator by value; migrate
to `GroupQuery::fold` with a reducer of type `FnMut(&mut A, T)`. If one initial
value is reused for every key, clone it in the initializer (`|_| initial.clone()`),
which retains the `Clone` requirement. The former `group_fold` and
`group_fold_with` map to `GroupQuery::fold`. For
`group_fold_with_workspace`, use
`group_by(key).fold_with_workspace(&mut workspace, initializer, reducer)`;
the initializer now receives `&key`, so a former `|| initial` becomes
`|_| initial`. This terminal returns a borrowed result slice.

For integer keys known to be in `0..groups`, `group_dense(groups, selector)`
returns `Result<Grouped<usize, T>, QueryError>`. It returns an error if a
selector produces an out-of-range key. The result contains only keys observed
in the input, ordered by first occurrence; it does not create empty groups for
unobserved integer keys.

```rust
use rivora::Query;

let groups = Query::from(vec![(2usize, "c"), (0, "a"), (2, "d")])
    .group_dense(4, |item| item.0)
    .unwrap();
assert_eq!(
    groups.groups.iter().map(|group| group.key).collect::<Vec<_>>(),
    vec![2, 0],
);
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
`Sorted<I, C>` type. Adjacent `then_by(selector)` /
`then_by_desc(selector)` calls add stable secondary keys. Each key is computed
once per item and all criteria are compared by one typed comparator in one
stable sort. `order_with(compare)` starts an ordering from a comparator over
item references; `then_with(compare)` adds a comparator criterion after
previous criteria. Every ordering is stable by default, preserving input order
for equal comparisons. Call `.unstable()` on a `Sorted` value to choose an
unstable sort when equal-item order does not matter.

Use `Sorted::with_strategy(SortStrategy::CachedKey)` for a stable std
cached-key sort fast path on a simple single-key `order_by` or `order_by_desc`.
`SortStrategy::Direct` selects the direct comparator path. Other sorter shapes,
including secondary keys and custom comparators, and unstable mode fall back
to `Direct`. For an eligible stable sort, the key selector is invoked once per
item, including a singleton.

```rust
use rivora::{Query, SortStrategy};

let result = Query::from(vec![(2, "b"), (1, "z"), (1, "a")])
    .order_with(|left, right| left.0.cmp(&right.0))
    .then_with(|left, right| left.1.cmp(right.1))
    .execute();
assert_eq!(result, vec![(1, "a"), (1, "z"), (2, "b")]);

let unstable = Query::from(vec![3, 1, 2])
    .order_by(|value| *value)
    .unstable()
    .execute();
assert_eq!(unstable, vec![1, 2, 3]);

let cached = Query::from(vec![3, 1, 2])
    .order_by(|value| *value)
    .with_strategy(SortStrategy::CachedKey)
    .execute();
assert_eq!(cached, vec![1, 2, 3]);
```

Ordering is deferred until consumption and normally materializes the sequence.
`order_by(...).take(k)` uses a bounded selection heap retaining at most `k`
items, then sorts the selected prefix: for `k > 0`, expected O(n log k + k log k)
time and O(k) retained selection storage. `Sorted::first()` scans the input once,
retaining only the current best item and its key (O(n) comparisons, O(1)
retained item storage); it does not fully sort the input.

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
  query. `count` returns the number of results. `first()` on an ordinary
  `Query` reads only the first source item; on `Sorted`, it finds the minimum
  according to the ordering in a linear scan instead of sorting.
- `GroupQuery` is a separate deferred grouping builder. Its `count`,
  `sum(value_fn)`, `fold(initializer, reducer)`, and `collect` methods are
  grouping terminals, not ordinary `Query` terminals.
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
| `order_by` / `then_by` / `order_with` / `then_with` | Collects `(item, cached keys)` and sorts once; stable by default, O(n log n) comparisons and O(n) materialization |
| `order_by(...).take(k)` | Bounded top-k selection and prefix sort; expected O(n log k + k log k) time, O(k) retained selection storage |
| `Sorted::first()` | Linear scan for the best item; O(n) comparisons and O(1) retained item storage |
| Equi-join | Builds a flat right-side hash index; streams left and matching output; O(L + R + matches), O(R) index |
| `inner_join_index` | Reuses a caller-built flat index and yields borrowed matches; O(L + matches), no per-probe heap allocation |
| Cross join | Buffers right rows, streams L×R results; O(R) buffering, output-sized only if caller collects |
| Full/right join | Materializes the indexed side and match tracking; emits results lazily |
| `group_by` | Returns a deferred `GroupQuery`; terminal calls consume input |
| `GroupQuery::{count, sum, fold}` | One pass; O(unique keys) lookup/result storage |
| `GroupQuery::collect` | Materializes ordered groups and all group members |
| `group_dense` | Immediately groups observed in-range keys; returns `Result`, first-seen order |
| `group_by_sorted` | Immediately groups adjacent equal keys; input must already be key-sorted |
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
`order_by(...).take(3)` performs bounded top-k selection, while
`take(3).order_by(...)` sorts only the first three items. If an operation is an
early-exit terminal such as ordinary `Query::first()` or `exists`, it can stop
pulling a lazy source once its answer is known. In contrast,
`Sorted::first()` must scan the complete input to identify the best item, but
does so without materializing or sorting it.

## Type and Error Constraints

- Hash-based keys for joins, membership, grouping, and set operations require
  `Eq + Hash`; ordering keys require `Ord`.
- Some joins clone matched items to produce every pair; consult the compiler
  errors for the exact bounds of the selected join method.
- Sources and closures need not be `'static`; `.boxed()` is the explicit
  exception.
- Invalid `window` and `chunk` dimensions return `QueryError`; they do not
  panic. `QueryError` is an exhaustive public enum, so downstream exhaustive
  matches must handle `InvalidWindowSize`, `InvalidChunkSize`, and
  `GroupKeyOutOfRange`.

