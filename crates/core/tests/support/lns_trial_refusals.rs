// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shared objective authority for measured, refused and defective trial controls.

#![expect(
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "shared integration fixtures expose bounded scenarios to several contract modules"
)]

use constraint_solver_core::{
    CandidateSelectionRepairAssemblyError, EntityId, EvaluatedObjectiveState, EvaluationStatus,
    LnsDecisionEvidenceContext, NumericUnit, OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
    ObjectiveComponentDefinition, ObjectiveComponentIdentity, ObjectiveObservation,
    ObjectiveObservationCaptureError, ObjectiveObservationContract, ObjectiveObservationSnapshot,
    ObjectiveParticipation, ObjectiveSemanticRef, ObjectiveSemanticVersion,
    ObjectiveStateEvaluator, ValidatedObjectiveObservationContract,
};

use crate::lns_multi_repair_support::MultiRepairProblem;

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

pub fn refusal_cause(value: i64) -> CandidateSelectionRepairAssemblyError {
    CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: EntityId::from("entity:focus"),
        candidate: EntityId::from(format!("candidate:value:{value}")),
    }
}

#[derive(Default)]
pub struct RefusalEvaluator {
    pub observed_values: Vec<i64>,
    pub refuse_values: Vec<i64>,
    pub refuse_calls: Vec<usize>,
    pub fatal_calls: Vec<usize>,
    pub malformed_calls: Vec<usize>,
    pub hard_invalid_values: Vec<i64>,
}

impl ObjectiveStateEvaluator<MultiRepairProblem> for RefusalEvaluator {
    fn evaluate(
        &mut self,
        problem: &MultiRepairProblem,
        contract: &ValidatedObjectiveObservationContract,
    ) -> Result<EvaluatedObjectiveState, ObjectiveObservationCaptureError> {
        self.observed_values.push(problem.focus);
        let call = self.observed_values.len();
        if self.fatal_calls.contains(&call) {
            return Err(ObjectiveObservationCaptureError::evaluation_failed_cause(
                refusal_cause(problem.focus),
            ));
        }
        if self.refuse_calls.contains(&call) || self.refuse_values.contains(&problem.focus) {
            return Err(ObjectiveObservationCaptureError::trial_refused(
                refusal_cause(problem.focus),
            ));
        }
        let mut score = normalized_score(problem.focus.abs(), 0);
        if self.hard_invalid_values.contains(&problem.focus) {
            score.status = EvaluationStatus::ModelInfeasible;
        }
        let mut observations = score
            .score
            .schema()
            .identity()
            .levels
            .iter()
            .zip(score.score.values())
            .map(|(level, value)| ObjectiveObservation {
                component_id: level.as_str().into(),
                normalized_value: *value,
                subjects: Vec::new(),
            })
            .collect::<Vec<_>>();
        if self.malformed_calls.contains(&call) {
            observations[0].normalized_value += 1;
        }
        Ok(EvaluatedObjectiveState {
            score,
            snapshot: ObjectiveObservationSnapshot {
                schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
                contract_digest: contract.digest().clone(),
                observations,
            },
        })
    }
}

pub fn objective_context(run: &str) -> LnsDecisionEvidenceContext {
    let score_schema = normalized_score(0, 0).score.schema().identity().clone();
    let components = score_schema
        .levels
        .iter()
        .map(|level| ObjectiveComponentDefinition {
            identity: ObjectiveComponentIdentity {
                id: level.as_str().into(),
                semantic_version: ObjectiveSemanticVersion(1),
                semantic_ref: ObjectiveSemanticRef::new(format!("fixture:{}:v1", level.as_str())),
                numeric_unit: NumericUnit::from("points"),
            },
            participation: ObjectiveParticipation::ScoreLevel(level.clone()),
        })
        .collect();
    LnsDecisionEvidenceContext::new(run, "config:trial-refusals")
        .expect("context")
        .with_objective_observation_contract(ObjectiveObservationContract {
            schema_version: OBJECTIVE_OBSERVATION_SCHEMA_VERSION,
            score_schema,
            components,
            ownership: Vec::new(),
        })
        .expect("complete objective contract")
}
