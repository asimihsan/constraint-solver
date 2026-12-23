// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Experiment-local scorer for replaying one declared exact destroy set.

use std::convert::Infallible;

use constraint_solver_lns::{
    Problem, ReadyScorer, ScoreFreed, ScoredWorkUnits, ScorerInvocation, ScorerPreflight,
    ScoringContext, VariableId, VariableScoreRow,
};

/// Work spent projecting the legal domain for one fixed-set trial.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedSetProjectionWork {
    /// Legal variables inspected.
    pub legal_variables: usize,
}

/// Work spent emitting fixed-set score rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedSetScorerWork {
    /// Complete score rows emitted.
    pub rows: usize,
}

impl ScoredWorkUnits for FixedSetProjectionWork {
    fn scored_work_units(&self) -> u64 {
        u64::try_from(self.legal_variables).unwrap_or(u64::MAX)
    }
}

impl ScoredWorkUnits for FixedSetScorerWork {
    fn scored_work_units(&self) -> u64 {
        u64::try_from(self.rows).unwrap_or(u64::MAX)
    }
}

/// A checked experiment-local scorer: members receive one, non-members zero.
///
/// The generic resolver, rather than this scorer, owns exact-cardinality and
/// canonical-order validation. This scorer exists to evaluate one fixed counterfactual set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixedSetScorer {
    members: Vec<VariableId>,
}

impl FixedSetScorer {
    /// Admits a readable member list for generic scored repair.
    #[must_use]
    pub fn ready(members: Vec<VariableId>) -> ReadyScorer<Self> {
        match ScorerPreflight::<Self, Infallible>::ready(Self { members }) {
            ScorerPreflight::Ready(ready) => ready,
            ScorerPreflight::RuntimeIncompatible(cause) => match cause {},
        }
    }
}

impl<P: Problem> ScoreFreed<P> for FixedSetScorer {
    type Workspace = ();
    type ProjectionWork = FixedSetProjectionWork;
    type ScorerWork = FixedSetScorerWork;
    type AbstentionCause = Infallible;
    type Failure = Infallible;

    fn score(
        &self,
        context: ScoringContext<'_, '_, P>,
        _workspace: &mut Self::Workspace,
        rows: &mut Vec<VariableScoreRow>,
    ) -> ScorerInvocation<Self::ProjectionWork, Self::ScorerWork, Infallible, Infallible> {
        let legal = context.legal();
        let legal_variables = legal.len();
        for variable in legal {
            let score = if self.members.contains(&variable) {
                1.0_f64
            } else {
                0.0_f64
            };
            rows.push(VariableScoreRow::new(variable, score));
        }
        ScorerInvocation::Scores {
            projection: FixedSetProjectionWork { legal_variables },
            scorer: FixedSetScorerWork { rows: rows.len() },
        }
    }
}

#[cfg(test)]
mod tests {
    use constraint_solver_lns::{
        CspProblem, DestroySize, RunSetupEvaluation, ScoredSelectionOutcome,
        ScoredSelectionWorkspace, VariableId, with_scored_variables,
    };
    use std::num::NonZeroUsize;

    use super::FixedSetScorer;

    #[test]
    fn fixed_set_is_resolved_in_legal_domain_order() {
        let mut problem = CspProblem::<u8>::new();
        problem.variables(4, vec![0, 1]);
        let state = vec![0; 4];
        let current = RunSetupEvaluation::evaluate(&problem, state).into_parts().0;
        let ready = FixedSetScorer::ready(vec![VariableId(3), VariableId(1)]);
        let mut workspace = ScoredSelectionWorkspace::default();
        with_scored_variables(
            &problem,
            &current,
            &ready,
            DestroySize::new(NonZeroUsize::new(2).unwrap()),
            &mut workspace,
            |outcome| match outcome {
                ScoredSelectionOutcome::Selected { selection, .. } => {
                    assert_eq!(
                        selection.ids().collect::<Vec<_>>(),
                        [VariableId(1), VariableId(3)]
                    );
                }
                ScoredSelectionOutcome::Abstained { .. }
                | ScoredSelectionOutcome::Failed { .. }
                | ScoredSelectionOutcome::DomainTooSmall { .. } => {
                    panic!("complete fixed-set rows must select")
                }
            },
        );
    }
}
