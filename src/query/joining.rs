use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use super::core::Query;

impl<T: 'static> Query<T> {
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
        let mut index: Option<HashMap<K, Vec<U>>> = None;
        let mut pending: Option<(T, K, usize)> = None;
        let iter = std::iter::from_fn(move || {
            let index = index.get_or_insert_with(|| {
                let mut built: HashMap<K, Vec<U>> = HashMap::new();
                for item in right.by_ref() {
                    built.entry(right_key(&item)).or_default().push(item);
                }
                built
            });
            loop {
                if let Some((item, key, right_index)) = pending.take()
                    && let Some(right_item) =
                        index.get(&key).and_then(|matches| matches.get(right_index))
                {
                    let pair = (item.clone(), right_item.clone());
                    pending = Some((item, key, right_index + 1));
                    return Some(pair);
                }
                let item = left.next()?;
                let key = left_key(&item);
                if index.get(&key).is_some_and(|matches| !matches.is_empty()) {
                    pending = Some((item, key, 0));
                }
            }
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
}
