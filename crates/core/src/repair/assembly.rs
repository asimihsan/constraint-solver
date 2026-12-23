// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Solver-owned assembly for scoped CP repair subproblems.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{CpSolveBudget, EvaluatedScore, lns::Neighborhood};

use super::{
    RepairAssignment, RepairEvidence, RepairMode, RepairModel, RepairModelKind, RepairPoolOptions,
    RepairSubproblem,
};

/// Solver-owned view of one repair neighborhood.
pub type NeighborhoodScope = Neighborhood;

/// Serialization version for the solver-owned repair assembly report.
pub const REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION: u32 = 1;

/// Deterministic evidence for a solver-owned repair assembly.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RepairAssemblyReport {
    /// Wire schema version for this report.
    pub schema_version: u32,
    /// Scope used to assemble the subproblem.
    pub scope: NeighborhoodScope,
    /// Stable repair subproblem name.
    pub subproblem: String,
    /// Entity IDs assigned by the repair backend.
    ///
    /// This field is required in serialized reports because assembly reports
    /// are audit evidence. A report without this field is from an older schema
    /// that cannot prove whether backend assignments targeted domain entities
    /// or synthetic compound-decision items.
    pub decision_entities: Vec<crate::EntityId>,
    /// Repair mode selected for the subproblem.
    pub mode: RepairMode,
    /// Backend budget selected for the subproblem.
    pub budget: CpSolveBudget,
    /// Candidate-pool request selected for the subproblem.
    pub repair_pool: RepairPoolOptions,
    /// Generated repair model family, when a model was attached.
    pub model_kind: Option<RepairModelKind>,
    /// Whether frozen reference assignment evidence was attached.
    pub has_frozen_assignment: bool,
    /// Deterministic typed evidence carried into the repair subproblem.
    pub evidence: Vec<RepairEvidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepairAssemblyReportWire {
    schema_version: u32,
    scope: NeighborhoodScope,
    subproblem: String,
    decision_entities: Vec<crate::EntityId>,
    mode: RepairMode,
    budget: CpSolveBudget,
    repair_pool: RepairPoolOptions,
    model_kind: Option<RepairModelKind>,
    has_frozen_assignment: bool,
    evidence: Vec<RepairEvidence>,
}

impl<'de> Deserialize<'de> for RepairAssemblyReport {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = RepairAssemblyReportWire::deserialize(deserializer)?;
        if wire.schema_version != REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION {
            return Err(serde::de::Error::custom(format_args!(
                "unsupported repair assembly report schema version {}; expected {}",
                wire.schema_version, REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION
            )));
        }
        Ok(Self {
            schema_version: wire.schema_version,
            scope: wire.scope,
            subproblem: wire.subproblem,
            decision_entities: wire.decision_entities,
            mode: wire.mode,
            budget: wire.budget,
            repair_pool: wire.repair_pool,
            model_kind: wire.model_kind,
            has_frozen_assignment: wire.has_frozen_assignment,
            evidence: wire.evidence,
        })
    }
}

/// Assembled repair subproblem plus deterministic assembly evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairAssembly {
    /// Bounded repair subproblem ready for a repair backend.
    pub subproblem: RepairSubproblem,
    /// Evidence describing how the subproblem was assembled.
    pub report: RepairAssemblyReport,
}

/// Builder for solver-owned repair assembly.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepairAssemblyBuilder {
    scope: NeighborhoodScope,
    current_score: EvaluatedScore,
    mode: RepairMode,
    budget: CpSolveBudget,
    repair_pool: RepairPoolOptions,
    decision_entities: Vec<crate::EntityId>,
    frozen_assignment: Option<RepairAssignment>,
    model: Option<RepairModel>,
    evidence: Vec<RepairEvidence>,
    report_only_evidence: Vec<RepairEvidence>,
}

impl RepairAssemblyBuilder {
    /// Creates an assembly builder from a scope and current domain score.
    #[must_use]
    pub fn new(scope: NeighborhoodScope, current_score: EvaluatedScore) -> Self {
        Self {
            scope,
            current_score,
            mode: RepairMode::Feasibility,
            budget: CpSolveBudget::unbounded(),
            repair_pool: RepairPoolOptions::default(),
            decision_entities: Vec::new(),
            frozen_assignment: None,
            model: None,
            evidence: Vec::new(),
            report_only_evidence: Vec::new(),
        }
    }

    /// Sets the repair mode.
    #[must_use]
    pub const fn with_mode(mut self, mode: RepairMode) -> Self {
        self.mode = mode;
        self
    }

    /// Sets the backend budget.
    #[must_use]
    pub const fn with_budget(mut self, budget: CpSolveBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Sets the repair candidate-pool request.
    #[must_use]
    pub const fn with_repair_pool(mut self, repair_pool: RepairPoolOptions) -> Self {
        self.repair_pool = repair_pool;
        self
    }

    /// Sets the backend decision entities assigned by the repair model.
    #[must_use]
    pub fn with_decision_entities(mut self, decision_entities: Vec<crate::EntityId>) -> Self {
        self.decision_entities = decision_entities;
        self
    }

    /// Adds frozen reference assignment evidence.
    #[must_use]
    pub fn with_frozen_assignment(mut self, frozen_assignment: RepairAssignment) -> Self {
        self.frozen_assignment = Some(frozen_assignment);
        self
    }

    /// Attaches a generated backend-neutral repair model.
    #[must_use]
    pub fn with_model(mut self, model: RepairModel) -> Self {
        self.model = Some(model);
        self
    }

    /// Adds deterministic typed evidence from the domain.
    #[must_use]
    pub fn with_evidence(mut self, evidence: RepairEvidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    /// Adds report-only typed evidence from the domain.
    ///
    /// Use this for detailed diagnostics that should be retained in the
    /// assembly report but should not be sent through every hot repair backend
    /// call.
    #[must_use]
    pub fn with_report_evidence(mut self, evidence: RepairEvidence) -> Self {
        self.report_only_evidence.push(evidence);
        self
    }

    /// Builds the repair assembly.
    #[must_use]
    pub fn build(self) -> RepairAssembly {
        let report_evidence = self.report_evidence();
        let subproblem_evidence = self.subproblem_evidence();
        let model_kind = self.model.as_ref().map(RepairModel::kind);
        let has_frozen_assignment = self.frozen_assignment.is_some();
        let mut subproblem = RepairSubproblem::new(
            self.scope.name.clone(),
            self.scope.free_entities.clone(),
            self.current_score,
        )
        .with_frozen_entities(self.scope.frozen_entities.clone())
        .with_decision_entities(self.decision_entities.clone())
        .with_mode(self.mode)
        .with_budget(self.budget)
        .with_repair_pool(self.repair_pool);
        if let Some(frozen_assignment) = self.frozen_assignment {
            subproblem = subproblem.with_frozen_assignment(frozen_assignment);
        }
        if let Some(model) = self.model {
            subproblem = subproblem.with_model(model);
        }
        for evidence in subproblem_evidence {
            subproblem = subproblem.with_evidence(evidence);
        }
        let report = RepairAssemblyReport {
            schema_version: REPAIR_ASSEMBLY_REPORT_SCHEMA_VERSION,
            scope: self.scope,
            subproblem: subproblem.name.clone(),
            decision_entities: subproblem.assignment_scope_entities().to_vec(),
            mode: subproblem.mode,
            budget: subproblem.budget,
            repair_pool: subproblem.repair_pool,
            model_kind,
            has_frozen_assignment,
            evidence: report_evidence,
        };
        RepairAssembly { subproblem, report }
    }

    /// Builds only the repair subproblem for hot LNS paths that do not need a
    /// retained assembly report.
    #[must_use]
    pub fn build_subproblem(self) -> RepairSubproblem {
        let subproblem_evidence = self.subproblem_evidence();
        let mut subproblem = RepairSubproblem::new(
            self.scope.name,
            self.scope.free_entities,
            self.current_score,
        )
        .with_frozen_entities(self.scope.frozen_entities)
        .with_decision_entities(self.decision_entities)
        .with_mode(self.mode)
        .with_budget(self.budget)
        .with_repair_pool(self.repair_pool);
        if let Some(frozen_assignment) = self.frozen_assignment {
            subproblem = subproblem.with_frozen_assignment(frozen_assignment);
        }
        if let Some(model) = self.model {
            subproblem = subproblem.with_model(model);
        }
        for evidence_item in subproblem_evidence {
            subproblem = subproblem.with_evidence(evidence_item);
        }
        subproblem
    }

    fn report_evidence(&self) -> Vec<RepairEvidence> {
        assembly_evidence(EvidenceInput {
            scope: &self.scope,
            mode: self.mode,
            budget: self.budget,
            repair_pool: self.repair_pool,
            model: self.model.as_ref(),
            evidence: &self.evidence,
            report_only_evidence: &self.report_only_evidence,
            detail: EvidenceDetail::Full,
        })
    }

    fn subproblem_evidence(&self) -> Vec<RepairEvidence> {
        assembly_evidence(EvidenceInput {
            scope: &self.scope,
            mode: self.mode,
            budget: self.budget,
            repair_pool: self.repair_pool,
            model: self.model.as_ref(),
            evidence: &self.evidence,
            report_only_evidence: &[],
            detail: EvidenceDetail::Compact,
        })
    }
}

/// Domain hook for solver-owned repair assembly.
pub trait RepairAssemblyProblem {
    /// Builds a generated repair model for this scope.
    fn build_repair_model(&self, _scope: &NeighborhoodScope) -> Option<RepairModel> {
        None
    }

    /// Returns frozen reference assignment evidence for this scope.
    fn frozen_assignment(&self, _scope: &NeighborhoodScope) -> Option<RepairAssignment> {
        None
    }

    /// Returns the repair mode for this scope.
    fn repair_mode(&self, _scope: &NeighborhoodScope) -> RepairMode {
        RepairMode::Feasibility
    }

    /// Returns the backend budget for this scope.
    fn repair_budget(&self, _scope: &NeighborhoodScope) -> CpSolveBudget {
        CpSolveBudget::unbounded()
    }

    /// Returns the requested repair candidate pool for this scope.
    fn repair_pool(&self, _scope: &NeighborhoodScope) -> RepairPoolOptions {
        RepairPoolOptions::default()
    }

    /// Returns deterministic typed evidence for this scope.
    fn repair_evidence(&self, _scope: &NeighborhoodScope) -> Vec<RepairEvidence> {
        Vec::new()
    }

    /// Assembles a repair subproblem and evidence report for this scope.
    #[must_use]
    fn assemble_repair(
        &self,
        scope: NeighborhoodScope,
        current_score: EvaluatedScore,
    ) -> RepairAssembly {
        self.repair_assembly_builder(scope, current_score).build()
    }

    /// Assembles only a repair subproblem for hot LNS paths.
    #[must_use]
    fn assemble_repair_subproblem(
        &self,
        scope: NeighborhoodScope,
        current_score: EvaluatedScore,
    ) -> RepairSubproblem {
        self.repair_assembly_builder(scope, current_score)
            .build_subproblem()
    }

    /// Creates a repair assembly builder from domain hooks.
    #[must_use]
    fn repair_assembly_builder(
        &self,
        scope: NeighborhoodScope,
        current_score: EvaluatedScore,
    ) -> RepairAssemblyBuilder {
        let mode = self.repair_mode(&scope);
        let budget = self.repair_budget(&scope);
        let repair_pool = self.repair_pool(&scope);
        let maybe_frozen_assignment = self.frozen_assignment(&scope);
        let maybe_model = self.build_repair_model(&scope);
        let evidence = self.repair_evidence(&scope);
        let mut builder = RepairAssemblyBuilder::new(scope, current_score)
            .with_mode(mode)
            .with_budget(budget)
            .with_repair_pool(repair_pool);
        if let Some(frozen_assignment) = maybe_frozen_assignment {
            builder = builder.with_frozen_assignment(frozen_assignment);
        }
        if let Some(model) = maybe_model {
            builder = builder.with_model(model);
        }
        for item in evidence {
            builder = builder.with_evidence(item);
        }
        builder
    }
}

struct EvidenceInput<'input> {
    scope: &'input NeighborhoodScope,
    mode: RepairMode,
    budget: CpSolveBudget,
    repair_pool: RepairPoolOptions,
    model: Option<&'input RepairModel>,
    evidence: &'input [RepairEvidence],
    report_only_evidence: &'input [RepairEvidence],
    detail: EvidenceDetail,
}

fn assembly_evidence(input: EvidenceInput<'_>) -> Vec<RepairEvidence> {
    let mut evidence = vec![
        RepairEvidence::RepairAssembly {
            name: input.scope.name.clone(),
        },
        RepairEvidence::RepairBudget {
            budget: input.budget,
        },
        RepairEvidence::RepairPoolRequestedCandidateCount {
            count: crate::repair::evidence_count(input.repair_pool.max_candidate_count()),
        },
    ];
    if input.detail.includes_mode() {
        evidence.push(RepairEvidence::RepairMode { mode: input.mode });
    }
    evidence.push(RepairEvidence::RepairModel {
        kind: input.model.map(RepairModel::kind),
    });
    if input.detail.includes_model_details() {
        extend_model_evidence(&mut evidence, input.model);
    }
    if let Some(selector_id) = &input.scope.selector_id {
        evidence.push(RepairEvidence::Selector {
            id: selector_id.clone(),
        });
    }
    if !input.scope.reason.is_empty() {
        evidence.push(RepairEvidence::NeighborhoodReason {
            reason: input.scope.reason.clone(),
        });
    }
    evidence.extend(
        input
            .scope
            .dirty_regions
            .iter()
            .cloned()
            .map(|region| RepairEvidence::DirtyRegion { region }),
    );
    evidence.extend(
        input
            .scope
            .source_labels
            .iter()
            .cloned()
            .map(|label| RepairEvidence::SourceLabel { label }),
    );
    evidence.extend(input.evidence.iter().cloned());
    if input.detail.includes_report_only_evidence() {
        evidence.extend(input.report_only_evidence.iter().cloned());
    }
    dedup_evidence(evidence)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EvidenceDetail {
    Compact,
    Full,
}

impl EvidenceDetail {
    const fn includes_mode(self) -> bool {
        matches!(self, Self::Full)
    }

    const fn includes_model_details(self) -> bool {
        matches!(self, Self::Full)
    }

    const fn includes_report_only_evidence(self) -> bool {
        matches!(self, Self::Full)
    }
}

fn extend_model_evidence(evidence: &mut Vec<RepairEvidence>, model: Option<&RepairModel>) {
    let Some(RepairModel::CandidateSelection(problem)) = model else {
        return;
    };
    evidence.push(RepairEvidence::RepairModelName {
        name: problem.name.clone(),
    });
    for item in &problem.items {
        evidence.push(RepairEvidence::RepairItem {
            item: item.id.clone(),
        });
        for candidate in &item.candidates {
            evidence.push(RepairEvidence::RepairCandidate {
                item: item.id.clone(),
                candidate: candidate.id.clone(),
            });
        }
    }
    for conflict in &problem.conflicts {
        evidence.push(RepairEvidence::RepairConflict {
            left: conflict.left.clone(),
            right: conflict.right.clone(),
        });
    }
    for cost in &problem.costs {
        evidence.push(RepairEvidence::RepairCost {
            feature: cost.feature.clone(),
            candidate: cost.candidate.clone(),
        });
    }
    for cost in &problem.tuple_costs {
        evidence.push(RepairEvidence::RepairTupleCost {
            feature: cost.feature.clone(),
            candidates: cost.candidates.clone(),
        });
    }
}

fn dedup_evidence(evidence: Vec<RepairEvidence>) -> Vec<RepairEvidence> {
    let mut seen = BTreeSet::new();
    let mut deduped = Vec::new();
    for item in evidence {
        if seen.insert(item.label()) {
            deduped.push(item);
        }
    }
    deduped
}
