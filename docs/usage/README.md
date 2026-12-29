# Usage

Rivora builds typed, single-use pipelines over any iterator `I`, including
borrowed iterators. Start with the Query guide for filtering and shaping data;
use the Pipeline guide for reusable stages, errors, validation, tracing,
batching, and sinks.

## Getting Started

- [Installation and local development](installation.md)

## Data Processing

- [Query API](query.md)
- [Pipeline features](pipeline.md)

## Feature Map

| Need | Main APIs | Guide |
|---|---|---|
| Filter, project, and limit records | `where_`, `select`, `bounds`, `distinct`, `take` | [Query](query.md#filtering-and-projection) |
| Combine related sources | `inner_join`, outer joins, `semi_join`, `cross_join` | [Query](query.md#joins) |
| Group and summarize | `group_by`, `GroupQuery::{collect, count, sum, fold}`, workspace terminals | [Query](query.md#grouping-and-aggregation) |
| Sort and compare collections | `order_by`, `order_with`, `then_by`, `then_with`, `union`, `intersect`, `except` | [Query](query.md#ordering-and-set-operations) |
| Transform or consume a pipeline | `zip`, `flat_map`, `window`, `execute`, `profile` | [Query](query.md#transforms-and-terminals) |
| Reuse a stage or handle item errors | `pipe`, `and_then`, `map_ok`, `map_err`, `try_execute` | [Pipeline](pipeline.md) |
| Validate and inspect items | `Validator`, `validate`, `Trace`, `trace` | [Pipeline](pipeline.md) |
| Batch or send results to a destination | `chunk`, `chain`, `Sink`, `drain_into` | [Pipeline](pipeline.md) |

Rivora has no built-in database, file, network, asynchronous, or parallel
execution layer. Implement a `Sink` for a destination of your own, or adapt an
iterator with the standard library.

