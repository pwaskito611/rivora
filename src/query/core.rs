use std::any::Any;
use std::cmp::Ordering;
use std::fmt;
use std::time::{Duration, Instant};

/// A value produced by a union of unlike Rust types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Either<L, R> {
    Left(L),
    Right(R),
}

/// A single group produced by [`Query::group_by`].
#[derive(Clone, Debug, PartialEq)]
pub struct Group<K, T> {
    pub key: K,
    pub items: Vec<T>,
}

/// Materialized groups and their stable first-occurrence order.
#[derive(Clone, Debug, PartialEq)]
pub struct Grouped<K, T> {
    pub groups: Vec<Group<K, T>>,
}

impl<K, T> Grouped<K, T> {
    /// Keep only groups for which the predicate succeeds.
    pub fn having<F>(mut self, predicate: F) -> Self
    where
        F: FnMut(&K, &[T]) -> bool,
        K: 'static,
        T: 'static,
    {
        let mut predicate = predicate;
        self.groups.retain(|g| predicate(&g.key, &g.items));
        self
    }

    /// Project every group into a value without changing the key.
    pub fn map_values<U, F>(self, mut projection: F) -> Vec<(K, U)>
    where
        F: FnMut(&K, &[T]) -> U,
        U: 'static,
    {
        self.groups
            .into_iter()
            .map(|group| {
                let value = projection(&group.key, &group.items);
                (group.key, value)
            })
            .collect()
    }

    pub fn project<U, F>(self, projection: F) -> Vec<(K, U)>
    where
        F: FnMut(&K, &[T]) -> U,
        U: 'static,
    {
        self.map_values(projection)
    }

    /// Reduce each group to an accumulator.
    pub fn fold_groups<A, F>(self, initial: A, mut reducer: F) -> Vec<(K, A)>
    where
        A: Clone,
        F: FnMut(A, &T, &K) -> A,
    {
        self.groups
            .into_iter()
            .map(|group| {
                let mut acc = initial.clone();
                for item in &group.items {
                    acc = reducer(acc, item, &group.key);
                }
                (group.key, acc)
            })
            .collect()
    }

    pub fn reduce<A, F>(self, initial: A, reducer: F) -> Vec<(K, A)>
    where
        A: Clone,
        F: FnMut(A, &T, &K) -> A,
    {
        self.fold_groups(initial, reducer)
    }
}

pub(super) type OwnedIter<T> = Box<dyn Iterator<Item = T>>;
pub(super) type SortKey<T> = Box<dyn Fn(&T) -> Box<dyn Any> + 'static>;
pub(super) type SortCompare = Box<dyn Fn(&dyn Any, &dyn Any) -> Ordering + 'static>;
pub(super) struct SortCriterion<T> {
    pub(super) key: SortKey<T>,
    pub(super) compare: SortCompare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    InvalidWindowSize { size: usize, step: usize },
    InvalidChunkSize { size: usize },
}

impl fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            QueryError::InvalidWindowSize { size, step } => write!(
                formatter,
                "window size and step must be positive (size={size}, step={step})"
            ),
            QueryError::InvalidChunkSize { size } => {
                write!(formatter, "chunk size must be positive (size={size})")
            }
        }
    }
}

impl std::error::Error for QueryError {}

/// A consuming query pipeline over an owned iterator.
pub struct Query<T> {
    pub(super) source: OwnedIter<T>,
    pub(super) sort_criteria: Vec<SortCriterion<T>>,
}

/// Human-readable, lightweight query plan.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryExplanation {
    pub mode: &'static str,
    pub sort_criteria: usize,
}

/// Opt-in execution statistics.
///
/// The element counters describe items yielded by the final pipeline, not
/// raw items consumed from the original source.
#[derive(Clone, Debug)]
pub struct Profile<T> {
    pub result: Vec<T>,
    pub source_elements: usize,
    pub traversed_elements: usize,
    pub duration: Duration,
}

impl<T: 'static> Query<T> {
    /// Create a query from any owned or borrowing iterator-backed collection.
    pub fn from<I>(source: I) -> Self
    where
        I: IntoIterator<Item = T>,
        I::IntoIter: 'static,
    {
        Self {
            source: Box::new(source.into_iter()),
            sort_criteria: Vec::new(),
        }
    }
    /// Materialize the pipeline as a `Vec`.
    pub fn execute(self) -> Vec<T> {
        self.apply_sort().source.collect()
    }
    /// Return the remaining pipeline as a boxed lazy iterator.
    pub fn execute_lazy(self) -> OwnedIter<T> {
        self.apply_sort().source
    }
    pub fn explain(&self) -> QueryExplanation {
        QueryExplanation {
            mode: "lazy",
            sort_criteria: self.sort_criteria.len(),
        }
    }
    pub fn profile(mut self) -> Profile<T> {
        self = self.apply_sort();
        let started = Instant::now();
        let mut counted = 0;
        let mut output = Vec::new();
        for item in self.source.by_ref() {
            counted += 1;
            output.push(item);
        }
        let duration = started.elapsed();
        Profile {
            result: output,
            source_elements: counted,
            traversed_elements: counted,
            duration,
        }
    }
}
