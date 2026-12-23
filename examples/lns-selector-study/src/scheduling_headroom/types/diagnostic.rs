// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structurally valid study-validation diagnostics.

#![expect(
    clippy::empty_enums,
    reason = "Serde generates an empty helper for internally tagged deserialization"
)]

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{GroupKey, SetId, TrialKey};

/// One closed validation fact whose variant owns every required operand.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "issue", rename_all = "kebab-case", deny_unknown_fields)]
#[expect(
    clippy::empty_enum_variants_with_brackets,
    reason = "struct variants make serde reject meaningless diagnostic operands"
)]
pub enum ValidationDiagnostic {
    /// Two rows claim the same complete key.
    DuplicateRowKey {
        /// Complete identity shared by duplicate rows.
        key: TrialKey,
    },
    /// A row names no frozen group.
    UnknownGroup {
        /// Complete identity naming the absent group.
        key: TrialKey,
    },
    /// A row names the wrong isolated root.
    WrongRoot {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// A row disagrees with the group's destroy size.
    WrongExactK {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// Membership is incomplete, duplicated, unordered, or outside the domain.
    NonCanonicalMembership {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// A row uses a stream outside its declared split.
    WrongStreamPool {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// Retained RNG evidence disagrees with the stream declaration.
    MutatedStreamEvidence {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// Engine, checker, replay, isolation, or repair evidence disagrees.
    InvalidRepairEvidence {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// A checked objective exceeds its declared upper bound.
    ObjectiveAboveBound {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// A selection row has no selection rank.
    MissingSelectionRank {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// A confirmation row contains selection-only information.
    LeakedSelectionRank {
        /// Complete identity of the affected row.
        key: TrialKey,
    },
    /// The retained bundle has the wrong number of rows.
    WrongRowCount {
        /// Required complete row count.
        expected: usize,
        /// Retained row count.
        actual: usize,
    },
    /// Complete row keys are not unique.
    NonUniqueRowKeys {},
    /// At least one frozen group is absent.
    IncompleteGroupCoverage {},
    /// A group has the wrong number of candidate sets.
    WrongSetCount {
        /// Affected group.
        group: GroupKey,
        /// Required set count.
        expected: usize,
        /// Retained distinct set count.
        actual: usize,
    },
    /// Two set identities name the same membership.
    ReusedMembership {
        /// Affected group.
        group: GroupKey,
    },
    /// A set has incomplete selection or confirmation coverage.
    IncompleteSplitCoverage {
        /// Affected group.
        group: GroupKey,
        /// Affected set.
        set: SetId,
    },
    /// One set changes role across rows.
    ChangedSetRole {
        /// Affected group.
        group: GroupKey,
        /// Affected set.
        set: SetId,
    },
    /// One set changes membership across rows.
    ChangedMembership {
        /// Affected group.
        group: GroupKey,
        /// Affected set.
        set: SetId,
    },
    /// One set changes rank across selection rows.
    ChangedSelectionRank {
        /// Affected group.
        group: GroupKey,
        /// Affected set.
        set: SetId,
    },
    /// A group has no selection-ranked set.
    MissingProposedSet {
        /// Affected group.
        group: GroupKey,
    },
    /// A group has no deterministic comparator.
    MissingComparator {
        /// Affected group.
        group: GroupKey,
    },
    /// A group has no confirmation menu.
    MissingConfirmationMenu {
        /// Affected group.
        group: GroupKey,
    },
}

impl fmt::Display for ValidationDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateRowKey { key } => row(f, "duplicate row key", key),
            Self::UnknownGroup { key } => row(f, "unknown training group", key),
            Self::WrongRoot { key } => row(f, "wrong isolated root", key),
            Self::WrongExactK { key } => row(f, "wrong exact-k", key),
            Self::NonCanonicalMembership { key } => row(f, "non-canonical exact-k membership", key),
            Self::WrongStreamPool { key } => row(f, "stream belongs to the wrong pool", key),
            Self::MutatedStreamEvidence { key } => {
                row(f, "mutated matched-stream RNG evidence", key)
            }
            Self::InvalidRepairEvidence { key } => row(
                f,
                "checker, replay, isolation, or repair evidence failed",
                key,
            ),
            Self::ObjectiveAboveBound { key } => {
                row(f, "objective exceeds the declared upper bound", key)
            }
            Self::MissingSelectionRank { key } => row(f, "selection rank is missing", key),
            Self::LeakedSelectionRank { key } => {
                row(f, "confirmation row leaked a selection rank", key)
            }
            Self::WrongRowCount { expected, actual } => {
                write!(
                    f,
                    "complete row count differs (expected {expected}, actual {actual})"
                )
            }
            Self::NonUniqueRowKeys {} => f.write_str("row keys are not unique"),
            Self::IncompleteGroupCoverage {} => {
                f.write_str("training group coverage is incomplete")
            }
            Self::WrongSetCount {
                group,
                expected,
                actual,
            } => write!(
                f,
                "group set count differs for group {} (expected {expected}, actual {actual})",
                group.group
            ),
            Self::ReusedMembership { group } => {
                group_only(f, "another set identity reuses the membership", group)
            }
            Self::IncompleteSplitCoverage { group, set } => group_set(
                f,
                "selection or confirmation coverage is incomplete",
                group,
                set,
            ),
            Self::ChangedSetRole { group, set } => {
                group_set(f, "set role changes across rows", group, set)
            }
            Self::ChangedMembership { group, set } => {
                group_set(f, "set membership changes across rows", group, set)
            }
            Self::ChangedSelectionRank { group, set } => {
                group_set(f, "selection rank changes across rows", group, set)
            }
            Self::MissingProposedSet { group } => group_only(f, "proposed set is missing", group),
            Self::MissingComparator { group } => {
                group_only(f, "deterministic comparator is missing", group)
            }
            Self::MissingConfirmationMenu { group } => {
                group_only(f, "confirmation menu is missing", group)
            }
        }
    }
}

fn row(formatter: &mut fmt::Formatter<'_>, message: &str, key: &TrialKey) -> fmt::Result {
    write!(
        formatter,
        "{message} for group {} set {}",
        key.group.group, key.set
    )
}

fn group_only(formatter: &mut fmt::Formatter<'_>, message: &str, group: &GroupKey) -> fmt::Result {
    write!(formatter, "{message} for group {}", group.group)
}

fn group_set(
    formatter: &mut fmt::Formatter<'_>,
    message: &str,
    group: &GroupKey,
    set: &SetId,
) -> fmt::Result {
    write!(formatter, "{message} for group {} set {set}", group.group)
}

#[cfg(test)]
mod tests {
    use super::ValidationDiagnostic;

    #[test]
    fn count_diagnostic_requires_both_operands() {
        let malformed = r#"{"issue":"wrong-row-count","expected":12}"#;
        serde_json::from_str::<ValidationDiagnostic>(malformed)
            .expect_err("missing actual count must be rejected");
    }

    #[test]
    fn set_diagnostic_requires_its_group() {
        let malformed = r#"{"issue":"changed-set-role","set":"candidate"}"#;
        serde_json::from_str::<ValidationDiagnostic>(malformed)
            .expect_err("set-scoped diagnostic must retain its group");
    }

    #[test]
    fn diagnostic_schema_rejects_unknown_fields_and_variants() {
        serde_json::from_str::<ValidationDiagnostic>(
            r#"{"issue":"non-unique-row-keys","unexpected":1}"#,
        )
        .expect_err("unknown operands must be rejected");
        serde_json::from_str::<ValidationDiagnostic>(r#"{"issue":"unknown"}"#)
            .expect_err("unknown diagnostic variants must be rejected");
    }
}
