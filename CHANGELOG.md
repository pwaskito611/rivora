# Changelog

## 0.2.0

### Breaking changes and migration

| Before 0.2.0 | In 0.2.0 |
|---|---|
| `group_by(key)` immediately returned `Grouped<K, T>` | `group_by(key)` returns a deferred `GroupQuery`; call `.collect()` to materialize groups, or use `.count()`, `.sum(value_fn)`, or `.fold(initializer, reducer)` for an aggregate |
| `Sorted::sort_unstable()` consumed the sorted builder and returned a query | Use `.unstable()` on the `Sorted` builder to select unstable ordering, then consume it with `.execute()`, `.execute_lazy()`, `.take(k)`, or another supported operation |
| `Query::order_by_cached` / `Query::sort_by` aliases | Use `Query::order_by` |
| `Sorted::order_by`, `Sorted::order_by_cached`, `Sorted::sort_by`, and `Sorted::then_by_cached` aliases | Use `Sorted::then_by` |
| `Sorted::order_by_desc` alias | Use `Sorted::then_by_desc` |
| Exhaustive matches covered the existing `QueryError` variants | Handle `QueryError::GroupKeyOutOfRange { key, groups }` as well; `group_dense` returns this error for an out-of-range key |

### Added

- Deferred `GroupQuery` terminals for materializing groups, counting, summing
  selected values, folding per-key accumulators, and reusable workspace
  aggregation. Group results retain only observed keys in first-seen order.
- `expected_groups` and custom `BuildHasher` configuration for owned grouping
  terminals, plus custom hashers for reusable group workspaces.
- Stable-by-default ordering with `order_with` / `then_with` custom comparison
  criteria and an explicit `.unstable()` mode.
- Bounded O(k)-storage top-k selection and a linear-scan `Sorted::first()`.

- Added pipeline stages, fallible result handling, validation, tracing, lazy
  chunking, chaining, and sink support.
- Added `QueryError::InvalidChunkSize`. `QueryError` is an exhaustive public
  enum, so downstream exhaustive matches must handle this new variant.
- Set the minimum supported Rust version to 1.88, which stabilizes the
  let-chain syntax used by the join implementation.
- Removed the misleading `Profile::source_elements` field. Use
  `Profile::traversed_elements` for the final pipeline's output count and
  `Trace` for per-stage item statistics.

## Unreleased
