// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Real diagram-adapter proof for offline exhaustive tree expansion.

use std::cell::Cell;

use constraint_solver_core::{EntityId, FiniteTreeDepth};
use constraint_solver_example_diagram_synthetic::{
    CpRepairProofReport, DiagramOracleAdapterHooks, DiagramOracleError, DiagramOracleMode,
    DiagramOracleTreeExecution, diagram_oracle_tree_bytes, legacy_diagram_run_bytes,
    run_diagram_oracle, run_diagram_oracle_with_hooks,
};

#[derive(Default)]
struct PoisonAdapterHooks {
    construction_attempts: Cell<u64>,
    callback_attempts: Cell<u64>,
}

#[expect(
    clippy::panic,
    reason = "A same-revision legacy fixture failure must abort the proof test."
)]
fn parent_legacy_report() -> CpRepairProofReport {
    let bytes = match legacy_diagram_run_bytes() {
        Ok(bytes) => bytes,
        Err(error) => panic!("same-revision legacy report: {error}"),
    };
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("legacy report has a typed JSON shape: {error}"))
}

#[expect(
    clippy::panic,
    reason = "Malformed canonical test evidence must abort the proof test."
)]
fn legacy_report(bytes: &[u8]) -> CpRepairProofReport {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|error| panic!("legacy report has a typed JSON shape: {error}"))
}

fn assert_expected_legacy_semantics(report: &CpRepairProofReport) {
    assert_eq!(
        report.small_backend.fixture, "diagram-label-cp-repair",
        "small backend must run the canonical diagram repair fixture"
    );
    assert_eq!(
        report.pumpkin_backend.fixture, "diagram-label-cp-repair",
        "Pumpkin backend must run the canonical diagram repair fixture"
    );
    assert_eq!(
        report.small_backend.seed_score.score.values(),
        &[1, 0],
        "small backend must start with one hard conflict"
    );
    assert_eq!(
        report.pumpkin_backend.seed_score.score.values(),
        &[1, 0],
        "Pumpkin backend must start with one hard conflict"
    );
    assert_eq!(
        report.small_backend.returned_score.score.values(),
        &[0, 2],
        "small backend must return a conflict-free assignment"
    );
    assert_eq!(
        report.pumpkin_backend.returned_score.score.values(),
        &[0, 2],
        "Pumpkin backend must return a conflict-free assignment"
    );
    assert_eq!(
        report.small_backend.accepted_count, 1,
        "small backend must accept the repaired assignment"
    );
    assert_eq!(
        report.pumpkin_backend.accepted_count, 1,
        "Pumpkin backend must accept the repaired assignment"
    );
    assert!(
        report.small_final_assignment_check.valid,
        "small backend final assignment must pass the independent checker"
    );
    assert!(
        report.pumpkin_final_assignment_check.valid,
        "Pumpkin backend final assignment must pass the independent checker"
    );
    assert_eq!(
        report.small_final_assignment, report.pumpkin_final_assignment,
        "both backends must produce the same repaired assignment"
    );
    assert_eq!(
        report.small_final_assignment.get("label:repair-alpha"),
        Some(&EntityId::from("candidate:alpha-north")),
        "the repaired alpha label must use the non-conflicting candidate"
    );
    assert_eq!(
        report.small_final_assignment.get("label:repair-beta"),
        Some(&EntityId::from("candidate:beta-west")),
        "the repaired beta label must retain its lower-cost candidate"
    );
    assert_eq!(
        report.small_final_assignment.get("label:repair-context"),
        Some(&EntityId::from("candidate:context-stable")),
        "the frozen context label must remain unchanged"
    );
}

#[test]
fn legacy_path_retains_structural_semantics() {
    let report = parent_legacy_report();
    assert_expected_legacy_semantics(&report);
}

fn assert_same_legacy_semantics(bytes: &[u8]) {
    assert_eq!(
        legacy_report(bytes),
        parent_legacy_report(),
        "sidecar execution must not change the typed legacy repair result"
    );
}

impl DiagramOracleAdapterHooks for PoisonAdapterHooks {
    fn adapter_constructed(&self) -> Result<(), String> {
        self.construction_attempts
            .set(self.construction_attempts.get() + 1);
        Err("poison adapter construction must not be reached in disabled mode".to_owned())
    }

    fn adapter_callback(&self) -> Result<(), String> {
        self.callback_attempts.set(self.callback_attempts.get() + 1);
        Err("poison adapter callback must not be reached in disabled mode".to_owned())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AdapterFault {
    DomainGeneration,
    CloneOrRestore,
    ActionApplication,
    Serialization,
    Checker,
}

impl AdapterFault {
    const fn diagnostic(self) -> &'static str {
        match self {
            Self::DomainGeneration => "injected domain-generation failure",
            Self::CloneOrRestore => "injected clone-or-restore failure",
            Self::ActionApplication => "injected action-application failure",
            Self::Serialization => "injected serialization failure",
            Self::Checker => "injected checker failure",
        }
    }
}

struct FaultAdapterHooks {
    fault: AdapterFault,
    construction_attempts: Cell<u64>,
    callback_attempts: Cell<u64>,
}

impl FaultAdapterHooks {
    const fn new(fault: AdapterFault) -> Self {
        Self {
            fault,
            construction_attempts: Cell::new(0),
            callback_attempts: Cell::new(0),
        }
    }

    fn fail_at(&self, stage: AdapterFault) -> Result<(), String> {
        if self.fault == stage {
            return Err(stage.diagnostic().to_owned());
        }
        Ok(())
    }
}

impl DiagramOracleAdapterHooks for FaultAdapterHooks {
    fn adapter_constructed(&self) -> Result<(), String> {
        self.construction_attempts
            .set(self.construction_attempts.get() + 1);
        Ok(())
    }

    fn adapter_callback(&self) -> Result<(), String> {
        self.callback_attempts.set(self.callback_attempts.get() + 1);
        Ok(())
    }

    fn domain_generation(&self) -> Result<(), String> {
        self.fail_at(AdapterFault::DomainGeneration)
    }

    fn clone_or_restore(&self) -> Result<(), String> {
        self.fail_at(AdapterFault::CloneOrRestore)
    }

    fn action_application(&self) -> Result<(), String> {
        self.fail_at(AdapterFault::ActionApplication)
    }

    fn serialization(&self) -> Result<(), String> {
        self.fail_at(AdapterFault::Serialization)
    }

    fn checker(&self) -> Result<(), String> {
        self.fail_at(AdapterFault::Checker)
    }
}

#[test]
fn disabled_mode_is_observationally_absent_from_the_legacy_path() {
    let hooks = PoisonAdapterHooks::default();
    let disabled = run_diagram_oracle_with_hooks(DiagramOracleMode::Disabled, &hooks)
        .expect("disabled sidecar run");

    assert_same_legacy_semantics(&disabled.legacy_bytes);
    assert!(!disabled.adapter_constructed);
    assert_eq!(disabled.sidecar_callbacks, 0);
    assert!(disabled.sidecar.is_none());
    assert_eq!(hooks.construction_attempts.get(), 0);
    assert_eq!(hooks.callback_attempts.get(), 0);
}

#[test]
fn poison_adapter_fails_closed_if_exhaustive_mode_constructs_it() {
    let hooks = PoisonAdapterHooks::default();
    let error = run_diagram_oracle_with_hooks(
        DiagramOracleMode::Exhaustive {
            depth: FiniteTreeDepth::new(1),
        },
        &hooks,
    )
    .expect_err("poison construction must fail exhaustive mode");

    assert!(matches!(error, DiagramOracleError::Sidecar { .. }));
    assert_eq!(hooks.construction_attempts.get(), 1);
    assert_eq!(hooks.callback_attempts.get(), 0);
}

#[test]
fn typed_adapter_faults_fail_closed_instead_of_becoming_terminal_nodes() {
    for fault in [
        AdapterFault::DomainGeneration,
        AdapterFault::CloneOrRestore,
        AdapterFault::ActionApplication,
        AdapterFault::Serialization,
        AdapterFault::Checker,
    ] {
        let hooks = FaultAdapterHooks::new(fault);
        let error = run_diagram_oracle_with_hooks(
            DiagramOracleMode::Exhaustive {
                depth: FiniteTreeDepth::new(1),
            },
            &hooks,
        )
        .expect_err("typed adapter fault must not produce a terminal report");

        let DiagramOracleError::Sidecar { message } = error else {
            panic!("{fault:?} must fail through the sidecar boundary");
        };
        assert!(
            message.contains(fault.diagnostic()),
            "unexpected {fault:?} diagnostic: {message}"
        );
        assert_eq!(hooks.construction_attempts.get(), 1);
        assert!(hooks.callback_attempts.get() > 0);
    }
}

#[test]
fn exhaustive_mode_rebuilds_every_node_domain_through_depth_four() {
    for (depth, expected_nodes) in [(0, 1), (1, 4), (2, 13), (4, 121)] {
        let run = run_diagram_oracle(DiagramOracleMode::Exhaustive {
            depth: FiniteTreeDepth::new(depth),
        })
        .expect("exhaustive sidecar run");
        let sidecar = run.sidecar.expect("exhaustive evidence");

        assert_same_legacy_semantics(&run.legacy_bytes);
        assert!(run.adapter_constructed);
        assert_eq!(sidecar.depth, depth);
        assert_eq!(sidecar.node_count, expected_nodes);
        assert_eq!(sidecar.edge_count, expected_nodes - 1);
        assert_eq!(sidecar.terminal_node_count, 0);
        assert_eq!(sidecar.domain_rebuilds, expected_nodes);
        assert_eq!(
            sidecar.observations.len(),
            usize::try_from(expected_nodes).expect("small proof node count")
        );
        assert_eq!(run.sidecar_callbacks, sidecar.callback_count);
        assert!(run.sidecar_callbacks > 0);
        assert_eq!(
            sidecar
                .observations
                .iter()
                .map(|observation| observation.rebuild_ordinal)
                .collect::<Vec<_>>(),
            (0..expected_nodes).collect::<Vec<_>>()
        );
    }
}

#[test]
fn sibling_branches_clone_every_mutable_context_component() {
    let run = run_diagram_oracle(DiagramOracleMode::Exhaustive {
        depth: FiniteTreeDepth::new(2),
    })
    .expect("depth-two exhaustive sidecar");
    let sidecar = run.sidecar.expect("exhaustive evidence");
    let depth_one = sidecar
        .observations
        .iter()
        .filter(|observation| observation.depth == 1)
        .collect::<Vec<_>>();
    let depth_two = sidecar
        .observations
        .iter()
        .filter(|observation| observation.depth == 2)
        .collect::<Vec<_>>();

    assert_eq!(depth_one.len(), 3);
    assert_eq!(depth_two.len(), 9);
    assert_eq!(
        depth_one
            .iter()
            .map(|observation| observation.state_identity.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
    assert_eq!(
        depth_one
            .iter()
            .map(|observation| observation.lineage.as_slice())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
    for siblings in [&depth_one, &depth_two] {
        let first = siblings[0];
        assert!(siblings.iter().all(|observation| {
            let depth = usize::try_from(observation.depth).expect("small proof depth");
            observation.remaining_budget == first.remaining_budget
                && observation.rng_cursor == first.rng_cursor
                && observation.proof_cursor == first.proof_cursor
                && observation.history_len == depth
                && observation.archive_len == depth
                && observation.report_len == depth * 2
                && observation.checker_count == u64::from(observation.depth) * 4
        }));
    }
}

#[test]
fn monolithic_resumed_and_sharded_runs_have_identical_canonical_results() {
    let depth = FiniteTreeDepth::new(2);
    let monolithic = diagram_oracle_tree_bytes(depth, DiagramOracleTreeExecution::Monolithic)
        .expect("monolithic tree bytes");
    let resumed =
        diagram_oracle_tree_bytes(depth, DiagramOracleTreeExecution::Resumed { work_limit: 2 })
            .expect("resumed tree bytes");
    let sharded = diagram_oracle_tree_bytes(
        depth,
        DiagramOracleTreeExecution::Sharded {
            prefix_depth: FiniteTreeDepth::new(1),
        },
    )
    .expect("sharded tree bytes");

    assert_eq!(resumed, monolithic);
    assert_eq!(sharded, monolithic);
}
