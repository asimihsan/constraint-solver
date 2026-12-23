// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

use crate::{
    BackendEvidence, BackendSlot, CandidateSelectionPoolRequest, CandidateSelectionProblemShape,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchWork,
    CandidateSelectionTerminationDisposition, CpSolveBudget, SolveBudgetScope,
};

/// Search-work state owned by a candidate-selection terminal.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionSearchWorkDisposition {
    /// No traversal was started; the typed cause explains why.
    NotStarted,
    /// The backend completed a deterministic traversal and supplied counters.
    Completed(Box<CandidateSelectionSearchWork>),
    /// The backend completed traversal but cannot expose portable work counters.
    CompletedWithoutCounters,
}

/// Assignment-visit state owned by a candidate-selection terminal.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionAssignmentsDisposition {
    /// Number of complete assignments visited.
    Available(u64),
    /// This backend does not expose complete-assignment counts.
    Unavailable,
}

/// Common evidence required by every candidate-selection terminal.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "CandidateSelectionCommonEvidenceWire")]
pub struct CandidateSelectionCommonEvidence {
    backend: BackendSlot,
    problem_shape: CandidateSelectionProblemShape,
    pool_request: CandidateSelectionPoolRequest,
    budget: CpSolveBudget,
    termination: CandidateSelectionTerminationDisposition,
    retained_contradiction: CandidateSelectionRetainedContradiction,
    search_work: CandidateSelectionSearchWorkDisposition,
    assignments: CandidateSelectionAssignmentsDisposition,
}

#[derive(Deserialize)]
struct CandidateSelectionCommonEvidenceWire {
    backend: BackendSlot,
    problem_shape: CandidateSelectionProblemShape,
    pool_request: CandidateSelectionPoolRequest,
    budget: CpSolveBudget,
    termination: CandidateSelectionTerminationDisposition,
    retained_contradiction: CandidateSelectionRetainedContradiction,
    search_work: CandidateSelectionSearchWorkDisposition,
    assignments: CandidateSelectionAssignmentsDisposition,
}

impl TryFrom<CandidateSelectionCommonEvidenceWire> for CandidateSelectionCommonEvidence {
    type Error = CandidateSelectionCommonEvidenceValidationError;

    fn try_from(wire: CandidateSelectionCommonEvidenceWire) -> Result<Self, Self::Error> {
        Self::try_from(CandidateSelectionCommonEvidenceParts {
            backend: wire.backend,
            problem_shape: wire.problem_shape,
            pool_request: wire.pool_request,
            budget: wire.budget,
            termination: wire.termination,
            retained_contradiction: wire.retained_contradiction,
            search_work: wire.search_work,
            assignments: wire.assignments,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum CandidateSelectionCommonEvidenceValidationError {
    #[error("candidate-selection common evidence has an invalid lifecycle")]
    Lifecycle,
    #[error(
        "candidate-selection work counted {completed} assignments but report declared {reported:?}"
    )]
    AssignmentsAgainstWork {
        completed: u64,
        reported: Option<u64>,
    },
}

#[derive(bon::Builder)]
pub(super) struct CandidateSelectionCommonEvidenceParts {
    backend: BackendSlot,
    problem_shape: CandidateSelectionProblemShape,
    pool_request: CandidateSelectionPoolRequest,
    budget: CpSolveBudget,
    termination: CandidateSelectionTerminationDisposition,
    retained_contradiction: CandidateSelectionRetainedContradiction,
    search_work: CandidateSelectionSearchWorkDisposition,
    assignments: CandidateSelectionAssignmentsDisposition,
}

impl TryFrom<CandidateSelectionCommonEvidenceParts> for CandidateSelectionCommonEvidence {
    type Error = CandidateSelectionCommonEvidenceValidationError;

    fn try_from(parts: CandidateSelectionCommonEvidenceParts) -> Result<Self, Self::Error> {
        if !valid_lifecycle(
            &parts.termination,
            &parts.search_work,
            &parts.retained_contradiction,
            parts.assignments,
        ) {
            return Err(CandidateSelectionCommonEvidenceValidationError::Lifecycle);
        }
        if let CandidateSelectionSearchWorkDisposition::Completed(work) = &parts.search_work {
            let completed = work.completed_assignments;
            if parts.assignments != CandidateSelectionAssignmentsDisposition::Available(completed) {
                let reported = match parts.assignments {
                    CandidateSelectionAssignmentsDisposition::Available(count) => Some(count),
                    CandidateSelectionAssignmentsDisposition::Unavailable => None,
                };
                return Err(
                    CandidateSelectionCommonEvidenceValidationError::AssignmentsAgainstWork {
                        completed,
                        reported,
                    },
                );
            }
        }
        Ok(Self {
            backend: parts.backend,
            problem_shape: parts.problem_shape,
            pool_request: parts.pool_request,
            budget: parts.budget,
            termination: parts.termination,
            retained_contradiction: parts.retained_contradiction,
            search_work: parts.search_work,
            assignments: parts.assignments,
        })
    }
}

/// Rejects every envelope whose retained-contradiction disposition disagrees
/// with the traversal state it sits beside.
///
/// The absence reason is derived by the constructors, so in-process assembly
/// cannot reach a disagreement; this function is what makes the same guarantee
/// hold for a decoded wire payload, which is the one path that can name an
/// absence reason directly.
fn valid_lifecycle(
    termination: &CandidateSelectionTerminationDisposition,
    work: &CandidateSelectionSearchWorkDisposition,
    contradiction: &CandidateSelectionRetainedContradiction,
    assignments: CandidateSelectionAssignmentsDisposition,
) -> bool {
    if !matches!(
        (termination, work, assignments),
        (
            CandidateSelectionTerminationDisposition::NotStarted
                | CandidateSelectionTerminationDisposition::BackendFailed,
            CandidateSelectionSearchWorkDisposition::NotStarted,
            CandidateSelectionAssignmentsDisposition::Unavailable,
        ) | (
            CandidateSelectionTerminationDisposition::Terminated(_)
                | CandidateSelectionTerminationDisposition::BackendFailed,
            CandidateSelectionSearchWorkDisposition::Completed(_)
                | CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters,
            CandidateSelectionAssignmentsDisposition::Available(_)
                | CandidateSelectionAssignmentsDisposition::Unavailable,
        )
    ) {
        return false;
    }
    let CandidateSelectionRetainedContradiction::Absent(reason) = contradiction else {
        return matches!(
            work,
            CandidateSelectionSearchWorkDisposition::Completed(_)
                | CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters
        );
    };
    match work {
        CandidateSelectionSearchWorkDisposition::NotStarted => matches!(
            reason,
            crate::CandidateSelectionContradictionAbsence::SearchNotStarted
        ),
        CandidateSelectionSearchWorkDisposition::Completed(counters) => {
            // Compared against the derivation itself rather than against a
            // list of the pairs it can currently produce: a second list would
            // be a second copy of the rule, and adding a reason to the helper
            // would silently start rejecting reports the helper had just
            // produced.
            *reason
                == crate::CandidateSelectionContradictionAbsence::from_observed_work(
                    counters.as_ref(),
                )
        }
        CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters => matches!(
            reason,
            crate::CandidateSelectionContradictionAbsence::CountersUnavailable
        ),
    }
}

#[bon::bon]
impl CandidateSelectionCommonEvidence {
    /// Reclassifies a completed envelope after a projection invariant fails.
    #[must_use]
    pub fn into_backend_failed(self) -> Self {
        Self::assemble(
            self.backend,
            self.problem_shape,
            self.pool_request,
            self.budget,
            CandidateSelectionTerminationDisposition::BackendFailed,
            self.retained_contradiction,
            self.search_work,
            self.assignments,
        )
    }

    /// Constructs common evidence for a request rejected before search.
    #[builder]
    pub const fn not_started(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
    ) -> Self {
        Self::assemble(
            backend,
            problem_shape,
            pool_request,
            budget,
            CandidateSelectionTerminationDisposition::NotStarted,
            CandidateSelectionRetainedContradiction::Absent(
                crate::CandidateSelectionContradictionAbsence::SearchNotStarted,
            ),
            CandidateSelectionSearchWorkDisposition::NotStarted,
            CandidateSelectionAssignmentsDisposition::Unavailable,
        )
    }

    /// Constructs common evidence for a backend failure before traversal began.
    #[builder]
    pub const fn backend_failed_before_search(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
    ) -> Self {
        Self::assemble(
            backend,
            problem_shape,
            pool_request,
            budget,
            CandidateSelectionTerminationDisposition::BackendFailed,
            CandidateSelectionRetainedContradiction::Absent(
                crate::CandidateSelectionContradictionAbsence::SearchNotStarted,
            ),
            CandidateSelectionSearchWorkDisposition::NotStarted,
            CandidateSelectionAssignmentsDisposition::Unavailable,
        )
    }

    /// Constructs common evidence for a failed traversal without portable counters.
    #[builder]
    pub const fn backend_failed_without_work(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
    ) -> Self {
        Self::assemble(
            backend,
            problem_shape,
            pool_request,
            budget,
            CandidateSelectionTerminationDisposition::BackendFailed,
            CandidateSelectionRetainedContradiction::Absent(
                crate::CandidateSelectionContradictionAbsence::CountersUnavailable,
            ),
            CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters,
            CandidateSelectionAssignmentsDisposition::Unavailable,
        )
    }

    /// Constructs common evidence for a completed or budget-stopped traversal.
    ///
    /// Callers hand over the sealed chain if they have one; they cannot name
    /// an absence reason, because that reason is a claim about what the solve
    /// observed and the counters already carry it. A traversal that emptied a
    /// domain therefore cannot report `NotObserved`. The work also supplies
    /// the single authoritative completed-assignment count.
    #[builder]
    pub fn terminated_with_work(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
        termination: crate::CandidateSelectionSearchTermination,
        retained_chain: Option<crate::RetainedChain>,
        work: CandidateSelectionSearchWork,
    ) -> Self {
        let retained_contradiction =
            CandidateSelectionRetainedContradiction::from_completed_work(retained_chain, &work);
        Self::assemble(
            backend,
            problem_shape,
            pool_request,
            budget,
            CandidateSelectionTerminationDisposition::Terminated(termination),
            retained_contradiction,
            CandidateSelectionSearchWorkDisposition::Completed(Box::new(work)),
            CandidateSelectionAssignmentsDisposition::Available(work.completed_assignments),
        )
    }

    /// Constructs common evidence for traversal without portable work counters.
    ///
    /// A backend that publishes no counters has nothing that could witness an
    /// observation, so an absent chain is reported as
    /// [`crate::CandidateSelectionContradictionAbsence::CountersUnavailable`]
    /// rather than as the stronger claim that none was observed.
    #[builder]
    pub fn terminated_without_work(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
        termination: crate::CandidateSelectionSearchTermination,
        retained_chain: Option<crate::RetainedChain>,
        assignments: CandidateSelectionAssignmentsDisposition,
    ) -> Self {
        let retained_contradiction =
            CandidateSelectionRetainedContradiction::from_uncounted_traversal(retained_chain);
        Self::assemble(
            backend,
            problem_shape,
            pool_request,
            budget,
            CandidateSelectionTerminationDisposition::Terminated(termination),
            retained_contradiction,
            CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters,
            assignments,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "private assembly is reached only through terminal-specific bon builders"
    )]
    const fn assemble(
        backend: BackendSlot,
        problem_shape: CandidateSelectionProblemShape,
        pool_request: CandidateSelectionPoolRequest,
        budget: CpSolveBudget,
        termination: CandidateSelectionTerminationDisposition,
        retained_contradiction: CandidateSelectionRetainedContradiction,
        search_work: CandidateSelectionSearchWorkDisposition,
        assignments: CandidateSelectionAssignmentsDisposition,
    ) -> Self {
        Self {
            backend,
            problem_shape,
            pool_request,
            budget,
            termination,
            retained_contradiction,
            search_work,
            assignments,
        }
    }

    /// Serializes this typed envelope into its canonical evidence sequence.
    #[must_use]
    pub fn into_evidence(self) -> Vec<BackendEvidence> {
        let mut evidence = vec![
            BackendEvidence::SolveBudget {
                budget: self.budget,
            },
            BackendEvidence::SolveBudgetScope {
                scope: self.budget.scope(),
            },
            BackendEvidence::CandidateSelectionProblemShape {
                backend: self.backend,
                shape: self.problem_shape,
            },
            BackendEvidence::CandidateSelectionPoolRequest {
                backend: self.backend,
                request: self.pool_request,
            },
            BackendEvidence::CandidateSelectionSearchTermination {
                backend: self.backend,
                disposition: self.termination,
            },
            BackendEvidence::CandidateSelectionRetainedContradiction {
                backend: self.backend,
                retained: self.retained_contradiction,
            },
        ];
        match self.search_work {
            CandidateSelectionSearchWorkDisposition::NotStarted => {
                evidence.push(BackendEvidence::CandidateSelectionSearchWorkNotStarted {
                    backend: self.backend,
                });
            }
            CandidateSelectionSearchWorkDisposition::Completed(work) => {
                evidence.push(BackendEvidence::CandidateSelectionSearchWork {
                    backend: self.backend,
                    work: *work,
                });
            }
            CandidateSelectionSearchWorkDisposition::CompletedWithoutCounters => {
                evidence.push(BackendEvidence::CandidateSelectionSearchWorkUnavailable {
                    backend: self.backend,
                });
            }
        }
        match self.assignments {
            CandidateSelectionAssignmentsDisposition::Available(count) => {
                evidence.push(BackendEvidence::AssignmentsVisited {
                    backend: self.backend,
                    count,
                });
            }
            CandidateSelectionAssignmentsDisposition::Unavailable => {
                evidence.push(BackendEvidence::AssignmentsVisitedUnavailable {
                    backend: self.backend,
                });
            }
        }
        evidence
    }

    /// Returns the backend identity.
    #[must_use]
    pub const fn backend(&self) -> BackendSlot {
        self.backend
    }
    /// Returns validated problem shape evidence.
    #[must_use]
    pub const fn problem_shape(&self) -> &CandidateSelectionProblemShape {
        &self.problem_shape
    }
    /// Returns the complete bounded-pool request.
    #[must_use]
    pub const fn pool_request(&self) -> CandidateSelectionPoolRequest {
        self.pool_request
    }
    /// Returns the accepted solve budget.
    #[must_use]
    pub const fn budget(&self) -> CpSolveBudget {
        self.budget
    }
    /// Returns the budget application scope.
    #[must_use]
    pub const fn budget_scope(&self) -> SolveBudgetScope {
        self.budget.scope()
    }
    /// Returns the search-start/termination disposition.
    #[must_use]
    pub const fn termination(&self) -> &CandidateSelectionTerminationDisposition {
        &self.termination
    }
    /// Returns the bounded retained contradiction disposition.
    #[must_use]
    pub const fn retained_contradiction(&self) -> &CandidateSelectionRetainedContradiction {
        &self.retained_contradiction
    }
    /// Returns deterministic search-work disposition.
    #[must_use]
    pub const fn search_work(&self) -> &CandidateSelectionSearchWorkDisposition {
        &self.search_work
    }
    /// Returns complete-assignment visit disposition.
    #[must_use]
    pub const fn assignments(&self) -> CandidateSelectionAssignmentsDisposition {
        self.assignments
    }
}

#[cfg(test)]
#[path = "common_evidence_tests.rs"]
mod tests;
