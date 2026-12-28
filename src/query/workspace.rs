use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};

/// Reusable first-seen storage for keyed accumulations.
pub struct GroupWorkspace<K, V, S = std::collections::hash_map::RandomState> {
    pub(crate) lookup: HashMap<K, usize, S>,
    pub(crate) entries: Vec<(K, V)>,
}

impl<K: Eq + Hash, V> GroupWorkspace<K, V> {
    pub fn new() -> Self {
        Self::with_hasher(std::collections::hash_map::RandomState::new())
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> GroupWorkspace<K, V, S> {
    pub fn with_hasher(hasher: S) -> Self {
        Self {
            lookup: HashMap::with_hasher(hasher),
            entries: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.lookup.clear();
        self.entries.clear();
    }

    pub fn reserve(&mut self, additional: usize) {
        self.lookup.reserve(additional);
        self.entries.reserve(additional);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn capacity(&self) -> usize {
        self.entries.capacity()
    }
    pub fn as_slice(&self) -> &[(K, V)] {
        &self.entries
    }
}

impl<K: Eq + Hash, V> Default for GroupWorkspace<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

/// Reusable typed key/item storage for sorted materialization.
pub struct SortWorkspace<T, K> {
    pub(crate) entries: Vec<(T, K)>,
}

impl<T, K> SortWorkspace<T, K> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn reserve(&mut self, additional: usize) {
        self.entries.reserve(additional);
    }
    pub fn capacity(&self) -> usize {
        self.entries.capacity()
    }
}

impl<T, K> Default for SortWorkspace<T, K> {
    fn default() -> Self {
        Self::new()
    }
}
