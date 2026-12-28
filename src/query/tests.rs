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
    let grouped = Query::from(vec![1, 2, 2, 3]).group_by(|n| n % 2);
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

    let folded = Query::from(items).group_fold(|item| item.0, |_| 0, |acc, item| *acc += item.1);
    assert_eq!(folded, vec![("a", 6), ("b", 3)]);

    let groups = Query::from(vec![1, 2, 3, 4])
        .group_by(|n| n % 2)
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
