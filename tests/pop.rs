use std::cell::Cell;
use std::rc::Rc;

use rivora::{Query, QueryError, Sink, Trace, Validator};

fn evens(q: Query<u32>) -> Query<u32> {
    q.where_(|n| n % 2 == 0)
}

#[test]
fn stage_is_reusable() {
    assert_eq!(
        Query::from(vec![1, 2, 3, 4]).pipe(evens).execute(),
        vec![2, 4]
    );
    assert_eq!(Query::from(vec![6, 7]).pipe(evens).execute(), vec![6]);
}

#[test]
fn errors_short_circuit_or_split() {
    let parse = || Query::from(vec!["1", "x", "3"]).select(|s| s.parse::<u32>().map_err(|_| s));
    assert_eq!(parse().try_execute(), Err("x"));
    assert_eq!(
        parse().map_ok(|n| n * 10).split_results(),
        (vec![10, 30], vec!["x"])
    );
}

#[test]
fn validation_reports_every_violation() {
    let rules = Validator::new()
        .rule(|n: &i32| if *n > 0 { Ok(()) } else { Err("positive") })
        .rule(|n: &i32| if n % 2 == 0 { Ok(()) } else { Err("even") });
    let (ok, bad) = Query::from(vec![2, -1]).validate(rules).split_results();
    assert_eq!(ok, vec![2]);
    assert_eq!(bad[0].violations, vec!["positive", "even"]);
}

#[test]
fn validated_pipeline_sends_accepted_items_to_sink() {
    struct Reading {
        id: u32,
        value: i32,
    }

    let validator = Validator::new()
        .rule(|reading: &Reading| {
            if reading.id > 0 {
                Ok(())
            } else {
                Err("id must be positive")
            }
        })
        .rule(|reading: &Reading| {
            if reading.value >= 0 {
                Ok(())
            } else {
                Err("value must not be negative")
            }
        });

    let readings = vec![
        Reading { id: 1, value: 20 },
        Reading { id: 2, value: -1 },
        Reading { id: 3, value: 80 },
    ];
    let (valid, rejected) = Query::from(readings).validate(validator).split_results();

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
}

#[test]
fn trace_counts_only_pulled_items() {
    let trace = Trace::new();
    let out = Query::from(1..100)
        .trace("source", &trace)
        .where_(|n| n % 2 == 0)
        .trace("even", &trace)
        .take(2)
        .execute();
    assert_eq!(out, vec![2, 4]);
    let items: Vec<_> = trace.stages().iter().map(|s| s.items).collect();
    assert_eq!(items, vec![4, 2]);
}

#[test]
fn chunk_chain_and_sink() {
    let mut sink: Vec<Vec<u32>> = Vec::new();
    let written = Query::from(vec![1, 2])
        .chain(vec![3])
        .chunk(2)
        .unwrap()
        .drain_into(&mut sink)
        .unwrap();
    assert_eq!((written, sink), (2, vec![vec![1, 2], vec![3]]));
    assert!(matches!(
        Query::from(vec![1]).chunk(0),
        Err(QueryError::InvalidChunkSize { size: 0 })
    ));
}

struct Failing(bool);

impl Sink<u32> for Failing {
    type Error = &'static str;

    fn write(&mut self, _: u32) -> Result<(), Self::Error> {
        Err("full")
    }

    fn finish(&mut self) -> Result<(), Self::Error> {
        self.0 = true;
        Ok(())
    }
}

#[test]
fn failed_sink_is_not_finished() {
    let mut sink = Failing(false);
    assert_eq!(Query::from(vec![1]).drain_into(&mut sink), Err("full"));
    assert!(!sink.0);
}

#[test]
fn inner_join_streams_the_left_side() {
    let trace = Trace::new();
    let out = Query::from(1..100)
        .trace("left", &trace)
        .inner_join(vec![1, 2, 3], |l| *l, |r| *r)
        .take(1)
        .execute();
    assert_eq!(out, vec![(1, 1)]);
    assert_eq!(trace.stages()[0].items, 1);
}

struct CountedRight {
    key: u32,
    clones: Rc<Cell<usize>>,
}

impl Clone for CountedRight {
    fn clone(&self) -> Self {
        self.clones.set(self.clones.get() + 1);
        Self {
            key: self.key,
            clones: Rc::clone(&self.clones),
        }
    }
}

#[test]
fn inner_join_clones_only_the_match_pulled() {
    let clones = Rc::new(Cell::new(0));
    let right = (0..100)
        .map(|_| CountedRight {
            key: 1,
            clones: Rc::clone(&clones),
        })
        .collect::<Vec<_>>();

    let out = Query::from(vec![1])
        .inner_join(right, |left| *left, |right| right.key)
        .take(1)
        .execute();

    assert_eq!(out.len(), 1);
    assert_eq!(clones.get(), 1);
}
