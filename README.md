# Rivora

Rivora is a lean, typed pipeline library for shaping and moving in-memory data
in Rust, using a query vocabulary familiar from SQL, LINQ, and collection APIs.
Lazy where it can be, predictable in ordering, and free of runtime dependencies.
Pipelines you can verify at a glance.

> **AI agents and coding assistants:** Read [AGENTS.md](AGENTS.md) before
> exploring or changing this repository.

## Set up

See the [installation guide](docs/usage/installation.md) for a local path
dependency setup. This guide does not assume Rivora is available from a
package registry:

```toml
[dependencies]
rivora = { path = "../rivora" }
```

## Quick start

`Query` composes filtering and projection, and can join related iterators:

```rust
use rivora::Query;

let names = vec![(1, "Ada"), (2, "Bo")];
let report = Query::from(vec![(1, 12), (2, 7)])
    .inner_join(names, |row| row.0, |name| name.0)
    .where_(|(row, _)| row.1 >= 10)
    .select(|((id, score), (_, name))| (name, id, score))
    .execute();

assert_eq!(report, vec![("Ada", 1, 12)]);
```

Use the deferred `GroupQuery` returned by `group_by` for common summaries.
These terminals retain observed keys in first-seen order:

```rust
use rivora::Query;

let rows = vec![("red", 3), ("blue", 4), ("red", 2)];
let counts = Query::from(rows.clone())
    .group_by(|row| row.0)
    .count();
let sums = Query::from(rows.clone())
    .group_by(|row| row.0)
    .sum(|row| row.1);
let totals = Query::from(rows)
    .group_by(|row| row.0)
    .fold(|_key| 0, |total, row| *total += row.1);

assert_eq!(counts, vec![("red", 2), ("blue", 1)]);
assert_eq!(sums, vec![("red", 5), ("blue", 4)]);
assert_eq!(totals, vec![("red", 5), ("blue", 4)]);
```

Ordering can also select a bounded prefix:

```rust
use rivora::Query;

let highest = Query::from(vec![8, 2, 5, 1, 9])
    .order_by(|value| *value)
    .take(3)
    .execute();
assert_eq!(highest, vec![1, 2, 5]);
```

Pipelines can combine filtering, joins, flattening, grouping, and ranking:

```rust
use rivora::Query;

struct Item {
    qty: u64,
    price: u64,
}

struct Order {
    paid: bool,
    customer_id: u64,
    items: Vec<Item>,
}

struct Customer {
    id: u64,
    city: String,
}

let orders = vec![
    Order {
        paid: true,
        customer_id: 1,
        items: vec![
            Item { qty: 2, price: 50 },
            Item { qty: 1, price: 20 },
        ],
    },
    Order {
        paid: true,
        customer_id: 2,
        items: vec![Item { qty: 3, price: 30 }],
    },
    Order {
        paid: false,
        customer_id: 1,
        items: vec![Item { qty: 1, price: 10_000 }],
    },
];
let customers = vec![
    Customer { id: 1, city: "Oslo".to_owned() },
    Customer { id: 2, city: "Bergen".to_owned() },
];

let totals = Query::from(orders)
    .where_(|o| o.paid)
    .inner_join(customers, |o| o.customer_id, |c| c.id)
    .flat_map(|(o, c)| {
        o.items
            .into_iter()
            .map(move |i| (c.city.clone(), i.qty * i.price))
    })
    .group_by(|line| line.0.clone())
    .sum(|line| line.1);

let top = Query::from(totals)
    .order_by_desc(|row| row.1)
    .then_by(|row| row.0.clone())
    .take(3)
    .execute();

assert_eq!(top, vec![("Oslo".to_owned(), 120), ("Bergen".to_owned(), 90)]);
```

## How pipelines behave

- Queries are **single-use**: chaining and terminals consume the builder.
- Sources and selectors may borrow data; predicates and key selectors borrow
  their items, while projections consume items.
- Filtering, projection, and most iterator transforms are lazy. Grouping and
  joins defer work until consumed, but build their required indexes then.
- Full sorting materializes its input. `order_by(...).take(k)` uses bounded
  top-k selection, and `Sorted::first()` scans for the best item without a full
  sort.
- Ordering is stable by default: items comparing equal retain input order.
  `.unstable()` opts out when the relative order of equal items is irrelevant.

## Documentation and benchmarks

- [Usage documentation](docs/usage/README.md), including the
  [Query guide](docs/usage/query.md)
- [0.2.0 migration notes](CHANGELOG.md#breaking-changes-and-migration)
- [Benchmark comparison](benches/COMPARISON.md): workload-specific
  measurements for comparison, not performance guarantees
