// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{DecisionRecordOrdinal, LnsDecisionEvent, OnlineDecisionRecorder, SearchStateVisitId};

impl OnlineDecisionRecorder {
    pub(super) fn append_pre_lns_visit(
        &mut self,
        visit: &crate::OperatorVisitEvent,
        selection: &crate::PreLnsSelectionRecord,
        resulting_score: &crate::EvaluatedScore,
        resulting_fingerprint: Option<&crate::StateFingerprint>,
    ) {
        self.append(LnsDecisionEvent::OperatorVisit(Box::new(visit.clone())));
        let resulting_visit = matches!(selection, crate::PreLnsSelectionRecord::Selected { .. })
            .then(|| {
                assert!(
                    self.next_visit < self.capacity.max_visits,
                    "admitted pre-LNS visit capacity must be infallible"
                );
                let identity = self.identity(SearchStateVisitId(self.next_visit));
                self.next_visit += 1;
                self.source = Some(
                    crate::lns::decision_evidence::lifecycle_model::SearchSource::Live {
                        visit: identity.clone(),
                    },
                );
                identity
            });
        self.previous_best = Some(resulting_score.clone());
        self.append(LnsDecisionEvent::PreLnsSelectionTransition(Box::new(
            crate::PreLnsSelectionTransition {
                record_ordinal: DecisionRecordOrdinal(0),
                schema_version: crate::PRE_LNS_SELECTION_TRANSITION_SCHEMA_VERSION,
                selection: selection.clone(),
                resulting_visit,
                resulting_score: resulting_score.clone(),
                resulting_fingerprint: resulting_fingerprint.cloned(),
            },
        )));
    }
}
