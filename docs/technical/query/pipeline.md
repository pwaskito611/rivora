# Pipeline Modules

The pipeline extension is implemented as focused modules that add consuming
methods to `Query<I: Iterator>` without introducing another pipeline type:

- `src/pipeline/stage.rs` supplies `pipe`, which invokes a
  `FnOnce(Query<I>) -> R`, preserving concrete iterator types through a stage.
- `src/pipeline/fallible.rs` operates on an iterator of `Result<T, E>`, allowing normal Rust errors to
  flow through the pipeline.
- `src/pipeline/validate.rs` stores ordered rules using static dispatch, with
  full-reporting and fail-fast modes.
- `src/pipeline/observe.rs` adds lazy trace points backed by shared
  `Rc<RefCell<_>>` statistics.
- `src/pipeline/flow.rs` provides lazy chunking and source chaining.
- `src/pipeline/sink.rs` isolates terminal writes and finish behavior.

These areas are implementation details: `src/lib.rs` declares `pipeline` and
`query` as private modules, and `src/pipeline/mod.rs` re-exports its public
extension types. `src/lib.rs` re-exports those types and `Query` at the crate
root. Consumers therefore use `rivora::Query`, `rivora::Trace`,
`rivora::Validator`, and the other public types rather than addressing
`rivora::pipeline::...` or `rivora::query::...` paths.

`Sorted::pipe` is a lazy boundary: it invokes `FnOnce` with a
`Query<SortedIter<I, C>>` and does not sort before the stage result is
consumed. The reusable stage may be any function with that exact source stage
shape. It cannot call `Sorted::then_by` after the boundary; callers must add
secondary sort criteria to `Sorted` before `pipe`.

The modules do not add asynchronous, parallel, branch, tee, or dedicated
fallible-query abstractions. Per-item failures remain ordinary `Result` values.
Chunk size validation returns a typed `QueryError` rather than panicking; this
adds an exhaustive public enum variant and therefore requires downstream
exhaustive matches to handle `InvalidChunkSize`. Dense grouping likewise
reports out-of-range keys with `GroupKeyOutOfRange`.

Equi-joins defer right-side indexing until the first pull. The complete right
input is indexed in order, then left items are consumed one at a time and
matching pairs are emitted in left/right input order. This avoids buffering
all joined output and allows downstream short-circuiting to stop left-side
consumption.

`JoinIndex` is reusable and exposes allocation-free borrowed probes.
`GroupWorkspace` and `SortWorkspace` similarly let callers retain hash,
accumulator, and keyed-sort capacity across executions. Workspace reuse is
explicit; ordinary query operations remain consuming.
