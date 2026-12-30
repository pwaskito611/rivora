use super::*;

#[test]
fn lazy_take_short_circuits() {
    // Capture the counter in a separate shared cell to observe execution.
    use std::cell::Cell;
    use std::rc::Rc;
    let visited = Rc::new(Cell::new(0));
    let producer = visited.clone();
    let iter = std::iter::from_fn(move || {
        let n = producer.get() + 1;
        producer.set(n);
        (n <= 10).then_some(n)
    });
    let out = Query::from(iter).where_(|n| *n > 0).take(3).execute();
    assert_eq!(out, vec![1, 2, 3]);
    assert_eq!(visited.get(), 3);
}

#[test]
fn duplicate_inner_join_is_cartesian_per_key() {
    let left = vec![(1, "a"), (1, "b")];
    let right = vec![(1, "x"), (1, "y")];
    let out = Query::from(left)
        .inner_join(right, |l| l.0, |r| r.0)
        .execute();
    assert_eq!(
        out,
        vec![
            ((1, "a"), (1, "x")),
            ((1, "a"), (1, "y")),
            ((1, "b"), (1, "x")),
            ((1, "b"), (1, "y")),
        ]
    );
}

#[test]
fn group_and_set_semantics_are_deterministic() {
    let grouped = Query::from(vec![1, 2, 2, 3]).group_by(|n| n % 2).collect();
    assert_eq!(grouped.groups[0].key, 1);
    assert_eq!(grouped.groups[0].items, vec![1, 3]);
    assert_eq!(grouped.groups[1].items, vec![2, 2]);

    let union = Query::from(vec![1, 2, 2])
        .union(vec![2, 3, 3], |n| *n, |n| *n)
        .execute();
    assert_eq!(
        union,
        vec![Either::Left(1), Either::Left(2), Either::Right(3)]
    );

    let intersect = Query::from(vec![1, 2, 2, 3])
        .intersect(vec![2, 3, 4], |n| *n, |n| *n)
        .execute();
    assert_eq!(intersect, vec![2, 3]);
}

#[test]
fn deferred_group_builder_config_and_aggregate_workspaces() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::BuildHasherDefault;

    let rows = vec![("red", 2), ("blue", 3), ("red", 4)];
    let counts = Query::from(rows.clone())
        .group_by(|row| row.0)
        .expected_groups(2)
        .with_hasher(BuildHasherDefault::<DefaultHasher>::default())
        .count();
    assert_eq!(counts, vec![("red", 2), ("blue", 1)]);
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .sum(|row| row.1),
        vec![("red", 6), ("blue", 3)]
    );
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .fold(|_| 0, |total, row| *total += row.1),
        vec![("red", 6), ("blue", 3)]
    );

    let mut count_workspace = GroupWorkspace::<&str, usize>::new();
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .expected_groups(2)
            .count_with_workspace(&mut count_workspace),
        [("red", 2), ("blue", 1)]
    );
    let capacity = count_workspace.capacity();
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .count_with_workspace(&mut count_workspace),
        [("red", 2), ("blue", 1)]
    );
    assert_eq!(count_workspace.capacity(), capacity);

    let mut sum_workspace = GroupWorkspace::<&str, i32>::new();
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .sum_with_workspace(&mut sum_workspace, |row| row.1),
        [("red", 6), ("blue", 3)]
    );

    let mut fold_workspace = GroupWorkspace::<&str, i32>::new();
    assert_eq!(
        Query::from(rows).group_by(|row| row.0).fold_with_workspace(
            &mut fold_workspace,
            |_| 10,
            |total, row| *total += row.1
        ),
        [("red", 16), ("blue", 13)]
    );
}

#[test]
fn grouped_sum_uses_first_projected_value_not_default() {
    #[derive(Debug, PartialEq)]
    struct Offset(i32);

    impl Default for Offset {
        fn default() -> Self {
            Self(100)
        }
    }

    impl std::ops::AddAssign for Offset {
        fn add_assign(&mut self, rhs: Self) {
            self.0 += rhs.0;
        }
    }

    let rows = vec![("a", 2), ("a", 3), ("b", 4)];
    let expected = vec![("a", Offset(5)), ("b", Offset(4))];
    assert_eq!(
        Query::from(rows.clone())
            .group_by(|row| row.0)
            .sum(|row| Offset(row.1)),
        expected
    );

    let mut workspace = GroupWorkspace::<&str, Offset>::new();
    assert_eq!(
        Query::from(rows)
            .group_by(|row| row.0)
            .sum_with_workspace(&mut workspace, |row| Offset(row.1)),
        [("a", Offset(5)), ("b", Offset(4))]
    );
}

#[test]
fn group_query_defers_source_until_a_terminal() {
    use std::cell::Cell;

    let visited = Cell::new(0);
    let source = std::iter::from_fn(|| {
        let next = visited.get() + 1;
        visited.set(next);
        (next <= 3).then_some(next)
    });
    let grouped = Query::from(source).group_by(|number| number % 2);
    assert_eq!(visited.get(), 0);
    assert_eq!(grouped.count(), vec![(1, 2), (0, 1)]);
    assert_eq!(visited.get(), 4);
}

#[test]
fn dense_grouping_checks_bounds_and_keeps_first_seen_order() {
    let groups = Query::from(vec![(2usize, 'a'), (0, 'b'), (2, 'c'), (1, 'd')])
        .group_dense(3, |row| row.0)
        .unwrap();
    assert_eq!(
        groups.groups,
        vec![
            Group {
                key: 2,
                items: vec![(2, 'a'), (2, 'c')]
            },
            Group {
                key: 0,
                items: vec![(0, 'b')]
            },
            Group {
                key: 1,
                items: vec![(1, 'd')]
            }
        ]
    );
    assert_eq!(
        Query::from(vec![0usize, 2]).group_dense(2, |key| *key),
        Err(QueryError::GroupKeyOutOfRange { key: 2, groups: 2 })
    );
}

#[test]
fn empty_aggregates_are_well_defined() {
    assert_eq!(Query::from(Vec::<i32>::new()).sum(), None);
    assert_eq!(Query::from(Vec::<i32>::new()).mean(), None);
    assert_eq!(Query::from(Vec::<i32>::new()).min(), None);
    assert_eq!(Query::from(Vec::<i32>::new()).max(), None);
    assert_eq!(Query::from(Vec::<i32>::new()).fold(7, |a, b| a + b), 7);
}

#[test]
fn profile_counts_final_pipeline_outputs() {
    let profile = Query::from(1..10).where_(|value| value % 2 == 0).profile();

    assert_eq!(profile.result, vec![2, 4, 6, 8]);
    assert_eq!(profile.traversed_elements, 4);
}

#[test]
fn windows_and_stable_order() {
    let windows = Query::from(vec![1, 2, 3, 4])
        .window(3, 2)
        .unwrap()
        .execute();
    assert_eq!(windows, vec![vec![1, 2, 3]]);

    let out = Query::from(vec![(2, "b"), (1, "a"), (2, "c")])
        .order_by(|x| x.0)
        .execute();
    assert_eq!(out, vec![(1, "a"), (2, "b"), (2, "c")]);
}

#[test]
fn custom_sort_comparators_and_unstable_mode() {
    use std::cmp::Ordering;

    let rows = vec![(1, 'c'), (0, 'z'), (1, 'a'), (1, 'c')];
    let sorted = Query::from(rows.clone())
        .order_with(|left, right| left.0.cmp(&right.0))
        .then_with(|left, right| left.1.cmp(&right.1))
        .execute();
    assert_eq!(sorted, vec![(0, 'z'), (1, 'a'), (1, 'c'), (1, 'c')]);

    let stable = Query::from(vec![(1, 'a'), (1, 'b'), (1, 'c')])
        .order_with(|_, _| Ordering::Equal)
        .execute();
    assert_eq!(stable, vec![(1, 'a'), (1, 'b'), (1, 'c')]);

    let explanation = Query::from(vec![3, 1, 2])
        .order_with(|left, right| left.cmp(right))
        .unstable()
        .explain();
    assert_eq!(explanation.mode, "unstable-sort");
}

#[test]
fn cached_key_sort_preserves_stability_and_workspace_output() {
    let rows = vec![(2, 'a'), (1, 'x'), (2, 'b'), (1, 'y'), (2, 'c')];
    let expected = vec![(1, 'x'), (1, 'y'), (2, 'a'), (2, 'b'), (2, 'c')];

    assert_eq!(
        Query::from(rows.clone())
            .order_by(|row| row.0)
            .with_strategy(SortStrategy::CachedKey)
            .execute(),
        expected
    );
    assert_eq!(
        Query::from(rows.clone())
            .order_by_desc(|row| row.0)
            .with_strategy(SortStrategy::CachedKey)
            .execute(),
        vec![(2, 'a'), (2, 'b'), (2, 'c'), (1, 'x'), (1, 'y')]
    );
    assert_eq!(
        Query::from(rows.clone())
            .order_by(|row| row.0)
            .with_strategy(SortStrategy::CachedKey)
            .execute_lazy()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        Query::from(vec![(1, 'b'), (1, 'a'), (1, 'b')])
            .order_by(|row| row.0)
            .then_by(|row| row.1)
            .with_strategy(SortStrategy::CachedKey)
            .execute(),
        vec![(1, 'a'), (1, 'b'), (1, 'b')]
    );
    let key_calls = std::cell::Cell::new(0);
    Query::from(rows.clone())
        .order_by(|row| {
            key_calls.set(key_calls.get() + 1);
            row.0
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute();
    assert_eq!(key_calls.get(), rows.len());

    let mut appended = vec![(0, 'z')];
    Query::from(rows.clone())
        .order_by(|row| row.0)
        .with_strategy(SortStrategy::CachedKey)
        .execute_into(&mut appended);
    assert_eq!(
        appended,
        [(0, 'z')]
            .into_iter()
            .chain(expected.clone())
            .collect::<Vec<_>>()
    );

    let mut workspace = SortWorkspace::new();
    let mut output = Vec::new();
    Query::from(rows)
        .order_by(|row| row.0)
        .with_strategy(SortStrategy::CachedKey)
        .execute_with_workspace(&mut workspace, &mut output);
    assert_eq!(output, expected);
    let capacity = workspace.capacity();

    output.clear();
    Query::from(vec![(1, 'y'), (1, 'x')])
        .order_by(|row| row.0)
        .with_strategy(SortStrategy::CachedKey)
        .execute_with_workspace(&mut workspace, &mut output);
    assert_eq!(output, vec![(1, 'y'), (1, 'x')]);
    assert_eq!(workspace.capacity(), capacity);
}

#[test]
fn cached_key_sort_calls_singleton_selector_once_for_each_terminal() {
    use std::cell::Cell;

    let calls = Cell::new(0);
    let output = Query::from(vec![7])
        .order_by(|value| {
            calls.set(calls.get() + 1);
            *value
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute();
    assert_eq!(output, vec![7]);
    assert_eq!(calls.get(), 1);

    calls.set(0);
    let output = Query::from(vec![7])
        .order_by(|value| {
            calls.set(calls.get() + 1);
            *value
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute_lazy()
        .collect::<Vec<_>>();
    assert_eq!(output, vec![7]);
    assert_eq!(calls.get(), 1);

    calls.set(0);
    let mut appended = Vec::new();
    Query::from(vec![7])
        .order_by(|value| {
            calls.set(calls.get() + 1);
            *value
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute_into(&mut appended);
    assert_eq!(appended, vec![7]);
    assert_eq!(calls.get(), 1);

    calls.set(0);
    let mut workspace = SortWorkspace::new();
    let mut output = Vec::new();
    Query::from(vec![7])
        .order_by(|value| {
            calls.set(calls.get() + 1);
            *value
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute_with_workspace(&mut workspace, &mut output);
    assert_eq!(output, vec![7]);
    assert_eq!(calls.get(), 1);

    calls.set(0);
    let output = Query::from(Vec::<i32>::new())
        .order_by(|value| {
            calls.set(calls.get() + 1);
            *value
        })
        .with_strategy(SortStrategy::CachedKey)
        .execute();
    assert!(output.is_empty());
    assert_eq!(calls.get(), 0);
}

#[test]
fn sorting_flushes_at_each_pipeline_boundary() {
    assert_eq!(
        Query::from(vec![3, 1, 2])
            .order_by(|n| *n)
            .take(1)
            .execute(),
        vec![1]
    );
    assert_eq!(
        Query::from(vec![3, 1, 2])
            .take(2)
            .order_by(|n| *n)
            .execute(),
        vec![1, 3]
    );

    use std::cell::RefCell;
    use std::rc::Rc;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let key_calls = calls.clone();
    let filter_calls = calls.clone();
    Query::from(vec![3, 1, 2])
        .order_by(move |n| {
            key_calls.borrow_mut().push("key");
            *n
        })
        .filter(move |_| {
            filter_calls.borrow_mut().push("filter");
            true
        })
        .execute();
    assert_eq!(
        *calls.borrow(),
        vec!["key", "key", "key", "filter", "filter", "filter"]
    );
}

#[test]
fn outer_join_marks_missing_sides() {
    let left = vec![("a", 1), ("b", 2)];
    let right = vec![("b", 20), ("c", 30)];
    let out = Query::from(left)
        .full_join(right, |l| l.0, |r| r.0)
        .execute();
    assert_eq!(
        out,
        vec![
            (Some(("a", 1)), None),
            (Some(("b", 2)), Some(("b", 20))),
            (None, Some(("c", 30))),
        ]
    );
}

#[test]
fn scan_starts_with_initial_accumulator() {
    let out = Query::from(vec![1, 2, 3])
        .scan(10, |acc, item| acc + item)
        .execute();
    assert_eq!(out, vec![10, 11, 13, 16]);
}

#[test]
fn membership_and_grouped_reductions() {
    let items = vec![("a", 2), ("b", 3), ("a", 4)];
    let out = Query::from(items.clone())
        .where_in(vec![String::from("a")], |item: &(&str, i32)| {
            item.0.to_owned()
        })
        .execute();
    assert_eq!(out, vec![("a", 2), ("a", 4)]);

    let folded = Query::from(items)
        .group_by(|item| item.0)
        .fold(|_| 0, |acc, item| *acc += item.1);
    assert_eq!(folded, vec![("a", 6), ("b", 3)]);

    let groups = Query::from(vec![1, 2, 3, 4])
        .group_by(|n| n % 2)
        .collect()
        .fold_groups(0, |acc, item, _| acc + item);
    assert_eq!(groups, vec![(1, 4), (0, 6)]);
}

#[test]
fn invalid_window_and_lazy_join() {
    assert!(matches!(
        Query::from(vec![1]).window(0, 1),
        Err(QueryError::InvalidWindowSize { size: 0, step: 1 })
    ));
    assert!(matches!(
        Query::from(vec![1]).window(1, 0),
        Err(QueryError::InvalidWindowSize { size: 1, step: 0 })
    ));

    use std::cell::Cell;
    use std::rc::Rc;
    let left_seen = Rc::new(Cell::new(0));
    let left_seen_producer = left_seen.clone();
    let left = std::iter::from_fn(move || {
        let n = left_seen_producer.get();
        if n < 2 {
            left_seen_producer.set(n + 1);
            Some(n + 1)
        } else {
            None
        }
    });
    let right_seen = Rc::new(Cell::new(0));
    let right_seen_producer = right_seen.clone();
    let right = std::iter::from_fn(move || {
        let n = right_seen_producer.get();
        if n < 2 {
            right_seen_producer.set(n + 1);
            Some(n + 1)
        } else {
            None
        }
    });
    let query = Query::from(left).cross_join(right);
    assert_eq!(left_seen.get(), 0);
    assert_eq!(right_seen.get(), 0);
    assert_eq!(query.execute(), vec![(1, 1), (1, 2), (2, 1), (2, 2)]);
}
