// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Streaming LNS observability projection.

use serde::{Deserialize, Serialize};

use crate::LnsReport;

use super::{
    LnsArchiveObservabilityRecord, LnsCandidateObservabilityRecord,
    LnsIterationObservabilityRecord, LnsObservabilityOptions, LnsRunObservabilityRecord,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum LnsObservabilitySchema {
    #[serde(rename = "lns-observability-v2")]
    V1,
}

/// One versioned JSONL-ready LNS observability record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsObservabilityRecord {
    schema: LnsObservabilitySchema,
    row: LnsObservabilityRow,
}

impl LnsObservabilityRecord {
    /// Borrow the typed record payload.
    #[must_use]
    pub const fn row(&self) -> &LnsObservabilityRow {
        &self.row
    }
}

impl From<LnsObservabilityRow> for LnsObservabilityRecord {
    fn from(row: LnsObservabilityRow) -> Self {
        Self {
            schema: LnsObservabilitySchema::V1,
            row,
        }
    }
}

/// Typed payload of a solver observability record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsObservabilityRow {
    /// Aggregate row for the whole LNS run.
    RunSummary(Box<LnsRunObservabilityRecord>),
    /// Row for one LNS iteration.
    Iteration(Box<LnsIterationObservabilityRecord>),
    /// Row for one complete-state archive event.
    Archive(Box<LnsArchiveObservabilityRecord>),
    /// Row for one evaluated repair candidate.
    Candidate(Box<LnsCandidateObservabilityRecord>),
}

/// Streaming projection over an LNS report.
pub struct LnsObservabilityRows<'report> {
    report: &'report LnsReport,
    options: LnsObservabilityOptions,
    cursor: LnsRowCursor,
}

impl<'report> LnsObservabilityRows<'report> {
    /// Creates a streaming row projection for JSONL/log/tracing emitters.
    #[must_use]
    pub const fn new(report: &'report LnsReport, options: LnsObservabilityOptions) -> Self {
        Self {
            report,
            options,
            cursor: LnsRowCursor::Run,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LnsRowCursor {
    Run,
    Iteration {
        index: usize,
    },
    Candidate {
        iteration_index: usize,
        index: usize,
    },
    Archive {
        iteration_index: usize,
        index: usize,
    },
    Done,
}

impl Iterator for LnsObservabilityRows<'_> {
    type Item = LnsObservabilityRecord;

    fn next(&mut self) -> Option<Self::Item> {
        match self.cursor {
            LnsRowCursor::Run => {
                self.cursor = LnsRowCursor::Iteration { index: 0 };
                Some(
                    LnsObservabilityRow::RunSummary(Box::new(
                        LnsRunObservabilityRecord::from_report(self.report, &self.options),
                    ))
                    .into(),
                )
            }
            LnsRowCursor::Iteration { index } => self.next_iteration(index),
            LnsRowCursor::Candidate {
                iteration_index,
                index,
            } => self.next_candidate(iteration_index, index),
            LnsRowCursor::Archive {
                iteration_index,
                index,
            } => self.next_archive(iteration_index, index),
            LnsRowCursor::Done => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.remaining_rows();
        (remaining, Some(remaining))
    }
}

impl LnsObservabilityRows<'_> {
    /// Counts the rows the cursor has yet to yield; every row count is known
    /// from the report, so `size_hint` can be exact.
    fn remaining_rows(&self) -> usize {
        match self.cursor {
            LnsRowCursor::Run => 1_usize.saturating_add(self.rows_from_iteration(0)),
            LnsRowCursor::Iteration { index } => self.rows_from_iteration(index),
            LnsRowCursor::Archive {
                iteration_index,
                index,
            } => self
                .report
                .iterations
                .get(iteration_index)
                .map_or(0, |iteration| {
                    iteration
                        .archive_events
                        .len()
                        .saturating_sub(index)
                        .saturating_add(iteration.candidate_evaluations.len())
                })
                .saturating_add(self.rows_from_iteration(iteration_index.saturating_add(1))),
            LnsRowCursor::Candidate {
                iteration_index,
                index,
            } => self
                .report
                .iterations
                .get(iteration_index)
                .map_or(0, |iteration| {
                    iteration.candidate_evaluations.len().saturating_sub(index)
                })
                .saturating_add(self.rows_from_iteration(iteration_index.saturating_add(1))),
            LnsRowCursor::Done => 0,
        }
    }

    /// Counts one iteration row plus its archive and candidate rows for every
    /// iteration at or after `index`.
    fn rows_from_iteration(&self, index: usize) -> usize {
        self.report
            .iterations
            .get(index..)
            .unwrap_or_default()
            .iter()
            .fold(0_usize, |total, iteration| {
                total
                    .saturating_add(1)
                    .saturating_add(iteration.archive_events.len())
                    .saturating_add(iteration.candidate_evaluations.len())
            })
    }

    fn next_iteration(&mut self, index: usize) -> Option<LnsObservabilityRecord> {
        let Some(iteration) = self.report.iterations.get(index) else {
            self.cursor = LnsRowCursor::Done;
            return None;
        };
        self.cursor = if iteration.archive_events.is_empty() {
            self.next_iteration_cursor(index)
        } else {
            LnsRowCursor::Archive {
                iteration_index: index,
                index: 0,
            }
        };
        Some(
            LnsObservabilityRow::Iteration(Box::new(
                LnsIterationObservabilityRecord::from_iteration(
                    self.report,
                    iteration,
                    &self.options,
                ),
            ))
            .into(),
        )
    }

    fn next_archive(
        &mut self,
        iteration_index: usize,
        index: usize,
    ) -> Option<LnsObservabilityRecord> {
        let Some(iteration) = self.report.iterations.get(iteration_index) else {
            self.cursor = LnsRowCursor::Done;
            return None;
        };
        let Some(event) = iteration.archive_events.get(index) else {
            self.cursor = self.next_iteration_cursor(iteration_index);
            return self.next();
        };
        self.cursor = LnsRowCursor::Archive {
            iteration_index,
            index: index.saturating_add(1),
        };
        Some(
            LnsObservabilityRow::Archive(Box::new(LnsArchiveObservabilityRecord::from_event(
                self.report,
                iteration,
                event,
                &self.options,
            )))
            .into(),
        )
    }

    fn next_iteration_cursor(&self, index: usize) -> LnsRowCursor {
        let Some(iteration) = self.report.iterations.get(index) else {
            return LnsRowCursor::Done;
        };
        if iteration.candidate_evaluations.is_empty() {
            LnsRowCursor::Iteration {
                index: index.saturating_add(1),
            }
        } else {
            LnsRowCursor::Candidate {
                iteration_index: index,
                index: 0,
            }
        }
    }

    fn next_candidate(
        &mut self,
        iteration_index: usize,
        index: usize,
    ) -> Option<LnsObservabilityRecord> {
        let Some(iteration) = self.report.iterations.get(iteration_index) else {
            self.cursor = LnsRowCursor::Done;
            return None;
        };
        let Some(candidate) = iteration.candidate_evaluations.get(index) else {
            self.cursor = LnsRowCursor::Iteration {
                index: iteration_index.saturating_add(1),
            };
            return self.next();
        };
        self.cursor = LnsRowCursor::Candidate {
            iteration_index,
            index: index.saturating_add(1),
        };
        Some(
            LnsObservabilityRow::Candidate(Box::new(
                LnsCandidateObservabilityRecord::from_candidate(
                    self.report,
                    iteration,
                    candidate,
                    &self.options,
                ),
            ))
            .into(),
        )
    }
}
