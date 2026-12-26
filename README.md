# Rivora

Rivora is a Rust library for composing typed, in-memory query pipelines.

## Core Features

- Lazy filtering, projection, bounds, and iterator transformations.
- Hash-based inner, outer, semi, anti, and cross joins.
- Stable grouping, set operations, ordering, and grouped reductions.
- Short-circuit terminals, numeric aggregates, windows, and query profiling.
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

Query builders consume themselves as they are chained. Streaming operations
remain deferred until execution; grouping and joins are materialization
boundaries. Rust's type system makes key equality, ordering, ownership, and
empty aggregate behavior explicit. See the [Query guide](docs/usage/query.md)
for the full API and its Rust-specific semantics.

## Project Structure

```text
src/
└── lib.rs     Query pipeline, grouped results, and unit tests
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

Rivora is currently an early, evolving crate; public APIs may change before a
stable release.

## Documentation

- [Usage documentation](docs/usage/README.md)
- [Query API guide](docs/usage/query.md)
- [Technical documentation](docs/technical/README.md)
- [Query design](docs/technical/query/query-design.md)

