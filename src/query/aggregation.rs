use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Add;

use super::core::Query;

impl<T: 'static> Query<T> {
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
}
