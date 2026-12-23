// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic, streaming traversal of finite assignment domains.

use std::ops::ControlFlow;

mod carry;
pub mod dag;
pub mod lexicographic;

/// Why assignment traversal ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisitOutcome<B> {
    /// No tuple remains to visit.
    Exhausted,
    /// The visitor requested early termination.
    Stopped(B),
    /// The limit was reached with at least one tuple left to visit.
    Cutoff,
}

/// The outcome and number of tuples delivered to a successful visitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VisitReport<B> {
    /// Number of visitor calls, including a call that stopped traversal.
    /// Skipped tuples do not count. The count saturates at `u64::MAX`.
    pub visited: u64,
    /// Why traversal ended.
    pub outcome: VisitOutcome<B>,
}

/// How to proceed after visiting a complete assignment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisitDecision<B> {
    /// Visit the next assignment in ordinal order.
    Continue,
    /// Stop and return this value.
    Stop(B),
    /// Discard subsequent assignments that share this many leading ordinals.
    SkipPrefix(usize),
}

/// Why a pruning traversal failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrunedVisitError<E> {
    /// The callback returned an error.
    Visitor(E),
    /// The callback requested a prefix longer than the tuple.
    InvalidPrefix {
        /// Requested prefix length.
        len: usize,
        /// Number of axes.
        arity: usize,
    },
}

/// Visit the Cartesian product of ordered ordinal axes, with the rightmost axis varying fastest.
///
/// A tuple contains an ordinal less than its axis size at each position. An
/// empty axis yields no tuples. Zero axes yield one empty tuple. The visitor
/// borrows a single reusable tuple buffer. The limit counts complete tuples,
/// and a limit equal to the product size still allows exhaustion.
///
/// The visitor also receives the first axis changed since the preceding tuple.
/// Earlier axes are unchanged. The first tuple uses axis zero, including when
/// the tuple is empty.
///
/// # Errors
///
/// Returns a visitor error immediately.
pub fn visit_assignments<B, E>(
    axis_sizes: &[usize],
    limit: Option<u64>,
    mut visit: impl FnMut(&[usize], usize) -> Result<ControlFlow<B>, E>,
) -> Result<VisitReport<B>, E> {
    walk(axis_sizes, limit, |tuple, changed| {
        visit(tuple, changed).map(|decision| match decision {
            ControlFlow::Continue(()) => Advance::Prefix(axis_sizes.len()),
            ControlFlow::Break(value) => Advance::Stop(value),
        })
    })
}

/// Visit assignments in the same order as [`visit_assignments`], allowing
/// the visitor to skip the rest of the current prefix.
///
/// A zero-length prefix skips all remaining tuples. A prefix equal to the
/// arity behaves like [`VisitDecision::Continue`]. The callback still counts
/// toward the limit. Exhaustion takes precedence if its decision leaves no
/// further tuple, even at the exact limit.
///
/// # Errors
/// Returns a callback error or an invalid prefix length immediately.
pub fn visit_assignments_with_pruning<B, E>(
    axis_sizes: &[usize],
    limit: Option<u64>,
    mut visit: impl FnMut(&[usize], usize) -> Result<VisitDecision<B>, E>,
) -> Result<VisitReport<B>, PrunedVisitError<E>> {
    let arity = axis_sizes.len();
    walk(axis_sizes, limit, |tuple, changed| {
        match visit(tuple, changed).map_err(PrunedVisitError::Visitor)? {
            VisitDecision::Continue => Ok(Advance::Prefix(arity)),
            VisitDecision::Stop(value) => Ok(Advance::Stop(value)),
            VisitDecision::SkipPrefix(len) if len <= arity => Ok(Advance::Prefix(len)),
            VisitDecision::SkipPrefix(len) => Err(PrunedVisitError::InvalidPrefix { len, arity }),
        }
    })
}

enum Advance<B> {
    Prefix(usize),
    Stop(B),
}

fn walk<B, E>(
    axis_sizes: &[usize],
    limit: Option<u64>,
    mut visit: impl FnMut(&[usize], usize) -> Result<Advance<B>, E>,
) -> Result<VisitReport<B>, E> {
    let mut visited = 0_u64;
    if axis_sizes.contains(&0) {
        return Ok(VisitReport {
            visited,
            outcome: VisitOutcome::Exhausted,
        });
    }

    let mut ordinals = vec![0; axis_sizes.len()];
    let mut first_changed = 0;
    let outcome = loop {
        if limit == Some(visited) {
            break VisitOutcome::Cutoff;
        }

        visited = visited.saturating_add(1);
        let prefix = match visit(&ordinals, first_changed)? {
            Advance::Stop(result) => break VisitOutcome::Stopped(result),
            Advance::Prefix(0) => break VisitOutcome::Exhausted,
            Advance::Prefix(prefix) => prefix,
        };
        let Some(axis) = advance(&mut ordinals, axis_sizes, prefix) else {
            break VisitOutcome::Exhausted;
        };
        first_changed = axis;
    };
    Ok(VisitReport { visited, outcome })
}

#[inline]
fn advance(ordinals: &mut [usize], axis_sizes: &[usize], prefix: usize) -> Option<usize> {
    macro_rules! rust_expression {
        ($expression:expr) => {
            $expression
        };
    }
    carry::carry!(rust_expression, ordinals, axis_sizes, prefix, axis)
}
