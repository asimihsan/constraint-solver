// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Independent preflight and post-evaluation validation for declared CSPs.

use crate::conflict::VariableId;
use crate::relation::ChangedValue;
use crate::search::{CandidateFacts, EvaluatedCandidateFacts, Evaluation as _, PhaseExecution};

use super::{
    CspProblem, DeclaredAction, DeclaredFinalValidationError, DeclaredRealizationError,
    DeclaredValidationWork,
};

pub(super) fn validate_submission<V, Q>(
    problem: &CspProblem<V, Q>,
    current: &crate::EvaluatedState<CspProblem<V, Q>>,
    facts: &CandidateFacts<CspProblem<V, Q>>,
    state: &[V],
) -> Result<(), DeclaredRealizationError<V>>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    {
        let action = *facts.attempted().action();
        let candidate = facts.attempted().candidate();
        let relations = facts.relations();
        let requested = relations.requested().as_slice();
        if requested != [action] {
            return Err(DeclaredRealizationError::RequestedScope {
                expected: action,
                actual: requested.to_vec(),
            });
        }
        if candidate.assignments.is_empty() {
            return Err(DeclaredRealizationError::EmptyCandidate { action });
        }
        if candidate.assignments.len() > action.destroy.get() {
            return Err(DeclaredRealizationError::TooManyAssignments {
                allowance: action.destroy.get(),
                actual: candidate.assignments.len(),
            });
        }

        let mut reconstructed = current.state().clone();
        let mut realized = Vec::with_capacity(candidate.assignments.len());
        let mut changed = Vec::new();
        for (position, (decision, value)) in candidate.assignments.iter().enumerate() {
            if let Some(first) = candidate.assignments[..position]
                .iter()
                .position(|(prior, _)| prior == decision)
            {
                return Err(DeclaredRealizationError::DuplicateDecision {
                    decision: *decision,
                    first,
                    duplicate: position,
                });
            }
            let Some(slot) = problem.slot(*decision) else {
                return Err(DeclaredRealizationError::UnknownDecision {
                    decision: *decision,
                });
            };
            if !problem.domain(*decision).contains(value) {
                return Err(DeclaredRealizationError::ValueOutsideDomain {
                    decision: *decision,
                    value: *value,
                });
            }
            let Some(before) = reconstructed.get(slot).copied() else {
                return Err(DeclaredRealizationError::UnknownDecision {
                    decision: *decision,
                });
            };
            reconstructed[slot] = *value;
            realized.push(*decision);
            if before != *value
                && let Ok(change) = ChangedValue::try_new(*decision, before, *value)
            {
                changed.push(change);
            }
        }

        validate_relations::<V, Q>(facts, action, &realized, &changed)?;
        if reconstructed != state {
            return Err(DeclaredRealizationError::SubmittedState {
                expected: reconstructed,
                actual: state.to_vec(),
            });
        }
        Ok(())
    }
}

fn validate_relations<V, Q>(
    facts: &CandidateFacts<CspProblem<V, Q>>,
    action: DeclaredAction,
    realized: &[VariableId],
    changed: &[ChangedValue<VariableId, V>],
) -> Result<(), DeclaredRealizationError<V>>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    let relations = facts.relations();
    if relations.realized().as_slice() != realized {
        return Err(DeclaredRealizationError::RealizedOrder {
            expected: realized.to_vec(),
            actual: relations.realized().as_slice().to_vec(),
        });
    }
    let expected_requested: Vec<_> = realized
        .iter()
        .copied()
        .map(|decision| (action, decision))
        .collect();
    let actual_requested: Vec<_> = relations
        .requested_to_realized()
        .iter()
        .map(|edge| (*edge.left(), *edge.right()))
        .collect();
    if actual_requested != expected_requested {
        return Err(DeclaredRealizationError::RequestedRelation {
            expected: expected_requested,
            actual: actual_requested,
        });
    }
    if relations.changed().as_slice() != changed {
        return Err(DeclaredRealizationError::ChangedValues {
            expected: changed.to_vec(),
            actual: relations.changed().as_slice().to_vec(),
        });
    }
    let expected_changed: Vec<_> = changed
        .iter()
        .cloned()
        .map(|change| {
            let decision = *change.decision();
            (change, decision)
        })
        .collect();
    let actual_changed: Vec<_> = relations
        .changed_to_realized()
        .iter()
        .map(|edge| (edge.left().clone(), *edge.right()))
        .collect();
    if actual_changed != expected_changed {
        return Err(DeclaredRealizationError::ChangedRelation {
            expected: expected_changed,
            actual: actual_changed,
        });
    }
    Ok(())
}

pub(super) fn validate_final<V, Q>(
    problem: &CspProblem<V, Q>,
    candidate: &EvaluatedCandidateFacts<'_, CspProblem<V, Q>>,
) -> PhaseExecution<(), DeclaredValidationWork, DeclaredFinalValidationError>
where
    V: Copy + Eq,
    Q: Copy + Ord,
{
    let state = candidate.state();
    let mut used = DeclaredValidationWork {
        validations: 1,
        decisions: 0,
        constraint_tests: 0,
        soft_objective_evaluations: 0,
        evaluation_comparisons: 0,
    };
    if state.len() != problem.inventory.domains.len() {
        return PhaseExecution::failed(
            used,
            DeclaredFinalValidationError::StateArity {
                expected: problem.inventory.domains.len(),
                actual: state.len(),
            },
        );
    }
    for (slot, value) in state.iter().enumerate() {
        used.decisions = used.decisions.saturating_add(1);
        if !problem.inventory.domains[slot].contains(value) {
            return PhaseExecution::failed(
                used,
                DeclaredFinalValidationError::ValueOutsideDomain {
                    decision: VariableId(u32::try_from(slot).unwrap_or(u32::MAX)),
                },
            );
        }
    }
    let expected = problem.evaluate_state(state);
    used.constraint_tests = u64::try_from(problem.constraints.len()).unwrap_or(u64::MAX);
    used.soft_objective_evaluations = 1;
    used.evaluation_comparisons = 1;
    let scores_differ = expected.score() != candidate.evaluation().score();
    let conflict_sets_differ = expected.conflicts() != candidate.evaluation().conflicts();
    if scores_differ || conflict_sets_differ {
        return PhaseExecution::failed(
            used,
            DeclaredFinalValidationError::EvaluationMismatch {
                scores_differ,
                conflict_sets_differ,
            },
        );
    }
    PhaseExecution::completed((), used)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use crate::event::{ActionOrdinal, CandidateOrdinal};
    use crate::lns::DestroySize;
    use crate::relation::{
        CandidateRelations, ChangedValue, OrderedValues, RelationEdge, RelationEdges,
    };
    use crate::search::{
        CandidateFacts, Evaluated, EvaluationContext, PhaseExecution, Problem as _,
    };

    use super::super::{
        CspProblem, DeclaredAction, DeclaredCandidate, DeclaredFinalValidationError,
        DeclaredRealizationError,
    };

    fn fixture() -> CspProblem<u8> {
        let mut problem = CspProblem::new();
        let variables = problem.variables(1, vec![0, 1]);
        problem.constraint(variables, |values| values == [1]);
        problem
    }

    fn candidate_facts(
        action: DeclaredAction,
        before: u8,
        after: u8,
    ) -> CandidateFacts<CspProblem<u8>> {
        let decision = crate::VariableId(0);
        let requested = OrderedValues::try_new(vec![action]).unwrap();
        let realized = OrderedValues::try_new(vec![decision]).unwrap();
        let changed_value = ChangedValue::try_new(decision, before, after).unwrap();
        let changed = OrderedValues::try_new(vec![changed_value.clone()]).unwrap();
        let requested_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(action, decision)],
            &requested,
            &realized,
        )
        .unwrap();
        let changed_to_realized = RelationEdges::try_new(
            vec![RelationEdge::new(changed_value, decision)],
            &changed,
            &realized,
        )
        .unwrap();
        let relations = CandidateRelations::try_new(
            requested,
            realized,
            changed,
            requested_to_realized,
            changed_to_realized,
        )
        .unwrap();
        crate::search::CandidateFactsData::new(
            crate::search::CandidateAttemptFactsData::new(
                ActionOrdinal::new(0),
                action,
                CandidateOrdinal::new(0),
                DeclaredCandidate {
                    assignments: vec![(decision, after)],
                },
            ),
            relations,
        )
    }

    #[test]
    fn evaluation_reports_context_and_exact_deterministic_units() {
        let problem = fixture();
        let (_setup_evaluation, setup) =
            problem.evaluate_with_work(&vec![0], EvaluationContext::RunSetup);
        let (_transaction_evaluation, transaction) =
            problem.evaluate_with_work(&vec![1], EvaluationContext::Transaction);

        assert_eq!(setup.context, EvaluationContext::RunSetup);
        assert_eq!(transaction.context, EvaluationContext::Transaction);
        assert_eq!(setup.evaluations, 1);
        assert_eq!(setup.constraint_tests, 1);
        assert_eq!(setup.soft_objective_evaluations, 1);
    }

    #[test]
    fn preflight_accepts_exact_requested_realized_and_changed_facts() {
        let problem = fixture();
        let (evaluation, _) = problem.evaluate_with_work(&vec![0], EvaluationContext::RunSetup);
        let current = Evaluated::from_parts(vec![0], evaluation);
        let action = DeclaredAction {
            destroy: DestroySize::new(NonZeroUsize::new(1).unwrap()),
        };
        let facts = candidate_facts(action, 0, 1);

        assert_eq!(
            super::validate_submission(&problem, &current, &facts, &[1]),
            Ok(())
        );
    }

    #[test]
    fn preflight_retains_the_exact_submitted_state_disagreement() {
        let problem = fixture();
        let (evaluation, _) = problem.evaluate_with_work(&vec![0], EvaluationContext::RunSetup);
        let current = Evaluated::from_parts(vec![0], evaluation);
        let action = DeclaredAction {
            destroy: DestroySize::new(NonZeroUsize::new(1).unwrap()),
        };
        let facts = candidate_facts(action, 0, 1);

        assert_eq!(
            super::validate_submission(&problem, &current, &facts, &[0]),
            Err(DeclaredRealizationError::SubmittedState {
                expected: vec![1],
                actual: vec![0],
            })
        );
    }

    #[test]
    fn final_validation_independently_rejects_a_stale_evaluation() {
        let problem = fixture();
        let (current_evaluation, _) =
            problem.evaluate_with_work(&vec![0], EvaluationContext::RunSetup);
        let current = Evaluated::from_parts(vec![0], current_evaluation.clone());
        let action = DeclaredAction {
            destroy: DestroySize::new(NonZeroUsize::new(1).unwrap()),
        };
        let facts = candidate_facts(action, 0, 1);
        let state = vec![1];
        let candidate =
            crate::search::EvaluatedCandidateFactsData::new(&facts, &state, &current_evaluation);

        let PhaseExecution::Failed { used, error } =
            problem.validate_evaluated_candidate(&current, &candidate)
        else {
            panic!("a stale evaluation must fail final validation");
        };
        assert_eq!(used.validations, 1);
        assert_eq!(used.decisions, 1);
        assert_eq!(used.constraint_tests, 1);
        assert_eq!(used.soft_objective_evaluations, 1);
        assert_eq!(used.evaluation_comparisons, 1);
        assert_eq!(
            error,
            DeclaredFinalValidationError::EvaluationMismatch {
                scores_differ: true,
                conflict_sets_differ: true,
            }
        );
    }
}
