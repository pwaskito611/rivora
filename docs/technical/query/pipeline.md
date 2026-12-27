# Pipeline Modules

The pipeline extension is implemented as focused modules that add consuming
methods to `Query<T>` without introducing another pipeline type:

- `src/pipeline/stage.rs` supplies `pipe`, which invokes a
  `FnOnce(Query<T>) -> Query<U>`.
- `src/pipeline/fallible.rs` operates on `Query<Result<T, E>>`, allowing normal Rust errors to
  flow through the pipeline.
- `src/pipeline/validate.rs` evaluates each ordered rule and gathers all
  violations per item.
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

The modules do not add asynchronous, parallel, branch, tee, or dedicated
fallible-query abstractions. Per-item failures remain ordinary `Result` values.
Chunk size validation returns a typed `QueryError` rather than panicking; this
adds an exhaustive public enum variant and therefore requires downstream
exhaustive matches to handle `InvalidChunkSize`.

Equi-joins defer right-side indexing until the first pull. The complete right
input is indexed in order, then left items are consumed one at a time and
matching pairs are emitted in left/right input order. This avoids buffering
all joined output and allows downstream short-circuiting to stop left-side
consumption.
