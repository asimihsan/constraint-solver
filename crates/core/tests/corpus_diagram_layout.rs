// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated diagram-layout corpus fixtures and checker tests.

#![allow(
    clippy::panic,
    reason = "Corpus tests use explicit panic branches for unexpected setup failures."
)]

use constraint_solver_core::{
    CandidateSelectionAssignment, CpSolveBudget, EntityId, SmallCandidateSelectionBackend,
    SolveAssignment, SolveBackendReport, SolveRequest, check_candidate_selection_assignment,
};

#[path = "support/diagram_layout.rs"]
mod diagram_layout;

use diagram_layout::{
    BaselineRole, DiagramBaselineEngine, DiagramDataPolicy, DiagramLayoutFamily,
    DiagramLayoutFixture, Point, Rect, box_non_overlap_infeasible, fixtures,
};

#[test]
fn generated_diagram_layout_fixtures_solve_and_check() {
    for fixture in fixtures() {
        assert_diagram_family_matches_fixture_id(&fixture);
        let model = fixture.build_model();
        let Ok(lowering) = model.lower_to_candidate_selection_problem() else {
            panic!("{} should lower to candidate selection", fixture.id);
        };
        let oracle = fixture.oracle();
        let report = SolveRequest::candidate_selection(&model, &SmallCandidateSelectionBackend)
            .with_budget(CpSolveBudget::assignment_limit(oracle.assignments_visited))
            .solve();

        assert_eq!(report.status, fixture.expected_status, "{}", fixture.id);
        assert_eq!(oracle.status, fixture.expected_status, "{}", fixture.id);
        let backend_report = match report.backend_report.as_ref() {
            Some(SolveBackendReport::CandidateSelection(candidate_report)) => candidate_report,
            Some(SolveBackendReport::ExactCp(_)) => {
                panic!("{} solved through the wrong backend target", fixture.id)
            }
            None => {
                assert_eq!(oracle.metrics, None, "{}", fixture.id);
                continue;
            }
        };
        assert_eq!(
            backend_report.assignments_visited(),
            Some(oracle.assignments_visited),
            "{}",
            fixture.id
        );
        if oracle.metrics.is_none() {
            assert_eq!(backend_report.assignment(), None, "{}", fixture.id);
            assert_eq!(backend_report.score(), None, "{}", fixture.id);
            assert_eq!(report.assignment, None, "{}", fixture.id);
            continue;
        }
        let Some(SolveAssignment::CandidateSelection(assignment)) = report.assignment.as_ref()
        else {
            panic!("{} should expose a public assignment", fixture.id);
        };
        assert_generic_candidate_selection_assignment(&fixture, &lowering.problem, assignment);
        assert_diagram_assignment(&fixture, assignment, oracle.metrics);
        assert_eq!(
            backend_report.score().as_ref().and_then(|score| {
                let index = score
                    .schema()
                    .levels()
                    .iter()
                    .position(|level| level.as_str() == "cost")?;
                score.values().get(index).copied()
            }),
            oracle.metrics.map(|metrics| metrics.encoded_score),
            "{}",
            fixture.id
        );
        for (item, expected_candidate) in &fixture.expected_selection {
            assert_eq!(
                assignment.get(*item),
                Some(&EntityId::from(*expected_candidate)),
                "{}",
                fixture.id
            );
        }
    }
}

#[test]
fn diagram_layout_fixtures_stage_public_corpora_baselines_and_downstream_boundary() {
    const RANDDAG_FAMILY: &str = "layered-graph-layout";
    const RANDDAG_SUITE: &str = "GLaDOS / RandDAG / DAGmar";
    let fixture = fixtures().remove(0);
    assert_eq!(
        box_non_overlap_infeasible().expected_status,
        constraint_solver_core::CpSolveStatus::Infeasible
    );
    let manifest = include_str!("../../../benchmarks/public-staged.toml");
    let manifest_rows = manifest_family_suites(manifest);
    assert!(manifest_rows.contains(&(RANDDAG_FAMILY, RANDDAG_SUITE)));
    for row in &fixture.staged_rows {
        assert!(
            manifest_rows.contains(&(row.family, row.corpus)),
            "{}/{} should be staged in benchmarks/public-staged.toml",
            row.family,
            row.corpus
        );
    }
    assert!(fixture.staged_rows.iter().any(|row| {
        row.corpus == "BPMN MIWG test suite" && row.policy == DiagramDataPolicy::StagedAllowed
    }));
    assert!(fixture.staged_rows.iter().any(|row| {
        row.family == RANDDAG_FAMILY
            && row.corpus == RANDDAG_SUITE
            && row.policy == DiagramDataPolicy::StagedAllowed
    }));
    assert!(fixture.staged_rows.iter().any(|row| {
        row.corpus == "Camunda bpmn-for-research"
            && row.policy == DiagramDataPolicy::ManualResearchOnly
    }));
    let mut engines = fixture
        .baseline_hooks
        .iter()
        .map(|hook| {
            assert_eq!(hook.role, BaselineRole::ReportOnly);
            hook.engine
        })
        .collect::<Vec<_>>();
    engines.sort();
    assert_eq!(
        engines,
        [
            DiagramBaselineEngine::Graphviz,
            DiagramBaselineEngine::Elk,
            DiagramBaselineEngine::Ogdf,
            DiagramBaselineEngine::WebCola,
            DiagramBaselineEngine::Adaptagrams,
        ],
    );
    assert!(fixture.downstream_handoff.solver_owns_modeling_pressure);
    assert!(
        fixture
            .downstream_handoff
            .solver_owns_checker_infrastructure
    );
    assert!(fixture.downstream_handoff.solver_owns_lns_repair_evidence);
    assert!(fixture.downstream_handoff.domain_owns_extraction);
    assert!(fixture.downstream_handoff.domain_owns_candidate_generation);
    assert!(fixture.downstream_handoff.domain_owns_patch_application);
    assert!(
        fixture
            .downstream_handoff
            .domain_owns_rendered_quality_scoring
    );
    assert_eq!(fixture.downstream_handoff.future_export_min, 30);
    assert_eq!(fixture.downstream_handoff.future_export_max, 100);
    assert!(fixture.downstream_handoff.proof_first);
}

#[test]
fn geometry_helpers_cover_page_bounds_and_route_intersections() {
    let obstacle = Rect::new(45, 0, 10, 20);
    let direct = diagram_layout::Segment::new(Point::new(20, 10), Point::new(80, 10));
    let detour = diagram_layout::Segment::new(Point::new(20, 30), Point::new(80, 30));

    assert!(direct.intersects_rect_interior(obstacle));
    assert!(!detour.intersects_rect_interior(obstacle));
    assert!(Rect::new(0, 0, 120, 80).contains_point(Point::new(80, 30)));
}

fn manifest_family_suites(manifest: &str) -> Vec<(&str, &str)> {
    let mut rows = Vec::new();
    let mut current_family = None;
    for line in manifest.lines().map(str::trim) {
        if line == "[[cases]]" {
            current_family = None;
            continue;
        }
        if let Some(family) = parse_toml_string(line, "family = \"") {
            current_family = Some(family);
            continue;
        }
        if let Some(suite) = parse_toml_string(line, "public_suite = \"")
            && let Some(family) = current_family
        {
            rows.push((family, suite));
        }
    }
    rows
}

fn parse_toml_string<'line>(line: &'line str, prefix: &str) -> Option<&'line str> {
    let value = line.strip_prefix(prefix)?;
    value.strip_suffix('"')
}

fn assert_generic_candidate_selection_assignment(
    fixture: &DiagramLayoutFixture,
    problem: &constraint_solver_core::CandidateSelectionProblem,
    assignment: &CandidateSelectionAssignment,
) {
    let generic_check = check_candidate_selection_assignment(problem, assignment, fixture.id);
    assert!(
        generic_check.valid,
        "{} generic checker failures: {:?}",
        fixture.id, generic_check.failures
    );
}

fn assert_diagram_assignment(
    fixture: &DiagramLayoutFixture,
    assignment: &CandidateSelectionAssignment,
    expected_metrics: Option<diagram_layout::DiagramQualityMetrics>,
) {
    let diagram_check = fixture.check_assignment(assignment, expected_metrics);
    assert!(
        diagram_check.valid(),
        "{} diagram checker failures: {:?}",
        fixture.id,
        diagram_check.failures
    );
}

fn assert_diagram_family_matches_fixture_id(fixture: &DiagramLayoutFixture) {
    match fixture.family {
        DiagramLayoutFamily::BoxNonOverlap => assert!(
            fixture.id.starts_with("box-non-overlap/"),
            "{} should use the box-non-overlap family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::SmallTree => assert!(
            fixture.id.starts_with("small-tree/"),
            "{} should use the small-tree family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::SmallDag => assert!(
            fixture.id.starts_with("small-dag/"),
            "{} should use the small-dag family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::SmallBipartite => assert!(
            fixture.id.starts_with("small-bipartite/"),
            "{} should use the small-bipartite family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::LabelPlacement => assert!(
            fixture.id.starts_with("label-placement/"),
            "{} should use the label-placement family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::PortSideAssignment => assert!(
            fixture.id.starts_with("port-side-assignment/"),
            "{} should use the port-side-assignment family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::OrthogonalRoutingAroundObstacles => assert!(
            fixture.id.starts_with("orthogonal-routing/"),
            "{} should use the orthogonal-routing family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::CompoundContainment => assert!(
            fixture.id.starts_with("compound-node/"),
            "{} should use the compound-node family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::SwimlaneAssignment => assert!(
            fixture.id.starts_with("swimlane/"),
            "{} should use the swimlane family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::PinnedIncrementalLayout => assert!(
            fixture.id.starts_with("incremental-layout/"),
            "{} should use the incremental-layout family prefix",
            fixture.id
        ),
        DiagramLayoutFamily::CurrentLayoutPreservation => assert!(
            fixture.id.starts_with("current-layout-preservation/"),
            "{} should use the current-layout-preservation family prefix",
            fixture.id
        ),
    }
}
