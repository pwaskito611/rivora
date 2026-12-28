use crate::{KeyedSort, Query, QueryError, Sorted};

impl<I: Iterator> Query<I> {
    /// Lazily group items into batches of at most `size`.
    ///
    /// The final batch may contain fewer than `size` items. A size of zero
    /// returns [`QueryError::InvalidChunkSize`].
    pub fn chunk(
        self,
        size: usize,
    ) -> Result<Query<impl Iterator<Item = Vec<I::Item>>>, QueryError> {
        if size == 0 {
            return Err(QueryError::InvalidChunkSize { size });
        }

        let mut source = self.source.fuse();
        Ok(Query::from(std::iter::from_fn(move || {
            let batch: Vec<I::Item> = source.by_ref().take(size).collect();
            (!batch.is_empty()).then_some(batch)
        })))
    }

    /// Append another source of the same item type.
    pub fn chain<O>(self, other: O) -> Query<impl Iterator<Item = I::Item>>
    where
        O: IntoIterator<Item = I::Item>,
    {
        Query::from(self.source.chain(other))
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn chunk(
        self,
        size: usize,
    ) -> Result<Query<impl Iterator<Item = Vec<I::Item>>>, QueryError> {
        self.into_query().chunk(size)
    }

    pub fn chain<O>(self, other: O) -> Query<impl Iterator<Item = I::Item>>
    where
        O: IntoIterator<Item = I::Item>,
    {
        self.into_query().chain(other)
    }
}
