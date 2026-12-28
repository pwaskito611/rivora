use crate::{KeyedSort, Query, Sorted};

impl<I: Iterator<Item = Result<T, E>>, T, E> Query<I> {
    pub fn and_then<U, F>(self, mut step: F) -> Query<impl Iterator<Item = Result<U, E>>>
    where
        F: FnMut(T) -> Result<U, E>,
    {
        Query::from(self.source.map(move |item| item.and_then(&mut step)))
    }

    pub fn map_ok<U, F>(self, mut projection: F) -> Query<impl Iterator<Item = Result<U, E>>>
    where
        F: FnMut(T) -> U,
    {
        Query::from(self.source.map(move |item| item.map(&mut projection)))
    }

    pub fn map_err<G, F>(self, mut projection: F) -> Query<impl Iterator<Item = Result<T, G>>>
    where
        F: FnMut(E) -> G,
    {
        Query::from(self.source.map(move |item| item.map_err(&mut projection)))
    }

    pub fn try_execute(self) -> Result<Vec<T>, E> {
        self.source.collect()
    }

    pub fn split_results(self) -> (Vec<T>, Vec<E>) {
        let (lower, _) = self.source.size_hint();
        let mut values = Vec::with_capacity(lower);
        let mut errors = Vec::new();
        for item in self.source {
            match item {
                Ok(value) => values.push(value),
                Err(error) => errors.push(error),
            }
        }
        (values, errors)
    }
}

impl<I: Iterator<Item = Result<T, E>>, T, E, C> Sorted<I, C>
where
    C: KeyedSort<Result<T, E>>,
{
    pub fn and_then<U, F>(self, step: F) -> Query<impl Iterator<Item = Result<U, E>>>
    where
        F: FnMut(T) -> Result<U, E>,
    {
        self.into_query().and_then(step)
    }

    pub fn map_ok<U, F>(self, projection: F) -> Query<impl Iterator<Item = Result<U, E>>>
    where
        F: FnMut(T) -> U,
    {
        self.into_query().map_ok(projection)
    }

    pub fn map_err<G, F>(self, projection: F) -> Query<impl Iterator<Item = Result<T, G>>>
    where
        F: FnMut(E) -> G,
    {
        self.into_query().map_err(projection)
    }

    pub fn try_execute(self) -> Result<Vec<T>, E> {
        self.into_query().try_execute()
    }

    pub fn split_results(self) -> (Vec<T>, Vec<E>) {
        self.into_query().split_results()
    }
}
