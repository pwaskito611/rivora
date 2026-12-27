use super::core::{Query, QueryError};

impl<T: 'static> Query<T> {
    pub fn zip<U, I>(self, other: I) -> Query<(T, U)>
    where
        U: 'static,
        I: IntoIterator<Item = U>,
        I::IntoIter: 'static,
    {
        self.zip_with(other, |l, r| (l, r))
    }
    pub fn zip_with<U, I, V, F>(self, other: I, mut combine: F) -> Query<V>
    where
        U: 'static,
        V: 'static,
        I: IntoIterator<Item = U>,
        I::IntoIter: 'static,
        F: FnMut(T, U) -> V + 'static,
    {
        let this = self.apply_sort();
        let mut right = other.into_iter();
        let iter = this
            .source
            .filter_map(move |left| right.next().map(|r| combine(left, r)));
        Query::from(iter)
    }
    pub fn flat_map<U, I, F>(self, mapper: F) -> Query<U>
    where
        U: 'static,
        I: IntoIterator<Item = U> + 'static,
        F: FnMut(T) -> I + 'static,
    {
        Query::from(self.apply_sort().source.flat_map(mapper))
    }
    pub fn filter_map<U, F>(self, mapper: F) -> Query<U>
    where
        U: 'static,
        F: FnMut(T) -> Option<U> + 'static,
    {
        Query::from(self.apply_sort().source.filter_map(mapper))
    }
    pub fn window(self, size: usize, step: usize) -> Result<Query<Vec<T>>, QueryError>
    where
        T: Clone,
    {
        if size == 0 || step == 0 {
            return Err(QueryError::InvalidWindowSize { size, step });
        }
        let mut source = self.apply_sort().source;
        let mut state: Option<std::vec::IntoIter<Vec<T>>> = None;
        let iter = std::iter::from_fn(move || {
            if state.is_none() {
                let items: Vec<T> = source.by_ref().collect();
                let mut out = Vec::new();
                let mut start = 0usize;
                while let Some(end) = start.checked_add(size) {
                    if end > items.len() {
                        break;
                    }
                    out.push(items[start..end].to_vec());
                    match start.checked_add(step) {
                        Some(next) => start = next,
                        None => break,
                    }
                }
                state = Some(out.into_iter());
            }
            state.as_mut()?.next()
        });
        Ok(Query::from(iter))
    }
}
