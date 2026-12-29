use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::ops::AddAssign;

use super::core::{Group, GroupQuery, Grouped, KeyedSort, Query, QueryError, Sorted, SortedIter};
use super::workspace::GroupWorkspace;

const DEFAULT_GROUP_RESERVE_LIMIT: usize = 1024;

fn reserve_hint(lower: usize, expected_groups: Option<usize>) -> usize {
    expected_groups.unwrap_or(lower.min(DEFAULT_GROUP_RESERVE_LIMIT))
}

pub(super) fn group_source<I, K, F>(source: I, mut key: F) -> Grouped<K, I::Item>
where
    I: Iterator,
    K: Hash + Eq + Clone,
    F: FnMut(&I::Item) -> K,
{
    let (lower, _) = source.size_hint();
    group_source_with_hasher(
        source,
        &mut key,
        reserve_hint(lower, None),
        std::collections::hash_map::RandomState::new(),
    )
}

fn group_source_with_hasher<I, K, F, S>(
    source: I,
    key: &mut F,
    reserve: usize,
    hasher: S,
) -> Grouped<K, I::Item>
where
    I: Iterator,
    K: Hash + Eq + Clone,
    F: FnMut(&I::Item) -> K,
    S: BuildHasher,
{
    let mut lookup: HashMap<K, usize, S> = HashMap::with_capacity_and_hasher(reserve, hasher);
    let mut groups: Vec<Group<K, I::Item>> = Vec::with_capacity(reserve);
    for item in source {
        let group_key = key(&item);
        if let Some(&position) = lookup.get(&group_key) {
            groups[position].items.push(item);
        } else {
            lookup.insert(group_key.clone(), groups.len());
            groups.push(Group {
                key: group_key,
                items: vec![item],
            });
        }
    }
    Grouped { groups }
}

impl<I: Iterator> Query<I> {
    /// Begin a deferred grouping operation, preserving first-seen key order.
    pub fn group_by<K, F>(self, key: F) -> GroupQuery<I, K, F>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        GroupQuery {
            source: self.source,
            key,
            expected_groups: None,
            hasher: std::collections::hash_map::RandomState::new(),
            marker: std::marker::PhantomData,
        }
    }

    /// Group by a dense integer key in `0..groups`, preserving first-seen order.
    ///
    /// Only observed keys are returned; unobserved values in the range do not
    /// produce empty groups. Returns [`QueryError::GroupKeyOutOfRange`] if a
    /// selected key is outside the range.
    ///
    /// ```
    /// use rivora::Query;
    ///
    /// let grouped = Query::from(vec![(2usize, "c"), (0, "a"), (2, "d")])
    ///     .group_dense(4, |item| item.0)
    ///     .unwrap();
    /// assert_eq!(
    ///     grouped.groups.iter().map(|group| group.key).collect::<Vec<_>>(),
    ///     vec![2, 0],
    /// );
    /// ```
    pub fn group_dense<F>(
        self,
        groups: usize,
        mut key: F,
    ) -> Result<Grouped<usize, I::Item>, QueryError>
    where
        F: FnMut(&I::Item) -> usize,
    {
        let mut positions: Vec<Option<usize>> = vec![None; groups];
        let mut output: Vec<Group<usize, I::Item>> = Vec::new();
        for item in self.source {
            let group_key = key(&item);
            let Some(position) = positions.get_mut(group_key) else {
                return Err(QueryError::GroupKeyOutOfRange {
                    key: group_key,
                    groups,
                });
            };
            if let Some(position) = *position {
                output[position].items.push(item);
            } else {
                *position = Some(output.len());
                output.push(Group {
                    key: group_key,
                    items: vec![item],
                });
            }
        }
        Ok(Grouped { groups: output })
    }

    pub fn group_by_sorted<K, F>(self, mut key: F) -> Vec<(K, Vec<I::Item>)>
    where
        K: Eq,
        F: FnMut(&I::Item) -> K,
    {
        let mut groups: Vec<(K, Vec<I::Item>)> = Vec::new();
        for item in self.source {
            let group_key = key(&item);
            if let Some((last, values)) = groups.last_mut()
                && *last == group_key
            {
                values.push(item);
            } else {
                groups.push((group_key, vec![item]));
            }
        }
        groups
    }
}

impl<I: Iterator, K, F, S> GroupQuery<I, K, F, S>
where
    K: Hash + Eq + Clone,
    F: FnMut(&I::Item) -> K,
    S: BuildHasher,
{
    /// Set the expected number of distinct keys to reserve for this operation.
    ///
    /// This is a capacity hint; it does not limit the number of groups.
    pub fn expected_groups(mut self, count: usize) -> Self {
        self.expected_groups = Some(count);
        self
    }

    /// Use a caller-selected hash builder for owned grouping terminals.
    ///
    /// Workspace-backed terminals use the hasher owned by their workspace.
    pub fn with_hasher<H: BuildHasher>(self, hasher: H) -> GroupQuery<I, K, F, H> {
        GroupQuery {
            source: self.source,
            key: self.key,
            expected_groups: self.expected_groups,
            hasher,
            marker: std::marker::PhantomData,
        }
    }

    fn reserve(&self) -> usize {
        reserve_hint(self.source.size_hint().0, self.expected_groups)
    }

    /// Materialize groups and their items, preserving first-seen key order.
    pub fn collect(self) -> Grouped<K, I::Item> {
        let reserve = self.reserve();
        let mut key = self.key;
        group_source_with_hasher(self.source, &mut key, reserve, self.hasher)
    }

    /// Return each first-seen key and its number of items.
    pub fn count(self) -> Vec<(K, usize)> {
        let reserve = self.reserve();
        let mut key = self.key;
        let mut lookup: HashMap<K, usize, S> =
            HashMap::with_capacity_and_hasher(reserve, self.hasher);
        let mut result: Vec<(K, usize)> = Vec::with_capacity(reserve);
        for item in self.source {
            let group_key = key(&item);
            if let Some(&position) = lookup.get(&group_key) {
                result[position].1 += 1;
            } else {
                lookup.insert(group_key.clone(), result.len());
                result.push((group_key, 1));
            }
        }
        result
    }

    /// Sum projected values for each first-seen key.
    ///
    /// The value selector borrows each source item; the selected value type
    /// implements [`AddAssign`].
    pub fn sum<V, VF>(self, mut value: VF) -> Vec<(K, V)>
    where
        V: AddAssign<V>,
        VF: FnMut(&I::Item) -> V,
    {
        let reserve = self.reserve();
        let mut key = self.key;
        let mut lookup: HashMap<K, usize, S> =
            HashMap::with_capacity_and_hasher(reserve, self.hasher);
        let mut result: Vec<(K, V)> = Vec::with_capacity(reserve);
        for item in self.source {
            let group_key = key(&item);
            let value = value(&item);
            if let Some(&position) = lookup.get(&group_key) {
                result[position].1 += value;
            } else {
                lookup.insert(group_key.clone(), result.len());
                result.push((group_key, value));
            }
        }
        result
    }

    /// Fold each key into a fresh in-place accumulator.
    ///
    /// The initializer receives a reference to each newly observed key. The
    /// reducer receives a mutable accumulator and each owned source item.
    pub fn fold<A, IF, RF>(self, mut initial: IF, mut reducer: RF) -> Vec<(K, A)>
    where
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        let reserve = self.reserve();
        let mut key = self.key;
        let mut lookup: HashMap<K, usize, S> =
            HashMap::with_capacity_and_hasher(reserve, self.hasher);
        let mut result: Vec<(K, A)> = Vec::with_capacity(reserve);
        for item in self.source {
            let group_key = key(&item);
            let position = if let Some(&position) = lookup.get(&group_key) {
                position
            } else {
                let position = result.len();
                lookup.insert(group_key.clone(), position);
                let accumulator = initial(&group_key);
                result.push((group_key, accumulator));
                position
            };
            reducer(&mut result[position].1, item);
        }
        result
    }

    /// Count into reusable workspace storage and borrow the ordered result.
    ///
    /// The workspace's hasher is used for workspace-backed terminals.
    pub fn count_with_workspace<S2>(
        self,
        workspace: &mut GroupWorkspace<K, usize, S2>,
    ) -> &[(K, usize)]
    where
        S2: BuildHasher,
    {
        workspace.clear();
        workspace.reserve(self.reserve());
        let mut key = self.key;
        drop(self.hasher);
        for item in self.source {
            let group_key = key(&item);
            if let Some(&position) = workspace.lookup.get(&group_key) {
                workspace.entries[position].1 += 1;
            } else {
                let position = workspace.entries.len();
                workspace.lookup.insert(group_key.clone(), position);
                workspace.entries.push((group_key, 1));
            }
        }
        &workspace.entries
    }

    /// Sum into reusable workspace storage and borrow the ordered result.
    pub fn sum_with_workspace<V, S2, VF>(
        self,
        workspace: &mut GroupWorkspace<K, V, S2>,
        mut value: VF,
    ) -> &[(K, V)]
    where
        V: AddAssign<V>,
        S2: BuildHasher,
        VF: FnMut(&I::Item) -> V,
    {
        workspace.clear();
        workspace.reserve(self.reserve());
        let mut key = self.key;
        drop(self.hasher);
        for item in self.source {
            let group_key = key(&item);
            let value = value(&item);
            if let Some(&position) = workspace.lookup.get(&group_key) {
                workspace.entries[position].1 += value;
            } else {
                let position = workspace.entries.len();
                workspace.lookup.insert(group_key.clone(), position);
                workspace.entries.push((group_key, value));
            }
        }
        &workspace.entries
    }

    /// Fold into reusable workspace storage and borrow the ordered result.
    pub fn fold_with_workspace<A, S2, IF, RF>(
        self,
        workspace: &mut GroupWorkspace<K, A, S2>,
        mut initial: IF,
        mut reducer: RF,
    ) -> &[(K, A)]
    where
        S2: BuildHasher,
        IF: FnMut(&K) -> A,
        RF: FnMut(&mut A, I::Item),
    {
        workspace.clear();
        workspace.reserve(self.reserve());
        let mut key = self.key;
        drop(self.hasher);
        for item in self.source {
            let group_key = key(&item);
            let position = if let Some(&position) = workspace.lookup.get(&group_key) {
                position
            } else {
                let position = workspace.entries.len();
                workspace.lookup.insert(group_key.clone(), position);
                workspace
                    .entries
                    .push((group_key.clone(), initial(&group_key)));
                position
            };
            reducer(&mut workspace.entries[position].1, item);
        }
        &workspace.entries
    }
}

impl<I: Iterator, C> Sorted<I, C>
where
    C: KeyedSort<I::Item>,
{
    pub fn group_by<K, F>(self, key: F) -> GroupQuery<SortedIter<I, C>, K, F>
    where
        K: Hash + Eq + Clone,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().group_by(key)
    }

    pub fn group_dense<F>(
        self,
        groups: usize,
        key: F,
    ) -> Result<Grouped<usize, I::Item>, QueryError>
    where
        F: FnMut(&I::Item) -> usize,
    {
        self.into_query().group_dense(groups, key)
    }

    pub fn group_by_sorted<K, F>(self, key: F) -> Vec<(K, Vec<I::Item>)>
    where
        K: Eq,
        F: FnMut(&I::Item) -> K,
    {
        self.into_query().group_by_sorted(key)
    }
}
