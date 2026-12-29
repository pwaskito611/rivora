# Rivora

Rivora is a Rust library for composing typed, in-memory query pipelines.

## Positioning

Rivora is an abstraction layer that encapsulates query-processing complexity
behind an explicit, approachable API. Its pipeline-oriented design lets
developers compose processing stages without needing to understand every
implementation detail. This reduces cognitive load, helps readers understand
code sooner, and makes software easier for both people and AI agents to read,
extend, and maintain. Important behavior—such as ownership, ordering,
materialization, and errors—remains explicit in the API and documentation.

## Core Features

- Lazy filtering, projection, bounds, and iterator transformations.
- Hash-based inner, outer, semi, anti, and cross joins.
- Deferred grouping, stable set operations and ordering, and grouped reductions.
- Short-circuit terminals, numeric aggregates, windows, and query profiling.
- Reusable `pipe` stages, fallible pipelines and typed `QueryError` handling,
  validation, per-stage `trace` points, lazy `chunk` batches, chaining, and
  sinks.
- Standard-library only; no runtime dependencies.

## Example

```rust
use rivora::Query;

#[derive(Debug)]
struct Order {
    id: u64,
    customer_id: u64,
    total: f64,
}

#[derive(Debug)]
struct Customer {
    id: u64,
    name: &'static str,
}

let orders = vec![
    Order { id: 1, customer_id: 10, total: 80.0 },
    Order { id: 2, customer_id: 11, total: 150.0 },
];
let customers = vec![
    Customer { id: 10, name: "Ari" },
    Customer { id: 11, name: "Bea" },
];

let report = Query::from(orders)
    .inner_join(customers, |order| order.customer_id, |customer| customer.id)
    .where_(|(order, _customer)| order.total >= 100.0)
    .select(|(order, customer)| (order.id, customer.name, order.total))
    .execute();

assert_eq!(report, vec![(2, "Bea", 150.0)]);
```

The same explicit stages can carry records from validation to an output sink.
Validation keeps invalid items and their violations separate; accepted items
continue through filtering and projection before being written:

```rust
use rivora::{Query, Validator};

struct Reading {
    id: u32,
    value: i32,
}

let validator = Validator::new()
    .rule(|reading: &Reading| {
        if reading.id > 0 { Ok(()) } else { Err("id must be positive") }
    })
    .rule(|reading: &Reading| {
        if reading.value >= 0 { Ok(()) } else { Err("value must not be negative") }
    });

let readings = vec![
    Reading { id: 1, value: 20 },
    Reading { id: 2, value: -1 },
    Reading { id: 3, value: 80 },
];
let (valid, rejected) = Query::from(readings)
    .validate(validator)
    .split_results();

let mut sink: Vec<(u32, i32)> = Vec::new();
let written = Query::from(valid)
    .where_(|reading| reading.value >= 50)
    .select(|reading| (reading.id, reading.value))
    .drain_into(&mut sink)
    .unwrap();

assert_eq!(written, 1);
assert_eq!(sink, vec![(3, 80)]);
assert_eq!(rejected.len(), 1);
assert_eq!(rejected[0].violations, vec!["value must not be negative"]);
```

Query builders consume themselves as they are chained. Streaming operations
remain deferred until execution. `group_by` also returns a deferred
`GroupQuery`: choose `collect`, `count`, `sum`, or `fold` to consume the source.
Grouping and equi-joins materialize indexes as needed; joins index the right
side while streaming the left. Ordering is stable by default, with
`.unstable()` available when stability is unnecessary. Rust's type system makes
key equality, ordering, ownership, and empty aggregate behavior explicit. See
the [Query guide](docs/usage/query.md) and
[Pipeline guide](docs/usage/pipeline.md) for the full API and its
Rust-specific semantics.

## Project Structure

```text
src/
├── lib.rs             Public facade and root re-exports
├── query/
│   ├── mod.rs          Query module exports
│   ├── core.rs         Query and public result types
│   ├── filtering.rs    Predicates and projection
│   ├── joining.rs      Join implementations
│   ├── grouping.rs     Grouping implementations
│   ├── aggregation.rs  Accumulation and reductions
│   ├── sorting.rs      Stable ordering
│   ├── set_ops.rs      Union, intersection, and difference
│   ├── limiting.rs     Bounds and inspection
│   ├── pairing.rs      Zip and window operations
│   ├── terminal.rs     Short-circuit and aggregate terminals
│   └── tests.rs        Query unit tests
└── pipeline/
    ├── mod.rs          Pipeline module exports
    ├── stage.rs        Reusable pipe stages
    ├── fallible.rs     Result pipeline operations
    ├── validate.rs     Validation rules and rejected values
    ├── observe.rs      Trace points and stage statistics
    ├── flow.rs         Chunks and source chaining
    └── sink.rs         Sink destinations
tests/
└── pop.rs     Pipeline integration tests
docs/
├── usage/     User-facing guides
└── technical/ Design and implementation notes
```

Rivora is a standalone Rust library and keeps query behavior out of collection
types.

## Development

Run the test suite, lint, and generate API documentation with:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo doc --no-deps
```

Rivora is at version 0.2.0; public APIs may continue to evolve before a
stable 1.0 release.

## Documentation

- [Usage documentation](docs/usage/README.md)
- [Query API guide](docs/usage/query.md)
- [Pipeline guide](docs/usage/pipeline.md)
- [Technical documentation](docs/technical/README.md)
- [Query design](docs/technical/query/query-design.md)

