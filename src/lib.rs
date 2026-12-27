//! Lazy, owned, in-memory query pipelines.
//!
//! `Query<T>` is a consuming fluent builder over owned iterators.

mod pipeline;
mod query;

pub use pipeline::{Rejected, Sink, StageStats, Trace, Validator};
pub use query::{Either, Group, Grouped, Profile, Query, QueryError, QueryExplanation};
