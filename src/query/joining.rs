use std::collections::HashMap;
use std::hash::Hash;

use super::core::{KeyedSort, Query, Sorted};

struct Node<T> {
    item: T,
    next: Option<usize>,
}

/// Reusable right-side equi-join index. Probes borrow stored rows and allocate
/// nothing; `write_matches` appends to a caller-provisioned output buffer.
pub struct JoinIndex<K, T, S = std::collections::hash_map::RandomState> {
    nodes: Vec<Node<T>>,
    lookup: HashMap<K, (usize, usize), S>,
}

impl<K: Eq + Hash, T> JoinIndex<K, T> {
    pub fn new() -> Self {
        Self::with_hasher(std::collections::hash_map::RandomState::new())
    }
}

impl<K: Eq + Hash, T, S: std::hash::BuildHasher> JoinIndex<K, T, S> {
    pub fn with_hasher(hasher: S) -> Self {
        Self {
            nodes: Vec::new(),
            lookup: HashMap::with_hasher(hasher),
        }
    }

    pub fn insert(&mut self, key: K, item: T) {
        let index = self.nodes.len();
        self.nodes.push(Node { item, next: None });
        if let Some((head, tail)) = self.lookup.get_mut(&key) {
            self.nodes[*tail].next = Some(index);
            *tail = index;
            let _ = head;
        } else {
            self.lookup.insert(key, (index, index));
        }
    }

    /// Build an index once, preserving insertion order among equal keys.
    pub fn from_iter<I, F>(rows: I, mut key: F) -> Self
    where
        I: IntoIterator<Item = T>,
        F: FnMut(&T) -> K,
        S: Default,
    {
        let rows = rows.into_iter();
        let (lower, _) = rows.size_hint();
        let mut index = Self::with_hasher(S::default());
        index.reserve(lower);
        for item in rows {
            index.insert(key(&item), item);
        }
        index
    }

    pub fn reserve(&mut self, additional: usize) {
        self.nodes.reserve(additional);
        self.lookup.reserve(additional);
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.lookup.clear();
    }

    pub fn probe<'a>(&'a self, key: &K) -> JoinProbe<'a, T> {
        JoinProbe {
            nodes: &self.nodes,
            next: self.lookup.get(key).map(|(head, _)| *head),
        }
    }

    fn first_index(&self, key: &K) -> Option<usize> {
        self.lookup.get(key).map(|(head, _)| *head)
    }

    fn node(&self, index: usize) -> &Node<T> {
        &self.nodes[index]
    }

    fn node_mut(&mut self, index: usize) -> &mut Node<T> {
        &mut self.nodes[index]
    }

    fn nodes_len(&self) -> usize {
        self.nodes.len()
    }

    pub fn write_matches<'a>(&'a self, key: &K, output: &mut Vec<&'a T>) {
        output.extend(self.probe(key));
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl<K: Eq + Hash, T> Default for JoinIndex<K, T> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct JoinProbe<'a, T> {
    nodes: &'a [Node<T>],
    next: Option<usize>,
}

impl<'a, T> Iterator for JoinProbe<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next?;
        let node = &self.nodes[index];
        self.next = node.next;
        Some(&node.item)
    }
}

impl<I: Iterator<Item = T>, T> Query<I> {
    pub fn cross_join<U, O>(self, other: O) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        O: IntoIterator<Item = U>,
    {
        let mut left = self.source;
        let mut right = Some(other.into_iter());
        let mut right_rows: Option<Vec<U>> = None;
        let mut active: Option<T> = None;
        let mut position = 0usize;
        Query::from(std::iter::from_fn(move || {
            if right_rows.is_none() {
                let iter = right.take().unwrap();
                right_rows = Some(iter.collect());
            }

            let rows = right_rows.as_ref().unwrap();
            loop {
                if let Some(item) = active.as_ref()
                    && let Some(other) = rows.get(position)
                {
                    position += 1;
                    return Some((item.clone(), other.clone()));
                }
                active = Some(left.next()?);
                position = 0;
            }
        }))
    }

    pub fn cross_join_with<U, O, V, F>(
        self,
        other: O,
        mut combine: F,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        O: IntoIterator<Item = U>,
        F: FnMut(T, U) -> V,
    {
        self.cross_join(other).select(move |(l, r)| combine(l, r))
    }

    pub fn inner_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut left = self.source;
        let mut right = Some(other.into_iter());
        let mut index: Option<JoinIndex<K, U>> = None;
        let mut pending: Option<(T, Option<usize>)> = None;
        Query::from(std::iter::from_fn(move || {
            let index = index.get_or_insert_with(|| {
                let iter = right.take().unwrap();
                let (lower, _) = iter.size_hint();
                let mut built = JoinIndex::new();
                built.reserve(lower);
                for item in iter {
                    built.insert(right_key(&item), item);
                }
                built
            });
            loop {
                if let Some((item, Some(position))) = pending.take() {
                    let node = index.node(position);
                    pending = Some((item.clone(), node.next));
                    return Some((item, node.item.clone()));
                }
                let item = left.next()?;
                let key = left_key(&item);
                if let Some(position) = index.first_index(&key) {
                    pending = Some((item, Some(position)));
                }
            }
        }))
    }

    pub fn inner_join_index<'a, U, K, S, LF>(
        self,
        index: &'a JoinIndex<K, U, S>,
        mut key: LF,
    ) -> Query<impl Iterator<Item = (T, &'a U)> + 'a>
    where
        K: Hash + Eq,
        S: std::hash::BuildHasher,
        LF: FnMut(&I::Item) -> K + 'a,
        I: 'a,
        I::Item: Clone + 'a,
        U: 'a,
    {
        let mut left = self.source;
        let mut active: Option<(T, JoinProbe<'a, U>)> = None;
        Query::from(std::iter::from_fn(move || {
            loop {
                if let Some((item, matches)) = active.as_mut()
                    && let Some(other) = matches.next()
                {
                    return Some((item.clone(), other));
                }
                let item = left.next()?;
                let key = key(&item);
                active = Some((item, index.probe(&key)));
            }
        }))
    }

    pub fn join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.inner_join(other, left_key, right_key)
    }

    pub fn inner_join_with<U, K, O, LF, RF, C, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        C: FnMut(T, U) -> V,
    {
        self.inner_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn left_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = (T, Option<U>)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut left = self.source;
        let mut right = Some(other.into_iter());
        let mut index: Option<JoinIndex<K, U>> = None;
        let mut pending: Option<(T, Option<usize>)> = None;
        Query::from(std::iter::from_fn(move || {
            let index = index.get_or_insert_with(|| {
                let rows = right.take().unwrap();
                let (lower, _) = rows.size_hint();
                let mut built = JoinIndex::new();
                built.reserve(lower);
                for row in rows {
                    built.insert(right_key(&row), row);
                }
                built
            });
            loop {
                if let Some((item, Some(position))) = pending.take() {
                    let node = index.node(position);
                    pending = Some((item.clone(), node.next));
                    return Some((item, Some(node.item.clone())));
                }
                let item = left.next()?;
                let key = left_key(&item);
                if let Some(position) = index.first_index(&key) {
                    pending = Some((item, Some(position)));
                } else {
                    return Some((item, None));
                }
            }
        }))
    }

    pub fn left_join_with<U, K, O, LF, RF, C, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        C: FnMut(T, Option<U>) -> V,
    {
        self.left_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn right_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = (Option<T>, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut left = Some(self.source);
        let mut right = Some(other.into_iter());
        let mut index: Option<JoinIndex<K, T>> = None;
        let mut pending: Option<(U, Option<usize>, bool)> = None;
        Query::from(std::iter::from_fn(move || {
            let index = index.get_or_insert_with(|| {
                let rows = left.take().unwrap();
                let (lower, _) = rows.size_hint();
                let mut built = JoinIndex::new();
                built.reserve(lower);
                for row in rows {
                    built.insert(left_key(&row), row);
                }
                built
            });
            loop {
                if let Some((row, position, unmatched)) = pending.take() {
                    match position {
                        Some(position) => {
                            let node = index.node(position);
                            pending = Some((row.clone(), node.next, false));
                            return Some((Some(node.item.clone()), row));
                        }
                        None if unmatched => return Some((None, row)),
                        None => {}
                    }
                }
                let row = right.as_mut()?.next()?;
                let key = right_key(&row);
                if let Some(position) = index.first_index(&key) {
                    pending = Some((row, Some(position), false));
                } else {
                    pending = Some((row, None, true));
                }
            }
        }))
    }

    pub fn right_join_with<U, K, O, LF, RF, C, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        C: FnMut(Option<T>, U) -> V,
    {
        self.right_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn full_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = (Option<T>, Option<U>)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut left = Some(self.source);
        let mut right = Some(other.into_iter());
        let mut index: Option<JoinIndex<K, (Option<U>, bool)>> = None;
        let mut initialized = false;
        let mut pending: Option<(T, Option<usize>)> = None;
        let mut right_position = 0usize;
        let mut left_finished = false;
        Query::from(std::iter::from_fn(move || {
            if !initialized {
                let rows = right.take().unwrap();
                let (lower, _) = rows.size_hint();
                let mut by_key = JoinIndex::new();
                by_key.reserve(lower);
                for row in rows {
                    by_key.insert(right_key(&row), (Some(row), false));
                }
                index = Some(by_key);
                initialized = true;
            }
            loop {
                if let Some((item, Some(position))) = pending.take() {
                    let index = index.as_mut().unwrap();
                    let node = index.node_mut(position);
                    node.item.1 = true;
                    let row = node.item.0.as_ref().unwrap().clone();
                    let next = node.next;
                    pending = Some((item.clone(), next));
                    return Some((Some(item), Some(row)));
                }
                if !left_finished {
                    if let Some(item) = left.as_mut().unwrap().next() {
                        let key = left_key(&item);
                        if let Some(position) = index.as_ref().unwrap().first_index(&key) {
                            pending = Some((item, Some(position)));
                        } else {
                            return Some((Some(item), None));
                        }
                        continue;
                    }
                    left_finished = true;
                    left = None;
                }
                while right_position < index.as_ref().unwrap().nodes_len() {
                    let current = right_position;
                    right_position += 1;
                    let node = index.as_mut().unwrap().node_mut(current);
                    if !node.item.1 {
                        return Some((None, node.item.0.take()));
                    }
                }
                return None;
            }
        }))
    }

    pub fn full_join_with<U, K, O, LF, RF, C, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        mut combine: C,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        C: FnMut(Option<T>, Option<U>) -> V,
    {
        self.full_join(other, left_key, right_key)
            .select(move |(l, r)| combine(l, r))
    }

    pub fn semi_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut right = Some(other.into_iter());
        let mut keys = None;
        Query::from(self.source.filter(move |l| {
            if keys.is_none() {
                let iter = right.take().unwrap();
                let mut set = HashMap::new();
                for row in iter {
                    set.insert(right_key(&row), ());
                }
                keys = Some(set);
            }
            keys.as_ref()
                .is_some_and(|set: &HashMap<K, ()>| set.contains_key(&left_key(l)))
        }))
    }

    pub fn anti_join<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut right = Some(other.into_iter());
        let mut keys = None;
        Query::from(self.source.filter(move |l| {
            if keys.is_none() {
                let iter = right.take().unwrap();
                let mut set = HashMap::new();
                for row in iter {
                    set.insert(right_key(&row), ());
                }
                keys = Some(set);
            }
            keys.as_ref()
                .is_some_and(|set: &HashMap<K, ()>| !set.contains_key(&left_key(l)))
        }))
    }
}

impl<I: Iterator<Item = T>, T, C> Sorted<I, C>
where
    C: KeyedSort<T>,
{
    pub fn inner_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().inner_join(other, left_key, right_key)
    }

    pub fn join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().join(other, left_key, right_key)
    }

    pub fn inner_join_index<'a, U, K, S, LF>(
        self,
        index: &'a JoinIndex<K, U, S>,
        key: LF,
    ) -> Query<impl Iterator<Item = (T, &'a U)> + 'a>
    where
        K: Hash + Eq,
        S: std::hash::BuildHasher,
        LF: FnMut(&T) -> K + 'a,
        I: 'a,
        C: 'a,
        T: Clone + 'a,
        U: 'a,
    {
        self.into_query().inner_join_index(index, key)
    }

    pub fn inner_join_with<U, K, O, LF, RF, CB, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        combine: CB,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        CB: FnMut(T, U) -> V,
    {
        self.into_query()
            .inner_join_with(other, left_key, right_key, combine)
    }

    pub fn left_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (T, Option<U>)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().left_join(other, left_key, right_key)
    }

    pub fn left_join_with<U, K, O, LF, RF, CB, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        combine: CB,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        CB: FnMut(T, Option<U>) -> V,
    {
        self.into_query()
            .left_join_with(other, left_key, right_key, combine)
    }

    pub fn right_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (Option<T>, U)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().right_join(other, left_key, right_key)
    }

    pub fn right_join_with<U, K, O, LF, RF, CB, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        combine: CB,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        CB: FnMut(Option<T>, U) -> V,
    {
        self.into_query()
            .right_join_with(other, left_key, right_key, combine)
    }

    pub fn full_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = (Option<T>, Option<U>)>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().full_join(other, left_key, right_key)
    }

    pub fn full_join_with<U, K, O, LF, RF, CB, V>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
        combine: CB,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
        CB: FnMut(Option<T>, Option<U>) -> V,
    {
        self.into_query()
            .full_join_with(other, left_key, right_key, combine)
    }

    pub fn semi_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().semi_join(other, left_key, right_key)
    }

    pub fn anti_join<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        K: Hash + Eq,
        O: IntoIterator<Item = U>,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().anti_join(other, left_key, right_key)
    }

    pub fn cross_join<U, O>(self, other: O) -> Query<impl Iterator<Item = (T, U)>>
    where
        T: Clone,
        U: Clone,
        O: IntoIterator<Item = U>,
    {
        self.into_query().cross_join(other)
    }

    pub fn cross_join_with<U, O, V, CB>(
        self,
        other: O,
        combine: CB,
    ) -> Query<impl Iterator<Item = V>>
    where
        T: Clone,
        U: Clone,
        O: IntoIterator<Item = U>,
        CB: FnMut(T, U) -> V,
    {
        self.into_query().cross_join_with(other, combine)
    }
}
