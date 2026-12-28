use std::marker::PhantomData;

use crate::{KeyedSort, Query, Sorted};

/// Static rule-list terminator.
#[doc(hidden)]
pub struct NoRules;
/// Static rule-list node.
#[doc(hidden)]
pub struct RuleChain<R, F>(pub R, pub F);

pub trait ApplyRules<T, V> {
    fn apply(&self, item: &T, violations: &mut Vec<V>, fail_fast: bool) -> bool;
}

impl<T, V> ApplyRules<T, V> for NoRules {
    fn apply(&self, _: &T, _: &mut Vec<V>, _: bool) -> bool {
        true
    }
}

impl<T, V, R, F> ApplyRules<T, V> for RuleChain<R, F>
where
    R: ApplyRules<T, V>,
    F: Fn(&T) -> Result<(), V>,
{
    fn apply(&self, item: &T, violations: &mut Vec<V>, fail_fast: bool) -> bool {
        if !self.0.apply(item, violations, fail_fast) {
            return false;
        }
        if let Err(violation) = (self.1)(item) {
            violations.push(violation);
            return !fail_fast;
        }
        true
    }
}

/// An ordered statically-dispatched set of validation rules.
pub struct Validator<T, V, R = NoRules> {
    rules: R,
    fail_fast: bool,
    marker: PhantomData<fn(&T) -> V>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected<T, V> {
    pub item: T,
    pub violations: Vec<V>,
}

impl<T, V> Validator<T, V, NoRules> {
    pub fn new() -> Self {
        Self {
            rules: NoRules,
            fail_fast: false,
            marker: PhantomData,
        }
    }
}

impl<T, V, R> Validator<T, V, R> {
    pub fn rule<F>(self, rule: F) -> Validator<T, V, RuleChain<R, F>>
    where
        F: Fn(&T) -> Result<(), V>,
    {
        Validator {
            rules: RuleChain(self.rules, rule),
            fail_fast: self.fail_fast,
            marker: PhantomData,
        }
    }

    /// Stop checking rules for an item after the first rejection.
    pub fn fail_fast(mut self) -> Self {
        self.fail_fast = true;
        self
    }
}

impl<T, V> Default for Validator<T, V, NoRules> {
    fn default() -> Self {
        Self::new()
    }
}

impl<I: Iterator<Item = T>, T> Query<I> {
    pub fn validate<V, R>(
        self,
        validator: Validator<T, V, R>,
    ) -> Query<impl Iterator<Item = Result<T, Rejected<T, V>>>>
    where
        R: ApplyRules<T, V>,
    {
        Query::from(self.source.map(move |item| {
            let mut violations = Vec::new();
            validator
                .rules
                .apply(&item, &mut violations, validator.fail_fast);
            if violations.is_empty() {
                Ok(item)
            } else {
                Err(Rejected { item, violations })
            }
        }))
    }
}

impl<I: Iterator<Item = T>, T, C> Sorted<I, C>
where
    C: KeyedSort<T>,
{
    pub fn validate<V, R>(
        self,
        validator: Validator<T, V, R>,
    ) -> Query<impl Iterator<Item = Result<T, Rejected<T, V>>>>
    where
        R: ApplyRules<T, V>,
    {
        self.into_query().validate(validator)
    }
}
