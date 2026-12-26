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

## Lookup and verification

1. Check the public API in `src/lib.rs`.
2. Read [Query usage](docs/usage/query.md) or
   [Query design](docs/technical/query/query-design.md) as relevant.
3. Add focused tests for changed behavior and run the checks above.
4. Keep rustdoc and the usage guide aligned with actual Rust signatures and
   semantics.

