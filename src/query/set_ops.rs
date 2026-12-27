use std::collections::HashSet;
use std::hash::Hash;

use super::core::{Either, Query};

impl<T: 'static> Query<T> {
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
}
