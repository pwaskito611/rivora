use criterion::{BatchSize, BenchmarkId, Criterion, black_box, criterion_group, criterion_main};
use rivora::{Query, SortStrategy};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Clone, Copy)]
struct Record {
    key: u32,
    sequence: u32,
    #[allow(dead_code)]
    payload: [u8; 120],
}

fn records(size: usize, cardinality: usize) -> Vec<Record> {
    let mut state = 0x4d59_5df4_d0f3_3173_u64;
    (0..size)
        .map(|sequence| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let key = (state as usize % cardinality) as u32;
            Record {
                key,
                sequence: sequence as u32,
                payload: [key as u8; 120],
            }
        })
        .collect()
}

fn join_records(size: usize) -> Vec<Record> {
    (0..size)
        .map(|sequence| Record {
            key: sequence as u32,
            sequence: sequence as u32,
            payload: [sequence as u8; 120],
        })
        .collect()
}

fn group_std<K, F>(rows: Vec<Record>, mut key_for: F) -> Vec<(K, Vec<Record>)>
where
    K: Eq + Hash + Clone,
    F: FnMut(&Record) -> K,
{
    let mut positions: HashMap<K, usize> = HashMap::new();
    let mut groups: Vec<(K, Vec<Record>)> = Vec::new();
    for row in rows {
        let key = key_for(&row);
        if let Some(&position) = positions.get(&key) {
            groups[position].1.push(row);
        } else {
            positions.insert(key.clone(), groups.len());
            groups.push((key, vec![row]));
        }
    }
    groups
}

fn join_std<'a>(left: &'a [Record], right: &'a [Record]) -> Vec<(&'a Record, &'a Record)> {
    // The fixture uses unique keys, so one indexed row per key is sufficient.
    let mut index: HashMap<u32, &Record> = HashMap::with_capacity(right.len());
    for row in right {
        index.insert(row.key, row);
    }

    let mut matches = Vec::new();
    for left_row in left {
        if let Some(right_row) = index.get(&left_row.key) {
            matches.push((left_row, *right_row));
        }
    }
    matches
}

fn workload_benches(c: &mut Criterion) {
    let sizes = [4_096, 1_000_000];

    let mut filter_map = c.benchmark_group("workloads/filter-map");
    for size in sizes {
        let data = records(size, 4_096);
        filter_map.bench_function(BenchmarkId::new("rivora", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        Query::from(rows)
                            .where_(|record| record.key % 4 == 0)
                            .select(|record| (record.sequence, record.key * 2))
                            .execute(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
        filter_map.bench_function(BenchmarkId::new("std", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        rows.into_iter()
                            .filter(|record| record.key % 4 == 0)
                            .map(|record| (record.sequence, record.key * 2))
                            .collect::<Vec<_>>(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
    }
    filter_map.finish();

    let mut grouping = c.benchmark_group("workloads/group");
    for size in sizes {
        for (cardinality, label) in [(64, "low"), (size, "high")] {
            let data = records(size, cardinality);
            let string_keys: Vec<_> = (0..cardinality)
                .map(|key| format!("key-{key:08}"))
                .collect();

            grouping.bench_function(
                BenchmarkId::new(format!("{label}/integer/rivora"), size),
                |b| {
                    b.iter_batched(
                        || data.clone(),
                        |rows| {
                            black_box(Query::from(rows).group_by(|record| record.key).collect());
                        },
                        BatchSize::LargeInput,
                    )
                },
            );
            grouping.bench_function(
                BenchmarkId::new(format!("{label}/integer/std"), size),
                |b| {
                    b.iter_batched(
                        || data.clone(),
                        |rows| black_box(group_std(rows, |record| record.key)),
                        BatchSize::LargeInput,
                    )
                },
            );
            grouping.bench_function(
                BenchmarkId::new(format!("{label}/integer/dense"), size),
                |b| {
                    b.iter_batched(
                        || data.clone(),
                        |rows| {
                            black_box(
                                Query::from(rows)
                                    .group_dense(cardinality, |record| record.key as usize)
                                    .unwrap(),
                            );
                        },
                        BatchSize::LargeInput,
                    )
                },
            );

            grouping.bench_function(
                BenchmarkId::new(format!("{label}/string/rivora"), size),
                |b| {
                    b.iter_batched(
                        || data.clone(),
                        |rows| {
                            black_box(
                                Query::from(rows)
                                    .group_by(|record| string_keys[record.key as usize].clone())
                                    .collect(),
                            );
                        },
                        BatchSize::LargeInput,
                    )
                },
            );
            grouping.bench_function(BenchmarkId::new(format!("{label}/string/std"), size), |b| {
                b.iter_batched(
                    || data.clone(),
                    |rows| {
                        black_box(group_std(rows, |record| {
                            string_keys[record.key as usize].clone()
                        }));
                    },
                    BatchSize::LargeInput,
                )
            });
        }
    }
    grouping.finish();

    let mut joining = c.benchmark_group("workloads/join");
    for size in sizes {
        let left = join_records(size);
        let right = join_records(size);
        joining.bench_function(BenchmarkId::new("rivora-hash-index", size), |b| {
            b.iter(|| {
                black_box(
                    Query::from(left.iter())
                        .inner_join(right.iter(), |record| record.key, |record| record.key)
                        .execute(),
                );
            })
        });
        joining.bench_function(BenchmarkId::new("std-hash-index", size), |b| {
            b.iter(|| black_box(join_std(&left, &right)));
        });
    }
    joining.finish();

    let mut sorting = c.benchmark_group("workloads/sort");
    for size in sizes {
        let data = records(size, size);
        sorting.bench_function(BenchmarkId::new("full/rivora", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        Query::from(rows)
                            .order_by(|record| (record.key, record.sequence))
                            .execute(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
        sorting.bench_function(BenchmarkId::new("full/std", size), |b| {
            b.iter_batched(
                || data.clone(),
                |mut rows| {
                    rows.sort_by_key(|record| (record.key, record.sequence));
                    black_box(rows);
                },
                BatchSize::LargeInput,
            )
        });
        sorting.bench_function(BenchmarkId::new("full/rivora-unstable", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        Query::from(rows)
                            .order_by(|record| (record.key, record.sequence))
                            .unstable()
                            .execute(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
        sorting.bench_function(BenchmarkId::new("full/std-cached-key", size), |b| {
            b.iter_batched(
                || data.clone(),
                |mut rows| {
                    rows.sort_by_cached_key(|record| (record.key, record.sequence));
                    black_box(rows);
                },
                BatchSize::LargeInput,
            )
        });
        sorting.bench_function(BenchmarkId::new("full/rivora-cached-key", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        Query::from(rows)
                            .order_by(|record| (record.key, record.sequence))
                            .with_strategy(SortStrategy::CachedKey)
                            .execute(),
                    );
                },
                BatchSize::LargeInput,
            )
        });

        sorting.bench_function(BenchmarkId::new("take-128/rivora", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(
                        Query::from(rows)
                            .order_by(|record| (record.key, record.sequence))
                            .take(128)
                            .execute(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
        sorting.bench_function(BenchmarkId::new("take-128/std-select-nth", size), |b| {
            b.iter_batched(
                || data.clone(),
                |mut rows| {
                    rows.select_nth_unstable_by_key(127, |record| (record.key, record.sequence));
                    rows.truncate(128);
                    rows.sort_by_key(|record| (record.key, record.sequence));
                    black_box(rows);
                },
                BatchSize::LargeInput,
            )
        });
    }
    sorting.finish();

    let mut distinct = c.benchmark_group("workloads/distinct");
    for size in sizes {
        let data = records(size, 4_096);
        distinct.bench_function(BenchmarkId::new("rivora/cardinality-4096", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    black_box(Query::from(rows).distinct_by(|record| record.key).execute());
                },
                BatchSize::LargeInput,
            )
        });
        distinct.bench_function(BenchmarkId::new("std/cardinality-4096", size), |b| {
            b.iter_batched(
                || data.clone(),
                |rows| {
                    let mut seen = HashSet::new();
                    black_box(
                        rows.into_iter()
                            .filter(|record| seen.insert(record.key))
                            .collect::<Vec<_>>(),
                    );
                },
                BatchSize::LargeInput,
            )
        });
    }
    distinct.finish();
}

criterion_group!(benches, workload_benches);
criterion_main!(benches);
