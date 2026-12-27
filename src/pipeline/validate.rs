use crate::Query;

type Rule<T, V> = Box<dyn Fn(&T) -> Result<(), V>>;

/// An ordered set of rules. Every rule runs, so all violations are reported.
pub struct Validator<T, V> {
    rules: Vec<Rule<T, V>>,
}

/// An item that broke at least one rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected<T, V> {
    pub item: T,
    pub violations: Vec<V>,
}

impl<T, V> Validator<T, V> {
    /// Create an empty validator.
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    /// Append an ordered validation rule.
    pub fn rule<F>(mut self, rule: F) -> Self
    where
        F: Fn(&T) -> Result<(), V> + 'static,
    {
        self.rules.push(Box::new(rule));
        self
    }
}

impl<T, V> Default for Validator<T, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> Query<T> {
    /// Validate each item, returning every rule violation in declaration order.
    pub fn validate<V: 'static>(
        self,
        validator: Validator<T, V>,
    ) -> Query<Result<T, Rejected<T, V>>> {
        self.select(move |item| {
            let violations: Vec<V> = validator
                .rules
                .iter()
                .filter_map(|rule| rule(&item).err())
                .collect();
            if violations.is_empty() {
                Ok(item)
            } else {
                Err(Rejected { item, violations })
            }
        })
    }
}
