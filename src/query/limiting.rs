use super::core::Query;

impl<T: 'static> Query<T> {
    pub fn take(self, count: usize) -> Self {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.take(count)),
            sort_criteria: this.sort_criteria,
        }
    }
    pub fn limit(self, count: usize) -> Self {
        self.take(count)
    }
    pub fn drop(self, count: usize) -> Self {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.skip(count)),
            sort_criteria: this.sort_criteria,
        }
    }
    pub fn offset(self, count: usize) -> Self {
        self.drop(count)
    }
    pub fn take_while<F>(self, mut predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        let this = self.apply_sort();
        Self {
            source: Box::new(this.source.take_while(move |item| predicate(item))),
            sort_criteria: this.sort_criteria,
        }
    }
    pub fn skip_while<F>(self, mut predicate: F) -> Self
    where
        F: FnMut(&T) -> bool + 'static,
    {
        let this = self.apply_sort();
        let mut skipping = true;
        let mut source = this.source;
        let iter = std::iter::from_fn(move || {
            loop {
                if let Some(item) = source.next() {
                    if skipping && predicate(&item) {
                        continue;
                    }
                    skipping = false;
                    return Some(item);
                }
                return None;
            }
        });
        Self {
            source: Box::new(iter),
            sort_criteria: this.sort_criteria,
        }
    }
}
