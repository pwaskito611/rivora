use rivora::Query;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Metered;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

fn add_live(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::SeqCst) + size;
    PEAK.fetch_max(live, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Metered {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            add_live(layout.size());
            ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
            ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::SeqCst);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            if new_size >= layout.size() {
                add_live(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
            ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
            ALLOCATED_BYTES.fetch_add(new_size, Ordering::SeqCst);
        }
        new_ptr
    }
}

#[global_allocator]
static ALLOCATOR: Metered = Metered;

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
            Record {
                key: (state as usize % cardinality) as u32,
                sequence: sequence as u32,
                payload: [state as u8; 120],
            }
        })
        .collect()
}

fn measure<T>(name: &str, action: impl FnOnce() -> T) {
    let baseline = LIVE.load(Ordering::SeqCst);
    ALLOCATIONS.store(0, Ordering::SeqCst);
    ALLOCATED_BYTES.store(0, Ordering::SeqCst);
    PEAK.store(baseline, Ordering::SeqCst);
    let result = black_box(action());
    let live = LIVE.load(Ordering::SeqCst).saturating_sub(baseline);
    let peak = PEAK.load(Ordering::SeqCst).saturating_sub(baseline);
    println!(
        "{name}: allocations={} allocated_bytes={} live_result_bytes={} peak_extra_bytes={}",
        ALLOCATIONS.load(Ordering::SeqCst),
        ALLOCATED_BYTES.load(Ordering::SeqCst),
        live,
        peak
    );
    drop(result);
}

fn main() {
    let size = std::env::args()
        .nth(1)
        .map(|value| value.parse::<usize>().expect("size must be an integer"))
        .unwrap_or(4_096);
    for (cardinality, label) in [(64, "low"), (size, "high")] {
        let data = records(size, cardinality);
        measure(&format!("group/{size}/{label}"), || {
            let rows = data.clone();
            Query::from(rows).group_by(|record| record.key).collect()
        });
    }
    let data = records(size, size);
    measure(&format!("sort/{size}/full"), || {
        let rows = data.clone();
        Query::from(rows)
            .order_by(|record| (record.key, record.sequence))
            .execute()
    });
    measure(&format!("sort/{size}/take-128"), || {
        let rows = data.clone();
        Query::from(rows)
            .order_by(|record| (record.key, record.sequence))
            .take(128)
            .execute()
    });
}
