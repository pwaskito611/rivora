use crate::{KeyedSort, Query, Sorted};

impl<I: Iterator> Query<I> {
    /// Apply a reusable stage: any function from one query to another.
    pub fn pipe<R, S>(self, stage: S) -> R
    where
        S: FnOnce(Query<I>) -> R,
    {
        stage(self)
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    /// Apply a reusable Query stage to the lazily sorted iterator.
    ///
    /// Additional sort criteria must be added before this boundary.
    ///
    /// ```compile_fail
    /// use rivora::Query;
    ///
    /// let _ = Query::from([(1, "b"), (1, "a")])
    ///     .order_by(|row| row.0)
    ///     .pipe(|query| query.then_by(|row| row.1));
    /// ```
    pub fn pipe<R, S>(self, stage: S) -> R
    where
        S: FnOnce(Query<crate::SortedIter<I, C>>) -> R,
    {
        stage(self.into_query())
    }
}
