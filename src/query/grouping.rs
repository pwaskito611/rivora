use std::collections::HashMap;
use std::hash::Hash;

use super::core::{Group, Grouped, Query};

impl<T: 'static> Query<T> {
    /// Group items by key, preserving the first occurrence of each key.
    pub fn group_by<K, F>(self, mut key: F) -> Grouped<K, T>
    where
        K: Hash + Eq + Clone + 'static,
        F: FnMut(&T) -> K + 'static,
    {
        let this = self.apply_sort();
        let mut lookup: HashMap<K, usize> = HashMap::new();
        let mut groups: Vec<Group<K, T>> = Vec::new();
        for item in this.source {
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
}
