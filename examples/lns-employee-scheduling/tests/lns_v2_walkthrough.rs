// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Focused walkthrough checks for readable LNS v2 schedule evidence.

use constraint_solver_example_lns_employee_scheduling::{
    ScheduleAllowance, ScheduleCell, ScheduleEvidenceRecorder, SchedulePhaseFailure,
    ScheduleProblem, ScheduleProposer, ScheduleRequest, ScheduleUsed, SelectionPhase,
    phase_work_budget, tiny_instance,
};
use constraint_solver_lns::work::{
    ExecutionDisposition, PhaseWork, PhaseWorkOutcome, SelectionSlot,
};
use constraint_solver_lns::{
    AcceptancePolicy, DeterministicRng, Engine, IterationBudget, NoPolicy, Observers, RunSequence,
    StoppingRule,
};
use constraint_solver_lns_evidence::{RemainingSnapshots, WorkIntegrity, analyze_run};

#[test]
fn employee_day_request_expands_to_readable_dependencies() {
    let problem = ScheduleProblem::new(tiny_instance());
    let request = ScheduleRequest {
        employee: 0,
        day: 1,
    };

    assert_eq!(
        problem.dependency_scope(request),
        vec![
            ScheduleCell {
                employee: 0,
                day: 0,
            },
            ScheduleCell {
                employee: 0,
                day: 1,
            },
            ScheduleCell {
                employee: 0,
                day: 2,
            },
            ScheduleCell {
                employee: 1,
                day: 1,
            },
        ]
    );
}

#[test]
fn success_receipt_retains_exact_selection_work() {
    let allowance = ScheduleAllowance {
        starts: 3,
        units: 12,
    };
    let used = ScheduleUsed {
        starts: 1,
        units: 4,
    };
    let receipt = PhaseWork::<SelectionPhase, SelectionSlot>::decode_completed(allowance, used);

    assert_eq!(receipt.allowance(), &allowance);
    assert_eq!(
        receipt.outcome(),
        &PhaseWorkOutcome::Executed {
            used,
            disposition: ExecutionDisposition::Completed,
        }
    );
}

#[test]
fn failure_receipt_keeps_used_work_and_typed_operands() {
    let allowance = ScheduleAllowance {
        starts: 2,
        units: 8,
    };
    let used = ScheduleUsed {
        starts: 1,
        units: 8,
    };
    let failure = SchedulePhaseFailure::NoAlternative {
        employee: 3,
        day: 6,
    };
    let receipt =
        PhaseWork::<SelectionPhase, SelectionSlot>::decode_failed(allowance, used, failure.clone());

    assert_eq!(
        receipt.outcome(),
        &PhaseWorkOutcome::Executed {
            used,
            disposition: ExecutionDisposition::Failed(failure),
        }
    );
}

#[test]
fn engine_origin_schedule_evidence_keeps_structural_strength_explicit() {
    let problem = ScheduleProblem::new(tiny_instance());
    let mut initial_rng = DeterministicRng::new(17);
    let initial = problem.random_assignment(&mut initial_rng);
    let report = Engine::builder()
        .started(RunSequence::new().start_run(()))
        .problem(problem)
        .proposer(ScheduleProposer)
        .observers(Observers::new(NoPolicy, ScheduleEvidenceRecorder::new()))
        .initial(initial)
        .budget(IterationBudget::iterations(
            std::num::NonZeroU64::new(3).expect("nonzero"),
        ))
        .phase_work_budget(phase_work_budget(&ScheduleProblem::new(tiny_instance()), 3))
        .rng(DeterministicRng::new(19))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    let evidence = report
        .into_recorder()
        .finish()
        .expect("engine-origin evidence is complete");

    let analysis = analyze_run(&evidence).expect("ordinary evidence structure is valid");
    assert_eq!(
        analysis.work_integrity(),
        WorkIntegrity::StructurallyPresent
    );
    assert!(!analysis.phases().available);
    assert!(matches!(
        analysis.work().remaining(),
        RemainingSnapshots::Unavailable
    ));
    assert!(analysis.counts().transactions > 0);
    assert!(matches!(
        evidence.start().phase_work,
        constraint_solver_lns_evidence::LifecyclePhaseEvidence::Start(_)
    ));
    assert!(matches!(
        evidence.terminal().phase_work,
        constraint_solver_lns_evidence::LifecyclePhaseEvidence::Terminal(_)
    ));
    let constraint_solver_lns_evidence::LifecyclePhaseEvidence::Start(start) =
        &evidence.start().phase_work
    else {
        panic!("engine-origin evidence starts with named phase allowances");
    };
    let constraint_solver_lns_evidence::LifecyclePhaseEvidence::Terminal(terminal) =
        &evidence.terminal().phase_work
    else {
        panic!("engine-origin evidence ends with named remaining allowances");
    };
    assert_eq!(start.phase_budget.selection.starts, 3);
    assert_eq!(start.phase_budget.evaluation.starts, 3);
    assert_eq!(start.phase_budget.validation.starts, 3);
    assert_eq!(terminal.phase_budget, start.phase_budget);
    assert!(terminal.phase_remaining.selection.starts <= start.phase_budget.selection.starts);
    assert!(
        terminal.phase_remaining.evaluation.constraint_tests
            <= start.phase_budget.evaluation.constraint_tests
    );
}
