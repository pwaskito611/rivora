use std::cmp::{Ordering, Reverse};

use super::core::{KeyedSort, Query, SortStrategy, Sorted};

#[doc(hidden)]
pub struct OrderBy<F, const DESC: bool>(F);

impl<T, K: Ord, F: FnMut(&T) -> K, const DESC: bool> KeyedSort<T> for OrderBy<F, DESC> {
    type Key = K;

    fn key(&mut self, item: &T) -> K {
        (self.0)(item)
    }

    fn sort_items_by_key(&mut self, items: &mut Vec<T>, stable: bool) -> bool {
        if !stable {
            return false;
        }
        if items.len() == 1 {
            let _ = (self.0)(&items[0]);
            return true;
        }
        if DESC {
            items.sort_by_cached_key(|item| Reverse((self.0)(item)));
        } else {
            items.sort_by_cached_key(|item| (self.0)(item));
        }
        true
    }

    fn compare(&mut self, _left_item: &T, left: &K, _right_item: &T, right: &K) -> Ordering {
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

    fn compare(
        &mut self,
        left_item: &T,
        left: &Self::Key,
        right_item: &T,
        right: &Self::Key,
    ) -> Ordering {
        let order = self
            .previous
            .compare(left_item, &left.0, right_item, &right.0);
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

#[doc(hidden)]
pub struct OrderWith<F>(F);

impl<T, F: FnMut(&T, &T) -> Ordering> KeyedSort<T> for OrderWith<F> {
    type Key = ();

    fn key(&mut self, _item: &T) {}

    fn compare(&mut self, left_item: &T, _left: &(), right_item: &T, _right: &()) -> Ordering {
        (self.0)(left_item, right_item)
    }
}

#[doc(hidden)]
pub struct ThenWith<P, F> {
    previous: P,
    compare: F,
}

impl<T, P, F> KeyedSort<T> for ThenWith<P, F>
where
    P: KeyedSort<T>,
    F: FnMut(&T, &T) -> Ordering,
{
    type Key = (P::Key, ());

    fn key(&mut self, item: &T) -> Self::Key {
        (self.previous.key(item), ())
    }

    fn compare(
        &mut self,
        left_item: &T,
        left: &Self::Key,
        right_item: &T,
        right: &Self::Key,
    ) -> Ordering {
        let order = self
            .previous
            .compare(left_item, &left.0, right_item, &right.0);
        if order == Ordering::Equal {
            (self.compare)(left_item, right_item)
        } else {
            order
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
            stable: true,
            strategy: SortStrategy::Direct,
        }
    }

    /// Begin a stable descending ordering by a selected key.
    pub fn order_by_desc<K, F>(self, key: F) -> Sorted<I, OrderBy<F, true>>
    where
        K: Ord,
        F: FnMut(&I::Item) -> K,
    {
        Sorted {
            source: self.source,
            sorter: OrderBy(key),
            stable: true,
            strategy: SortStrategy::Direct,
        }
    }

    /// Begin an ordering with a custom comparison over items.
    ///
    /// ```
    /// use rivora::Query;
    ///
    /// let rows = Query::from(vec![(2, "b"), (1, "z"), (1, "a")])
    ///     .order_with(|left, right| left.0.cmp(&right.0))
    ///     .then_with(|left, right| left.1.cmp(right.1))
    ///     .execute();
    /// assert_eq!(rows, vec![(1, "a"), (1, "z"), (2, "b")]);
    ///
    /// let unstable = Query::from(vec![3, 1, 2])
    ///     .order_by(|value| *value)
    ///     .unstable()
    ///     .execute();
    /// assert_eq!(unstable, vec![1, 2, 3]);
    /// ```
    pub fn order_with<F>(self, compare: F) -> Sorted<I, OrderWith<F>>
    where
        F: FnMut(&I::Item, &I::Item) -> Ordering,
    {
        Sorted {
            source: self.source,
            sorter: OrderWith(compare),
            stable: true,
            strategy: SortStrategy::Direct,
        }
    }
}

impl<I: Iterator, P> Sorted<I, P>
where
    P: KeyedSort<I::Item>,
{
    /// Add a stable ascending key criterion after the existing criteria.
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
            stable: self.stable,
            strategy: self.strategy,
        }
    }

    /// Add a stable descending key criterion after the existing criteria.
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
            stable: self.stable,
            strategy: self.strategy,
        }
    }

    /// Add a custom comparison after the preceding sort criteria.
    pub fn then_with<F>(self, compare: F) -> Sorted<I, ThenWith<P, F>>
    where
        F: FnMut(&I::Item, &I::Item) -> Ordering,
    {
        Sorted {
            source: self.source,
            sorter: ThenWith {
                previous: self.sorter,
                compare,
            },
            stable: self.stable,
            strategy: self.strategy,
        }
    }

    /// Select how a full sort is materialized.
    ///
    /// `CachedKey` uses the standard library's stable cached-key sort for a
    /// simple `order_by` sorter. Other sorter shapes and unstable sorts use
    /// the direct keyed sort.
    pub fn with_strategy(mut self, strategy: SortStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    /// Select unstable sorting as the materialization mode.
    pub fn unstable(mut self) -> Self {
        self.stable = false;
        self
    }
}
