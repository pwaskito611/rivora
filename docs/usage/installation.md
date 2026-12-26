# Installation

Rivora is a Rust library crate with no runtime dependencies.

## Use from a Local Checkout

Add Rivora as a path dependency in the consuming project's `Cargo.toml`:

```toml
[dependencies]
rivora = { path = "../rivora" }
```

Import the query builder from the crate root:

```rust
use rivora::Query;
```

## Development

Run the unit tests and lint checks from the Rivora project directory:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

Continue with the [Query guide](query.md).

