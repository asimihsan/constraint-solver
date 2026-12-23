// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checked input artifacts for the candidate-selection benchmark runner.
//!
//! The artifact's SHA-256 checks canonical fixture bytes. The typed model and
//! independent checker govern encoded feasibility; domain realization is separate.

use constraint_solver_core::{
    CandidateSelectionProblem, CandidateSelectionValidationError, ValidatedCandidateModel,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

const SCHEMA_VERSION: u16 = 1;

/// Origin receipt for a candidate-selection input artifact.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplayProvenance {
    /// The named generator and fixture reproduce the normalized model.
    SyntheticGenerated {
        /// Repository-relative generator identity.
        generator: String,
        /// Generator input or named fixture.
        fixture: String,
    },
    /// The named capture identifies an already scoped and lowered solver model.
    NormalizedCapture {
        /// Full Git revision of the producer.
        source_revision: String,
        /// Stable identifier within the capture.
        capture_id: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplayEnvelope {
    schema_version: u16,
    provenance: ReplayProvenance,
    problem_sha256: String,
    problem: CandidateSelectionProblem,
}

/// A decoded, structurally validated replay model.
#[derive(Debug)]
pub struct CandidateSelectionReplay {
    model: ValidatedCandidateModel,
    provenance: ReplayProvenance,
}

impl CandidateSelectionReplay {
    /// Parses the complete artifact and validates its model, provenance and checksum.
    pub fn from_json(bytes: &[u8]) -> Result<Self, ReplayError> {
        if bytes
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            != Some(b'{')
        {
            return Err(ReplayError::EnvelopeObject);
        }
        let mut json = serde_json::Deserializer::from_slice(bytes);
        let mut unknown_field = None;
        let envelope: ReplayEnvelope = serde_ignored::deserialize(&mut json, |path| {
            if unknown_field.is_none() {
                unknown_field = Some(path.to_string());
            }
        })?;
        json.end()?;
        if let Some(path) = unknown_field {
            return Err(ReplayError::UnknownField { path });
        }
        if envelope.schema_version != SCHEMA_VERSION {
            return Err(ReplayError::SchemaVersion {
                observed: envelope.schema_version,
            });
        }
        let replay = Self::new(envelope.problem, envelope.provenance)?;
        let actual = problem_sha256(replay.model.problem())?;
        if actual != envelope.problem_sha256 {
            return Err(ReplayError::ProblemChecksum {
                declared: envelope.problem_sha256,
                actual,
            });
        }
        Ok(replay)
    }

    /// Validates and normalizes a captured or generated candidate-selection model.
    pub fn new(
        mut problem: CandidateSelectionProblem,
        provenance: ReplayProvenance,
    ) -> Result<Self, ReplayError> {
        validate_provenance(&provenance)?;
        normalize_problem(&mut problem);
        let model = ValidatedCandidateModel::new(&problem)?;
        Ok(Self { model, provenance })
    }

    /// Encodes this fixture with a checksum over its canonical problem JSON.
    pub fn to_json(&self) -> Result<Vec<u8>, ReplayError> {
        let problem = self.model.problem();
        Ok(serde_json::to_vec_pretty(&ReplayEnvelope {
            schema_version: SCHEMA_VERSION,
            provenance: self.provenance.clone(),
            problem_sha256: problem_sha256(problem)?,
            problem: problem.clone(),
        })?)
    }

    /// Views the validated model before it is transferred to the solver.
    #[must_use]
    pub const fn model(&self) -> &ValidatedCandidateModel {
        &self.model
    }

    /// Views the artifact's validated origin receipt.
    #[must_use]
    pub const fn provenance(&self) -> &ReplayProvenance {
        &self.provenance
    }

    /// Gives the backend the same validated model that was admitted at parsing.
    #[must_use]
    pub fn into_model(self) -> ValidatedCandidateModel {
        self.model
    }
}

/// Typed failure reading or constructing a replay model.
#[derive(Debug, Error)]
pub enum ReplayError {
    /// An envelope must name its members as a JSON object.
    #[error("candidate replay must be a JSON object")]
    EnvelopeObject,
    /// The envelope or typed problem is invalid JSON.
    #[error("invalid candidate replay JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A nested model field would otherwise be ignored by general model serde.
    #[error("unknown candidate replay field at {path}")]
    UnknownField {
        /// JSON field path.
        path: String,
    },
    /// This loader cannot validate the given schema.
    #[error("candidate replay schema version {observed} is unsupported; expected {SCHEMA_VERSION}")]
    SchemaVersion {
        /// Declared schema version.
        observed: u16,
    },
    /// A required provenance field lacked a value.
    #[error("candidate replay provenance field {field} is blank")]
    BlankProvenance {
        /// Missing source or generator operand.
        field: &'static str,
    },
    /// A captured replay requires the producer's full lowercase hexadecimal revision.
    #[error("invalid candidate replay capture revision {revision:?}")]
    CaptureRevision {
        /// Submitted source revision.
        revision: String,
    },
    /// A model changed since the declared artifact checksum was generated.
    #[error("candidate replay problem checksum mismatch: declared {declared}, calculated {actual}")]
    ProblemChecksum {
        /// Checksum in the artifact.
        declared: String,
        /// SHA-256 of the canonically encoded checked problem.
        actual: String,
    },
    /// The input violates the candidate model's reference, identity or objective contract.
    #[error(transparent)]
    Model(#[from] CandidateSelectionValidationError),
}

fn validate_provenance(provenance: &ReplayProvenance) -> Result<(), ReplayError> {
    let fields = match provenance {
        ReplayProvenance::SyntheticGenerated { generator, fixture } => {
            [("generator", generator), ("fixture", fixture)]
        }
        ReplayProvenance::NormalizedCapture {
            source_revision,
            capture_id,
        } => {
            if !matches!(source_revision.len(), 40 | 64)
                || !source_revision
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            {
                return Err(ReplayError::CaptureRevision {
                    revision: source_revision.clone(),
                });
            }
            [
                ("source_revision", source_revision),
                ("capture_id", capture_id),
            ]
        }
    };
    for (field, value) in fields {
        if value.trim().is_empty() {
            return Err(ReplayError::BlankProvenance { field });
        }
    }
    Ok(())
}

fn normalize_problem(problem: &mut CandidateSelectionProblem) {
    for item in &mut problem.items {
        item.candidates.sort_unstable();
    }
    problem.items.sort_unstable();
    for conflict in &mut problem.conflicts {
        if conflict.right < conflict.left {
            std::mem::swap(&mut conflict.left, &mut conflict.right);
        }
    }
    problem.conflicts.sort_unstable();
    for cost in &mut problem.costs {
        cost.sources.sort_unstable();
    }
    problem.costs.sort_unstable();
    for cost in &mut problem.tuple_costs {
        cost.candidates.sort_unstable();
        cost.sources.sort_unstable();
    }
    problem.tuple_costs.sort_unstable();
}

fn problem_sha256(problem: &CandidateSelectionProblem) -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_value(problem)?;
    json.sort_all_objects();
    let bytes = serde_json::to_vec(&json)?;
    let hexadecimal = Sha256::digest(bytes).into_iter().flat_map(|byte| {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        [
            DIGITS[usize::from(byte >> 4_u8)],
            DIGITS[usize::from(byte & 0x0f)],
        ]
        .map(char::from)
    });
    Ok(hexadecimal.collect())
}

#[cfg(test)]
#[path = "candidate_replay/tests.rs"]
mod tests;
