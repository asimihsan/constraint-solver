// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lifecycle-observer adapter for the online recorder.

use super::{
    EvaluatedScore, LnsLifecycleEvent, LnsLifecycleObserver, LnsProposalOriginToken, LnsReport,
    OnlineDecisionObserver, SearchStateAuthority, SearchStateVisitIdentity, StateFingerprint,
};

impl<O> LnsLifecycleObserver for OnlineDecisionObserver<'_, O>
where
    O: LnsLifecycleObserver,
{
    fn wants_lifecycle_events(&self) -> bool {
        true
    }

    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        self.delegate.on_lifecycle_event(event);
    }

    fn on_search_run_started(
        &mut self,
        score: &EvaluatedScore,
        fingerprint: Option<&StateFingerprint>,
    ) {
        self.recorder.start(score.clone(), fingerprint.cloned());
        if let Some((authority, selection)) = self.predecision_bootstrap.take() {
            self.recorder
                .append_predecision_bootstrap(authority, selection);
        }
        self.dispatch_new_records();
    }

    fn active_search_state_visit(&self) -> Option<SearchStateVisitIdentity> {
        self.recorder.currently_searched_visit()
    }

    fn on_predecision_operator_domain(
        &mut self,
        state: &crate::PredecisionStateRef,
        domain: &crate::PredecisionOperatorDomain,
    ) {
        self.recorder
            .append_predecision_operator_domain(state.clone(), domain.clone());
        self.dispatch_new_records();
    }

    fn on_predecision_neighborhood_domain(
        &mut self,
        state: &crate::PredecisionStateRef,
        occurrence: &crate::OperatorSelectionVisitOccurrence,
        selected_action: &crate::LnsOperatorAction,
        domain: &crate::PredecisionFactoredDomain,
    ) {
        self.recorder.append_predecision_neighborhood_domain(
            state.clone(),
            occurrence.clone(),
            selected_action.clone(),
            domain.clone(),
        );
        self.dispatch_new_records();
    }

    fn on_predecision_repair_domain(
        &mut self,
        state: &crate::PredecisionStateRef,
        selected_action: &crate::LnsOperatorAction,
        request_digest: &[u8; 32],
        domain: &crate::PredecisionFactoredDomain,
    ) {
        self.recorder.append_predecision_repair_domain(
            state.clone(),
            selected_action.clone(),
            *request_digest,
            domain.clone(),
        );
        self.dispatch_new_records();
    }

    fn on_predecision_proposal_pool(
        &mut self,
        state: &crate::PredecisionStateRef,
        selected_action: &crate::LnsOperatorAction,
        pool: &crate::PredecisionProposalPool,
    ) {
        self.recorder.append_predecision_proposal_pool(
            state.clone(),
            selected_action.clone(),
            pool.clone(),
        );
        self.dispatch_new_records();
    }

    fn on_operator_selection_transcript(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        trajectory_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        transcript: &crate::OperatorSelectionTranscript,
    ) -> Vec<crate::PendingNeighborhoodOperatorVisit> {
        let selected = self.recorder.append_operator_transcript(
            outer_iteration,
            execution,
            phase_instance_ordinal,
            trajectory_ordinal,
            step_decision_ordinal,
            transcript,
        );
        self.dispatch_new_records();
        selected
    }

    fn on_pre_lns_visit_finalized(
        &mut self,
        visit: &crate::OperatorVisitEvent,
        selection: &crate::PreLnsSelectionRecord,
        resulting_score: &EvaluatedScore,
        resulting_fingerprint: Option<&StateFingerprint>,
    ) {
        self.recorder.append_pre_lns_visit(
            visit,
            selection,
            resulting_score,
            resulting_fingerprint,
        );
        self.dispatch_new_records();
    }

    fn on_neighborhood_operator_visit_finalized(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        trajectory_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        visit: Option<&crate::PendingNeighborhoodOperatorVisit>,
        outcome: crate::OperatorVisitOutcome,
    ) -> Option<crate::OperatorVisitId> {
        let finalized = visit.map(|pending_visit| {
            self.recorder.finalize_operator_visit(
                outer_iteration,
                execution,
                phase_instance_ordinal,
                trajectory_ordinal,
                step_decision_ordinal,
                pending_visit,
                outcome,
            )
        });
        self.dispatch_new_records();
        finalized
    }

    fn on_proposal_refinement_visits_finalized(
        &mut self,
        visits: &[crate::ProposalRefinementVisit],
    ) {
        self.recorder.append_refinement_visits(visits);
        self.dispatch_new_records();
    }

    fn active_refinement_source_visit(&self) -> Option<crate::SearchStateVisitIdentity> {
        self.recorder.currently_searched_visit()
    }

    fn on_proposal_refinement_lineage_finalized(
        &mut self,
        root_producing_operator_visit: &crate::OperatorVisitId,
        root_input_count: u64,
        retained: &[crate::RetainedRefinementLineage],
        aliases: &[crate::ConvergentRefinementAlias],
        discarded_paths: &[crate::RefinementCandidatePath],
        layer_transitions: &[crate::RefinementLayerTransition],
    ) {
        let nodes = std::mem::take(&mut self.recorder.pending_refinement_nodes);
        let unchanged_outputs =
            std::mem::take(&mut self.recorder.pending_unchanged_refinement_outputs);
        self.recorder
            .append(crate::LnsDecisionEvent::ProposalRefinementLineage(
                Box::new(crate::ProposalRefinementLineageEvent {
                    record_ordinal: crate::DecisionRecordOrdinal(0),
                    schema_version: crate::PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION,
                    root_producing_operator_visit: root_producing_operator_visit.clone(),
                    root_input_count,
                    nodes,
                    unchanged_outputs,
                    discarded_paths: discarded_paths.to_vec(),
                    layer_transitions: layer_transitions.to_vec(),
                    rollback_boundaries: layer_transitions
                        .iter()
                        .filter_map(|transition| transition.rollback.clone())
                        .collect(),
                    retained: retained.to_vec(),
                    aliases: aliases.to_vec(),
                }),
            ));
        self.dispatch_new_records();
    }

    fn on_neighborhood_operator_visit_work_exhausted(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        visit: &crate::PendingNeighborhoodOperatorVisit,
        code: crate::OperatorVisitWorkExhaustedCode,
    ) {
        self.recorder.append_exhausted_operator_visit(
            outer_iteration,
            execution,
            phase_instance_ordinal,
            step_decision_ordinal,
            visit,
            code,
        );
        self.dispatch_new_records();
    }

    fn reserve_selected_search_visit(
        &mut self,
        proposal: &LnsProposalOriginToken,
        authority: SearchStateAuthority,
    ) -> Option<SearchStateVisitIdentity> {
        self.recorder.reserve_selected(proposal, authority)
    }

    fn commit_selected_search_visit(&mut self, visit: &SearchStateVisitIdentity) {
        self.recorder.commit_selected(visit);
    }

    fn reserve_searchable_restore(
        &mut self,
        kind: crate::SearchableRestoreKind,
        authority: SearchStateAuthority,
    ) -> Option<SearchStateVisitIdentity> {
        self.recorder.reserve_restore(kind, authority)
    }

    fn complete_searchable_restore(
        &mut self,
        reserved: Option<&SearchStateVisitIdentity>,
        outcome: crate::LnsLifecycleRestoreOutcome,
    ) {
        self.recorder.complete_restore(reserved, outcome);
        self.dispatch_new_records();
    }

    fn reserve_trajectory_installation(
        &mut self,
        phase: u64,
        trajectory: u64,
        selected_origins: &[LnsProposalOriginToken],
    ) -> Option<SearchStateVisitIdentity> {
        self.recorder
            .reserve_installation(phase, trajectory, selected_origins)
    }

    fn complete_trajectory_installation(
        &mut self,
        reserved: Option<&SearchStateVisitIdentity>,
        phase: u64,
        trajectory: u64,
        outcome: crate::LnsLifecycleRestoreOutcome,
    ) {
        self.recorder
            .complete_installation(reserved, phase, trajectory, outcome);
        self.dispatch_new_records();
    }

    fn on_preproposal_decision(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        trajectory_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        outcome: crate::LnsStepDecisionOutcome,
    ) {
        self.recorder.append_preproposal(
            outer_iteration,
            execution,
            phase_instance_ordinal,
            trajectory_ordinal,
            step_decision_ordinal,
            outcome,
        );
        self.dispatch_new_records();
    }

    fn on_repaired_step_started(
        &mut self,
        outer_iteration: u64,
        execution: crate::LnsDecisionExecutionContext,
        phase_instance_ordinal: Option<u64>,
        trajectory_ordinal: Option<u64>,
        step_decision_ordinal: u64,
        neighborhood: &crate::Neighborhood,
        operator_action: Option<&crate::LnsOperatorAction>,
        outcome: crate::LnsStepDecisionOutcome,
    ) {
        self.recorder.begin_repaired_step(
            outer_iteration,
            execution,
            phase_instance_ordinal,
            trajectory_ordinal,
            step_decision_ordinal,
            neighborhood,
            operator_action,
            outcome,
        );
        self.dispatch_new_records();
    }

    fn on_trial_rollback_observed(&mut self, proposal: &LnsProposalOriginToken) {
        self.recorder.observe_trial_rollback(proposal);
    }

    fn on_proposal_decisions_finalized(
        &mut self,
        current_score: &EvaluatedScore,
        authoritative_best_score: &EvaluatedScore,
        evaluations: &[crate::RepairCandidateEvaluation],
    ) {
        self.recorder
            .finalize_proposals(current_score, authoritative_best_score, evaluations);
        self.dispatch_new_records();
    }

    fn on_selected_application_committed(
        &mut self,
        evaluation: &crate::RepairCandidateEvaluation,
        current_score_before: &EvaluatedScore,
        current_score_after: &EvaluatedScore,
        best_improved: bool,
    ) {
        self.recorder.append_selected_application(
            evaluation,
            current_score_before,
            current_score_after,
            best_improved,
        );
        self.dispatch_new_records();
    }

    fn on_archive_decision(&mut self, event: &crate::LnsArchiveEvent) {
        self.recorder.append_archive(event);
        self.dispatch_new_records();
    }

    fn on_terminal_restore_outcome(
        &mut self,
        outcome: crate::LnsLifecycleRestoreOutcome,
        compensation: bool,
    ) {
        self.recorder.retain_terminal_restore(outcome, compensation);
    }

    fn on_search_run_finished(
        &mut self,
        report: &LnsReport,
        fingerprint: Option<&StateFingerprint>,
    ) {
        self.recorder.close(report, fingerprint.cloned());
        self.dispatch_new_records();
    }
}
