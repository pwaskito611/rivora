# Query

`rivora::Query` composes typed operations over an owned iterator. It is a
separate library module; it does not add query methods to collection types.
Query is a consuming builder: each stage takes ownership and returns the next
stage.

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
| Construct and execute | `Query::from`, `execute`, `execute_lazy`, `explain`, `profile` |
| Filter and project | `where_`, `filter`, `select`, `project`, `pluck`, `filter_map`, `flat_map` |
| Match keys and ranges | `where_in`, `where_not_in`, `where_in_values`, `where_not_in_values`, `bounds`, `where_between` |
| Bound and inspect items | `take`, `limit`, `drop`, `offset`, `take_while`, `skip_while`, `distinct`, `distinct_by`, `tap` |
| Join sources | `inner_join` (`join` alias), `left_join`, `right_join`, `full_join`, `semi_join`, `anti_join`, `cross_join`; `inner_join_with`, outer-join `_with` variants, and `cross_join_with` accept a combiner |
| Group and aggregate | `group_by`, `group_fold`, `aggregate_by`, `count_by`, `sum_by`, `aggregate`, `fold`, `fold_while`, `scan` |
| Order | `order_by`, `order_by_desc`, `then_by`, `then_by_desc`, `sort_by` |
| Set operations | `union`, `union_all`, `intersect`, `except` |
| Pair and batch | `zip`, `zip_with`, `window` |
| Terminal results | `exists`, `first`, `last`, `count`, `sum`, `mean`, `average`, `min`, `max`, `min_by`, `max_by`, `partition` |

Core public types include `Query<T>` (the consuming builder), `Group<K, T>`
and `Grouped<K, T>` (ordered group results), `Either<L, R>` (heterogeneous
union items), `QueryError` (invalid operation parameters),
`QueryExplanation` (a lightweight plan), and `Profile<T>` (a materialized
result with a final-output count and elapsed time).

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
  distinct value or hashable key.
- `take`, `limit`, `drop`, and `offset` control item bounds. `take_while` and
  `skip_while` apply predicate bounds.

Filtering and projection are lazy and can short-circuit. Predicates and key
selectors receive references; projection callbacks receive owned values.
Closures stored in the pipeline must be `'static`, and query sources must be
owned iterator types.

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
pairs are yielded as needed. Outer and cross joins may materialize their
outputs. Use joins with finite inputs and consider the result size before using
a cross join.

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

`group_fold(key_selector, initial, reducer)` performs a one-pass reduction
without keeping group members. `aggregate_by(key_selector, aggregate)` passes
each complete group to its aggregation callback. `count_by` and `sum_by`
provide grouped counts and sums. These APIs return `Vec<(K, V)>` to preserve
first-seen key ordering rather than returning a hash map.

Use `group_fold` when only a per-key accumulator is needed; it does not keep
all group members:

```rust
use rivora::Query;

let totals = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
    .group_fold(|item| item.0, 0, |total, item| total + item.1);

assert_eq!(totals, vec![("red", 5), ("blue", 4)]);
```

Other accumulation methods:

- `aggregate(initial, reducer)` / `fold(...)` reduce to one value.
- `fold_while(initial, continue, reducer)` stops before the first rejected
  item.
- `scan(initial, reducer)` emits the initial accumulator, then one accumulated
  value per source item.
- `partition(predicate)` returns `(matching, non_matching)` vectors.
- `tap(effect)` runs an effect for each item without changing it.

## Ordering and Set Operations

`order_by(selector)` and `order_by_desc(selector)` sort by a primary key.
Adjacent `then_by(selector)` / `then_by_desc(selector)` calls add stable
secondary keys. Keys are computed once per item per criterion. Sorting is
deferred until consumption and materializes the sequence; a following query
stage observes the sorted order.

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
- `execute()` collects to `Vec<T>`. `execute_lazy()` returns a boxed iterator
  that can be consumed directly.

Queries are single-use because they own their source iterator. Iterator and
callback errors or panics are not swallowed.

`window(size, step)` returns an error immediately if either value is zero. Its
output iterator is deferred, but the complete input is collected on its first
pull to build windows. Unlike `window`, the pipeline extension `chunk(size)`
produces bounded batches as they are requested and retains a final partial
batch.

## Inspection

`explain()` returns a lightweight `QueryExplanation` with the current mode and
number of pending sort criteria. `profile()` consumes the query and returns a
`Profile<T>` containing the result, duration, and `traversed_elements` count.
That count is the number of items yielded by the final pipeline; it does not
count raw source reads or report per-stage statistics. Use `trace` from the
Pipeline guide to add named observation points and count items at individual
stages.

## Execution and Materialization

Most filtering and mapping operations compose lazy iterators. The following
operations are important boundaries:

| Operation | Behavior when consumed |
|---|---|
| `order_by` / `then_by` | Collects and stably sorts the current input before yielding sorted items |
| Equi-join | Builds an index of the complete right input; streams left items and yields matching pairs |
| Outer or cross join | May materialize joined output |
| `group_by` | Immediately consumes the query and returns ordered `Grouped<K, T>` |
| `window` | Collects the complete source on the first output pull |
| `partition`, grouped reductions, terminals | Consume the input to produce their result |

Sort criteria are flushed before a following non-sort operation. Thus
`order_by(...).take(3)` sorts before taking, while `take(3).order_by(...)`
sorts only the first three items. If an operation is an early-exit terminal
such as `first` or `exists`, it can stop pulling a lazy source once its answer
is known.

## Type and Error Constraints

- Hash-based keys for joins, membership, grouping, and set operations require
  `Eq + Hash`; ordering keys require `Ord`.
- Some joins clone matched items to produce every pair; consult the compiler
  errors for the exact bounds of the selected join method.
- Sources and stored callbacks must satisfy the API's `'static` bounds.
- Invalid `window` and `chunk` dimensions return `QueryError`; they do not
  panic. `QueryError` is an exhaustive public enum, so downstream exhaustive
  matches must handle both variants.

