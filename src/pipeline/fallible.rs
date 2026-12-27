use crate::Query;

impl<T: 'static, E: 'static> Query<Result<T, E>> {
    /// Run a fallible step on `Ok` items; `Err` items pass through.
    pub fn and_then<U, F>(self, mut step: F) -> Query<Result<U, E>>
    where
        U: 'static,
        F: FnMut(T) -> Result<U, E> + 'static,
    {
        self.select(move |item| item.and_then(&mut step))
    }

    /// Project successful values while preserving errors.
    pub fn map_ok<U, F>(self, mut projection: F) -> Query<Result<U, E>>
    where
        U: 'static,
        F: FnMut(T) -> U + 'static,
    {
        self.select(move |item| item.map(&mut projection))
    }

    /// Project errors while preserving successful values.
    pub fn map_err<G, F>(self, mut projection: F) -> Query<Result<T, G>>
    where
        G: 'static,
        F: FnMut(E) -> G + 'static,
    {
        self.select(move |item| item.map_err(&mut projection))
    }

    /// Collect all values, stopping at the first error.
    pub fn try_execute(self) -> Result<Vec<T>, E> {
        self.execute_lazy().collect()
    }

    /// Consume everything, keeping values and errors in source order.
    pub fn split_results(self) -> (Vec<T>, Vec<E>) {
        let mut values = Vec::new();
        let mut errors = Vec::new();
        for item in self.execute_lazy() {
            match item {
                Ok(value) => values.push(value),
                Err(error) => errors.push(error),
            }
        }
        (values, errors)
    }
}
