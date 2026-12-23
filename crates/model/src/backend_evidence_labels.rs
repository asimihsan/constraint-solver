// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{BackendEvidence, BackendTarget};

pub(super) fn label(evidence: &BackendEvidence) -> String {
    match evidence {
        BackendEvidence::CapabilityClaim { backend, target } => {
            if *target == BackendTarget::Repair {
                format!("capabilities:{backend}:repair")
            } else {
                format!("capabilities:{backend}")
            }
        }
        BackendEvidence::SolveBudget { budget } => format!("budget:{}", budget.label()),
        BackendEvidence::SolveBudgetScope { scope } => match scope {
            crate::SolveBudgetScope::WholeRequest => "budget-scope:whole-request".to_owned(),
            crate::SolveBudgetScope::PerSubsolve => "budget-scope:per-subsolve".to_owned(),
        },
        BackendEvidence::AssignmentsVisited { backend, count } => {
            format!("{backend}:visited:{count}")
        }
        BackendEvidence::AssignmentsVisitedUnavailable { backend } => {
            format!("{backend}:assignments-visited:unavailable")
        }
        BackendEvidence::EncodingMetric {
            backend,
            metric,
            count,
        } => format!("{backend}:{}:{count}", metric.label()),
        BackendEvidence::CandidateSelectionProblemShape { backend, .. } => {
            format!("{backend}:candidate-selection:problem-shape")
        }
        BackendEvidence::CandidateSelectionPoolRequest { backend, .. } => {
            format!("{backend}:candidate-selection:pool-request")
        }
        BackendEvidence::CandidateSelectionSearchTermination { backend, .. } => {
            format!("{backend}:candidate-selection:search-termination")
        }
        BackendEvidence::CandidateSelectionRetainedContradiction { backend, .. } => {
            format!("{backend}:candidate-selection:retained-contradiction")
        }
        BackendEvidence::CandidateSelectionSearchWork { backend, .. } => {
            format!("{backend}:candidate-selection:search-work")
        }
        BackendEvidence::CandidateSelectionSearchWorkNotStarted { backend } => {
            format!("{backend}:candidate-selection:search-work:not-started")
        }
        BackendEvidence::CandidateSelectionSearchWorkUnavailable { backend } => {
            format!("{backend}:candidate-selection:search-work:unavailable")
        }
        BackendEvidence::CandidateSelectionBackendFailureCause {
            backend,
            phase,
            cause,
        } => format!("{backend}:candidate-selection:failure-cause:{phase:?}:{cause:?}"),
        BackendEvidence::CandidateSelectionTerminalCause { backend, cause } => {
            format!("{backend}:candidate-selection:terminal-cause:{cause:?}")
        }
        BackendEvidence::CandidateSelectionDomainWidth { backend, limit } => format!(
            "{backend}:candidate-selection:local-domain-width:{}:{}:{}",
            limit.item, limit.observed_width, limit.maximum_width
        ),
        BackendEvidence::ObjectivePresence { backend, present } => {
            format!("{backend}:objective:{present}")
        }
        BackendEvidence::EncodingKind { backend, kind } => {
            format!("{backend}:encoding:{}", kind.label())
        }
        BackendEvidence::ObjectiveWeightQuantization {
            backend,
            weight_quantum,
            absolute_error_bound,
        } => format!(
            "{backend}:objective-weight-quantization:{weight_quantum}:error<={absolute_error_bound}"
        ),
        BackendEvidence::CandidateSelectionCanonicalization {
            backend,
            state,
            completed_levels,
            total_levels,
            semantic_subsolves,
            tie_break_subsolves,
        } => format!(
            "{backend}:candidate-selection-canonicalization:{}:{completed_levels}/{total_levels}:subsolves:{semantic_subsolves}+{tie_break_subsolves}",
            state.label()
        ),
        BackendEvidence::BackendDiagnostic { backend, cause } => {
            format!("{backend}:backend-diagnostic:{cause:?}")
        }
    }
}
