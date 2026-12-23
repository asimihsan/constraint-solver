// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS ablation and usefulness baseline records.

use serde::{Deserialize, Deserializer, Serialize};

use super::ScoreObservation;
use crate::{
    CheckerContractId, CheckerStatus, EvaluatedScore, LnsAblationBudgetId, LnsReport,
    ModelSourceId, ModelSupportReport, ObservabilityMissingReason, ObservedValue, RunMetadata,
    ScoreComparisonError,
};

#[path = "lns_ablation_metrics.rs"]
mod metrics;
#[path = "lns_ablation_objectives.rs"]
mod objectives;
pub use metrics::{LnsObjectivePoint, LnsUsefulnessMetrics};
pub use objectives::{LnsAblationObjectiveProjectionError, LnsAblationOwnedObjectiveDeltaRow};

/// Serialization version for one LNS ablation run record.
pub const LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION: u32 = 4;

/// Candidate destroy-size policy used by an ablation row.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct LnsDestroySizePolicy {
    /// Number of domain entities released to the repair backend.
    pub free_entity_count: usize,
}

impl LnsDestroySizePolicy {
    /// Creates a fixed destroy-size policy.
    #[must_use]
    pub const fn fixed(free_entity_count: usize) -> Self {
        Self { free_entity_count }
    }
}

/// Neighborhood set compared by an LNS ablation row.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsAblationNeighborhoodSet {
    /// A single selected neighborhood is repaired.
    One,
    /// Every fixture-provided neighborhood may be repaired.
    All,
}

/// Solver mode compared in one ablation row.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsAblationMode {
    /// Exact CP only, without local search or LNS.
    ExactCpOnly,
    /// Reversible local search only, without CP repair.
    LocalSearchOnly,
    /// CP-backed LNS repair.
    CpLns {
        /// Neighborhood set used by the run.
        neighborhoods: LnsAblationNeighborhoodSet,
        /// Optional fixed destroy-size policy.
        destroy_size: Option<LnsDestroySizePolicy>,
    },
}

/// Typed reason a fixture cannot produce one requested ablation row.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsAblationSkipReason {
    /// The fixture has no exact CP model for this comparison.
    ExactCpModelUnavailable,
    /// The fixture has no reversible local-search move generator.
    LocalSearchModelUnavailable,
    /// The fixture has no fixed destroy-size neighborhood variant.
    FixedDestroySizeUnavailable,
    /// The fixture has no independent checker for this comparison.
    CheckerUnavailable,
}

/// Completion status for one ablation row.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsAblationRunStatus {
    /// The mode ran and produced checker-scored domain evidence.
    Completed,
    /// The backend reported an unsupported request through capability evidence.
    Unsupported {
        /// Backend support report explaining why the request was unsupported.
        support: Box<ModelSupportReport>,
    },
    /// The fixture intentionally does not expose this comparison mode.
    NotApplicable {
        /// Typed fixture gap.
        reason: LnsAblationSkipReason,
    },
}

/// One comparable ablation row for a mode, seed, fixture, and checker.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LnsAblationRunRecord {
    /// Version of this serialized ablation-record schema.
    pub schema_version: u32,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Stable fixture or scenario ID.
    pub fixture: ModelSourceId,
    /// Solver mode under comparison.
    pub mode: LnsAblationMode,
    /// Completion status for this mode.
    pub status: LnsAblationRunStatus,
    /// Budget contract shared by compared rows.
    pub budget_contract: LnsAblationBudgetId,
    /// Independent checker contract shared by compared rows.
    pub checker_contract: CheckerContractId,
    /// Independent checker status for the domain-applied result.
    pub checker_status: CheckerStatus,
    /// Authoritative domain-owned score after apply/rescore.
    pub domain_score: ObservedValue<EvaluatedScore>,
    /// Non-authoritative backend estimate when the backend reported one.
    pub backend_estimate: ObservedValue<ScoreObservation>,
    /// Usefulness metrics for this row.
    pub metrics: LnsUsefulnessMetrics,
    /// Canonical exact proposal-owned objective movements for CP-backed LNS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owned_objective_deltas: Vec<LnsAblationOwnedObjectiveDeltaRow>,
}

/// Exact current wire shape for [`LnsAblationRunRecord`].
///
/// The record contains proposal identities, so accepting an older nested
/// shape under the current top-level version would silently erase identity
/// fields. Keep the wire boundary closed and make stale records fail before
/// they become domain values.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LnsAblationRunRecordWire {
    schema_version: u32,
    run: RunMetadata,
    fixture: ModelSourceId,
    mode: LnsAblationMode,
    status: LnsAblationRunStatus,
    budget_contract: LnsAblationBudgetId,
    checker_contract: CheckerContractId,
    checker_status: CheckerStatus,
    domain_score: ObservedValue<EvaluatedScore>,
    backend_estimate: ObservedValue<ScoreObservation>,
    metrics: LnsUsefulnessMetrics,
    #[serde(default)]
    owned_objective_deltas: Vec<LnsAblationOwnedObjectiveDeltaRow>,
}

impl<'de> Deserialize<'de> for LnsAblationRunRecord {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = LnsAblationRunRecordWire::deserialize(deserializer)?;
        if wire.schema_version != LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION {
            return Err(serde::de::Error::custom(format_args!(
                "unsupported LNS ablation schema version {}; expected {}",
                wire.schema_version, LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION
            )));
        }
        Ok(Self {
            schema_version: wire.schema_version,
            run: wire.run,
            fixture: wire.fixture,
            mode: wire.mode,
            status: wire.status,
            budget_contract: wire.budget_contract,
            checker_contract: wire.checker_contract,
            checker_status: wire.checker_status,
            domain_score: wire.domain_score,
            backend_estimate: wire.backend_estimate,
            metrics: wire.metrics,
            owned_objective_deltas: wire.owned_objective_deltas,
        })
    }
}

/// Completed ablation evidence used to construct a run record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompletedLnsAblationRun {
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Stable fixture or scenario ID.
    pub fixture: ModelSourceId,
    /// Solver mode under comparison.
    pub mode: LnsAblationMode,
    /// Budget contract shared by compared rows.
    pub budget_contract: LnsAblationBudgetId,
    /// Independent checker contract shared by compared rows.
    pub checker_contract: CheckerContractId,
    /// Independent checker status for the domain-applied result.
    pub checker_status: CheckerStatus,
    /// Authoritative domain-owned score after apply/rescore.
    pub domain_score: EvaluatedScore,
    /// Non-authoritative backend estimate when the backend reported one.
    pub backend_estimate: ObservedValue<ScoreObservation>,
    /// Usefulness metrics for this row.
    pub metrics: LnsUsefulnessMetrics,
}

impl LnsAblationRunRecord {
    /// Decodes only the exact ablation-record schema implemented by this build.
    pub fn from_json(bytes: &[u8]) -> Result<Self, crate::LnsEnvelopeDecodeError> {
        crate::lns::decode_exact_schema(
            bytes,
            "lns-ablation-run-record",
            LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
        )
    }

    /// Creates a completed row with domain-owned score evidence.
    #[must_use]
    pub fn completed(completed: CompletedLnsAblationRun) -> Self {
        Self {
            schema_version: LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
            run: completed.run,
            fixture: completed.fixture,
            mode: completed.mode,
            status: LnsAblationRunStatus::Completed,
            budget_contract: completed.budget_contract,
            checker_contract: completed.checker_contract,
            checker_status: completed.checker_status,
            domain_score: ObservedValue::reported(completed.domain_score),
            backend_estimate: completed.backend_estimate,
            metrics: completed.metrics,
            owned_objective_deltas: Vec::new(),
        }
    }

    /// Extracts the first backend score estimate from an LNS report.
    #[must_use]
    pub fn backend_estimate_from_lns_report(report: &LnsReport) -> ObservedValue<ScoreObservation> {
        report
            .iterations
            .iter()
            .find_map(|iteration| iteration.repair_score_estimate.clone())
            .map_or(
                ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
                |score| ObservedValue::reported(ScoreObservation::from_unevaluated(&score)),
            )
    }

    /// Creates a row for a backend-unsupported comparison.
    #[must_use]
    pub fn unsupported(
        run: RunMetadata,
        fixture: impl Into<ModelSourceId>,
        mode: LnsAblationMode,
        budget_contract: impl Into<LnsAblationBudgetId>,
        checker_contract: impl Into<CheckerContractId>,
        support: ModelSupportReport,
    ) -> Self {
        Self::absent(
            run,
            fixture,
            mode,
            budget_contract,
            checker_contract,
            LnsAblationRunStatus::Unsupported {
                support: Box::new(support),
            },
        )
    }

    /// Creates a row for a fixture mode that is intentionally unavailable.
    #[must_use]
    pub fn not_applicable(
        run: RunMetadata,
        fixture: impl Into<ModelSourceId>,
        mode: LnsAblationMode,
        budget_contract: impl Into<LnsAblationBudgetId>,
        checker_contract: impl Into<CheckerContractId>,
        reason: LnsAblationSkipReason,
    ) -> Self {
        Self::absent(
            run,
            fixture,
            mode,
            budget_contract,
            checker_contract,
            LnsAblationRunStatus::NotApplicable { reason },
        )
    }

    fn absent(
        run: RunMetadata,
        fixture: impl Into<ModelSourceId>,
        mode: LnsAblationMode,
        budget_contract: impl Into<LnsAblationBudgetId>,
        checker_contract: impl Into<CheckerContractId>,
        status: LnsAblationRunStatus,
    ) -> Self {
        Self {
            schema_version: LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
            run,
            fixture: fixture.into(),
            mode,
            status,
            budget_contract: budget_contract.into(),
            checker_contract: checker_contract.into(),
            checker_status: CheckerStatus::NotRun,
            domain_score: ObservedValue::unavailable(ObservabilityMissingReason::NotApplicable),
            backend_estimate: ObservedValue::unavailable(ObservabilityMissingReason::NotApplicable),
            metrics: LnsUsefulnessMetrics::unavailable(),
            owned_objective_deltas: Vec::new(),
        }
    }

    /// Projects every evaluated proposal-owned vector from its authoritative decision stream.
    ///
    /// # Errors
    ///
    /// Returns a typed error for stale schemas, invalid source evidence, or a malformed join.
    pub fn with_owned_objective_deltas_from_stream(
        mut self,
        stream: &crate::LnsDecisionStream,
    ) -> Result<Self, LnsAblationObjectiveProjectionError> {
        self.owned_objective_deltas = objectives::project(&self, stream)?;
        objectives::validate(&self, Some(stream))?;
        Ok(self)
    }

    /// Validates schema, canonical rows, and optional source-stream joins.
    ///
    /// # Errors
    ///
    /// Returns a typed error for stale schemas, invalid row shape, or source disagreement.
    pub fn validate_owned_objective_deltas(
        &self,
        stream: Option<&crate::LnsDecisionStream>,
    ) -> Result<(), LnsAblationObjectiveProjectionError> {
        objectives::validate(self, stream)
    }
}

/// Collection of ablation rows with domain-score ranking helpers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsAblationComparison {
    /// Rows emitted by a deterministic ablation smoke fixture.
    pub runs: Vec<LnsAblationRunRecord>,
}

impl LnsAblationComparison {
    /// Creates a comparison from rows, preserving caller order for serialization.
    #[must_use]
    pub const fn new(runs: Vec<LnsAblationRunRecord>) -> Self {
        Self { runs }
    }

    /// Returns valid completed rows sorted by authoritative domain-owned score.
    pub fn completed_by_domain_score(
        &self,
    ) -> Result<Vec<&LnsAblationRunRecord>, ScoreComparisonError> {
        let mut rows = self
            .runs
            .iter()
            .filter(|run| run.status == LnsAblationRunStatus::Completed)
            .filter(|run| run.checker_status == CheckerStatus::Valid)
            .filter(|run| reported_domain_score(run).is_some())
            .collect::<Vec<_>>();
        let Some(reference) = rows.first().and_then(|row| reported_domain_score(row)) else {
            return Ok(rows);
        };
        for row in &rows[1..] {
            if let Some(score) = reported_domain_score(row) {
                reference.compare_score(score)?;
            }
        }
        rows.sort_by(|left, right| {
            reported_domain_score(left)
                .map(|score| score.score.values())
                .cmp(&reported_domain_score(right).map(|score| score.score.values()))
        });
        Ok(rows)
    }

    /// Returns the best valid completed row by authoritative domain-owned score.
    pub fn best_completed(&self) -> Result<Option<&LnsAblationRunRecord>, ScoreComparisonError> {
        Ok(self.completed_by_domain_score()?.into_iter().next())
    }
}

const fn reported_domain_score(run: &LnsAblationRunRecord) -> Option<&EvaluatedScore> {
    match &run.domain_score {
        ObservedValue::Reported(score) => Some(score),
        ObservedValue::Unavailable { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{EvaluationStatus, MultiLevelScore, RunTier, ScoreSchema};

    use super::*;

    fn row(schema_id: &str) -> LnsAblationRunRecord {
        let schema = ScoreSchema::new(schema_id, 1, ["cost"]).expect("test schema is valid");
        LnsAblationRunRecord::completed(CompletedLnsAblationRun {
            run: RunMetadata::new("ablation", "fixture", "hash", 1, RunTier::Quick),
            fixture: "fixture".into(),
            mode: LnsAblationMode::ExactCpOnly,
            budget_contract: "budget".into(),
            checker_contract: "checker".into(),
            checker_status: CheckerStatus::Valid,
            domain_score: MultiLevelScore::from_values(schema, [0])
                .expect("test score matches schema")
                .evaluated(EvaluationStatus::ModelFeasible),
            backend_estimate: ObservedValue::unavailable(
                ObservabilityMissingReason::BackendDidNotReport,
            ),
            metrics: LnsUsefulnessMetrics::unavailable(),
        })
    }

    #[test]
    fn ranking_rejects_mixed_domain_score_schemas() {
        let comparison = LnsAblationComparison::new(vec![row("test:first"), row("test:second")]);

        assert!(matches!(
            comparison.best_completed(),
            Err(ScoreComparisonError::SchemaMismatch { .. })
        ));
        assert!(matches!(
            comparison.completed_by_domain_score(),
            Err(ScoreComparisonError::SchemaMismatch { .. })
        ));
    }
}
