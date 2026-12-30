# AGENTS.md — Rivora contributor guide

Read this guide before using or changing Rivora APIs. The Rust source is
authoritative; use the relevant guide under `docs/` for behavior and rationale.

## Project facts

- Crate: `rivora`, Rust 2024, library-only.
- Runtime dependencies: none; use the standard library.
- Public API is centered on `rivora::Query<T>`.
- Run `cargo test`, `cargo clippy --all-targets -- -D warnings`, and
  `cargo doc --no-deps` after relevant changes.

## Query conventions

- `Query<T>` is a consuming fluent builder over owned iterators. Reassign or
  continue chaining the returned query; a query cannot be executed twice.
- Use `where_()` because `where` is a Rust keyword. Predicates and key
  selectors borrow items; projections and reducers consume their inputs.
- Keep operations typed and explicit. Hash lookups require `Eq + Hash`,
  ordering requires `Ord`, and membership/set operations take typed selectors.
- Preserve first-seen order for groups and set results. Preserve stable order
  for sorting and the documented left/right order for joins.
- Keep streaming operations lazy. If an operation needs materialization, defer
  it until the iterator is consumed when possible, and document the barrier.
- Invalid user input should produce a typed error rather than a panic.
- Do not add SQL, persistence, reflection, or dependencies unrelated to the
  in-memory query API without an explicit requirement.

## Performance-aware usage

- Choose operations for the data shape, not a fixed row-count threshold.
  Benchmark with representative item sizes, key cardinalities, and reuse
  patterns; Rivora is not guaranteed to beat hand-written standard-library
  code on every workload.
- `Sorted::with_strategy(SortStrategy::CachedKey)` is for stable, single-key
  `order_by` / `order_by_desc`. Secondary keys, custom comparators, and
  unstable sorting use `Direct`. Treat it as an opt-in measured choice, not an
  automatic speed guarantee. See
  [benchmark comparisons](benches/COMPARISON.md).
- For top-k, prefer `order_by(...).take(k)` over a full sort; use
  `Sorted::first()` when only the best item is needed.
- Use `group_dense` only for bounded `usize` keys, `group_by_sorted` only when
  equal keys are already adjacent, and workspace terminals when repeated
  aggregations can reuse capacity. Use `expected_groups` when cardinality is
  known.
- Use `inner_join_index` when the same right-side index is reused across
  queries. For a simple one-pass transform, ordinary iterators may be clearer;
  benchmark before changing code for speed alone.

## Efficient agent work

- Search for the relevant public method and read only its implementation,
  focused tests, and corresponding documentation. Prefer symbol searches and
  narrow file ranges over dumping large files into context.
- Keep task prompts and reports scoped: state the goal, relevant paths,
  constraints, and evidence needed. Refer to large inputs by path and inspect
  only the relevant functions instead of copying whole files into prompts.
- Avoid repeating searches, file reads, or successful checks without a code
  change or a specific unresolved question. Run the smallest relevant test
  command, then the required project checks when applicable.
- Handle small, continuous changes directly. Delegate only substantial,
  independent work, and request concise findings rather than duplicated
  repository summaries.

## Lookup and verification

1. Check the public API in `src/lib.rs`.
2. Read [Query usage](docs/usage/query.md) or
   [Query design](docs/technical/query/query-design.md) as relevant.
3. Add focused tests for changed behavior and run the checks above.
4. Keep rustdoc and the usage guide aligned with actual Rust signatures and
   semantics.

