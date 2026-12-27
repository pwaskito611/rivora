use crate::Query;

impl<T: 'static> Query<T> {
    /// Apply a reusable stage: any function from one query to another.
    pub fn pipe<U, S>(self, stage: S) -> Query<U>
    where
        S: FnOnce(Query<T>) -> Query<U>,
    {
        stage(self)
    }
}
