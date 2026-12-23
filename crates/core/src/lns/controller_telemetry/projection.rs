// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Trace and log projections for controller observations.

use crate::observability::{
    ObservabilityEventName, ObservabilityFieldKey, ObservabilityPhase, ObservabilityProjection,
    ObservabilitySpan, ObservabilityTraceEvent, field,
};

use super::model::ControllerObservation;

impl ObservabilityProjection for ControllerObservation {
    fn trace_event(&self) -> ObservabilityTraceEvent {
        let mut fields = vec![
            field(
                ObservabilityFieldKey::ControllerObservationId,
                self.observation_id.as_str(),
            ),
            field(ObservabilityFieldKey::Iteration, self.state.iteration),
            field(
                ObservabilityFieldKey::ControllerPolicyId,
                self.policy.policy_id.as_str(),
            ),
            field(
                ObservabilityFieldKey::RepairStatus,
                self.state.repair_status.label(),
            ),
            field(
                ObservabilityFieldKey::CandidateCount,
                self.state.candidate_evaluation_count,
            ),
            field(
                ObservabilityFieldKey::CheckerStatus,
                self.state.checker_status.label(),
            ),
            field(
                ObservabilityFieldKey::AcceptanceDecision,
                if self.state.accepted {
                    "accepted"
                } else {
                    "not-accepted"
                },
            ),
            field(
                ObservabilityFieldKey::Improvement,
                self.state
                    .score_delta
                    .as_ref()
                    .is_some_and(crate::ScoreDelta::is_improvement),
            ),
        ];
        if let Some(action) = &self.selected_action {
            fields.push(field(
                ObservabilityFieldKey::OperatorId,
                action.operator_id.as_str(),
            ));
        }
        if let Some(fingerprint) = &self.action_set_fingerprint {
            fields.push(field(
                ObservabilityFieldKey::ActionSetFingerprint,
                fingerprint.as_str(),
            ));
        }
        if let Some(decision) = &self.decision {
            fields.extend([
                field(
                    ObservabilityFieldKey::EligibleActionCount,
                    decision.eligible_count,
                ),
                field(
                    ObservabilityFieldKey::IneligibleActionCount,
                    decision.ineligible_count,
                ),
                field(
                    ObservabilityFieldKey::SelectedProbabilityPerMille,
                    u64::from(decision.selected_probability_per_mille),
                ),
            ]);
            if let Some(rng) = &decision.rng {
                fields.push(field(
                    ObservabilityFieldKey::RngStream,
                    rng.stream_id.as_str(),
                ));
            }
        }

        ObservabilityTraceEvent::new(
            ObservabilityEventName::LnsControllerObservation,
            ObservabilitySpan::new(ObservabilityPhase::LnsIteration, &self.run)
                .with_iteration(self.state.iteration),
            fields,
        )
    }
}
