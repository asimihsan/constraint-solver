// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One translated Pumpkin candidate-selection model, reusable across solves.
//!
//! Translating the candidate-selection problem into a Pumpkin model is the
//! most expensive setup step of a solve. A session keeps the translated
//! solver, brancher, and conflict resolver alive so callers can post
//! incremental exclusion constraints and re-solve without rebuilding static
//! model structure. Every solve returns the solver to its root state, so the
//! learned-clause store is retained while search state is reset.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "rustfmt rewrites pub(in crate) to pub(crate), while plain pub would leak private-module helpers"
)]

use constraint_solver_core::{
    BackendEvidence, CandidateSelectionCanonicalizationState, CandidateSelectionOutcome,
    CandidateSelectionStatus, CpSolveBudget, candidate_selection::backend_index::CandidateKey,
};
use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_core::{
    Solver,
    {DefaultBrancher, variables::DomainId},
};

use crate::runtime::TranslationFailure;

use super::CandidateSolveContext;
use super::canonical::CanonicalSolve;
use super::encoding::{ChoiceVariables, PumpkinSelectionModel, terminal_report};
use super::exclusion::add_assignment_exclusion;

/// Translated Pumpkin model plus the mutable search state needed to solve it.
pub(in crate::candidate_selection) struct SelectionSolveSession<'problem> {
    context: CandidateSolveContext<'problem>,
    solver: Solver,
    choices: ChoiceVariables,
    objective: Option<DomainId>,
    evidence: Vec<BackendEvidence>,
    brancher: DefaultBrancher,
    resolver: ResolutionResolver,
}

impl<'problem> SelectionSolveSession<'problem> {
    pub(in crate::candidate_selection) const fn context(&self) -> CandidateSolveContext<'problem> {
        self.context
    }

    /// Translates the indexed problem once into a reusable solver session.
    ///
    /// Translation failures remain typed until the solve request owns budget
    /// and common-evidence facts at its terminal boundary.
    pub(in crate::candidate_selection) fn translate(
        context: CandidateSolveContext<'problem>,
    ) -> Result<Self, TranslationFailure> {
        let index = context.index();
        let translated = PumpkinSelectionModel::translate(index)?;
        let parts = translated.into_parts();
        let solver = parts.solver;
        let brancher = solver.default_brancher();
        Ok(Self {
            context,
            solver,
            choices: parts.choices,
            objective: parts.objective,
            evidence: parts.evidence,
            brancher,
            resolver: ResolutionResolver::default(),
        })
    }

    /// Posts one incremental exclusion forbidding a previously seen assignment.
    pub(in crate::candidate_selection) fn exclude_assignment(
        &mut self,
        selected: &[CandidateKey],
    ) -> Result<(), TranslationFailure> {
        add_assignment_exclusion(
            &mut self.solver,
            &self.choices,
            self.context.index(),
            selected,
        )
    }

    /// Reports an unknown result for a budget that expired before solving.
    pub(in crate::candidate_selection) fn budget_exhausted_report(
        &self,
        requested_budget: CpSolveBudget,
    ) -> CandidateSelectionOutcome {
        let mut evidence = self.evidence.clone();
        evidence.push(BackendEvidence::CandidateSelectionCanonicalization {
            backend: super::BACKEND_SLOT,
            state: CandidateSelectionCanonicalizationState::PrimaryIncomplete,
            completed_levels: 0,
            total_levels: self.choices.len(),
            semantic_subsolves: 0,
            tie_break_subsolves: 0,
        });
        terminal_report(
            self.context.single_with_budget(requested_budget),
            CandidateSelectionStatus::Unknown,
            evidence,
        )
    }

    /// Solves the translated model under the given budget.
    ///
    /// The solver is restored to its root state when the solve finishes, so
    /// further exclusions and solves may follow.
    pub(in crate::candidate_selection) fn solve(
        &mut self,
        effective_budget: CpSolveBudget,
    ) -> CandidateSelectionOutcome {
        CanonicalSolve::builder()
            .context(self.context.single_with_budget(self.context.budget()))
            .effective_budget(effective_budget)
            .solver(&mut self.solver)
            .choices(&self.choices)
            .maybe_objective(self.objective)
            .base_evidence(&self.evidence)
            .brancher(&mut self.brancher)
            .resolver(&mut self.resolver)
            .build()
            .solve()
    }
}
