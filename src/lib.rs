//! Lazy, statically-dispatched in-memory query pipelines.
//!
//! `Query<I>` is a consuming fluent builder over any iterator `I`, including
//! iterators borrowing source data. Use `.boxed()` only when a type-erased
//! iterator is useful at an API boundary.

mod pipeline;
mod query;

pub use pipeline::{ApplyRules, Rejected, RuleChain, Sink, StageStats, Trace, Validator};
pub use query::{
    Either, Group, GroupWorkspace, Grouped, JoinIndex, KeyedSort, OrderBy, Profile, Query,
    QueryError, QueryExplanation, SortWorkspace, Sorted, SortedIter, ThenBy,
};
