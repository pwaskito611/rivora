use super::core::{KeyedSort, Query, Sorted};

impl<I: Iterator> Query<I> {
    pub fn exists<F>(mut self, mut predicate: F) -> bool
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.source.any(|item| predicate(&item))
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn exists<F>(self, predicate: F) -> bool
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.into_query().exists(predicate)
    }

    pub fn last(self) -> Option<I::Item> {
        self.into_query().last()
    }

    pub fn count(self) -> usize {
        self.into_query().count()
    }

    pub fn partition<F>(self, predicate: F) -> (Vec<I::Item>, Vec<I::Item>)
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.into_query().partition(predicate)
    }
}

impl<I: Iterator> Query<I> {
    pub fn first(mut self) -> Option<I::Item> {
        self.source.next()
    }
    pub fn last(self) -> Option<I::Item> {
        self.source.last()
    }
    pub fn count(self) -> usize {
        self.source.count()
    }

    pub fn partition<F>(self, mut predicate: F) -> (Vec<I::Item>, Vec<I::Item>)
    where
        F: FnMut(&I::Item) -> bool,
    {
        let (lower, _) = self.source.size_hint();
        let mut yes = Vec::with_capacity(lower);
        let mut no = Vec::new();
        for item in self.source {
            if predicate(&item) {
                yes.push(item);
            } else {
                no.push(item);
            }
        }
        (yes, no)
    }
}
