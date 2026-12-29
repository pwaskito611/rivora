use super::workspace::SortWorkspace;
use std::cmp::Ordering;
use std::fmt;
use std::time::{Duration, Instant};

/// A value produced by a union of unlike Rust types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Either<L, R> {
    Left(L),
    Right(R),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group<K, T> {
    pub key: K,
    pub items: Vec<T>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grouped<K, T> {
    pub groups: Vec<Group<K, T>>,
}

impl<K, T> Grouped<K, T> {
    pub fn having<F>(mut self, mut predicate: F) -> Self
    where
        F: FnMut(&K, &[T]) -> bool,
    {
        self.groups.retain(|g| predicate(&g.key, &g.items));
        self
    }

    pub fn map_values<U, F>(self, mut projection: F) -> Vec<(K, U)>
    where
        F: FnMut(&K, &[T]) -> U,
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
    {
        self.map_values(projection)
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    InvalidWindowSize { size: usize, step: usize },
    InvalidChunkSize { size: usize },
    GroupKeyOutOfRange { key: usize, groups: usize },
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
            QueryError::GroupKeyOutOfRange { key, groups } => write!(
                formatter,
                "dense group key must be less than group count (key={key}, groups={groups})"
            ),
        }
    }
}

impl std::error::Error for QueryError {}

/// A consuming, statically-dispatched pipeline over an iterator.
pub struct Query<I: Iterator> {
    pub(crate) source: I,
}

/// A deferred grouping builder returned by [`Query::group_by`].
///
/// The source is consumed only when a terminal such as [`collect`](Self::collect),
/// [`count`](Self::count), [`sum`](Self::sum), or [`fold`](Self::fold) is called.
/// Terminals preserve the first-seen order of observed keys. Use
/// [`expected_groups`](Self::expected_groups) to provide a reservation hint and
/// [`with_hasher`](Self::with_hasher) to configure the hasher used by owned
/// result terminals.
///
/// ```
/// use rivora::{GroupWorkspace, Query};
/// use std::collections::hash_map::DefaultHasher;
/// use std::hash::BuildHasherDefault;
///
/// type CustomBuildHasher = BuildHasherDefault<DefaultHasher>;
///
/// let counts = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
///     .group_by(|item| item.0)
///     .expected_groups(2)
///     .with_hasher(CustomBuildHasher::default())
///     .count();
/// assert_eq!(counts, vec![("red", 2), ("blue", 1)]);
///
/// let totals = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
///     .group_by(|item| item.0)
///     .sum(|item| item.1);
/// assert_eq!(totals, vec![("red", 5), ("blue", 4)]);
///
/// let folded = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
///     .group_by(|item| item.0)
///     .fold(|_key| 0, |total, item| *total += item.1);
/// assert_eq!(folded, vec![("red", 5), ("blue", 4)]);
///
/// let mut workspace = GroupWorkspace::<&str, usize>::new();
/// let borrowed = Query::from(vec![("red", 3), ("blue", 4), ("red", 2)])
///     .group_by(|item| item.0)
///     .count_with_workspace(&mut workspace);
/// assert_eq!(borrowed, &[("red", 2), ("blue", 1)]);
/// ```
pub struct GroupQuery<I: Iterator, K, F, S = std::collections::hash_map::RandomState> {
    pub(crate) source: I,
    pub(crate) key: F,
    pub(crate) expected_groups: Option<usize>,
    pub(crate) hasher: S,
    pub(crate) marker: std::marker::PhantomData<fn() -> K>,
}

/// A query with deferred ordering, stable by default.
///
/// Consume it with a terminal or iterator operation. Call [`unstable`](Self::unstable)
/// to opt out of stable ordering for equal comparisons.
pub struct Sorted<I: Iterator, C> {
    pub(crate) source: I,
    pub(crate) sorter: C,
    pub(crate) stable: bool,
}

#[doc(hidden)]
pub trait KeyedSort<T> {
    type Key;
    fn key(&mut self, item: &T) -> Self::Key;
    fn compare(
        &mut self,
        left_item: &T,
        left: &Self::Key,
        right_item: &T,
        right: &Self::Key,
    ) -> Ordering;
    fn criteria_count(&self) -> usize {
        1
    }
}

#[doc(hidden)]
pub struct SortedIter<I: Iterator, C: KeyedSort<I::Item>> {
    source: Option<I>,
    sorter: Option<C>,
    sorted: Option<std::vec::IntoIter<(I::Item, C::Key)>>,
    stable: bool,
}

impl<I: Iterator, C: KeyedSort<I::Item>> SortedIter<I, C> {
    fn new(source: I, sorter: C, stable: bool) -> Self {
        Self {
            source: Some(source),
            sorter: Some(sorter),
            sorted: None,
            stable,
        }
    }

    fn initialize(&mut self) {
        if self.sorted.is_some() {
            return;
        }
        let source = self.source.as_mut().expect("sorted source available");
        let sorter = self.sorter.as_mut().expect("sorted comparator available");
        let mut keyed: Vec<_> = source
            .by_ref()
            .map(|item| {
                let key = sorter.key(&item);
                (item, key)
            })
            .collect();
        if self.stable {
            keyed.sort_by(|(left_item, left), (right_item, right)| {
                sorter.compare(left_item, left, right_item, right)
            });
        } else {
            keyed.sort_unstable_by(|(left_item, left), (right_item, right)| {
                sorter.compare(left_item, left, right_item, right)
            });
        }
        self.sorted = Some(keyed.into_iter());
        self.source = None;
        self.sorter = None;
    }
}

impl<I: Iterator, C: KeyedSort<I::Item>> Iterator for SortedIter<I, C> {
    type Item = I::Item;

    fn next(&mut self) -> Option<Self::Item> {
        self.initialize();
        self.sorted.as_mut()?.next().map(|(item, _)| item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if let Some(sorted) = &self.sorted {
            sorted.size_hint()
        } else if let Some(source) = &self.source {
            source.size_hint()
        } else {
            (0, Some(0))
        }
    }
}

impl<I: Iterator, C: KeyedSort<I::Item>> std::iter::FusedIterator for SortedIter<I, C> {}

#[derive(Clone, Debug, PartialEq)]
pub struct QueryExplanation {
    pub mode: &'static str,
    pub sort_criteria: usize,
}

#[derive(Clone, Debug)]
pub struct Profile<T> {
    pub result: Vec<T>,
    pub traversed_elements: usize,
    pub duration: Duration,
}

impl Query<std::iter::Empty<()>> {
    /// Create a query from any iterator source, including borrowed iterators.
    pub fn from<S: IntoIterator>(source: S) -> Query<S::IntoIter> {
        Query {
            source: source.into_iter(),
        }
    }
}

impl<I: Iterator> Query<I> {
    /// Collect all remaining items, reserving from the iterator's size hint.
    pub fn execute(self) -> Vec<I::Item> {
        let mut output = Vec::with_capacity(self.source.size_hint().0);
        output.extend(self.source);
        output
    }

    /// Append all remaining items to a caller-owned vector.
    pub fn execute_into(self, output: &mut Vec<I::Item>) {
        output.reserve(self.source.size_hint().0);
        output.extend(self.source);
    }

    /// Return the concrete, lazy iterator without collecting or boxing.
    pub fn execute_lazy(self) -> I {
        self.source
    }

    /// Erase the iterator type explicitly. The source and item must be static.
    pub fn boxed(self) -> Query<Box<dyn Iterator<Item = I::Item> + 'static>>
    where
        I: 'static,
        I::Item: 'static,
    {
        Query {
            source: Box::new(self.source),
        }
    }

    pub fn explain(&self) -> QueryExplanation {
        QueryExplanation {
            mode: "lazy",
            sort_criteria: 0,
        }
    }

    pub fn profile(self) -> Profile<I::Item> {
        let started = Instant::now();
        let result = self.execute();
        let traversed_elements = result.len();
        Profile {
            result,
            traversed_elements,
            duration: started.elapsed(),
        }
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub(crate) fn into_query(self) -> Query<SortedIter<I, C>> {
        Query::from(self.sorted_iter())
    }

    fn sorted_iter(self) -> SortedIter<I, C> {
        SortedIter::new(self.source, self.sorter, self.stable)
    }

    pub fn execute(self) -> Vec<I::Item> {
        let lower = self.source.size_hint().0;
        let mut output = Vec::with_capacity(lower);
        output.extend(self.sorted_iter());
        output
    }

    pub fn execute_into(self, output: &mut Vec<I::Item>) {
        output.reserve(self.source.size_hint().0);
        output.extend(self.sorted_iter());
    }

    /// Sort into caller-reused keyed storage and append to `output`.
    pub fn execute_with_workspace(
        self,
        workspace: &mut SortWorkspace<I::Item, C::Key>,
        output: &mut Vec<I::Item>,
    ) {
        workspace.clear();
        workspace.reserve(self.source.size_hint().0);
        let mut sorter = self.sorter;
        workspace.entries.extend(self.source.map(|item| {
            let key = sorter.key(&item);
            (item, key)
        }));
        if self.stable {
            workspace
                .entries
                .sort_by(|(left_item, left), (right_item, right)| {
                    sorter.compare(left_item, left, right_item, right)
                });
        } else {
            workspace
                .entries
                .sort_unstable_by(|(left_item, left), (right_item, right)| {
                    sorter.compare(left_item, left, right_item, right)
                });
        }
        output.extend(workspace.entries.drain(..).map(|(item, _)| item));
    }

    pub fn execute_lazy(self) -> SortedIter<I, C> {
        self.sorted_iter()
    }

    pub fn boxed(self) -> Query<Box<dyn Iterator<Item = I::Item> + 'static>>
    where
        I: 'static,
        I::Item: 'static,
        C: KeyedSort<I::Item> + 'static,
    {
        Query {
            source: Box::new(self.sorted_iter()),
        }
    }

    pub fn explain(&self) -> QueryExplanation {
        QueryExplanation {
            mode: if self.stable {
                "stable-sort"
            } else {
                "unstable-sort"
            },
            sort_criteria: self.sorter.criteria_count(),
        }
    }

    pub fn profile(self) -> Profile<I::Item> {
        let started = Instant::now();
        let result = self.execute();
        let traversed_elements = result.len();
        Profile {
            result,
            traversed_elements,
            duration: started.elapsed(),
        }
    }
}
