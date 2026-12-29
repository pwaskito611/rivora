# Rivora versus standard-library workloads

## Method

- Run: `cargo bench --bench workloads -- --sample-size 10 --warm-up-time 0.1 --measurement-time 0.3`
- Compiler: `rustc 1.101.0 (4fe83d837 2026-12-22)`, LLVM 23.1.8; Cargo 1.101.0; Criterion 0.5; optimized bench profile.
- Host: x86_64 Linux 6.8.0-155-generic, Intel Core i7-8550U @ 1.80 GHz, 8 logical CPUs. Gnuplot was unavailable; Criterion used its plotters backend.
- Records are deterministic xorshift-generated 128-byte values (`u32` key, `u32` sequence, 120-byte payload). Each workload runs at 4,096 and 1,000,000 rows. `iter_batched` clones owned inputs during setup, outside measured time. The join fixtures are prepared before timing and use borrowed rows. Operations and result materialization are timed; outputs are passed to `black_box`.
- The standard-library implementations use `Vec`, `HashMap`, `HashSet`, sorting, and iterator adapters only. They preserve the compared Rivora output semantics and first-seen order.

## Results

Values are Criterion's reported point estimate, followed by its interval. The ratio is the point estimate `Rivora / std`; values above 1 mean the std baseline was faster. Units are shown per column.

| Workload | 4K Rivora | 4K std | Ratio | 1M Rivora | 1M std | Ratio |
|---|---:|---:|---:|---:|---:|---:|
| Filter + map | 11.55 µs [10.10–12.97] | 7.35 µs [7.26–7.48] | 1.57× | 16.10 ms [15.78–16.49] | 24.71 ms [21.42–28.09] | 0.65× |
| Group, low, integer | 209.98 µs [207.32–214.48] | 201.90 µs [199.89–205.97] | 1.04× | 154.08 ms [150.61–158.26] | 161.12 ms [154.46–167.26] | 0.96× |
| Group, low, String | 459.35 µs [452.96–465.46] | 410.06 µs [402.69–419.78] | 1.12× | 237.40 ms [229.22–246.15] | 179.39 ms [171.80–186.95] | 1.32× |
| Group, high, integer | 668.78 µs [626.41–753.24] | 520.60 µs [498.55–563.13] | 1.28× | 543.46 ms [528.80–560.74] | 394.94 ms [375.80–415.97] | 1.38× |
| Group, high, String | 1.568 ms [1.512–1.629] | 1.383 ms [1.322–1.431] | 1.13× | 1.273 s [1.213–1.345] | 1.358 s [1.319–1.400] | 0.94× |
| Join, hash index | 352.02 µs [335.45–364.99] | 244.92 µs [206.43–288.96] | 1.44× | 227.96 ms [199.51–257.54] | 176.79 ms [165.08–188.19] | 1.29× |
| Full sort, 128-byte records | 1.165 ms [1.142–1.200] | 567.06 µs [559.00–582.45] | 2.05× | 743.60 ms [703.42–818.03] | 537.27 ms [478.46–598.27] | 1.38× |
| Top 128 | 116.85 µs [115.13–118.92] | 52.73 µs [51.81–54.54] | 2.22× | 26.55 ms [25.80–27.24] | 37.95 ms [37.18–38.90] | 0.70× |
| Distinct, 4,096 keys | 283.24 µs [270.71–308.48] | 213.21 µs [212.05–215.60] | 1.33× | 35.67 ms [35.01–36.51] | 38.39 ms [36.22–41.90] | 0.93× |

## Workload details and caveats

- Filter/map keeps rows where `key % 4 == 0`, then projects `(sequence, key * 2)`.
- Grouping uses 64 low-cardinality keys or `size` high-cardinality keys. String keys are prebuilt outside the timed section; both implementations clone the selected `String` per row. The std baseline uses a `HashMap` for group positions and an ordered vector of groups.
- Join uses unique keys on both sides, producing exactly one result per left row and avoiding multiplicative output growth. Rivora builds its hash join index; the std baseline builds a reserved `HashMap<u32, &Record>`. This fixture compares one-to-one hash lookup, not duplicate-key join behavior. It is not the nested-loop comparison from the older `hot_paths` benchmark.
- Full sort compares Rivora's stable `order_by((key, sequence))` with std `sort_by_key` on the same pair. The sequence makes the ordering key unique.
- Top-128 returns the same first 128 sorted rows. Rivora's stable `Sorted::take` uses a bounded heap, with O(n log k) work and O(k) auxiliary storage. The std baseline uses `select_nth_unstable_by_key` over the owned input, truncates to 128, then sorts that prefix: expected O(n + k log k) work, but it mutates and retains the full O(n) input allocation during selection. This is intentionally a comparison of different algorithms and memory strategies, not a like-for-like implementation.
- Distinct keeps the first row for each of 4,096 integer keys, using `distinct_by` versus `HashSet::insert` inside a std iterator filter.
- These short 10-sample runs are directional, not thresholds. For large inputs, Criterion warned that the 300 ms target could not cover 10 samples and scaled the estimated collection time upward. Some intervals are broad, especially for join and sorting; host contention can affect results. The final harness was not rerun for repeatability, and no allocation/RSS measurement was performed.
