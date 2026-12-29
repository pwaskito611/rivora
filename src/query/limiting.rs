use super::core::{KeyedSort, Query, Sorted};
use std::cmp::Ordering;

fn compare_rows<T, C: KeyedSort<T>>(
    sorter: &mut C,
    left: &(usize, T, C::Key),
    right: &(usize, T, C::Key),
    stable: bool,
) -> Ordering {
    let order = sorter.compare(&left.1, &left.2, &right.1, &right.2);
    if stable {
        order.then_with(|| left.0.cmp(&right.0))
    } else {
        order
    }
}

fn sift_up<T, C: KeyedSort<T>>(
    heap: &mut [(usize, T, C::Key)],
    mut child: usize,
    sorter: &mut C,
    stable: bool,
) {
    while child > 0 {
        let parent = (child - 1) / 2;
        if compare_rows(sorter, &heap[parent], &heap[child], stable) != Ordering::Less {
            break;
        }
        heap.swap(parent, child);
        child = parent;
    }
}

fn sift_down<T, C: KeyedSort<T>>(
    heap: &mut [(usize, T, C::Key)],
    mut parent: usize,
    sorter: &mut C,
    stable: bool,
) {
    loop {
        let left = parent * 2 + 1;
        if left >= heap.len() {
            break;
        }
        let right = left + 1;
        let worse_child = if right < heap.len()
            && compare_rows(sorter, &heap[left], &heap[right], stable) == Ordering::Less
        {
            right
        } else {
            left
        };
        if compare_rows(sorter, &heap[parent], &heap[worse_child], stable) != Ordering::Less {
            break;
        }
        heap.swap(parent, worse_child);
        parent = worse_child;
    }
}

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
        let stable = self.stable;
        let mut output = None;
        Query::from(std::iter::from_fn(move || {
            if output.is_none() {
                if count == 0 {
                    output = Some(Vec::new().into_iter());
                    return None;
                }
                let mut heap = Vec::with_capacity(count.min(source.size_hint().0));
                for (index, item) in source.by_ref().enumerate() {
                    let key = sorter.key(&item);
                    let row = (index, item, key);
                    if heap.len() < count {
                        heap.push(row);
                        let child = heap.len() - 1;
                        sift_up(&mut heap, child, &mut sorter, stable);
                    } else if compare_rows(&mut sorter, &row, &heap[0], stable) == Ordering::Less {
                        heap[0] = row;
                        sift_down(&mut heap, 0, &mut sorter, stable);
                    }
                }
                if stable {
                    heap.sort_by(|left, right| compare_rows(&mut sorter, left, right, true));
                } else {
                    heap.sort_unstable_by(|left, right| {
                        compare_rows(&mut sorter, left, right, false)
                    });
                }
                let mut selected = Vec::with_capacity(heap.len());
                selected.extend(heap.into_iter().map(|(_, item, _)| item));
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

    /// Return the item that sorts first using a linear scan, without sorting.
    pub fn first(self) -> Option<I::Item> {
        let mut source = self.source;
        let mut sorter = self.sorter;
        let mut best: Option<(I::Item, C::Key)> = None;
        for item in source.by_ref() {
            let key = sorter.key(&item);
            let replace = best.as_ref().is_none_or(|(best_item, best_key)| {
                sorter.compare(&item, &key, best_item, best_key) == Ordering::Less
            });
            if replace {
                best = Some((item, key));
            }
        }
        best.map(|(item, _)| item)
    }
}
