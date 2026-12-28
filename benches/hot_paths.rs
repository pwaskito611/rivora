use criterion::{Criterion, black_box, criterion_group, criterion_main};
use rivora::Query;
use std::collections::{HashMap, HashSet};

fn hot_paths(c: &mut Criterion) {
    let values: Vec<usize> = (0..4096).collect();
    c.bench_function("filter_map/rivora", |b| {
        b.iter(|| {
            Query::from(black_box(values.iter().copied()))
                .filter(|n| n % 3 == 0)
                .select(|n| n * 2)
                .execute()
        })
    });
    c.bench_function("filter_map/iterators", |b| {
        b.iter(|| {
            black_box(values.iter().copied())
                .filter(|n| n % 3 == 0)
                .map(|n| n * 2)
                .collect::<Vec<_>>()
        })
    });

    let left: Vec<_> = (0..512).map(|n| n % 128).collect();
    let right: Vec<_> = (0..256).map(|n| n % 128).collect();
    c.bench_function("join/rivora", |b| {
        b.iter(|| {
            Query::from(black_box(left.iter().copied()))
                .inner_join(black_box(right.iter().copied()), |n| *n, |n| *n)
                .execute()
        })
    });
    c.bench_function("join/iterators", |b| {
        b.iter(|| {
            let r = black_box(&right);
            black_box(&left)
                .iter()
                .flat_map(|l| r.iter().filter(move |r| *r == l).map(move |r| (*l, *r)))
                .collect::<Vec<_>>()
        })
    });

    c.bench_function("group/rivora", |b| {
        b.iter(|| {
            Query::from(black_box(values.iter().copied())).group_fold(
                |n| n % 64,
                |_| 0usize,
                |total, n| *total += n,
            )
        })
    });
    c.bench_function("group/iterators", |b| {
        b.iter(|| {
            let mut groups = HashMap::new();
            for n in black_box(&values) {
                *groups.entry(n % 64).or_insert(0usize) += n;
            }
            groups
        })
    });

    c.bench_function("sort/rivora", |b| {
        b.iter(|| {
            Query::from(black_box(values.iter().copied()))
                .order_by(|n| usize::MAX - n)
                .execute()
        })
    });
    c.bench_function("sort/iterators", |b| {
        b.iter(|| {
            let mut rows = black_box(&values).clone();
            rows.sort_by_key(|n| usize::MAX - n);
            rows
        })
    });

    c.bench_function("distinct/rivora", |b| {
        b.iter(|| {
            Query::from(black_box(values.iter().map(|n| n % 512)))
                .distinct()
                .execute()
        })
    });
    c.bench_function("distinct/iterators", |b| {
        b.iter(|| {
            let mut seen = HashSet::new();
            black_box(&values)
                .iter()
                .map(|n| n % 512)
                .filter(|n| seen.insert(*n))
                .collect::<Vec<_>>()
        })
    });
}

criterion_group!(benches, hot_paths);
criterion_main!(benches);
