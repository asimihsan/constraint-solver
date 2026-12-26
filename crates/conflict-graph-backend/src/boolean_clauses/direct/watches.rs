// SPDX-License-Identifier: MPL-2.0

mod learning;
#[cfg(any(test, feature = "clause-learning-profile"))]
pub use learning::LearningPhaseWork;
pub use learning::{
    LearningAnswer, LearningLimits, LearningMode, LearningProof, LearningStop, ProofRecordingLimits,
};

use std::num::NonZeroU64;

use super::{DirectClauseAnswer, ExhaustedBudget, Literal, Scan, Search};
use crate::boolean_clauses::{BooleanFormula, BooleanVerdict};

struct Clause {
    literals: Vec<Literal>,
    watched: [usize; 2],
}

struct Watches {
    clauses: Vec<Clause>,
    by_literal: Vec<Vec<usize>>,
    propagated: usize,
}

impl Literal {
    fn watch_index(self) -> usize {
        self.variable * 2 + usize::from(self.positive)
    }
}

impl BooleanFormula {
    /// Solve directly with watched-literal propagation and deterministic branching.
    pub fn solve_watched(&self, work_limit: NonZeroU64) -> DirectClauseAnswer {
        let mut search = Search::new(self, work_limit);
        let verdict = Watches::prepare(&mut search)
            .and_then(|start| match start {
                Some(mut watches) => watches.run(&mut search),
                None => Ok(BooleanVerdict::Unsat),
            })
            .unwrap_or(BooleanVerdict::Unknown);
        DirectClauseAnswer {
            verdict,
            work: search.work,
        }
    }
}

impl Watches {
    fn prepare(search: &mut Search<'_>) -> Result<Option<Self>, ExhaustedBudget> {
        let mut watches = Self {
            clauses: Vec::new(),
            by_literal: vec![Vec::new(); search.values.len() * 2],
            propagated: 0,
        };
        for source in search.clauses {
            search.charge()?;
            let mut signs = std::collections::BTreeSet::new();
            let mut tautology = false;
            for &literal in source {
                search.charge()?;
                if signs.contains(&(literal.watch_index() ^ 1)) {
                    tautology = true;
                    break;
                }
                signs.insert(literal.watch_index());
            }
            if tautology {
                continue;
            }
            let literals: Vec<_> = signs
                .into_iter()
                .map(|index| Literal {
                    variable: index / 2,
                    positive: index % 2 != 0,
                })
                .collect();
            match literals.as_slice() {
                [] => {
                    search.work.conflicts += 1;
                    return Ok(None);
                }
                [literal] => match search.values[literal.variable] {
                    Some(value) if value != literal.positive => {
                        search.work.conflicts += 1;
                        return Ok(None);
                    }
                    Some(_) => {}
                    None => {
                        search.work.propagations += 1;
                        search.assign(*literal);
                    }
                },
                _ => {
                    watches.attach(literals);
                }
            }
        }
        Ok(Some(watches))
    }

    fn attach(&mut self, literals: Vec<Literal>) -> usize {
        let id = self.clauses.len();
        let watched = if literals.len() == 1 {
            // Learned unit clauses assert at root and are never rolled back.
            [0, 0]
        } else {
            self.by_literal[literals[0].watch_index()].push(id);
            self.by_literal[literals[1].watch_index()].push(id);
            [0, 1]
        };
        self.clauses.push(Clause { literals, watched });
        id
    }

    fn propagate(
        &mut self,
        search: &mut Search<'_>,
        mut record_reason: impl FnMut(Literal, usize),
    ) -> Result<Option<usize>, ExhaustedBudget> {
        while self.propagated < search.trail.len() {
            let variable = search.trail[self.propagated];
            self.propagated += 1;
            let value = search.values[variable].expect("trail variables are assigned");
            let falsified = Literal {
                variable,
                positive: !value,
            }
            .watch_index();
            let mut position = 0;
            while position < self.by_literal[falsified].len() {
                search.charge()?;
                let id = self.by_literal[falsified][position];
                let clause = &mut self.clauses[id];
                let slot =
                    usize::from(clause.literals[clause.watched[0]].watch_index() != falsified);
                let other = clause.literals[clause.watched[1 - slot]];
                if search.values[other.variable] == Some(other.positive) {
                    position += 1;
                    continue;
                }
                let mut replacement = None;
                for (index, &literal) in clause.literals.iter().enumerate() {
                    search.charge()?;
                    if !clause.watched.contains(&index)
                        && search.values[literal.variable] != Some(!literal.positive)
                    {
                        replacement = Some((index, literal));
                        break;
                    }
                }
                if let Some((index, literal)) = replacement {
                    clause.watched[slot] = index;
                    self.by_literal[falsified].swap_remove(position);
                    self.by_literal[literal.watch_index()].push(id);
                    continue;
                }
                match search.values[other.variable] {
                    Some(_) => return Ok(Some(id)),
                    None => {
                        search.work.propagations += 1;
                        search.assign(other);
                        record_reason(other, id);
                    }
                }
                position += 1;
            }
        }
        Ok(None)
    }

    fn run(&mut self, search: &mut Search<'_>) -> Result<BooleanVerdict, ExhaustedBudget> {
        loop {
            let step = if self.propagate(search, |_, _| {})?.is_none() {
                search.scan()?
            } else {
                Scan::Contradiction
            };
            let was_conflict = matches!(step, Scan::Contradiction);
            if let Some(answer) = search.advance(step)? {
                return Ok(answer);
            }
            if was_conflict {
                // The restored prefix was already propagated before the branch.
                self.propagated = search.trail.len() - 1;
            }
        }
    }
}
