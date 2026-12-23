// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::cell::Cell;
use std::rc::Rc;

use constraint_solver_core::{
    CheckpointAuthority, DecisionRecordOrdinal, FiniteTreeDepth, PredecisionContinuationCommitment,
    PredecisionContinuationIdentity, PredecisionContinuationInput, SearchStateVisitId,
    SearchStateVisitIdentity, TreeRunDisposition, run_tree_until,
};

use super::{BinaryTree, manifest, reach_finalization_checkpoint, run_identity};

#[test]
fn continuation_binds_frontier_and_finalization_checkpoint_phases() {
    let adapter = BinaryTree {
        manifest: manifest(),
        bounded_calls: Rc::new(Cell::new(0)),
        finalization_overreport: Rc::new(Cell::new(None)),
    };
    let authority =
        CheckpointAuthority::new("continuation-phase-key/v1", [13; 32]).expect("authority");
    let run = run_identity(
        &adapter.manifest,
        FiniteTreeDepth::new(2),
        "continuation-phases",
    );
    let frontier = match run_tree_until(&adapter, &run, &authority, &Vec::new(), &(), 0) {
        TreeRunDisposition::Paused(checkpoint) => *checkpoint,
        other @ (TreeRunDisposition::Complete(_) | TreeRunDisposition::Failed(_)) => {
            panic!("zero work must pause, got {other:?}")
        }
    };
    assert_ne!(frontier.frontier(), []);
    let identity = PredecisionContinuationIdentity {
        run_id: "continuation-run".to_owned(),
        branch_id: "branch/root".to_owned(),
        parent_event_ordinal: None,
        current_visit: SearchStateVisitIdentity {
            run_id: "continuation-run".to_owned(),
            ordinal: SearchStateVisitId::RUN_START,
        },
    };
    let genesis = PredecisionContinuationCommitment::new(
        &frontier,
        b"",
        PredecisionContinuationInput {
            identity: identity.clone(),
            generation: 0,
            predecessor: None,
            next_observer_ordinal: 0,
            next_record_ordinal: DecisionRecordOrdinal(0),
        },
    )
    .expect("frontier commitment");
    let encoded = genesis.to_json().expect("commitment bytes");
    assert_eq!(
        PredecisionContinuationCommitment::from_json(&encoded, &frontier, b"")
            .expect("checked decode"),
        genesis
    );

    let finalization = reach_finalization_checkpoint(&adapter, &run, &authority);
    assert_eq!(finalization.frontier(), []);
    let successor = PredecisionContinuationCommitment::new(
        &finalization,
        b"",
        PredecisionContinuationInput {
            identity,
            generation: 1,
            predecessor: Some(genesis.digest().expect("digest")),
            next_observer_ordinal: 0,
            next_record_ordinal: DecisionRecordOrdinal(0),
        },
    )
    .expect("finalization commitment");
    assert_ne!(genesis.checkpoint_digest(), successor.checkpoint_digest());
}
