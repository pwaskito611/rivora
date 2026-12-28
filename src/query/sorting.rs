use std::cmp::Ordering;

use super::core::{KeyedSort, Query, Sorted};

#[doc(hidden)]
pub struct OrderBy<F, const DESC: bool>(F);

impl<T, K: Ord, F: FnMut(&T) -> K, const DESC: bool> KeyedSort<T> for OrderBy<F, DESC> {
    type Key = K;
    fn key(&mut self, item: &T) -> K {
        (self.0)(item)
    }
    fn compare(&self, left: &K, right: &K) -> Ordering {
        if DESC {
            right.cmp(left)
        } else {
            left.cmp(right)
        }
    }
}

#[doc(hidden)]
pub struct ThenBy<P, F, const DESC: bool> {
    previous: P,
    key: F,
}

impl<T, P, F, K, const DESC: bool> KeyedSort<T> for ThenBy<P, F, DESC>
where
    P: KeyedSort<T>,
    F: FnMut(&T) -> K,
    K: Ord,
{
    type Key = (P::Key, K);
    fn key(&mut self, item: &T) -> Self::Key {
        (self.previous.key(item), (self.key)(item))
    }
    fn compare(&self, left: &Self::Key, right: &Self::Key) -> Ordering {
        let order = self.previous.compare(&left.0, &right.0);
        if order != Ordering::Equal {
            return order;
        }
        if DESC {
            right.1.cmp(&left.1)
        } else {
            left.1.cmp(&right.1)
        }
    }
    fn criteria_count(&self) -> usize {
        self.previous.criteria_count() + 1
    }
}

impl<I: Iterator> Query<I> {
    /// Begin a stable ordering. Each selected key is computed once per item.
    pub fn order_by<K, F>(self, key: F) -> Sorted<I, OrderBy<F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        Sorted {
            source: self.source,
            sorter: OrderBy(key),
        }
    }

    pub fn order_by_cached<K, F>(self, key: F) -> Sorted<I, OrderBy<F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.order_by(key)
    }

    pub fn order_by_desc<K, F>(self, key: F) -> Sorted<I, OrderBy<F, true>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        Sorted {
            source: self.source,
            sorter: OrderBy(key),
        }
    }

    pub fn sort_by<K, F>(self, key: F) -> Sorted<I, OrderBy<F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.order_by(key)
    }
}

impl<I: Iterator, P> Sorted<I, P>
where
    P: KeyedSort<I::Item>,
{
    pub fn then_by<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        Sorted {
            source: self.source,
            sorter: ThenBy {
                previous: self.sorter,
                key,
            },
        }
    }

    pub fn then_by_desc<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, true>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        Sorted {
            source: self.source,
            sorter: ThenBy {
                previous: self.sorter,
                key,
            },
        }
    }

    pub fn order_by<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.then_by(key)
    }

    pub fn order_by_desc<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, true>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.then_by_desc(key)
    }

    pub fn order_by_cached<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.then_by(key)
    }

    pub fn sort_by<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.then_by(key)
    }

    pub fn then_by_cached<K, F>(self, key: F) -> Sorted<I, ThenBy<P, F, false>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        self.then_by(key)
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn sort_unstable(self) -> Query<impl Iterator<Item = I::Item>> {
        let mut source = self.source;
        let mut sorter = self.sorter;
        let mut sorted = None;
        Query::from(std::iter::from_fn(move || {
            if sorted.is_none() {
                let mut rows: Vec<_> = source
                    .by_ref()
                    .map(|item| {
                        let key = sorter.key(&item);
                        (item, key)
                    })
                    .collect();
                rows.sort_unstable_by(|(_, a), (_, b)| sorter.compare(a, b));
                sorted = Some(rows.into_iter().map(|(item, _)| item));
            }
            sorted.as_mut()?.next()
        }))
    }
}
