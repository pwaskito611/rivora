//! Lazy, owned, in-memory query pipelines.
//!
//! `Query<T>` is a consuming fluent builder. Streaming methods create boxed
//! owned iterators and are evaluated only when the query is executed.

use std::any::Any;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;
use std::ops::Add;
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

type OwnedIter<T> = Box<dyn Iterator<Item = T>>;
type SortKey<T> = Box<dyn Fn(&T) -> Box<dyn Any> + 'static>;
type SortCompare = Box<dyn Fn(&dyn Any, &dyn Any) -> Ordering + 'static>;
struct SortCriterion<T> {
    key: SortKey<T>,
    compare: SortCompare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    InvalidWindowSize { size: usize, step: usize },
}

impl fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            QueryError::InvalidWindowSize { size, step } => write!(
                formatter,
                "window size and step must be positive (size={size}, step={step})"
            ),
        }
    }
}

impl std::error::Error for QueryError {}

/// A consuming query pipeline over an owned iterator.
pub struct Query<T> {
    source: OwnedIter<T>,
    sort_criteria: Vec<SortCriterion<T>>,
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

    /// Keep items accepted by the predicate.
    pub fn where_<F>(self, predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        self.filter(predicate)
    }

    /// Alias for `where_` using the familiar iterator name.
    pub fn filter<F>(self, mut predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.filter(move |item| predicate(item))),
            sort_criteria: this.sort_criteria,
        }
    }

    /// Transform every item.
    pub fn select<U, F>(self, projection: F) -> Query<U>
    where
        U: 'static,
        F: FnMut(T) -> U + 'static,
    {
        let this = self.apply_sort();
        Query {
            source: Box::new(this.source.map(projection)),
            sort_criteria: Vec::new(),
        }
    }

    /// Alias for [`Query::select`].
    pub fn project<U, F>(self, projection: F) -> Query<U>
    where
        U: 'static,
        F: FnMut(T) -> U + 'static,
    {
        self.select(projection)
    }

    /// Alias for [`Query::select`].
    pub fn pluck<U, F>(self, projection: F) -> Query<U>
    where
        U: 'static,
        F: FnMut(T) -> U + 'static,
    {
        self.select(projection)
    }

    /// Keep values inside an inclusive key range.
    pub fn bounds<K, F>(self, min: K, max: K, mut selector: F) -> Self
    where
        K: Ord + 'static,
        F: FnMut(&T) -> K + 'static,
    {
        self.filter(move |item| {
            let key = selector(item);
            key >= min && key <= max
        })
    }

    /// Keep values between the bounds with a key selector.
    pub fn where_between<K, F>(self, min: K, max: K, selector: F) -> Self
    where
        K: Ord + 'static,
        F: FnMut(&T) -> K + 'static,
    {
        self.bounds(min, max, selector)
    }

    /// Keep items whose selected key belongs to `values`.
    pub fn where_in<K, I, F>(self, values: I, mut selector: F) -> Self
    where
        K: Eq + Hash + 'static,
        I: IntoIterator<Item = K>,
        I::IntoIter: 'static,
        F: FnMut(&T) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut values = values.into_iter();
        let mut set: Option<HashSet<K>> = None;
        let source = this.source.filter(move |item| {
            if set.is_none() {
                set = Some(values.by_ref().collect());
            }
            set.as_ref()
                .is_some_and(|set| set.contains(&selector(item)))
        });
        Self {
            source: Box::new(source),
            sort_criteria: this.sort_criteria,
        }
    }

    /// Keep items whose selected key is absent from `values`.
    pub fn where_not_in<K, I, F>(self, values: I, mut selector: F) -> Self
    where
        K: Eq + Hash + 'static,
        I: IntoIterator<Item = K>,
        I::IntoIter: 'static,
        F: FnMut(&T) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut values = values.into_iter();
        let mut set: Option<HashSet<K>> = None;
        let source = this.source.filter(move |item| {
            if set.is_none() {
                set = Some(values.by_ref().collect());
            }
            set.as_ref()
                .is_some_and(|set| !set.contains(&selector(item)))
        });
        Self {
            source: Box::new(source),
            sort_criteria: this.sort_criteria,
        }
    }

    /// Identity-key convenience for [`Query::where_in`].
    pub fn where_in_values<I>(self, values: I) -> Self
    where
        T: Eq + Hash + Clone,
        I: IntoIterator<Item = T>,
        I::IntoIter: 'static,
    {
        self.where_in(values, |item| item.clone())
    }

    /// Identity-key convenience for [`Query::where_not_in`].
    pub fn where_not_in_values<I>(self, values: I) -> Self
    where
        T: Eq + Hash + Clone,
        I: IntoIterator<Item = T>,
        I::IntoIter: 'static,
    {
        self.where_not_in(values, |item| item.clone())
    }

    pub fn take(self, count: usize) -> Self {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.take(count)),
            sort_criteria: this.sort_criteria,
        }
    }
    pub fn limit(self, count: usize) -> Self {
        self.take(count)
    }

    pub fn drop(self, count: usize) -> Self {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.skip(count)),
            sort_criteria: this.sort_criteria,
        }
    }
    pub fn offset(self, count: usize) -> Self {
        self.drop(count)
    }

    pub fn take_while<F>(self, mut predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.take_while(move |item| predicate(item))),
            sort_criteria: this.sort_criteria,
        }
    }

    pub fn skip_while<F>(self, mut predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        let this = self.apply_sort();
        let mut skipping = true;
        let mut source = this.source;
        let iter = std::iter::from_fn(move || {
            loop {
                if let Some(item) = source.next() {
                    if skipping && predicate(&item) {
                        continue;
                    }
                    skipping = false;
                    return Some(item);
                }
                return None;
            }
        });
        Self {
            source: Box::new(iter),
            sort_criteria: this.sort_criteria,
        }
    }

    /// Remove duplicate items.
    pub fn distinct(self) -> Self
    where
        T: Clone + Eq + Hash,
    {
        self.distinct_by(|item: &T| item.clone())
    }

    /// Remove duplicate items using a hashable key.
    pub fn distinct_by<K, F>(self, mut key: F) -> Self
    where
        K: Eq + Hash + 'static,
        F: FnMut(&T) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut seen = HashSet::<K>::new();
        Self {
            source: Box::new(this.source.filter(move |item| seen.insert(key(item)))),
            sort_criteria: this.sort_criteria,
        }
    }

    /// Cross join, yielding `(left, right)` pairs in left-then-right order.
    pub fn cross_join<U>(self, other: impl IntoIterator<Item = U> + 'static) -> Query<(T, U)>
    where
        T: Clone,
        U: Clone + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut state: Option<std::vec::IntoIter<(T, U)>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let right_items: Vec<U> = right.by_ref().collect();
                let mut out = Vec::new();
                for left_item in left.by_ref() {
                    for right_item in &right_items {
                        out.push((left_item.clone(), right_item.clone()));
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    /// Cross join with a caller-provided combination function.
    pub fn cross_join_with<U, V, F>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        combine: F,
    ) -> Query<V>
    where
        T: Clone,
        U: Clone + 'static,
        V: 'static,
        F: FnMut(T, U) -> V + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut state: Option<std::vec::IntoIter<V>> = None;
        let mut combine = combine;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let right_items: Vec<U> = right.by_ref().collect();
                let mut out = Vec::new();
                for left_item in left.by_ref() {
                    for right_item in &right_items {
                        out.push(combine(left_item.clone(), right_item.clone()));
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    /// Inner equi-join, preserving left and right duplicate order.
    pub fn inner_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<(T, U)>
    where
        T: Clone,
        U: Clone + 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut left_key = left_key;
        let mut right_key = right_key;
        let mut state: Option<std::vec::IntoIter<(T, U)>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let right_items: Vec<U> = right.by_ref().collect();
                let mut index: HashMap<K, Vec<U>> = HashMap::new();
                for item in right_items {
                    let key = right_key(&item);
                    index.entry(key).or_default().push(item);
                }
                let mut out = Vec::new();
                for item in left.by_ref() {
                    let key = left_key(&item);
                    if let Some(matches) = index.get(&key) {
                        for right_item in matches {
                            out.push((item.clone(), right_item.clone()));
                        }
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    pub fn inner_join_with<U, V, K, LF, RF, C>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<V>
    where
        T: Clone,
        U: Clone + 'static,
        V: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
        C: FnMut(T, U) -> V + 'static,
    {
        let joined = self.inner_join(other, left_key, right_key);
        joined.select(move |(l, r)| combine(l, r))
    }

    pub fn left_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<(T, Option<U>)>
    where
        T: Clone,
        U: Clone + 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut left_key = left_key;
        let mut right_key = right_key;
        let mut state: Option<std::vec::IntoIter<(T, Option<U>)>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let right_items: Vec<U> = right.by_ref().collect();
                let mut index: HashMap<K, Vec<U>> = HashMap::new();
                for item in right_items {
                    let key = right_key(&item);
                    index.entry(key).or_default().push(item);
                }
                let mut out = Vec::new();
                for item in left.by_ref() {
                    match index.get(&left_key(&item)) {
                        Some(matches) => {
                            for r in matches {
                                out.push((item.clone(), Some(r.clone())));
                            }
                        }
                        None => out.push((item.clone(), None)),
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    pub fn left_join_with<U, V, K, LF, RF, C>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<V>
    where
        T: Clone,
        U: Clone + 'static,
        V: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
        C: FnMut(T, Option<U>) -> V + 'static,
    {
        self.left_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn right_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<(Option<T>, U)>
    where
        T: Clone,
        U: Clone + 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut left_key = left_key;
        let mut right_key = right_key;
        let mut state: Option<std::vec::IntoIter<(Option<T>, U)>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let left_items: Vec<T> = left.by_ref().collect();
                let mut index: HashMap<K, Vec<T>> = HashMap::new();
                for item in left_items {
                    let key = left_key(&item);
                    index.entry(key).or_default().push(item);
                }
                let mut out = Vec::new();
                for r in right.by_ref() {
                    match index.get(&right_key(&r)) {
                        Some(matches) => {
                            for l in matches {
                                out.push((Some(l.clone()), r.clone()));
                            }
                        }
                        None => out.push((None, r.clone())),
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    pub fn right_join_with<U, V, K, LF, RF, C>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<V>
    where
        T: Clone,
        U: Clone + 'static,
        V: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
        C: FnMut(Option<T>, U) -> V + 'static,
    {
        self.right_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn full_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<(Option<T>, Option<U>)>
    where
        T: Clone,
        U: Clone + 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut left_key = left_key;
        let mut right_key = right_key;
        let mut state: Option<std::vec::IntoIter<(Option<T>, Option<U>)>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let left_items: Vec<T> = left.by_ref().collect();
                let right_items: Vec<U> = right.by_ref().collect();
                let mut right_index: HashMap<K, Vec<(usize, U)>> = HashMap::new();
                for (i, r) in right_items.iter().enumerate() {
                    right_index
                        .entry(right_key(r))
                        .or_default()
                        .push((i, r.clone()));
                }
                let mut emitted_right = vec![false; right_items.len()];
                let mut out = Vec::new();
                for l in &left_items {
                    if let Some(matches) = right_index.get(&left_key(l)) {
                        for (i, r) in matches {
                            emitted_right[*i] = true;
                            out.push((Some(l.clone()), Some(r.clone())));
                        }
                    } else {
                        out.push((Some(l.clone()), None));
                    }
                }
                for (i, r) in right_items.into_iter().enumerate() {
                    if !emitted_right[i] {
                        out.push((None, Some(r)));
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    pub fn full_join_with<U, V, K, LF, RF, C>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<V>
    where
        T: Clone,
        U: Clone + 'static,
        V: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
        C: FnMut(Option<T>, Option<U>) -> V + 'static,
    {
        self.full_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn semi_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        mut left_key: LF,
        right_key: RF,
    ) -> Self
    where
        U: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let mut right_key = right_key;
        let mut keys: Option<HashSet<K>> = None;
        Self {
            source: Box::new(this.source.filter(move |l| {
                if keys.is_none() {
                    keys = Some(right.by_ref().map(|r| right_key(&r)).collect());
                }
                keys.as_ref()
                    .is_some_and(|keys| keys.contains(&left_key(l)))
            })),
            sort_criteria: this.sort_criteria,
        }
    }

    pub fn anti_join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        mut left_key: LF,
        right_key: RF,
    ) -> Self
    where
        U: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let mut right_key = right_key;
        let mut keys: Option<HashSet<K>> = None;
        Self {
            source: Box::new(this.source.filter(move |l| {
                if keys.is_none() {
                    keys = Some(right.by_ref().map(|r| right_key(&r)).collect());
                }
                keys.as_ref()
                    .is_some_and(|keys| !keys.contains(&left_key(l)))
            })),
            sort_criteria: this.sort_criteria,
        }
    }

    pub fn join<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<(T, U)>
    where
        T: Clone,
        U: Clone + 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        self.inner_join(other, left_key, right_key)
    }

    /// Group items by key, preserving the first occurrence of each key.
    pub fn group_by<K, F>(self, mut key: F) -> Grouped<K, T>
    where
        K: Hash + Eq + Clone + 'static,
        F: FnMut(&T) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut lookup: HashMap<K, usize> = HashMap::new();
        let mut groups: Vec<Group<K, T>> = Vec::new();
        for item in this.source {
            let k = key(&item);
            if let Some(&i) = lookup.get(&k) {
                groups[i].items.push(item);
            } else {
                lookup.insert(k.clone(), groups.len());
                groups.push(Group {
                    key: k,
                    items: vec![item],
                });
            }
        }
        Grouped { groups }
    }

    /// Sort by a key; equal keys retain their existing relative order.
    pub fn order_by<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                a.cmp(b)
            }),
        });
        self
    }

    pub fn order_by_desc<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                b.cmp(a)
            }),
        });
        self
    }

    /// Stable secondary sort criterion; previous criteria take precedence.
    pub fn then_by<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                a.cmp(b)
            }),
        });
        self
    }

    pub fn then_by_desc<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                b.cmp(a)
            }),
        });
        self
    }

    pub fn sort_by<K, F>(self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.order_by(key)
    }

    fn apply_sort(mut self) -> Self {
        if self.sort_criteria.is_empty() {
            return self;
        }
        let mut source = self.source;
        let criteria = std::mem::take(&mut self.sort_criteria);
        let mut state: Option<std::vec::IntoIter<T>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let mut items: Vec<T> = source.by_ref().collect();
                for criterion in criteria.iter().rev() {
                    let mut keyed: Vec<(T, Box<dyn Any>)> = items
                        .drain(..)
                        .map(|item| {
                            let key = (criterion.key)(&item);
                            (item, key)
                        })
                        .collect();
                    keyed.sort_by(|(a_item, a), (b_item, b)| {
                        let ordering = (criterion.compare)(a.as_ref(), b.as_ref());
                        let _ = (a_item, b_item);
                        ordering
                    });
                    items = keyed.into_iter().map(|(item, _)| item).collect();
                }
                state = Some(items.into_iter());
            }
            state.as_mut()?.next()
        });
        self.source = Box::new(iter);
        self
    }

    pub fn union<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        left_key: LF,
        right_key: RF,
    ) -> Query<Either<T, U>>
    where
        U: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut left = this.source;
        let mut right = other.into_iter();
        let mut left_key = left_key;
        let mut right_key = right_key;
        let mut state: Option<std::vec::IntoIter<Either<T, U>>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for item in left.by_ref() {
                    let k = left_key(&item);
                    if seen.insert(k) {
                        out.push(Either::Left(item));
                    }
                }
                for item in right.by_ref() {
                    let k = right_key(&item);
                    if seen.insert(k) {
                        out.push(Either::Right(item));
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Query::from(iter)
    }

    pub fn union_all<U, I>(self, other: I) -> Query<Either<T, U>>
    where
        U: 'static,
        I: IntoIterator<Item = U>,
        I::IntoIter: 'static,
    {
        let this = self.apply_sort();
        Query::from(
            this.source
                .map(Either::Left)
                .chain(other.into_iter().map(Either::Right)),
        )
    }

    pub fn intersect<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        mut left_key: LF,
        right_key: RF,
    ) -> Query<T>
    where
        U: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let mut right_key = right_key;
        let mut seen = HashSet::new();
        let mut right_set: Option<HashSet<K>> = None;
        let iter = this.source.filter(move |item| {
            if right_set.is_none() {
                right_set = Some(right.by_ref().map(|item| right_key(&item)).collect());
            }
            let k = left_key(item);
            right_set.as_ref().is_some_and(|right| right.contains(&k)) && seen.insert(k)
        });
        Query {
            source: Box::new(iter),
            sort_criteria: Vec::new(),
        }
    }

    pub fn except<U, K, LF, RF>(
        self,
        other: impl IntoIterator<Item = U> + 'static,
        mut left_key: LF,
        right_key: RF,
    ) -> Query<T>
    where
        U: 'static,
        K: Hash + Eq + Clone + 'static,
        LF: FnMut(&T) -> K + 'static,
        RF: FnMut(&U) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let mut right_key = right_key;
        let mut seen = HashSet::new();
        let mut right_set: Option<HashSet<K>> = None;
        let iter = this.source.filter(move |item| {
            if right_set.is_none() {
                right_set = Some(right.by_ref().map(|item| right_key(&item)).collect());
            }
            let k = left_key(item);
            right_set.as_ref().is_some_and(|right| !right.contains(&k)) && seen.insert(k)
        });
        Query {
            source: Box::new(iter),
            sort_criteria: Vec::new(),
        }
    }

    /// One-pass per-key reduction.
    pub fn group_fold<K, A, KF, RF>(self, mut key: KF, initial: A, mut reducer: RF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone + 'static,
        A: Clone,
        KF: FnMut(&T) -> K,
        RF: FnMut(A, T) -> A,
    {
        let mut lookup: HashMap<K, usize> = HashMap::new();
        let mut out: Vec<(K, A)> = Vec::new();
        for item in self.apply_sort().source {
            let k = key(&item);
            if let Some(&i) = lookup.get(&k) {
                out[i].1 = reducer(out[i].1.clone(), item);
            } else {
                lookup.insert(k.clone(), out.len());
                let acc = reducer(initial.clone(), item);
                out.push((k, acc));
            }
        }
        out
    }

    /// Aggregate whole groups, preserving first-occurrence key order.
    pub fn aggregate_by<K, A, KF, AF>(self, key: KF, mut aggregate: AF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone + 'static,
        A: 'static,
        KF: FnMut(&T) -> K + 'static,
        AF: FnMut(&K, &[T]) -> A,
    {
        let groups = self.group_by(key);
        groups.map_values(|key, items| aggregate(key, items))
    }

    /// Reduce to a final accumulator.
    pub fn aggregate<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, T) -> A,
    {
        self.apply_sort().source.fold(initial, reducer)
    }

    pub fn fold<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, T) -> A,
    {
        self.aggregate(initial, reducer)
    }

    pub fn fold_while<A, C, R>(self, initial: A, mut continue_fn: C, mut reducer: R) -> A
    where
        C: FnMut(&A, &T) -> bool,
        R: FnMut(A, T) -> A,
    {
        let mut acc = initial;
        for item in self.apply_sort().source {
            if !continue_fn(&acc, &item) {
                break;
            }
            acc = reducer(acc, item);
        }
        acc
    }

    pub fn scan<U, F>(self, initial: U, mut reducer: F) -> Query<U>
    where
        U: Clone + 'static,
        F: FnMut(U, T) -> U + 'static,
    {
        let mut source = self.apply_sort().source;
        let mut acc = initial;
        let mut first = true;
        let iter = std::iter::from_fn(move || {
            if first {
                first = false;
                Some(acc.clone())
            } else {
                let item = source.next()?;
                acc = reducer(acc.clone(), item);
                Some(acc.clone())
            }
        });
        Query::from(iter)
    }

    pub fn sum(self) -> Option<T>
    where
        T: Copy + Add<Output = T> + Default,
    {
        let mut found = false;
        let mut sum = T::default();
        for item in self.apply_sort().source {
            found = true;
            sum = sum + item;
        }
        found.then_some(sum)
    }

    pub fn mean(self) -> Option<f64>
    where
        T: Copy + Into<f64>,
    {
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for item in self.apply_sort().source {
            sum += item.into();
            count += 1;
        }
        (count != 0).then_some(sum / count as f64)
    }
    pub fn average(self) -> Option<f64>
    where
        T: Copy + Into<f64>,
    {
        self.mean()
    }

    pub fn min(self) -> Option<T>
    where
        T: Ord,
    {
        let mut source = self.apply_sort().source;
        source
            .next()
            .map(|first| source.fold(first, |a, b| if b < a { b } else { a }))
    }
    pub fn max(self) -> Option<T>
    where
        T: Ord,
    {
        let mut source = self.apply_sort().source;
        source
            .next()
            .map(|first| source.fold(first, |a, b| if b > a { b } else { a }))
    }

    pub fn min_by<K, F>(self, mut key: F) -> Option<T>
    where
        K: Ord,
        F: FnMut(&T) -> K,
    {
        let mut best: Option<T> = None;
        let mut best_key: Option<K> = None;
        for item in self.apply_sort().source {
            let item_key = key(&item);
            let keep = match &best_key {
                None => true,
                Some(b) => item_key.cmp(b).is_lt(),
            };
            if keep {
                best_key = Some(item_key);
                best = Some(item);
            }
        }
        best
    }

    pub fn max_by<K, F>(self, mut key: F) -> Option<T>
    where
        K: Ord,
        F: FnMut(&T) -> K,
    {
        let mut best: Option<T> = None;
        let mut best_key: Option<K> = None;
        for item in self.apply_sort().source {
            let item_key = key(&item);
            let keep = match &best_key {
                None => true,
                Some(b) => item_key.cmp(b).is_gt(),
            };
            if keep {
                best_key = Some(item_key);
                best = Some(item);
            }
        }
        best
    }

    pub fn count_by<K, F>(self, mut key: F) -> Vec<(K, usize)>
    where
        K: Hash + Eq + Clone + 'static,
        F: FnMut(&T) -> K,
    {
        let mut lookup: HashMap<K, usize> = HashMap::new();
        let mut out: Vec<(K, usize)> = Vec::new();
        for item in self.apply_sort().source {
            let k = key(&item);
            if let Some(i) = lookup.get(&k).copied() {
                out[i].1 += 1;
            } else {
                lookup.insert(k.clone(), out.len());
                out.push((k, 1));
            }
        }
        out
    }

    pub fn sum_by<K, V, KF, VF>(self, mut key: KF, mut value: VF) -> Vec<(K, V)>
    where
        K: Hash + Eq + Clone + 'static,
        V: Copy + Add<Output = V> + Default,
        KF: FnMut(&T) -> K,
        VF: FnMut(&T) -> V,
    {
        let mut lookup: HashMap<K, usize> = HashMap::new();
        let mut out: Vec<(K, V)> = Vec::new();
        for item in self.apply_sort().source {
            let k = key(&item);
            let v = value(&item);
            if let Some(i) = lookup.get(&k).copied() {
                out[i].1 = out[i].1 + v;
            } else {
                lookup.insert(k.clone(), out.len());
                out.push((k, v));
            }
        }
        out
    }

    pub fn exists<F>(mut self, mut predicate: F) -> bool
    where
        F: FnMut(&T) -> bool,
    {
        self = self.apply_sort();
        self.source.any(|item| predicate(&item))
    }

    pub fn first(mut self) -> Option<T> {
        self = self.apply_sort();
        self.source.next()
    }
    pub fn last(self) -> Option<T> {
        self.apply_sort().source.last()
    }

    pub fn count(self) -> usize {
        self.apply_sort().source.count()
    }

    pub fn partition<F>(self, mut predicate: F) -> (Vec<T>, Vec<T>)
    where
        F: FnMut(&T) -> bool,
    {
        let mut yes = Vec::new();
        let mut no = Vec::new();
        for item in self.apply_sort().source {
            if predicate(&item) {
                yes.push(item);
            } else {
                no.push(item);
            }
        }
        (yes, no)
    }

    pub fn tap<F>(self, mut effect: F) -> Self
    where
        F: FnMut(&T) + 'static,
    {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.inspect(move |item| effect(item))),
            sort_criteria: this.sort_criteria,
        }
    }

    pub fn zip<U, I>(self, other: I) -> Query<(T, U)>
    where
        U: 'static,
        I: IntoIterator<Item = U>,
        I::IntoIter: 'static,
    {
        self.zip_with(other, |l, r| (l, r))
    }

    pub fn zip_with<U, I, V, F>(self, other: I, mut combine: F) -> Query<V>
    where
        U: 'static,
        V: 'static,
        I: IntoIterator<Item = U>,
        I::IntoIter: 'static,
        F: FnMut(T, U) -> V + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let iter = this
            .source
            .filter_map(move |left| right.next().map(|r| combine(left, r)));
        Query::from(iter)
    }

    pub fn flat_map<U, I, F>(self, mapper: F) -> Query<U>
    where
        U: 'static,
        I: IntoIterator<Item = U> + 'static,
        F: FnMut(T) -> I + 'static,
    {
        Query::from(self.apply_sort().source.flat_map(mapper))
    }

    pub fn filter_map<U, F>(self, mapper: F) -> Query<U>
    where
        U: 'static,
        F: FnMut(T) -> Option<U> + 'static,
    {
        Query::from(self.apply_sort().source.filter_map(mapper))
    }

    pub fn window(self, size: usize, step: usize) -> Result<Query<Vec<T>>, QueryError>
    where
        T: Clone,
    {
        if size == 0 || step == 0 {
            return Err(QueryError::InvalidWindowSize { size, step });
        }
        let mut source = self.apply_sort().source;
        let mut state: Option<std::vec::IntoIter<Vec<T>>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let items: Vec<T> = source.by_ref().collect();
                let mut out = Vec::new();
                let mut start = 0usize;
                while let Some(end) = start.checked_add(size) {
                    if end > items.len() {
                        break;
                    }
                    out.push(items[start..end].to_vec());
                    match start.checked_add(step) {
                        Some(next) => start = next,
                        None => break,
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Ok(Query::from(iter))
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

#[cfg(test)]
mod tests {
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
        assert_eq!(Query::<i32>::from(Vec::new()).sum(), None);
        assert_eq!(Query::<i32>::from(Vec::new()).mean(), None);
        assert_eq!(Query::<i32>::from(Vec::new()).min(), None);
        assert_eq!(Query::<i32>::from(Vec::new()).max(), None);
        assert_eq!(Query::<i32>::from(Vec::new()).fold(7, |a, b| a + b), 7);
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

        let folded = Query::from(items).group_fold(|item| item.0, 0, |acc, item| acc + item.1);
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
}
