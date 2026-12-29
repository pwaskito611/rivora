use std::ops::Add;

use super::core::{KeyedSort, Query, Sorted};

impl<I: Iterator> Query<I> {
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
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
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
