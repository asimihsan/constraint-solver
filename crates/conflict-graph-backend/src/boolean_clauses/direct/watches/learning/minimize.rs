// SPDX-License-Identifier: MPL-2.0

use super::{ExhaustedBudget, Literal, Search, Watches};

#[derive(Clone, Default)]
struct Marks {
    protected: u64,
    seen: u64,
}

/// Each attempt starts with clean visit marks. A failed attempt cannot lend a
/// partial derivation to the next. The stack holds each variable at most once.
pub(super) struct Minimizer {
    marks: Vec<Marks>,
    generation: u64,
    pending: Vec<usize>,
}

impl Minimizer {
    pub(super) fn new(variables: usize) -> Self {
        Self {
            marks: vec![Marks::default(); variables],
            generation: 0,
            pending: Vec::new(),
        }
    }

    pub(super) fn minimize(
        &mut self,
        learned: &mut Vec<Literal>,
        watches: &Watches,
        levels: &[usize],
        reasons: &[Option<usize>],
        search: &mut Search<'_>,
    ) -> Result<(), ExhaustedBudget> {
        if learned.is_empty() {
            return Ok(());
        }
        search.charge()?;
        self.generation += 1;
        let protected = self.generation;
        for literal in learned.iter() {
            search.charge()?;
            self.marks[literal.variable].protected = protected;
        }
        let mut kept = 0;
        for index in 0..learned.len() {
            let literal = learned[index];
            if !self.redundant(
                literal.variable,
                protected,
                watches,
                levels,
                reasons,
                search,
            )? {
                learned[kept] = literal;
                kept += 1;
            }
        }
        learned.truncate(kept);
        Ok(())
    }

    fn redundant(
        &mut self,
        variable: usize,
        protected: u64,
        watches: &Watches,
        levels: &[usize],
        reasons: &[Option<usize>],
        search: &mut Search<'_>,
    ) -> Result<bool, ExhaustedBudget> {
        search.charge()?;
        self.generation += 1;
        let seen = self.generation;
        self.pending.clear();
        self.pending.push(variable);
        self.marks[variable].seen = seen;
        while let Some(cause) = self.pending.pop() {
            search.charge()?;
            let Some(reason) = reasons[cause] else {
                return Ok(false);
            };
            for literal in &watches.clauses[reason].literals {
                search.charge()?;
                let antecedent = literal.variable;
                if antecedent == cause || levels[antecedent] == 0 {
                    continue;
                }
                // An original literal can be used even if removed later.
                // Its replacement uses strictly earlier trail assignments.
                let marks = &mut self.marks[antecedent];
                if marks.protected != protected && marks.seen != seen {
                    marks.seen = seen;
                    self.pending.push(antecedent);
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::{Literal, Minimizer, Search, Watches};
    use crate::boolean_clauses::{BooleanFormula, ClauseLimits};

    #[test]
    fn failed_walk_does_not_contaminate_shared_reason_walks() {
        let formula = BooleanFormula::new(
            6,
            &[vec![-1, 2], vec![-2, 3], vec![-2, 4], vec![-6, 5]],
            ClauseLimits {
                variables: 6,
                clauses: 4,
                literal_occurrences: 8,
                clause_width: 2,
            },
        )
        .unwrap();
        let mut search = Search::new(&formula, NonZeroU64::new(100).unwrap());
        let watches = Watches::prepare(&mut search).unwrap().unwrap();
        let initial = [4, 2, 3, 0].map(|variable| Literal {
            variable,
            positive: false,
        });
        let mut learned = initial.to_vec();
        let mut minimizer = Minimizer::new(6);
        minimizer
            .minimize(
                &mut learned,
                &watches,
                &[1; 6],
                &[None, Some(0), Some(1), Some(2), Some(3), None],
                &mut search,
            )
            .unwrap();
        assert_eq!(learned, [initial[0], initial[3]]);
    }
}
