use crate::{Query, QueryError};

impl<T: 'static> Query<T> {
    /// Lazily group items into batches of at most `size`.
    ///
    /// The final batch may contain fewer than `size` items. A size of zero
    /// returns [`QueryError::InvalidChunkSize`].
    pub fn chunk(self, size: usize) -> Result<Query<Vec<T>>, QueryError> {
        if size == 0 {
            return Err(QueryError::InvalidChunkSize { size });
        }
        let mut source = self.execute_lazy().fuse();
        Ok(Query::from(std::iter::from_fn(move || {
            let batch: Vec<T> = source.by_ref().take(size).collect();
            (!batch.is_empty()).then_some(batch)
        })))
    }

    /// Append another source of the same item type.
    pub fn chain<I>(self, other: I) -> Query<T>
    where
        I: IntoIterator<Item = T>,
        I::IntoIter: 'static,
    {
        Query::from(self.execute_lazy().chain(other))
    }
}
