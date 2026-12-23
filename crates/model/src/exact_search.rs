// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive finite-domain search for tiny proof fixtures.

use std::{convert::Infallible, ops::ControlFlow};

use constraint_solver_finite_search::{VisitOutcome, VisitReport, visit_assignments};

use crate::{
    BackendEvidence, BackendSlot, BackendTarget, CpSolveBudget, EvaluationStatus, MultiLevelScore,
    ScoreSchema,
};

use super::{
    CpAssignment, CpModel, CpModelValidationError, CpSolveReport, support::constraints_hold,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::exact) struct ParsedAssignmentBudget {
    pub max_assignments: Option<u64>,
    pub evidence: BackendEvidence,
}

#[derive(Debug)]
pub(in crate::exact) struct ExhaustiveSearch<'model> {
    backend_slot: BackendSlot,
    model: &'model CpModel,
    max_assignments: Option<u64>,
    budget_evidence: BackendEvidence,
    current: CpAssignment,
    best: Option<(CpAssignment, MultiLevelScore)>,
    score_schema: ScoreSchema,
}

impl<'model> ExhaustiveSearch<'model> {
    pub(in crate::exact) fn new(
        backend_slot: BackendSlot,
        model: &'model CpModel,
        max_assignments: Option<u64>,
        budget_evidence: BackendEvidence,
    ) -> Result<Self, super::CpModelValidationError> {
        Ok(Self {
            backend_slot,
            model,
            max_assignments,
            budget_evidence,
            current: CpAssignment::default(),
            best: None,
            score_schema: super::support::objective_schema()?,
        })
    }

    pub(in crate::exact) fn run(mut self) -> CpSolveReport {
        let sizes: Vec<_> = self
            .model
            .variables
            .iter()
            .map(|variable| variable.domain.len())
            .collect();
        let result = visit_assignments(&sizes, self.max_assignments, |ordinals, first_changed| {
            self.visit_current(ordinals, first_changed)?;
            Ok::<ControlFlow<Infallible>, CpModelValidationError>(ControlFlow::Continue(()))
        });
        match result {
            Ok(report) => self.into_report(report),
            Err(error) => unsupported_report(self.backend_slot, self.model, error.to_string()),
        }
    }

    fn visit_current(
        &mut self,
        ordinals: &[usize],
        first_changed: usize,
    ) -> Result<(), CpModelValidationError> {
        for (variable, &ordinal) in self
            .model
            .variables
            .iter()
            .zip(ordinals)
            .skip(first_changed)
        {
            let value = variable.domain[ordinal];
            if let Some(current) = self.current.values.get_mut(&variable.id) {
                *current = value;
            } else {
                self.current.insert(variable.id.clone(), value);
            }
        }

        if !constraints_hold(self.model, &self.current) {
            return Ok(());
        }

        let score =
            super::support::objective_score(self.model, &self.current, self.score_schema.clone())?;
        let replace = self
            .best
            .as_ref()
            .is_none_or(|(_, best_score)| score.values() < best_score.values());
        if replace {
            self.best = Some((self.current.clone(), score));
        }
        Ok(())
    }

    fn into_report(self, report: VisitReport<Infallible>) -> CpSolveReport {
        let visited = report.visited;
        let stopped_early = match report.outcome {
            VisitOutcome::Exhausted => false,
            VisitOutcome::Cutoff => true,
            VisitOutcome::Stopped(never) => match never {},
        };
        let evidence = vec![
            self.budget_evidence,
            BackendEvidence::AssignmentsVisited {
                backend: self.backend_slot,
                count: visited,
            },
        ];
        match (self.best, stopped_early) {
            (Some((assignment, score)), false) => CpSolveReport::optimal(
                self.model.name.clone(),
                self.backend_slot,
                assignment,
                score.evaluated(EvaluationStatus::ModelFeasible),
                Some(visited),
                evidence,
            ),
            (Some((assignment, score)), true) => CpSolveReport::feasible(
                self.model.name.clone(),
                self.backend_slot,
                assignment,
                score.evaluated(EvaluationStatus::ModelFeasible),
                Some(visited),
                evidence,
            ),
            (None, false) => CpSolveReport::infeasible(
                self.model.name.clone(),
                self.backend_slot,
                Some(visited),
                evidence,
            ),
            (None, true) => CpSolveReport::unknown(
                self.model.name.clone(),
                self.backend_slot,
                Some(visited),
                evidence,
            ),
        }
    }
}

pub(in crate::exact) fn unsupported_report(
    backend_slot: BackendSlot,
    model: &CpModel,
    reason: String,
) -> CpSolveReport {
    CpSolveReport::unsupported(
        model.name.clone(),
        backend_slot,
        reason,
        vec![BackendEvidence::CapabilityClaim {
            backend: backend_slot,
            target: BackendTarget::FiniteDomainCp,
        }],
    )
}

pub(in crate::exact) fn max_assignments_from_budget(
    budget: CpSolveBudget,
) -> Result<ParsedAssignmentBudget, String> {
    match budget {
        CpSolveBudget::Unbounded => Ok(ParsedAssignmentBudget {
            max_assignments: None,
            evidence: BackendEvidence::SolveBudget { budget },
        }),
        CpSolveBudget::AssignmentLimit(max_assignments) => Ok(ParsedAssignmentBudget {
            max_assignments: Some(max_assignments.get()),
            evidence: BackendEvidence::SolveBudget { budget },
        }),
        CpSolveBudget::SearchCycleLimit(limits) => Err(format!(
            "backend small-finite-domain does not support search-cycle budget {}",
            limits.label()
        )),
        CpSolveBudget::TimeLimit(duration) => Err(format!(
            "backend small-finite-domain does not support time budget of {}ms",
            duration.as_millis()
        )),
    }
}
