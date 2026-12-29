use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Add;

use super::core::{KeyedSort, Query, Sorted};
use super::workspace::GroupWorkspace;

impl<I: Iterator> Query<I> {
    /// Fold each key into a fresh, in-place accumulator without requiring
    /// `A: Clone`.
    pub fn group_fold<K, A, KF, IF, RF>(
        self,
        mut key: KF,
        mut initial: IF,
        mut reducer: RF,
    ) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        let (lower, _) = self.source.size_hint();
        let reserve = lower.min(1024);
        let mut lookup: HashMap<K, usize> = HashMap::with_capacity(reserve);
        let mut out: Vec<(K, A)> = Vec::with_capacity(reserve);
        for item in self.source {
            let group_key = key(&item);
            let position = if let Some(position) = lookup.get(&group_key).copied() {
                position
            } else {
                let position = out.len();
                lookup.insert(group_key.clone(), position);
                let accumulator = initial(&group_key);
                out.push((group_key, accumulator));
                position
            };
            reducer(&mut out[position].1, item);
        }

        out
    }

    /// Alias for [`group_fold`](Self::group_fold).
    pub fn group_fold_with<K, A, KF, IF, RF>(self, key: KF, initial: IF, reducer: RF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        self.group_fold(key, initial, reducer)
    }

    /// Reduce into caller-owned reusable storage, retaining its allocations.
    pub fn group_fold_with_workspace<K, A, S, KF, IF, RF>(
        self,
        workspace: &mut GroupWorkspace<K, A, S>,
        mut key: KF,
        mut initial: IF,
        mut reducer: RF,
    ) -> &[(K, A)]
    where
        K: Hash + Eq + Clone,
        S: std::hash::BuildHasher,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut() -> A,
        RF: FnMut(&mut A, I::Item),
    {
        workspace.clear();
        let (lower, _) = self.source.size_hint();
        workspace.reserve(lower.min(1024));
        for item in self.source {
            let group_key = key(&item);
            let position = if let Some(position) = workspace.lookup.get(&group_key).copied() {
                position
            } else {
                let position = workspace.entries.len();
                workspace.lookup.insert(group_key.clone(), position);
                workspace.entries.push((group_key, initial()));
                position
            };
            reducer(&mut workspace.entries[position].1, item);
        }
        &workspace.entries
    }

    pub fn aggregate_by<K, A, KF, AF>(self, key: KF, mut aggregate: AF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        AF: FnMut(&K, &[I::Item]) -> A,
    {
        super::grouping::group_source(self.source, key)
            .map_values(|key, items| aggregate(key, items))
    }

    /// Incrementally aggregate one accumulator per key without storing group rows.
    pub fn aggregate_by_fold<K, A, KF, RF>(
        self,
        mut key: KF,
        initial: A,
        mut reducer: RF,
    ) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        A: Clone,
        KF: FnMut(&I::Item) -> K,
        RF: FnMut(A, &I::Item) -> A,
    {
        let (lower, _) = self.source.size_hint();
        let reserve = lower.min(1024);
        let mut lookup: HashMap<K, usize> = HashMap::with_capacity(reserve);
        let mut out: Vec<(K, Option<A>)> = Vec::with_capacity(reserve);
        for item in self.source {
            let group_key = key(&item);
            if let Some(&position) = lookup.get(&group_key) {
                let accumulator = out[position].1.take().expect("group accumulator present");
                out[position].1 = Some(reducer(accumulator, &item));
            } else {
                lookup.insert(group_key.clone(), out.len());
                out.push((group_key, Some(reducer(initial.clone(), &item))));
            }
        }
        out.into_iter()
            .map(|(group_key, accumulator)| {
                (group_key, accumulator.expect("group accumulator present"))
            })
            .collect()
    }

    pub fn aggregate<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, I::Item) -> A,
    {
        self.source.fold(initial, reducer)
    }

    pub fn fold<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, I::Item) -> A,
    {
        self.aggregate(initial, reducer)
    }

    pub fn fold_while<A, C, R>(self, mut initial: A, mut continue_fn: C, mut reducer: R) -> A
    where
        C: FnMut(&A, &I::Item) -> bool,
        R: FnMut(A, I::Item) -> A,
    {
        for item in self.source {
            if !continue_fn(&initial, &item) {
                break;
            }
            initial = reducer(initial, item);
        }
        initial
    }

    pub fn scan<U, F>(self, initial: U, mut reducer: F) -> Query<impl Iterator<Item = U>>
    where
        U: Clone,
        F: FnMut(U, I::Item) -> U,
    {
        let mut source = self.source;
        let mut acc = Some(initial);
        let mut first = true;
        Query::from(std::iter::from_fn(move || {
            if first {
                first = false;
                Some(acc.as_ref().unwrap().clone())
            } else {
                let item = source.next()?;
                let prior = acc.take().unwrap();
                acc = Some(reducer(prior, item));
                Some(acc.as_ref().unwrap().clone())
            }
        }))
    }

    /// Scan with an in-place accumulator update; each emitted owned value is
    /// cloned once while the accumulator itself is retained.
    pub fn scan_in_place<U, F>(self, initial: U, mut reducer: F) -> Query<impl Iterator<Item = U>>
    where
        U: Clone,
        F: FnMut(&mut U, I::Item),
    {
        let mut source = self.source;
        let mut acc = initial;
        let mut first = true;
        Query::from(std::iter::from_fn(move || {
            if first {
                first = false;
            } else {
                reducer(&mut acc, source.next()?);
            }
            Some(acc.clone())
        }))
    }

    pub fn sum(self) -> Option<I::Item>
    where
        I::Item: Copy + Add<Output = I::Item> + Default,
    {
        let mut found = false;
        let mut sum = I::Item::default();
        for item in self.source {
            found = true;
            sum = sum + item;
        }
        found.then_some(sum)
    }

    pub fn mean(self) -> Option<f64>
    where
        I::Item: Copy + Into<f64>,
    {
        let (mut sum, mut count) = (0.0, 0usize);
        for item in self.source {
            sum += item.into();
            count += 1;
        }
        (count != 0).then_some(sum / count as f64)
    }

    pub fn average(self) -> Option<f64>
    where
        I::Item: Copy + Into<f64>,
    {
        self.mean()
    }

    pub fn min(self) -> Option<I::Item>
    where
        I::Item: Ord,
    {
        self.source.min()
    }

    pub fn max(self) -> Option<I::Item>
    where
        I::Item: Ord,
    {
        self.source.max()
    }

    pub fn min_by<K, F>(self, mut key: F) -> Option<I::Item>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.source.min_by_key(|item| key(item))
    }

    pub fn max_by<K, F>(self, mut key: F) -> Option<I::Item>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.source.max_by_key(|item| key(item))
    }

    pub fn count_by<K, F>(self, mut key: F) -> Vec<(K, usize)>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        let (lower, _) = self.source.size_hint();
        let reserve = lower.min(1024);
        let mut lookup: HashMap<K, usize> = HashMap::with_capacity(reserve);
        let mut out: Vec<(K, usize)> = Vec::with_capacity(reserve);
        for item in self.source {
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
        K: Hash + Eq + Clone,
        V: Copy + Add<Output = V> + Default,
        KF: FnMut(&I::Item) -> K,
        VF: FnMut(&I::Item) -> V,
    {
        let (lower, _) = self.source.size_hint();
        let reserve = lower.min(1024);
        let mut lookup: HashMap<K, usize> = HashMap::with_capacity(reserve);
        let mut out: Vec<(K, V)> = Vec::with_capacity(reserve);
        for item in self.source {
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
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn group_fold<K, A, KF, IF, RF>(self, key: KF, initial: IF, reducer: RF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        self.into_query().group_fold(key, initial, reducer)
    }

    pub fn group_fold_with<K, A, KF, IF, RF>(self, key: KF, initial: IF, reducer: RF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        self.into_query().group_fold_with(key, initial, reducer)
    }

    pub fn group_fold_with_workspace<K, A, S, KF, IF, RF>(
        self,
        workspace: &mut GroupWorkspace<K, A, S>,
        key: KF,
        initial: IF,
        reducer: RF,
    ) -> &[(K, A)]
    where
        K: Hash + Eq + Clone,
        S: std::hash::BuildHasher,
        KF: FnMut(&I::Item) -> K,
        IF: FnMut() -> A,
        RF: FnMut(&mut A, I::Item),
    {
        self.into_query()
            .group_fold_with_workspace(workspace, key, initial, reducer)
    }

    pub fn aggregate_by<K, A, KF, AF>(self, key: KF, aggregate: AF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        KF: FnMut(&I::Item) -> K,
        AF: FnMut(&K, &[I::Item]) -> A,
    {
        self.into_query().aggregate_by(key, aggregate)
    }

    pub fn aggregate_by_fold<K, A, KF, RF>(self, key: KF, initial: A, reducer: RF) -> Vec<(K, A)>
    where
        K: Hash + Eq + Clone,
        A: Clone,
        KF: FnMut(&I::Item) -> K,
        RF: FnMut(A, &I::Item) -> A,
    {
        self.into_query().aggregate_by_fold(key, initial, reducer)
    }

    pub fn count_by<K, F>(self, key: F) -> Vec<(K, usize)>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().count_by(key)
    }

    pub fn sum_by<K, V, KF, VF>(self, key: KF, value: VF) -> Vec<(K, V)>
    where
        K: Hash + Eq + Clone,
        V: Copy + Add<Output = V> + Default,
        KF: FnMut(&I::Item) -> K,
        VF: FnMut(&I::Item) -> V,
    {
        self.into_query().sum_by(key, value)
    }

    pub fn aggregate<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, I::Item) -> A,
    {
        self.into_query().aggregate(initial, reducer)
    }

    pub fn fold<A, F>(self, initial: A, reducer: F) -> A
    where
        F: FnMut(A, I::Item) -> A,
    {
        self.into_query().fold(initial, reducer)
    }

    pub fn fold_while<A, CF, R>(self, initial: A, continue_fn: CF, reducer: R) -> A
    where
        CF: FnMut(&A, &I::Item) -> bool,
        R: FnMut(A, I::Item) -> A,
    {
        self.into_query().fold_while(initial, continue_fn, reducer)
    }

    pub fn scan<U, F>(self, initial: U, reducer: F) -> Query<impl Iterator<Item = U>>
    where
        U: Clone,
        F: FnMut(U, I::Item) -> U,
    {
        self.into_query().scan(initial, reducer)
    }

    pub fn scan_in_place<U, F>(self, initial: U, reducer: F) -> Query<impl Iterator<Item = U>>
    where
        U: Clone,
        F: FnMut(&mut U, I::Item),
    {
        self.into_query().scan_in_place(initial, reducer)
    }

    pub fn sum(self) -> Option<I::Item>
    where
        I::Item: Copy + Add<Output = I::Item> + Default,
    {
        self.into_query().sum()
    }

    pub fn mean(self) -> Option<f64>
    where
        I::Item: Copy + Into<f64>,
    {
        self.into_query().mean()
    }

    pub fn average(self) -> Option<f64>
    where
        I::Item: Copy + Into<f64>,
    {
        self.into_query().average()
    }

    pub fn min(self) -> Option<I::Item>
    where
        I::Item: Ord,
    {
        self.into_query().min()
    }

    pub fn max(self) -> Option<I::Item>
    where
        I::Item: Ord,
    {
        self.into_query().max()
    }

    pub fn min_by<K, F>(self, key: F) -> Option<I::Item>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().min_by(key)
    }

    pub fn max_by<K, F>(self, key: F) -> Option<I::Item>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().max_by(key)
    }
}
