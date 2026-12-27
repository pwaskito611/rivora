use super::core::Query;

impl<T: 'static> Query<T> {
    pub fn exists<F>(mut self, mut predicate: F) -> bool
    where
        F: FnMut(&T) -> bool,
    {
        self = self.apply_sort();
        self.source.any(|item| predicate(&item))
    }
    pub fn first(mut self) -> Option<T> {
        self = self.apply_sort();
        self.source.next()
    }
    pub fn last(self) -> Option<T> {
        self.apply_sort().source.last()
    }
    pub fn count(self) -> usize {
        self.apply_sort().source.count()
    }
    pub fn partition<F>(self, mut predicate: F) -> (Vec<T>, Vec<T>)
    where
        F: FnMut(&T) -> bool,
    {
        let mut yes = Vec::new();
        let mut no = Vec::new();
        for item in self.apply_sort().source {
            if predicate(&item) {
                yes.push(item);
            } else {
                no.push(item);
            }
        }
        (yes, no)
    }
}
