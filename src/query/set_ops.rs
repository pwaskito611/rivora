use std::collections::HashSet;
use std::hash::Hash;

use super::core::{Either, KeyedSort, Query, Sorted};

impl<I: Iterator<Item = T>, T> Query<I> {
    pub fn union<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = Either<T, U>>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut left = self.source;
        let mut right = Some(other.into_iter());
        let mut seen = HashSet::new();
        let mut left_finished = false;
        Query::from(std::iter::from_fn(move || {
            if !left_finished {
                for item in left.by_ref() {
                    if seen.insert(left_key(&item)) {
                        return Some(Either::Left(item));
                    }
                }
                left_finished = true;
            }
            loop {
                let item = right.as_mut()?.next();
                if let Some(item) = item {
                    if seen.insert(right_key(&item)) {
                        return Some(Either::Right(item));
                    }
                } else {
                    right = None;
                    return None;
                }
            }
        }))
    }

    pub fn union_all<U, O>(self, other: O) -> Query<impl Iterator<Item = Either<T, U>>>
    where
        O: IntoIterator<Item = U>,
    {
        Query::from(
            self.source
                .map(Either::Left)
                .chain(other.into_iter().map(Either::Right)),
        )
    }

    pub fn intersect<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut right = Some(other.into_iter());
        let mut right_set: Option<HashSet<K>> = None;
        let mut seen = HashSet::new();
        Query::from(self.source.filter(move |item| {
            if right_set.is_none() {
                let iter = right.take().unwrap();
                let (lower, _) = iter.size_hint();
                let mut set = HashSet::with_capacity(lower);
                set.extend(iter.map(|item| right_key(&item)));
                right_set = Some(set);
            }
            let key = left_key(item);
            right_set.as_ref().is_some_and(|set| set.contains(&key)) && seen.insert(key)
        }))
    }

    pub fn except<U, K, O, LF, RF>(
        self,
        other: O,
        mut left_key: LF,
        mut right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        let mut right = Some(other.into_iter());
        let mut right_set: Option<HashSet<K>> = None;
        let mut seen = HashSet::new();
        Query::from(self.source.filter(move |item| {
            if right_set.is_none() {
                let iter = right.take().unwrap();
                let (lower, _) = iter.size_hint();
                let mut set = HashSet::with_capacity(lower);
                set.extend(iter.map(|item| right_key(&item)));
                right_set = Some(set);
            }
            let key = left_key(item);
            right_set.as_ref().is_some_and(|set| !set.contains(&key)) && seen.insert(key)
        }))
    }
}

impl<I: Iterator<Item = T>, T, C> Sorted<I, C>
where
    C: KeyedSort<T>,
{
    pub fn union<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = Either<T, U>>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().union(other, left_key, right_key)
    }

    pub fn union_all<U, O>(self, other: O) -> Query<impl Iterator<Item = Either<T, U>>>
    where
        O: IntoIterator<Item = U>,
    {
        self.into_query().union_all(other)
    }

    pub fn intersect<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().intersect(other, left_key, right_key)
    }

    pub fn except<U, K, O, LF, RF>(
        self,
        other: O,
        left_key: LF,
        right_key: RF,
    ) -> Query<impl Iterator<Item = T>>
    where
        O: IntoIterator<Item = U>,
        K: Hash + Eq,
        LF: FnMut(&T) -> K,
        RF: FnMut(&U) -> K,
    {
        self.into_query().except(other, left_key, right_key)
    }
}
