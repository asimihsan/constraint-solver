// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact proposal-owned objective projection for ablation records.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION, LnsAblationMode, LnsAblationRunRecord,
    LnsAblationRunStatus,
};

/// One source-exact objective delta uniquely keyed within an ablation run.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct LnsAblationOwnedObjectiveDeltaRow {
    /// Caller-owned source decision-run identity.
    pub run_id: String,
    /// Exact evaluated proposal occurrence.
    pub proposal: crate::LnsProposalDecisionIdentity,
    /// Objective component observed once for this proposal.
    pub component_id: crate::ObjectiveComponentId,
    /// Candidate minus current normalized value.
    pub delta: i64,
    /// Complete canonical set of matching owner identities.
    pub matched_owners: Vec<crate::ObjectiveOwnerKey>,
}

/// Typed schema or source-join failure for ablation objective rows.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum LnsAblationObjectiveProjectionError {
    /// Ablation record schema is stale or unsupported.
    #[error("unsupported LNS ablation schema version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the record.
        actual: u32,
    },
    /// Source decision evidence is invalid.
    #[error("invalid source decision stream: {source}")]
    InvalidDecisionStream {
        /// Canonical decision-stream validation failure.
        source: Box<crate::LnsDecisionStreamError>,
    },
    /// Rows are not strictly sorted and unique by run, proposal, and component.
    #[error("ablation owned-objective rows are not canonical and unique")]
    NonCanonicalRows,
    /// A non-LNS, unsupported, or not-applicable row contains objective deltas.
    #[error("ablation mode or status cannot carry proposal objective deltas")]
    DeltasNotApplicable,
    /// A row names another decision run or a proposal absent from the source.
    #[error("ablation objective row has an invalid run or proposal join")]
    InvalidSourceJoin,
    /// Rows differ from the exact source decision-stream projection.
    #[error("ablation objective rows differ from the source decision stream")]
    ProjectionMismatch,
}

pub(super) fn project(
    record: &LnsAblationRunRecord,
    stream: &crate::LnsDecisionStream,
) -> Result<Vec<LnsAblationOwnedObjectiveDeltaRow>, LnsAblationObjectiveProjectionError> {
    preflight(record, stream)?;
    if !applies(record) {
        return Ok(Vec::new());
    }
    let mut rows = stream
        .proposal_decisions()
        .flat_map(|proposal| {
            proposal.owned_objective_deltas().iter().map(|delta| {
                LnsAblationOwnedObjectiveDeltaRow {
                    run_id: stream.run_id.clone(),
                    proposal: proposal.identity.clone(),
                    component_id: delta.component_id.clone(),
                    delta: delta.delta,
                    matched_owners: delta.matched_owners.clone(),
                }
            })
        })
        .collect::<Vec<_>>();
    rows.sort();
    Ok(rows)
}

pub(super) fn validate(
    record: &LnsAblationRunRecord,
    stream: Option<&crate::LnsDecisionStream>,
) -> Result<(), LnsAblationObjectiveProjectionError> {
    validate_version(record)?;
    if !applies(record) {
        return if record.owned_objective_deltas.is_empty() {
            Ok(())
        } else {
            Err(LnsAblationObjectiveProjectionError::DeltasNotApplicable)
        };
    }
    if record
        .owned_objective_deltas
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if row_key(left) >= row_key(right)))
    {
        return Err(LnsAblationObjectiveProjectionError::NonCanonicalRows);
    }
    let Some(source_stream) = stream else {
        return if record.owned_objective_deltas.is_empty() {
            Ok(())
        } else {
            Err(LnsAblationObjectiveProjectionError::InvalidSourceJoin)
        };
    };
    preflight(record, source_stream)?;
    if record.owned_objective_deltas.iter().any(|row| {
        row.run_id != source_stream.run_id
            || !source_stream
                .proposal_decisions()
                .any(|proposal| proposal.identity == row.proposal)
    }) {
        return Err(LnsAblationObjectiveProjectionError::InvalidSourceJoin);
    }
    if record.owned_objective_deltas != project(record, source_stream)? {
        return Err(LnsAblationObjectiveProjectionError::ProjectionMismatch);
    }
    Ok(())
}

fn row_key(
    row: &LnsAblationOwnedObjectiveDeltaRow,
) -> (
    &str,
    &crate::LnsProposalDecisionIdentity,
    &crate::ObjectiveComponentId,
) {
    (&row.run_id, &row.proposal, &row.component_id)
}

fn preflight(
    record: &LnsAblationRunRecord,
    stream: &crate::LnsDecisionStream,
) -> Result<(), LnsAblationObjectiveProjectionError> {
    validate_version(record)?;
    stream.validate().map_err(
        |source| LnsAblationObjectiveProjectionError::InvalidDecisionStream {
            source: Box::new(source),
        },
    )
}

const fn validate_version(
    record: &LnsAblationRunRecord,
) -> Result<(), LnsAblationObjectiveProjectionError> {
    if record.schema_version == LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION {
        Ok(())
    } else {
        Err(LnsAblationObjectiveProjectionError::UnsupportedVersion {
            expected: LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
            actual: record.schema_version,
        })
    }
}

const fn applies(record: &LnsAblationRunRecord) -> bool {
    matches!(record.status, LnsAblationRunStatus::Completed)
        && matches!(record.mode, LnsAblationMode::CpLns { .. })
}
