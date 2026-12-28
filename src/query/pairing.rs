use super::core::{KeyedSort, Query, QueryError, Sorted};

impl<I: Iterator> Query<I> {
    pub fn zip<U, O>(self, other: O) -> Query<impl Iterator<Item = (I::Item, U)>>
    where
        O: IntoIterator<Item = U>,
    {
        self.zip_with(other, |left, right| (left, right))
    }

    pub fn zip_with<U, O, V, F>(self, other: O, mut combine: F) -> Query<impl Iterator<Item = V>>
    where
        O: IntoIterator<Item = U>,
        F: FnMut(I::Item, U) -> V,
    {
        Query {
            source: self
                .source
                .zip(other)
                .map(move |(left, right)| combine(left, right)),
        }
    }

    pub fn flat_map<U, O, F>(self, mapper: F) -> Query<impl Iterator<Item = U>>
    where
        O: IntoIterator<Item = U>,
        F: FnMut(I::Item) -> O,
    {
        Query {
            source: self.source.flat_map(mapper),
        }
    }

    pub fn filter_map<U, F>(self, mapper: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> Option<U>,
    {
        Query {
            source: self.source.filter_map(mapper),
        }
    }

    pub fn window(
        self,
        size: usize,
        step: usize,
    ) -> Result<Query<impl Iterator<Item = Vec<I::Item>>>, QueryError>
    where
        I::Item: Clone,
    {
        if size == 0 || step == 0 {
            return Err(QueryError::InvalidWindowSize { size, step });
        }
        let mut source = self.source;
        let mut windows = None;
        Ok(Query::from(std::iter::from_fn(move || {
            if windows.is_none() {
                let items: Vec<I::Item> = source.by_ref().collect();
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
                windows = Some(out.into_iter());
            }
            windows.as_mut()?.next()
        })))
    }
}

impl Query<std::iter::Empty<()>> {
    /// Borrow full-size windows directly from a slice without copying.
    pub fn slice_windows<T>(
        slice: &[T],
        size: usize,
        step: usize,
    ) -> Result<Query<impl Iterator<Item = &[T]>>, QueryError> {
        if size == 0 || step == 0 {
            return Err(QueryError::InvalidWindowSize { size, step });
        }

        Ok(Query::from(slice.windows(size).step_by(step)))
    }

    /// Borrow chunks directly from a slice without copying.
    pub fn slice_chunks<T>(
        slice: &[T],
        size: usize,
    ) -> Result<Query<impl Iterator<Item = &[T]>>, QueryError> {
        if size == 0 {
            return Err(QueryError::InvalidChunkSize { size });
        }
        Ok(Query::from(slice.chunks(size)))
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn zip<U, O>(self, other: O) -> Query<impl Iterator<Item = (I::Item, U)>>
    where
        O: IntoIterator<Item = U>,
    {
        self.into_query().zip(other)
    }

    pub fn zip_with<U, O, V, F>(self, other: O, combine: F) -> Query<impl Iterator<Item = V>>
    where
        O: IntoIterator<Item = U>,
        F: FnMut(I::Item, U) -> V,
    {
        self.into_query().zip_with(other, combine)
    }

    pub fn flat_map<U, O, F>(self, mapper: F) -> Query<impl Iterator<Item = U>>
    where
        O: IntoIterator<Item = U>,
        F: FnMut(I::Item) -> O,
    {
        self.into_query().flat_map(mapper)
    }

    pub fn filter_map<U, F>(self, mapper: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> Option<U>,
    {
        self.into_query().filter_map(mapper)
    }

    pub fn window(
        self,
        size: usize,
        step: usize,
    ) -> Result<Query<impl Iterator<Item = Vec<I::Item>>>, QueryError>
    where
        I::Item: Clone,
    {
        self.into_query().window(size, step)
    }
}
