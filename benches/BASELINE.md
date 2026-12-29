# Performance baseline

Captured before changing query implementations. Treat these figures as
calibration data, not pass/fail thresholds.

## Environment and method

- Compiler: `rustc 1.101.0 (4fe83d837 2026-12-22)`, LLVM 23.1.8
- Cargo: 1.101.0
- Host: x86_64 Linux 6.8.0-155-Ubuntu, Intel Core i7-8550U, 4 cores / 8 threads
- Criterion 0.5, release bench profile, 10 samples, 100 ms warmup, 300 ms
  target measurement per sample set
- Workload data is deterministic xorshift-generated; records are 128 bytes
  (`u32` key, `u32` sequence, 120-byte payload). `take-128` selects the first
  128 rows of the stable sorted output.
- Criterion's `iter_batched` creates a fresh owned input in setup. Input
  cloning is therefore excluded from latency measurements; operation work
  and result destruction are included.

The existing `hot_paths` benchmark was also run with the same Criterion
settings before adding the workload harness:

| Existing benchmark | Time |
|---|---:|
| `filter_map/rivora` | 3.364–3.430 µs |
| `filter_map/iterators` | 5.503–5.616 µs |
| `join/rivora` | 22.059–22.546 µs |
| `join/iterators` | 65.077–68.203 µs |
| `group/rivora` | 86.421–88.511 µs |
| `group/iterators` | 51.711–53.293 µs |
| `sort/rivora` | 26.783–28.799 µs |
| `sort/iterators` | 4.138–4.437 µs |
| `distinct/rivora` | 126.34–135.56 µs |
| `distinct/iterators` | 123.65–133.01 µs |

## Grouping and sorting latencies

Intervals are Criterion's reported estimates. Integer/string grouping is
measured separately; string grouping clones one prebuilt key per input item.

| Operation / cardinality / key | 4,096 rows | 1,000,000 rows |
|---|---:|---:|
| Group / low / integer | 189.46–194.07 µs | 148.66–155.54 ms |
| Group / low / string | 421.50–428.24 µs | 196.75–211.14 ms |
| Group / high / integer | 554.72–651.32 µs | 565.33–638.30 ms |
| Group / high / string | 1.215–1.285 ms | 1.129–1.189 s |
| Sort / full | 917.97–979.46 µs | 945.42–992.63 ms |
| Sort / take-128 | 118.28–129.04 µs | 133.16–145.06 ms |

## Allocation and peak-live-memory probe

Measured independently from Criterion using
`cargo run --release --example resource_probe -- <rows>` and a counting global
allocator. The table gives `allocations / requested bytes allocated / live
bytes while result retained / peak additional live bytes` (bytes are decimal).
Each operation includes its owned input clone. Prepared source records are
outside the measurement baseline. Grouping output retains records; sorted
output retains all records for full sort and 128 records for top-k.

| Operation | 4,096 rows | 1,000,000 rows |
|---|---:|---:|
| Group / low cardinality | 418 / 2,326,544 / 909,312 / 1,572,880 | 899 / 464,062,480 / 166,217,728 / 329,869,328 |
| Group / high cardinality | 3,686 / 1,699,728 / 888,192 / 1,551,760 | 899,920 / 415,495,952 / 216,181,120 / 379,832,720 |
| Sort / full | 4 / 2,162,688 / 524,288 / 2,162,688 | 4 / 460,000,000 / 128,000,000 / 460,000,000 |
| Sort / take-128 | 10 / 1,181,184 / 16,384 / 1,132,544 | 10 / 272,067,072 / 16,384 / 272,018,432 |

The allocator counts requested sizes and cannot report RSS, allocator
fragmentation, or external process memory. Host contention and this short
Criterion configuration add noise, especially for 4K high-cardinality cases.

## After the implementation

The same harness and settings were rerun against final code after the grouped
sum fix. The original baseline and environment above are retained unchanged.

| Operation / cardinality / key | 4,096 rows | 1,000,000 rows |
|---|---:|---:|
| Group / low / integer | 180.38–183.17 µs | 120.90–126.87 ms |
| Group / low / string | 352.87–401.73 µs | 174.96–184.83 ms |
| Group / high / integer | 473.45–476.84 µs | 521.26–535.42 ms |
| Group / high / string | 1.147–1.188 ms | 1.104–1.183 s |
| Sort / full | 713.76–723.51 µs | 716.16–724.91 ms |
| Sort / take-128 | 108.57–112.10 µs | 16.933–19.468 ms |

| Operation | 4,096 rows: allocs / allocated / live / peak | 1,000,000 rows: allocs / allocated / live / peak |
|---|---:|---:|
| Group / low | 418 / 2,123,792 / 811,008 / 1,370,128 | 899 / 396,478,480 / 134,250,496 / 262,285,328 |
| Group / high | 3,689 / 1,763,232 / 888,192 / 1,482,128 | 899,939 / 450,537,376 / 217,735,552 / 363,561,360 |
| Sort / full | 4 / 2,162,688 / 524,288 / 2,162,688 | 4 / 460,000,000 / 128,000,000 / 460,000,000 |
| Sort / take-128 | 10 / 609,792 / 16,384 / 561,152 | 10 / 128,085,504 / 16,384 / 128,036,864 |

At 1M rows, the top-128 median remains about 87% below the original baseline
and full-sort median about 26% below it. The repeated resource-probe outputs
match the prior post-implementation measurements. These results are
directional: the 10-sample measurement is noisy, and only the stated short
configuration was run.
