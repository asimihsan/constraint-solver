// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validated candidate-selection repair assembly output.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    reason = "validated repair assembly is shared across sibling modules without leaking outside candidate_selection"
)]

use crate::{
    CandidateSelectionAssignment, CandidateSelectionProblem, CpSolveBudget, EntityId,
    EvaluatedScore, RepairEvidence, RepairPoolOptions,
};

use super::{
    super::{
        NeighborhoodScope, RepairAssembly, RepairAssemblyBuilder, RepairAssignment, RepairMode,
        RepairModel, RepairSubproblem,
    },
    CompoundRepairCandidate, FrozenConflictPruning,
    compound_metadata::compound_candidate_evidence,
};

/// Validated scoped candidate-option repair assembly.
///
/// Values of this type have passed generic model validation, scope validation,
/// frozen-reference validation, frozen-context pruning, compound metadata
/// validation, and any supplied domain validators. Only this validated state
/// can emit a repair assembly or subproblem.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedCandidateSelectionRepairAssembly {
    pub(super) scope: NeighborhoodScope,
    pub(super) mode: RepairMode,
    pub(super) budget: CpSolveBudget,
    pub(super) repair_pool: RepairPoolOptions,
    pub(super) evidence: Vec<RepairEvidence>,
    pub(super) scoped: ScopedCandidateSelectionRepair,
}

impl ValidatedCandidateSelectionRepairAssembly {
    /// Builds the repair assembly and deterministic assembly report.
    ///
    /// `current_score` is the domain's score before repair. It is copied into
    /// the resulting subproblem and report as diagnostic context; the repair
    /// backend's score estimate remains solver-side evidence until the domain
    /// applies the assignment and recomputes its authoritative score.
    #[must_use]
    pub fn assemble(self, current_score: EvaluatedScore) -> RepairAssembly {
        self.repair_assembly_builder(current_score).build()
    }

    /// Builds only the scoped repair subproblem for hot LNS paths.
    ///
    /// Use this from [`crate::LnsProblem::build_repair_subproblem`] when the
    /// caller does not need the full assembly report. The subproblem still
    /// includes typed evidence, frozen assignment, repair mode, budget, and the
    /// scoped candidate-option model.
    #[must_use]
    pub fn assemble_subproblem(self, current_score: EvaluatedScore) -> RepairSubproblem {
        self.repair_assembly_builder(current_score)
            .build_subproblem()
    }

    /// Derived candidate-selection repair model over the active decision items.
    #[must_use]
    pub const fn scoped_problem(&self) -> &CandidateSelectionProblem {
        &self.scoped.problem
    }

    /// Frozen reference assignment attached to the repair subproblem.
    #[must_use]
    pub const fn frozen_assignment(&self) -> &CandidateSelectionAssignment {
        &self.scoped.frozen_assignment
    }

    /// Frozen-context pruning map applied before backend repair.
    #[must_use]
    pub const fn frozen_conflict_pruning(&self) -> &FrozenConflictPruning {
        &self.scoped.pruning
    }

    fn repair_assembly_builder(self, current_score: EvaluatedScore) -> RepairAssemblyBuilder {
        let Self {
            scope,
            mode,
            budget,
            repair_pool,
            evidence: assembly_evidence,
            scoped,
        } = self;
        let ScopedCandidateSelectionRepair {
            problem,
            decision_items,
            frozen_assignment,
            compound_candidates,
            evidence: scoped_evidence,
            report_evidence,
            ..
        } = scoped;
        let mut builder = RepairAssemblyBuilder::new(scope, current_score)
            .with_mode(mode)
            .with_budget(budget)
            .with_repair_pool(repair_pool)
            .with_decision_entities(decision_items)
            .with_frozen_assignment(RepairAssignment::CandidateSelection(frozen_assignment))
            .with_model(RepairModel::CandidateSelection(problem));
        for repair_evidence in scoped_evidence.into_iter().chain(assembly_evidence) {
            builder = builder.with_evidence(repair_evidence);
        }
        for repair_evidence in compound_candidate_evidence(&compound_candidates) {
            builder = builder.with_evidence(repair_evidence);
        }
        for repair_evidence in report_evidence {
            builder = builder.with_report_evidence(repair_evidence);
        }
        builder
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ScopedCandidateSelectionRepair {
    pub(super) problem: CandidateSelectionProblem,
    pub(super) decision_items: Vec<EntityId>,
    pub(super) frozen_assignment: CandidateSelectionAssignment,
    pub(super) pruning: FrozenConflictPruning,
    pub(super) compound_candidates: Vec<CompoundRepairCandidate>,
    pub(super) evidence: Vec<RepairEvidence>,
    pub(super) report_evidence: Vec<RepairEvidence>,
}
