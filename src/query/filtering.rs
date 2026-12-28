use std::collections::HashSet;
use std::hash::Hash;

use super::core::{KeyedSort, Query, Sorted};

impl<I: Iterator> Query<I> {
    pub fn where_<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.filter(predicate)
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn where_in<K, V, F>(self, values: V, selector: F) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        V: IntoIterator<Item = K>,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().where_in(values, selector)
    }

    pub fn where_not_in<K, V, F>(
        self,
        values: V,
        selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        V: IntoIterator<Item = K>,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().where_not_in(values, selector)
    }

    pub fn where_in_values<V>(self, values: V) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Eq + Hash + Clone,
        V: IntoIterator<Item = I::Item>,
    {
        self.into_query().where_in_values(values)
    }

    pub fn where_not_in_values<V>(self, values: V) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Eq + Hash + Clone,
        V: IntoIterator<Item = I::Item>,
    {
        self.into_query().where_not_in_values(values)
    }

    pub fn bounds<K, F>(self, min: K, max: K, selector: F) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().bounds(min, max, selector)
    }

    pub fn where_between<K, F>(
        self,
        min: K,
        max: K,
        selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().where_between(min, max, selector)
    }

    pub fn distinct(self) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Clone + Eq + Hash,
    {
        self.into_query().distinct()
    }

    pub fn distinct_by<K, F>(self, key: F) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().distinct_by(key)
    }

    pub fn tap<F>(self, effect: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item),
    {
        self.into_query().tap(effect)
    }
}

impl<I: Iterator> Query<I> {
    pub fn filter<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        Query {
            source: self.source.filter(predicate),
        }
    }

    pub fn select<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        Query {
            source: self.source.map(projection),
        }
    }

    pub fn project<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        self.select(projection)
    }

    pub fn pluck<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        self.select(projection)
    }

    pub fn bounds<K, F>(
        self,
        min: K,
        max: K,
        mut selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.filter(move |item| {
            let key = selector(item);
            key >= min && key <= max
        })
    }

    pub fn where_between<K, F>(
        self,
        min: K,
        max: K,
        selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.bounds(min, max, selector)
    }

    pub fn where_in<K, V, F>(
        self,
        values: V,
        mut selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        V: IntoIterator<Item = K>,
        F: FnMut(&I::Item) -> K,
    {
        let mut values = Some(values.into_iter());
        let mut set: Option<HashSet<K>> = None;
        Query {
            source: self.source.filter(move |item| {
                if set.is_none() {
                    let iter = values.take().expect("membership initialized");
                    let (lower, _) = iter.size_hint();
                    let mut collected = HashSet::with_capacity(lower);
                    collected.extend(iter);
                    set = Some(collected);
                }
                set.as_ref()
                    .is_some_and(|set| set.contains(&selector(item)))
            }),
        }
    }

    pub fn where_not_in<K, V, F>(
        self,
        values: V,
        mut selector: F,
    ) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        V: IntoIterator<Item = K>,
        F: FnMut(&I::Item) -> K,
    {
        let mut values = Some(values.into_iter());
        let mut set: Option<HashSet<K>> = None;
        Query {
            source: self.source.filter(move |item| {
                if set.is_none() {
                    let iter = values.take().expect("membership initialized");
                    let (lower, _) = iter.size_hint();
                    let mut collected = HashSet::with_capacity(lower);
                    collected.extend(iter);
                    set = Some(collected);
                }
                set.as_ref()
                    .is_some_and(|set| !set.contains(&selector(item)))
            }),
        }
    }

    pub fn where_in_values<V>(self, values: V) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Eq + Hash + Clone,
        V: IntoIterator<Item = I::Item>,
    {
        self.where_in(values, |item| item.clone())
    }

    pub fn where_not_in_values<V>(self, values: V) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Eq + Hash + Clone,
        V: IntoIterator<Item = I::Item>,
    {
        self.where_not_in(values, |item| item.clone())
    }

    pub fn distinct(self) -> Query<impl Iterator<Item = I::Item>>
    where
        I::Item: Clone + Eq + Hash,
    {
        self.distinct_by(Clone::clone)
    }

    pub fn distinct_by<K, F>(self, mut key: F) -> Query<impl Iterator<Item = I::Item>>
    where
        K: Eq + Hash,
        F: FnMut(&I::Item) -> K,
    {
        let mut seen = HashSet::<K>::new();
        Query {
            source: self.source.filter(move |item| seen.insert(key(item))),
        }
    }

    pub fn tap<F>(self, effect: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item),
    {
        Query {
            source: self.source.inspect(effect),
        }
    }
}
