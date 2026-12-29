# Pipeline Features

Rivora's pipeline additions are consuming methods on `Query<I>`. They use
standard-library iterators and remain lazy unless a terminal operation
consumes them.

## Module and API Map

| Implementation area (private module) | Public API | Use it for |
|---|---|---|
| `src/pipeline/stage.rs` (`stage`) | `Query::pipe`, `Sorted::pipe` | Reuse a function that transforms a query |
| `src/pipeline/fallible.rs` (`fallible`) | `and_then`, `map_ok`, `map_err`, `try_execute`, `split_results` | Work with `Query<Result<T, E>>` without a second query type |
| `src/pipeline/validate.rs` (`validate`) | `Validator`, `Rejected`, `Query::validate`, `Sorted::validate` | Run every rule and keep all violations for each item |
| `src/pipeline/observe.rs` (`observe`) | `Trace`, `StageStats`, `Query::trace` | Count yielded items and measure elapsed pull time at named points |
| `src/pipeline/flow.rs` (`flow`) | `Query::chunk`, `Query::chain` | Lazily form bounded batches or append a same-typed source |
| `src/pipeline/sink.rs` (`sink`) | `Sink`, `Query::drain_into` | Send items to a caller-defined destination |

These are extensions to the existing iterator-generic `Query<I>`; they do not add a separate
pipeline or collection type. The implementation modules are private; call the
methods on `Query` and import public types from `rivora`. All query methods
consume `self`, so save or reassign the returned query if more operations are
needed.

## Reusable stages

`pipe` applies any function from a query to another query. A normal function
can be reused with queries of the same input type:

```rust
use rivora::Query;

fn positive<I: Iterator<Item = i32>>(q: Query<I>) -> Query<impl Iterator<Item = i32>> {
    q.where_(|value| *value > 0)
}

let result = Query::from(vec![-2, 1, 3]).pipe(positive).execute();
assert_eq!(result, vec![1, 3]);
```

Stages are functions; there is no separate stage trait. `pipe` does not
materialize its input.

`Sorted::pipe` passes a `Query` whose source is the pending sorted iterator.
The stage accepts a reusable `FnOnce(Query<SortedIter<I, C>>) -> R`, remains lazy
until consumption, and then materializes the pending sort. Add `then_by`
criteria directly to `Sorted` before calling `pipe`; crossing from `Sorted`
into the `Query` stage removes the `Sorted`-specific API, so `then_by` is
unavailable after the boundary and the stage cannot add sorting criteria.

```rust,compile_fail
use rivora::Query;

let _ = Query::from([(1, "b"), (1, "a")])
    .order_by(|row| row.0)
    .pipe(|query| query.then_by(|row| row.1));
```

## Fallible pipelines

A projection can create an ordinary `Query<Result<T, E>>`. This is useful
when parsing each source item can fail:

```rust
use rivora::Query;

let parsed = Query::from(["12", "bad", "30"])
    .select(|text| text.parse::<u32>());
let (values, errors) = parsed.split_results();
assert_eq!(values, vec![12, 30]);
assert_eq!(errors.len(), 1);
```

`and_then` runs a fallible step only for successful items; `map_ok` and
`map_err` project one side while passing the other side through. `try_execute`
collects successful values but stops at the first error. `split_results`
continues through all items and collects values and errors separately, each
preserving their relative source order. Since the two outputs are separate
vectors, `split_results` does not preserve the original interleaving between
successes and errors. Keep the original `Result` values with `execute()` if
that interleaving matters. There is no separate fallible query type.

```rust
use rivora::Query;

let result = Query::from(vec![Ok::<i32, &'static str>(2), Err("bad"), Ok(4)])
    .and_then(|value| {
        if value % 2 == 0 { Ok(value * 10) } else { Err("odd") }
    })
    .map_err(|error| format!("invalid item: {error}"))
    .try_execute();

assert_eq!(result, Err("invalid item: bad".to_owned()));
```

## Validation

`Validator<T, V, Rules>` stores a statically-dispatched rule chain in declaration
order. By default every rule runs for every item, and all violations are
returned together in `Rejected<T, V>`:

```rust
use rivora::{Query, Validator};

let rules = Validator::new()
    .rule(|value: &i32| if *value > 0 { Ok(()) } else { Err("positive") })
    .rule(|value: &i32| if value % 2 == 0 { Ok(()) } else { Err("even") });
let (accepted, rejected) = Query::from(vec![2, -1])
    .validate(rules)
    .split_results();

assert_eq!(accepted, vec![2]);
assert_eq!(rejected[0].violations, vec!["positive", "even"]);
```

Call `.fail_fast()` to stop checking rules as soon as an item is rejected;
the rejected result then contains only the first violation. Validation results
use the same `Result` path as other fallible operations.
The successful side contains the original item; a rejected item is retained
inside `Rejected.item`, and its `violations` are ordered to match rule
declaration. A validator with no rules accepts every item.

## Tracing

`trace(name, &trace)` adds a debug observation point without changing items.
Cloning `Trace` shares its collector. `Trace::stages()` returns a snapshot in
declaration order, with each point's yielded-item count and cumulative elapsed
time spent pulling from it (including upstream work). Only items actually
pulled through a point are counted; a sort or join can pull more items while
building its required materialization. Elapsed time is cumulative; it includes time spent
in upstream stages, not just time in the trace wrapper. `Trace` uses
single-threaded shared state (`Rc<RefCell<_>>`) and is not intended for
cross-thread collection.

```rust
use rivora::{Query, Trace};

let trace = Trace::new();
let values = Query::from(1..10)
    .trace("source", &trace)
    .where_(|value| value % 2 == 0)
    .trace("even", &trace)
    .take(2)
    .execute();

assert_eq!(values, vec![2, 4]);
assert_eq!(trace.stages()[0].items, 4);
assert_eq!(trace.stages()[1].items, 2);
```

## Chaining, chunks, and sinks

`chain(other)` appends a source with the same item type. `chunk(size)` lazily
produces batches up to `size`, retaining a shorter final batch. A zero size
returns `QueryError::InvalidChunkSize`.

The chunk query is returned inside `Result` because size is checked when
`chunk` is called; the input is not consumed until the returned query is
executed. In contrast, `chain` concatenates without deduplicating and keeps
both source item types identical.

`Sink<T>` is a destination with `write` and an optional `finish` operation.
`drain_into(&mut sink)` writes all items and returns the count. If a write
fails, it returns immediately and does not call `finish`; after successful
writes, `finish` is called once. `Vec<T>` implements `Sink<T>`.

No file or network sink is included. Implement `Sink<T>` for the destination
you control; each call to `write` receives one owned item:

```rust
use rivora::{Query, Sink};

struct PositiveNumbers(Vec<i32>);

impl Sink<i32> for PositiveNumbers {
    type Error = &'static str;

    fn write(&mut self, item: i32) -> Result<(), Self::Error> {
        if item < 0 {
            return Err("negative item");
        }
        self.0.push(item);
        Ok(())
    }
}

let mut sink = PositiveNumbers(Vec::new());
let written = Query::from(vec![1, 2, 3])
    .drain_into(&mut sink)
    .unwrap();
assert_eq!(written, 3);
assert_eq!(sink.0, vec![1, 2, 3]);
```

The public `QueryError` enum is exhaustive. Downstream exhaustive matches must
handle `InvalidChunkSize` and `GroupKeyOutOfRange` in addition to
`InvalidWindowSize`.

## Deliberate Scope Limits

The current extensions do not include asynchronous or parallel stages,
branching, teeing, or a built-in `TryQuery`. Per-item errors use standard
`Result`; destinations are supplied through the `Sink` trait. All runtime
dependencies remain in the Rust standard library.
