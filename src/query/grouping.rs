use std::collections::HashMap;
use std::hash::Hash;

use super::core::{Group, Grouped, KeyedSort, Query, Sorted};

pub(super) fn group_source<I, K, F>(source: I, mut key: F) -> Grouped<K, I::Item>
where
    I: Iterator,
    K: Hash + Eq + Clone,
    F: FnMut(&I::Item) -> K,
{
    let (lower, _) = source.size_hint();
    let mut lookup: HashMap<K, usize> = HashMap::with_capacity(lower);
    let mut groups: Vec<Group<K, I::Item>> = Vec::with_capacity(lower);
    for item in source {
        let k = key(&item);
        if let Some(&i) = lookup.get(&k) {
            groups[i].items.push(item);
        } else {
            lookup.insert(k.clone(), groups.len());
            groups.push(Group {
                key: k,
                items: vec![item],
            });
        }
    }
    Grouped { groups }
}

impl<I: Iterator> Query<I> {
    pub fn group_by<K, F>(self, key: F) -> Grouped<K, I::Item>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        group_source(self.source, key)
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn group_by<K, F>(self, key: F) -> Grouped<K, I::Item>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().group_by(key)
    }

    pub fn group_by_sorted<K, F>(self, key: F) -> Vec<(K, Vec<I::Item>)>
    where
        K: Eq,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().group_by_sorted(key)
    }
}

impl<I: Iterator> Query<I> {
    pub fn group_by_sorted<K, F>(self, mut key: F) -> Vec<(K, Vec<I::Item>)>
    where
        K: Eq,
        F: FnMut(&I::Item) -> K,
    {
        let mut groups: Vec<(K, Vec<I::Item>)> = Vec::new();
        for item in self.source {
            let k = key(&item);
            if let Some((last, values)) = groups.last_mut()
                && *last == k
            {
                values.push(item);
            } else {
                groups.push((k, vec![item]));
            }
        }
        groups
    }
}
