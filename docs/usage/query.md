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

Joins defer work until the returned iterator is consumed, but materialize the
joined output at that point. Use them with finite inputs and consider the
result size before using a cross join.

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

## Inspection

`explain()` returns a lightweight `QueryExplanation` with the current mode and
number of pending sort criteria. `profile()` consumes the query and returns a
`Profile<T>` containing the result, duration, and item counts. The current
profile counts yielded final-pipeline items; it does not count raw source
traversals or report per-stage statistics.

