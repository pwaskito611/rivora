use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::{KeyedSort, Query, Sorted};

/// Statistics collected at a query trace point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageStats {
    pub name: &'static str,
    /// Items that passed this point.
    pub items: usize,
    /// Time spent pulling through this point, including all upstream work.
    pub elapsed: Duration,
}

/// Shared collector for per-stage statistics. Cloning shares the same data.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    stages: Rc<RefCell<Vec<StageStats>>>,
}

impl Trace {
    /// Create an empty trace collector.
    pub fn new() -> Self {
        Self::default()
    }

    /// Snapshot statistics in the order the trace points were declared.
    pub fn stages(&self) -> Vec<StageStats> {
        self.stages.borrow().clone()
    }
}

impl<I: Iterator> Query<I> {
    /// Record elapsed time and yielded-item counts at this point in the query.
    pub fn trace(self, name: &'static str, trace: &Trace) -> Query<impl Iterator<Item = I::Item>> {
        let stages = Rc::clone(&trace.stages);
        let index = {
            let mut list = stages.borrow_mut();
            list.push(StageStats {
                name,
                items: 0,
                elapsed: Duration::ZERO,
            });
            list.len() - 1
        };
        let mut source = self.source;
        Query::from(std::iter::from_fn(move || {
            let started = Instant::now();
            let item = source.next();
            let mut list = stages.borrow_mut();
            list[index].elapsed += started.elapsed();
            list[index].items += usize::from(item.is_some());
            item
        }))
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn trace(self, name: &'static str, trace: &Trace) -> Query<impl Iterator<Item = I::Item>> {
        self.into_query().trace(name, trace)
    }
}
