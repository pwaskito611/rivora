use std::any::Any;

use super::core::{Query, SortCriterion};

impl<T: 'static> Query<T> {
    /// Sort by a key; equal keys retain their existing relative order.
    pub fn order_by<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                a.cmp(b)
            }),
        });
        self
    }
    pub fn order_by_desc<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                b.cmp(a)
            }),
        });
        self
    }
    /// Stable secondary sort criterion; previous criteria take precedence.
    pub fn then_by<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                a.cmp(b)
            }),
        });
        self
    }
    pub fn then_by_desc<K, F>(mut self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.sort_criteria.push(SortCriterion {
            key: Box::new(move |item| Box::new(key(item))),
            compare: Box::new(|a, b| {
                let a = a.downcast_ref::<K>().expect("sort key type");
                let b = b.downcast_ref::<K>().expect("sort key type");
                b.cmp(a)
            }),
        });
        self
    }
    pub fn sort_by<K, F>(self, key: F) -> Self
    where
        K: Ord + 'static,
        F: Fn(&T) -> K + 'static,
    {
        self.order_by(key)
    }
    pub(super) fn apply_sort(mut self) -> Self {
        if self.sort_criteria.is_empty() {
            return self;
        }
        let mut source = self.source;
        let criteria = std::mem::take(&mut self.sort_criteria);
        let mut state: Option<std::vec::IntoIter<T>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let mut items: Vec<T> = source.by_ref().collect();
                for criterion in criteria.iter().rev() {
                    let mut keyed: Vec<(T, Box<dyn Any>)> = items
                        .drain(..)
                        .map(|item| {
                            let key = (criterion.key)(&item);
                            (item, key)
                        })
                        .collect();
                    keyed.sort_by(|(a_item, a), (b_item, b)| {
                        let ordering = (criterion.compare)(a.as_ref(), b.as_ref());
                        let _ = (a_item, b_item);
                        ordering
                    });
                    items = keyed.into_iter().map(|(item, _)| item).collect();
                }
                state = Some(items.into_iter());
            }
            state.as_mut()?.next()
        });
        self.source = Box::new(iter);
        self
    }
}
