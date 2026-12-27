use std::collections::HashSet;
use std::hash::Hash;

use super::core::Query;

impl<T: 'static> Query<T> {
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
}
