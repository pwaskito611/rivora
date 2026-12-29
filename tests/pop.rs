use std::cell::Cell;
use std::rc::Rc;

use rivora::{GroupWorkspace, Query, QueryError, Sink, SortWorkspace, Trace, Validator};

fn evens<I: Iterator<Item = u32>>(q: Query<I>) -> Query<impl Iterator<Item = u32>> {
    q.where_(|n| n % 2 == 0)
}

#[test]
fn borrowed_sources_and_closures_are_supported() {
    let rows = [1, 2, 3, 4];
    let threshold = 2;
    let output = Query::from(rows.iter())
        .where_(|row| **row > threshold)
        .select(|row| *row * 2)
        .execute();
    assert_eq!(output, vec![6, 8]);
}

#[test]
fn reusable_join_index_returns_borrowed_matches() {
    let index = rivora::JoinIndex::<usize, (usize, &str)>::from_iter(
        [(1, "first"), (1, "second"), (2, "third")],
        |row| row.0,
    );
    let result = Query::from([1usize, 2])
        .inner_join_index(&index, |left| *left)
        .select(|(left, right)| (left, right.1))
        .execute();
    assert_eq!(result, vec![(1, "first"), (1, "second"), (2, "third")]);
}

#[test]
fn outer_join_variants_preserve_unmatched_and_duplicate_rows() {
    let left = [("a", 1), ("b", 2)];
    let right = [("b", 20), ("b", 21), ("c", 30)];
    assert_eq!(
        Query::from(left)
            .left_join(right, |l| l.0, |r| r.0)
            .execute(),
        [
            (("a", 1), None),
            (("b", 2), Some(("b", 20))),
            (("b", 2), Some(("b", 21))),
        ]
    );
    assert_eq!(
        Query::from(left)
            .right_join(right, |l| l.0, |r| r.0)
            .execute(),
        [
            (Some(("b", 2)), ("b", 20)),
            (Some(("b", 2)), ("b", 21)),
            (None, ("c", 30)),
        ]
    );
    assert_eq!(
        Query::from(left)
            .full_join(right, |l| l.0, |r| r.0)
            .execute(),
        [
            (Some(("a", 1)), None),
            (Some(("b", 2)), Some(("b", 20))),
            (Some(("b", 2)), Some(("b", 21))),
            (None, Some(("c", 30))),
        ]
    );
}

#[derive(Debug, Eq, Hash, PartialEq)]
struct NonCloneRecord {
    key: u8,
    value: &'static str,
}

#[test]
fn borrowed_nonclone_records_work_with_distinct_and_joins() {
    let left = [
        NonCloneRecord {
            key: 1,
            value: "left-a",
        },
        NonCloneRecord {
            key: 1,
            value: "left-a",
        },
        NonCloneRecord {
            key: 2,
            value: "left-b",
        },
    ];
    let right = [
        NonCloneRecord {
            key: 1,
            value: "right-a",
        },
        NonCloneRecord {
            key: 2,
            value: "right-b",
        },
    ];

    let distinct = Query::from(left.iter())
        .distinct()
        .select(|record| record.value)
        .execute();
    assert_eq!(distinct, ["left-a", "left-b"]);

    let joined = Query::from(left.iter())
        .inner_join(right.iter(), |row| row.key, |row| row.key)
        .select(|(l, r)| (l.value, r.value))
        .execute();
    assert_eq!(
        joined,
        [
            ("left-a", "right-a"),
            ("left-a", "right-a"),
            ("left-b", "right-b"),
        ]
    );

    let index = rivora::JoinIndex::<u8, &NonCloneRecord>::from_iter(right.iter(), |r| r.key);
    let indexed = Query::from(left.iter())
        .inner_join_index(&index, |row| row.key)
        .select(|(l, r)| (l.value, r.value))
        .execute();
    assert_eq!(indexed, joined);
}

#[test]
fn group_query_fold_accepts_nonclone_accumulators() {
    struct Accumulator(u32);

    let grouped = Query::from([(1, 2), (2, 5), (1, 3)])
        .group_by(|row| row.0)
        .fold(|_| Accumulator(0), |acc, row| acc.0 += row.1);
    assert_eq!(
        grouped
            .into_iter()
            .map(|(key, acc)| (key, acc.0))
            .collect::<Vec<_>>(),
        [(1, 5), (2, 5)]
    );
}

#[test]
fn scan_clones_once_per_initial_and_item_output() {
    #[derive(Debug, PartialEq)]
    struct Counted {
        value: usize,
        clones: Rc<Cell<usize>>,
    }

    impl Clone for Counted {
        fn clone(&self) -> Self {
            self.clones.set(self.clones.get() + 1);
            Self {
                value: self.value,
                clones: self.clones.clone(),
            }
        }
    }

    let clones = Rc::new(Cell::new(0));
    let output = Query::from([1, 2, 3])
        .scan(
            Counted {
                value: 0,
                clones: clones.clone(),
            },
            |mut acc, item| {
                acc.value += item;
                acc
            },
        )
        .execute();
    assert_eq!(
        output.iter().map(|value| value.value).collect::<Vec<_>>(),
        [0, 1, 3, 6]
    );
    assert_eq!(clones.get(), output.len());
}

#[test]
fn execute_into_appends_for_queries_and_sorted_queries() {
    let mut output = vec![0];
    Query::from([1, 2, 3]).execute_into(&mut output);
    assert_eq!(output, [0, 1, 2, 3]);

    Query::from([4, 2, 3])
        .order_by(|item| *item)
        .execute_into(&mut output);
    assert_eq!(output, [0, 1, 2, 3, 2, 3, 4]);
}

#[test]
fn sorted_queries_keep_operator_surface_and_sort_before_stages() {
    use rivora::Either;

    let filtered = Query::from([(3, "c"), (1, "a"), (2, "b"), (1, "d")])
        .order_by(|row| row.0)
        .where_in([1, 3], |row| row.0)
        .execute();
    assert_eq!(filtered, [(1, "a"), (1, "d"), (3, "c")]);

    let grouped = Query::from([("b", 2), ("a", 1), ("b", 3)])
        .order_by(|row| row.0)
        .group_by(|row| row.0)
        .fold(|_| 0, |sum, row| *sum += row.1);
    assert_eq!(grouped, [("a", 1), ("b", 5)]);

    let joined = Query::from([(2, "b"), (1, "a")])
        .order_by(|row| row.0)
        .inner_join([(1, "one"), (2, "two")], |row| row.0, |row| row.0)
        .execute();
    assert_eq!(joined, [((1, "a"), (1, "one")), ((2, "b"), (2, "two"))]);

    let union = Query::from([3, 1, 2])
        .order_by(|n| *n)
        .union([2, 4], |n| *n, |n| *n)
        .execute();
    assert_eq!(
        union,
        [
            Either::Left(1),
            Either::Left(2),
            Either::Left(3),
            Either::Right(4)
        ]
    );

    assert_eq!(
        Query::from([3, 1, 2])
            .order_by(|n| *n)
            .chain([4, 0])
            .execute(),
        [1, 2, 3, 4, 0]
    );
}

#[test]
fn sorted_pipe_and_validate_flush_sort_before_processing() {
    use std::cell::Cell;
    use std::rc::Rc;

    fn select_values<I: Iterator<Item = (i32, char)>>(
        query: Query<I>,
    ) -> Query<impl Iterator<Item = char>> {
        query.select(|row| row.1)
    }

    let key_calls = Rc::new(Cell::new(0));
    let calls = key_calls.clone();
    let piped = Query::from([(1, 'b'), (0, 'z'), (1, 'a')])
        .order_by(move |row| {
            calls.set(calls.get() + 1);
            row.0
        })
        .then_by(|row| row.1)
        .pipe(select_values);
    assert_eq!(key_calls.get(), 0);
    assert_eq!(piped.execute(), ['z', 'a', 'b']);
    assert_eq!(key_calls.get(), 3);

    let validated = Query::from([3, 1, 2])
        .order_by(|item| *item)
        .validate(Validator::new().rule(|item: &i32| if *item == 2 { Err("two") } else { Ok(()) }))
        .execute();
    assert_eq!(validated[0], Ok(1));
    assert_eq!(validated[1].as_ref().unwrap_err().item, 2);
    assert_eq!(validated[2], Ok(3));
}

#[test]
fn top_k_sort_is_stable_and_cached_keys_are_once_per_item() {
    use std::cell::Cell;
    use std::rc::Rc;

    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let result = Query::from([(2, 'a'), (1, 'b'), (1, 'c'), (0, 'd')])
        .order_by(move |row| {
            counter.set(counter.get() + 1);
            row.0
        })
        .take(3)
        .execute();
    assert_eq!(result, [(0, 'd'), (1, 'b'), (1, 'c')]);
    assert_eq!(calls.get(), 4);
    assert_eq!(
        Query::from([4, 1, 3, 2])
            .order_by(|n| *n)
            .unstable()
            .execute(),
        [1, 2, 3, 4]
    );
}

#[test]
fn slice_windows_and_incremental_aggregate_work() {
    let rows = [1, 2, 3, 4, 5];
    assert_eq!(
        Query::slice_windows(&rows, 3, 2).unwrap().execute(),
        vec![&rows[0..3], &rows[2..5]]
    );
    assert_eq!(
        Query::slice_chunks(&rows, 2).unwrap().execute(),
        vec![&rows[0..2], &rows[2..4], &rows[4..5]]
    );
    assert_eq!(
        Query::from(rows)
            .group_by(|n| n % 2)
            .fold(|_| 0, |total, n| *total += n),
        vec![(1, 9), (0, 6)]
    );
}

#[test]
fn validation_fail_fast_stops_after_first_violation() {
    use std::cell::Cell;
    use std::rc::Rc;

    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let validator = Validator::new()
        .rule(|_: &i32| Err::<(), _>("first"))
        .rule(move |_: &i32| {
            counter.set(counter.get() + 1);
            Err::<(), _>("second")
        })
        .fail_fast();
    let (_, rejected) = Query::from([1]).validate(validator).split_results();
    assert_eq!(rejected[0].violations, ["first"]);
    assert_eq!(calls.get(), 0);
}

#[test]
fn group_and_sort_workspaces_reuse_storage() {
    let mut groups = GroupWorkspace::<usize, usize>::new();
    assert_eq!(
        Query::from([1usize, 2, 3])
            .group_by(|n| n % 2)
            .fold_with_workspace(&mut groups, |_| 0, |sum, n| *sum += n)
            .to_vec(),
        vec![(1, 4), (0, 2)]
    );
    let group_capacity = groups.capacity();
    Query::from([2usize, 2, 2])
        .group_by(|n| n % 2)
        .fold_with_workspace(&mut groups, |_| 0, |sum, n| *sum += n);
    assert_eq!(groups.as_slice(), &[(0, 6)]);
    assert_eq!(groups.capacity(), group_capacity);

    assert_eq!(
        Query::from([1usize, 2, 3])
            .group_by(|n| n % 2)
            .count()
            .as_slice(),
        &[(1, 2), (0, 1)]
    );
    assert_eq!(
        Query::from([1usize, 2, 3])
            .group_by(|n| n % 2)
            .sum(|n| *n)
            .as_slice(),
        &[(1, 4), (0, 2)]
    );
    assert_eq!(
        Query::from([1usize, 2, 3])
            .group_by(|n| n % 2)
            .count_with_workspace(&mut groups)
            .to_vec(),
        [(1, 2), (0, 1)]
    );
    assert_eq!(
        Query::from([1usize, 2, 3])
            .group_by(|n| n % 2)
            .sum_with_workspace(&mut groups, |n| *n)
            .to_vec(),
        [(1, 4), (0, 2)]
    );

    let mut workspace = SortWorkspace::new();
    let mut result = Vec::with_capacity(3);
    Query::from([3, 1, 2])
        .order_by(|n| *n)
        .execute_with_workspace(&mut workspace, &mut result);
    assert_eq!(result, [1, 2, 3]);
    let capacity = workspace.capacity();
    result.clear();
    Query::from([6, 4, 5])
        .order_by(|n| *n)
        .execute_with_workspace(&mut workspace, &mut result);
    assert_eq!(result, [4, 5, 6]);
    assert_eq!(workspace.capacity(), capacity);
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
