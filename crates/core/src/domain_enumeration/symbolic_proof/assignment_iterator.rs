// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Incremental mixed-radix symbolic assignment enumeration.

use crate::{AssignmentId, CpAssignment, check_cp_assignment};

use super::checker::SymbolicProofCheckError;
use super::{RawSymbolicAssignment, ValidatedSymbolicCpRequest};

/// Mixed-radix legal-assignment iterator. It owns only one assignment and the
/// current domain indices; the Cartesian product is never materialized.
pub(super) struct CanonicalLegalAssignments<'request> {
    request: &'request ValidatedSymbolicCpRequest,
    variable_indices: Vec<usize>,
    domains: Vec<Vec<i64>>,
    indices: Vec<usize>,
    started: bool,
    finished: bool,
    ordinal: u64,
}

impl<'request> CanonicalLegalAssignments<'request> {
    pub(super) fn new(
        request: &'request ValidatedSymbolicCpRequest,
    ) -> Result<Self, SymbolicProofCheckError> {
        let mut variable_indices = (0..request.model().variables.len()).collect::<Vec<_>>();
        variable_indices.sort_unstable_by(|left, right| {
            request.model().variables[*left]
                .id
                .cmp(&request.model().variables[*right].id)
        });
        let domains = variable_indices
            .iter()
            .map(|index| {
                let variable = &request.model().variables[*index];
                let mut values = variable.domain.clone();
                values.sort_unstable();
                values
            })
            .collect::<Vec<_>>();
        if domains.iter().any(Vec::is_empty) {
            return Err(SymbolicProofCheckError::InvalidAssignment);
        }
        let indices = vec![0; domains.len()];
        Ok(Self {
            request,
            variable_indices,
            domains,
            indices,
            started: false,
            finished: false,
            ordinal: 0,
        })
    }

    pub(super) fn next(
        &mut self,
    ) -> Result<Option<RawSymbolicAssignment>, SymbolicProofCheckError> {
        loop {
            if self.finished {
                return Ok(None);
            }
            if self.request.model().variables.is_empty() {
                self.finished = true;
            } else if self.started {
                let mut advanced = false;
                for index in (0..self.indices.len()).rev() {
                    let next = self.indices[index]
                        .checked_add(1)
                        .ok_or(SymbolicProofCheckError::ArithmeticOverflow)?;
                    if next < self.domains[index].len() {
                        self.indices[index] = next;
                        advanced = true;
                        break;
                    }
                    self.indices[index] = 0;
                }
                if !advanced {
                    self.finished = true;
                }
            } else {
                self.started = true;
            }
            if self.finished {
                return Ok(None);
            }
            let mut assignment = CpAssignment::default();
            for (domain_index, variable_index) in self.variable_indices.iter().enumerate() {
                let variable = &self.request.model().variables[*variable_index];
                assignment.insert(
                    variable.id.clone(),
                    self.domains[domain_index][self.indices[domain_index]],
                );
            }
            let assignment_id = AssignmentId::from(format!("symbolic:{}", self.ordinal));
            self.ordinal = self
                .ordinal
                .checked_add(1)
                .ok_or(SymbolicProofCheckError::ArithmeticOverflow)?;
            let report = check_cp_assignment(self.request.model(), &assignment, assignment_id);
            if report.valid {
                let score = report
                    .score
                    .ok_or(SymbolicProofCheckError::InvalidAssignment)?;
                return Ok(Some(RawSymbolicAssignment { assignment, score }));
            }
        }
    }
}
