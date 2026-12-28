use super::core::{KeyedSort, Query, Sorted};

impl<I: Iterator> Query<I> {
    pub fn take(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        Query {
            source: self.source.take(count),
        }
    }

    pub fn limit(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        self.take(count)
    }

    pub fn drop(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        Query {
            source: self.source.skip(count),
        }
    }

    pub fn offset(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        self.drop(count)
    }

    pub fn take_while<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        Query {
            source: self.source.take_while(predicate),
        }
    }

    pub fn skip_while<F>(self, mut predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        let mut source = self.source;
        let mut skipping = true;
        Query {
            source: std::iter::from_fn(move || {
                loop {
                    let item = source.next()?;
                    if skipping && predicate(&item) {
                        continue;
                    }
                    skipping = false;
                    return Some(item);
                }
            }),
        }
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn take(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        let mut source = self.source;
        let mut sorter = self.sorter;
        let mut output = None;
        Query::from(std::iter::from_fn(move || {
            if output.is_none() {
                if count == 0 {
                    output = Some(Vec::new().into_iter());
                    return None;
                }
                let mut rows: Vec<_> = source
                    .by_ref()
                    .enumerate()
                    .map(|(index, item)| {
                        let key = sorter.key(&item);
                        (index, item, key)
                    })
                    .collect();
                if rows.len() > count {
                    rows.select_nth_unstable_by(count, |a, b| {
                        sorter.compare(&a.2, &b.2).then_with(|| a.0.cmp(&b.0))
                    });
                    rows.truncate(count);
                }
                rows.sort_by(|a, b| sorter.compare(&a.2, &b.2).then_with(|| a.0.cmp(&b.0)));
                let selected: Vec<I::Item> = rows.into_iter().map(|(_, item, _)| item).collect();
                output = Some(selected.into_iter());
            }
            output.as_mut()?.next()
        }))
    }

    pub fn limit(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        self.take(count)
    }

    pub fn drop(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        Query::from(self.execute_lazy()).drop(count)
    }

    pub fn offset(self, count: usize) -> Query<impl Iterator<Item = I::Item>> {
        self.drop(count)
    }

    pub fn filter<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        Query::from(self.execute_lazy()).filter(predicate)
    }

    pub fn select<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        Query::from(self.execute_lazy()).select(projection)
    }

    pub fn where_<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.filter(predicate)
    }

    pub fn take_while<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.into_query().take_while(predicate)
    }

    pub fn skip_while<F>(self, predicate: F) -> Query<impl Iterator<Item = I::Item>>
    where
        F: FnMut(&I::Item) -> bool,
    {
        self.into_query().skip_while(predicate)
    }

    pub fn project<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        self.select(projection)
    }

    pub fn pluck<U, F>(self, projection: F) -> Query<impl Iterator<Item = U>>
    where
        F: FnMut(I::Item) -> U,
    {
        self.select(projection)
    }

    pub fn first(self) -> Option<I::Item> {
        self.take(1).execute().into_iter().next()
    }
}
