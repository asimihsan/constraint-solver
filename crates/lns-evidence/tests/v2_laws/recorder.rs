// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn recorder_retains_one_owned_stream_and_rejects_missing_terminal() {
    let record = evidence();
    let mut recorder = EventRecorder::new();
    recorder.record(EngineEvent::Start(record.start().clone()));
    for transaction in record.transactions().iter().cloned() {
        recorder.record(EngineEvent::Transaction(transaction));
    }
    recorder.record(EngineEvent::Terminal(TerminalEventEvidence {
        cause: record.terminal().cause.clone(),
        iterations: record.terminal().iterations,
        budget_remaining: record.terminal().budget_remaining,
        rng: record.terminal().rng.clone(),
        phase_work: record.terminal().phase_work.clone(),
    }));
    assert_eq!(recorder.finish().expect("valid stream"), record);

    let mut missing_terminal: Recorder = EventRecorder::new();
    missing_terminal.record(EngineEvent::Start(record.start().clone()));
    assert!(matches!(
        missing_terminal.finish(),
        Err(constraint_solver_lns_evidence::RecorderError::MissingTerminal)
    ));

    let mut transaction_before_start: Recorder = EventRecorder::new();
    transaction_before_start.record(EngineEvent::Transaction(record.transactions()[0].clone()));
    assert!(matches!(
        transaction_before_start.finish(),
        Err(constraint_solver_lns_evidence::RecorderError::TransactionBeforeStart)
    ));

    let mut duplicate_terminal: Recorder = EventRecorder::new();
    duplicate_terminal.record(EngineEvent::Start(record.start().clone()));
    duplicate_terminal.record(EngineEvent::Terminal(TerminalEventEvidence {
        cause: record.terminal().cause.clone(),
        iterations: record.terminal().iterations,
        budget_remaining: record.terminal().budget_remaining,
        rng: record.terminal().rng.clone(),
        phase_work: record.terminal().phase_work.clone(),
    }));
    duplicate_terminal.record(EngineEvent::Terminal(TerminalEventEvidence {
        cause: record.terminal().cause.clone(),
        iterations: 2,
        budget_remaining: 8,
        rng: record.terminal().rng.clone(),
        phase_work: record.terminal().phase_work.clone(),
    }));
    assert!(matches!(
        duplicate_terminal.finish(),
        Err(constraint_solver_lns_evidence::RecorderError::DuplicateTerminal)
    ));
}
