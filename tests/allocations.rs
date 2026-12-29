use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingAllocator;
static ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if ENABLED.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn borrowed_pipeline_and_indexed_joins_allocate_nothing() {
    let items = [1usize, 2, 3, 4, 5, 6];
    let index =
        rivora::JoinIndex::<usize, (usize, usize)>::from_iter([(5, 50), (5, 51)], |row| row.0);
    let mut matches = Vec::with_capacity(2);
    let mut joined_output = Vec::with_capacity(2);
    ALLOCATIONS.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    let sum = rivora::Query::from(items.iter())
        .where_(|item| **item % 2 == 0)
        .select(|item| *item * 3)
        .execute_lazy()
        .sum::<usize>();
    index.write_matches(&5, &mut matches);
    let joined = rivora::Query::from([5usize])
        .inner_join_index(&index, |left| *left)
        .execute_lazy()
        .count();
    ENABLED.store(false, Ordering::Relaxed);

    assert_eq!(sum, 36);
    assert_eq!(matches.len(), 2);
    assert_eq!(joined, 2);
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);

    ALLOCATIONS.store(0, Ordering::Relaxed);
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    rivora::Query::from([5usize])
        .inner_join_index(&index, |left| *left)
        .execute_into(&mut joined_output);
    ENABLED.store(false, Ordering::Relaxed);

    assert_eq!(joined_output.len(), 2);
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);

    ALLOCATIONS.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    let lazy_pipe = rivora::Query::from([3usize, 1, 2])
        .order_by(|item| *item)
        .pipe(|query| query.where_(|_| true).select(|item| item).execute_lazy());
    ENABLED.store(false, Ordering::Relaxed);

    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
    drop(lazy_pipe);

    let rows: Vec<_> = (0..1_000_000usize).rev().collect();
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    let top = rivora::Query::from(rows.iter().copied())
        .order_by(|value| *value)
        .take(8)
        .execute();
    ENABLED.store(false, Ordering::Relaxed);
    assert_eq!(top, (0..8).collect::<Vec<_>>());
    assert!(ALLOCATED_BYTES.load(Ordering::Relaxed) < 4096);

    use std::cell::Cell;
    let visited = Cell::new(0);
    let source = std::iter::from_fn(|| {
        visited.set(visited.get() + 1);
        Some(visited.get())
    });
    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    let empty = rivora::Query::from(source)
        .order_by(|value| *value)
        .take(0)
        .execute();
    ENABLED.store(false, Ordering::Relaxed);
    assert!(empty.is_empty());
    assert_eq!(visited.get(), 0);
    assert_eq!(ALLOCATED_BYTES.load(Ordering::Relaxed), 0);

    ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
    let first = rivora::Query::from(rows.iter())
        .order_by(|value| **value)
        .first();
    ENABLED.store(false, Ordering::Relaxed);
    assert_eq!(first, Some(&0));
    assert_eq!(ALLOCATED_BYTES.load(Ordering::Relaxed), 0);
}
