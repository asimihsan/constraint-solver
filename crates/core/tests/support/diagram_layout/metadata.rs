// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::super::{
    BaselineRole, DiagramBaselineEngine, DiagramBaselineHook, DiagramDataPolicy,
    DiagramDownstreamHandoff, DiagramPublicRow,
};

pub fn public_rows() -> Vec<DiagramPublicRow> {
    vec![
        row(
            "graph-layout",
            "GLaDOS / Rome graphs",
            DiagramDataPolicy::StagedAllowed,
        ),
        row(
            "layered-graph-layout",
            "GLaDOS / AT&T North DAGs",
            DiagramDataPolicy::StagedAllowed,
        ),
        row(
            "layered-graph-layout",
            "GLaDOS / RandDAG / DAGmar",
            DiagramDataPolicy::StagedAllowed,
        ),
        row(
            "graph-drawing-contest",
            "Graph Drawing Contest / Challenge",
            DiagramDataPolicy::RequiresLicenseReview,
        ),
        row(
            "graph-layout",
            "GD Collection v1",
            DiagramDataPolicy::StagedAllowed,
        ),
        row(
            "bpmn-diagram-layout",
            "BPMAI",
            DiagramDataPolicy::RequiresLicenseReview,
        ),
        row(
            "bpmn-diagram-layout",
            "BPMN MIWG test suite",
            DiagramDataPolicy::StagedAllowed,
        ),
        row(
            "bpmn-diagram-layout",
            "SAP-SAM",
            DiagramDataPolicy::ManualResearchOnly,
        ),
        row(
            "bpmn-diagram-layout",
            "Camunda bpmn-for-research",
            DiagramDataPolicy::ManualResearchOnly,
        ),
        row(
            "bpmn-diagram-layout",
            "BPMN-on-GitHub-style corpora",
            DiagramDataPolicy::RequiresLicenseReview,
        ),
        row(
            "uml-class-layout",
            "UML class diagrams for layout quality checking",
            DiagramDataPolicy::RequiresLicenseReview,
        ),
        row(
            "topology-diagram-layout",
            "Internet Topology Zoo",
            DiagramDataPolicy::StagedAllowed,
        ),
    ]
}

pub fn baseline_hooks() -> Vec<DiagramBaselineHook> {
    [
        DiagramBaselineEngine::Graphviz,
        DiagramBaselineEngine::Elk,
        DiagramBaselineEngine::Ogdf,
        DiagramBaselineEngine::WebCola,
        DiagramBaselineEngine::Adaptagrams,
    ]
    .into_iter()
    .map(|engine| DiagramBaselineHook {
        engine,
        role: BaselineRole::ReportOnly,
    })
    .collect()
}

pub const fn downstream_handoff() -> DiagramDownstreamHandoff {
    DiagramDownstreamHandoff {
        solver_owns_modeling_pressure: true,
        solver_owns_checker_infrastructure: true,
        solver_owns_lns_repair_evidence: true,
        domain_owns_extraction: true,
        domain_owns_candidate_generation: true,
        domain_owns_patch_application: true,
        domain_owns_rendered_quality_scoring: true,
        future_export_min: 30,
        future_export_max: 100,
        proof_first: true,
    }
}

const fn row(
    family: &'static str,
    corpus: &'static str,
    policy: DiagramDataPolicy,
) -> DiagramPublicRow {
    DiagramPublicRow {
        family,
        corpus,
        policy,
    }
}
