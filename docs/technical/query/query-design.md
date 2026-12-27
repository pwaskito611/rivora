# Query Module Design

`Query<T>` is an owned, consuming pipeline over boxed Rust iterators. The
current item type is represented by `T`; projection changes it to `U` at
compile time. The query module has no dependency on a collection framework.

## Positioning and Design Goals

Rivora is an abstraction layer around the mechanics of composing in-memory
query operations. Callers describe a pipeline through explicit, typed stages
instead of managing the internal iterator composition themselves. This keeps
ordinary data-processing code focused on intent, reduces cognitive load, and
helps both human developers and AI agents read, extend, and maintain a
pipeline.

The abstraction is deliberately not opaque: ownership, callback inputs,
ordering, materialization boundaries, key constraints, and typed errors are
documented as part of the API. Internal implementation may be reorganized
without requiring callers to depend on private module paths.

## Implementation Layout

The public library entry point is `src/lib.rs`. It declares the private
`query` and `pipeline` modules and re-exports their public types from the crate
root. The core query implementation is split across `src/query/`:

- `core.rs` defines `Query<T>` and the public core types.
- `filtering.rs`, `limiting.rs`, and `sorting.rs` implement streaming
  filtering, bounds, and ordering.
- `joining.rs`, `grouping.rs`, `aggregation.rs`, `set_ops.rs`, `pairing.rs`,
  and `terminal.rs` implement the corresponding focused operation domains.
- `mod.rs` re-exports the core types within the private query module.

Consumers do not need to and cannot rely on `rivora::query::...` module paths:
the public types are available directly from `rivora`, for example
`rivora::Query` and `rivora::QueryError`. Pipeline extensions follow the same
layout and re-export pattern in `src/pipeline/` and `src/lib.rs`.

## Execution and Ownership

Streaming operations compose iterators and defer callbacks until consumption.
The builder is consumed by each operation, and the source cannot be replayed.
This avoids requiring `Clone` for every pipeline item and makes single-use
sources such as generators natural inputs.

Materialization boundaries are explicit:

- Sorting defers collecting and ordering items until its iterator is consumed.
- Equi-joins defer execution, index the complete right side, and stream the
  left side; outer and cross joins may buffer their output.
- Grouping executes immediately and returns the separate `Grouped<K, T>`
  result type.
- Windows collect the input when their output iterator is consumed.
- Grouped reductions and aggregate terminals consume the source.

Callback execution follows pipeline order. Pending sort criteria are flushed
before subsequent non-ordering stages so `order_by(...).take(n)` sorts before
limiting, while `take(n).order_by(...)` sorts only the limited values.
Iterator and callback panics propagate; they are not converted into
success-shaped results.

## Typed Operations

The type system makes key and result constraints explicit:

- Join, grouping, membership, and set keys use `Eq + Hash`.
- Sort keys use `Ord`.
- Heterogeneous unions are represented by `Either<T, U>`.
- Optional join sides and empty-value terminals use `Option`.
- Invalid window dimensions return `QueryError`.

These constraints avoid reflection, implicit coercion, and runtime validation
of arbitrary key types. Grouped and grouped-reduction outputs use ordered
vectors of `(key, value)` pairs rather than hash maps so first-seen order is
stable.

## Inspection

`explain()` currently reports the lazy mode and the number of pending sort
criteria. `profile()` includes its materialized result and elapsed duration;
`Profile::traversed_elements` counts items yielded by the final pipeline, not
raw source reads. Per-stage counts and elapsed time are available through
`Trace`.

## Scope Decisions

- No SQL, database, ORM, persistence, or collection-specific query methods.
- No custom equality callback for set operations; Rust key types use
  `Eq + Hash`.
- No dynamic field selection; projection uses explicitly typed closures.
- Standard library only.

