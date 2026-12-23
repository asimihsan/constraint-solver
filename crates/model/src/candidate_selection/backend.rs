// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection backend trait and proof backend.

#[path = "backend/exhaustive.rs"]
mod exhaustive;

use crate::{
    BackendCapabilities, BackendSlot, BackendTarget, CandidateSelectionOutcome,
    CandidateSelectionSolveRequest,
};

/// Feature-dependent evidence obligation with one shared backend method list.
///
/// This trait is public only because it is a supertrait of the public backend
/// contract. Its blanket implementation prevents callers from implementing a
/// second method surface.
#[doc(hidden)]
#[cfg(feature = "diagnostics")]
pub trait CandidateSelectionEvidenceRequirement: crate::EvidenceContributor {}

#[cfg(feature = "diagnostics")]
impl<T> CandidateSelectionEvidenceRequirement for T where T: crate::EvidenceContributor {}

/// Feature-disabled evidence obligation with the same shared backend API.
#[doc(hidden)]
#[cfg(not(feature = "diagnostics"))]
pub trait CandidateSelectionEvidenceRequirement {}

#[cfg(not(feature = "diagnostics"))]
impl<T> CandidateSelectionEvidenceRequirement for T {}

/// Backend-neutral candidate-selection solver.
///
/// One by-value request is the only solve entry. It owns the validated model,
/// validated model, deterministic budget, and requested pool capacity, so support
/// and solve cannot observe different inputs. Diagnostics changes only the
/// evidence supertrait obligation, never the public method list.
///
/// Legacy parallel roots stay absent in every feature configuration:
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, SmallCandidateSelectionBackend};
/// SmallCandidateSelectionBackend.support_report(&CandidateSelectionProblem::new("x"));
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, SmallCandidateSelectionBackend, ValidatedCandidateModel};
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.support_report_for_model(&ValidatedCandidateModel::new(&problem).unwrap());
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend};
/// SmallCandidateSelectionBackend.solve(&CandidateSelectionProblem::new("x"), CpSolveBudget::Unbounded);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel};
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.solve_validated(&ValidatedCandidateModel::new(&problem).unwrap(), CpSolveBudget::Unbounded);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend};
/// use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.solve_indexed(&CandidateSelectionIndex::new(&problem).unwrap(), CpSolveBudget::Unbounded);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel};
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.solve_model(ValidatedCandidateModel::new(&problem).unwrap(), CpSolveBudget::Unbounded);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend};
/// SmallCandidateSelectionBackend.solve_pool(&CandidateSelectionProblem::new("x"), CpSolveBudget::Unbounded, 2);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel};
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.solve_validated_pool(&ValidatedCandidateModel::new(&problem).unwrap(), CpSolveBudget::Unbounded, 2);
/// ```
///
/// ```compile_fail
/// use constraint_solver_model::{CandidateSelectionBackend, CandidateSelectionProblem, CpSolveBudget, SmallCandidateSelectionBackend};
/// use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
/// let problem = CandidateSelectionProblem::new("x");
/// SmallCandidateSelectionBackend.solve_indexed_pool(&CandidateSelectionIndex::new(&problem).unwrap(), CpSolveBudget::Unbounded, 2);
/// ```
pub trait CandidateSelectionBackend: CandidateSelectionEvidenceRequirement {
    /// Owning backend's dense evidence identity.
    fn backend_slot(&self) -> BackendSlot;

    /// Static capability vocabulary for this backend.
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::undeclared(
            self.backend_slot().get().to_string(),
            BackendTarget::CandidateSelection,
        )
    }

    /// Consumes one validated candidate-selection transaction.
    fn solve_request(&self, request: CandidateSelectionSolveRequest) -> CandidateSelectionOutcome;
}

#[path = "backend/small.rs"]
mod small;
pub use small::SmallCandidateSelectionBackend;

#[cfg(test)]
#[path = "backend_tests.rs"]
mod tests;
