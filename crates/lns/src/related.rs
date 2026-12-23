// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Optional static relationships between a problem's variables.
//!
//! Conflicts describe what is violated in one state. Static relationships
//! describe what the problem declared even when every constraint is satisfied.
//! Keeping the capabilities separate lets computed-conflict problems implement
//! the kernel without manufacturing a constraint list, while structure-aware
//! selectors can require the richer contract explicitly.

use crate::{Problem, VariableId};

/// A problem that can name which variables are statically related and how
/// tightly.
///
/// One relationship occurrence represents one constraint shared by the queried
/// variable and another variable. The same neighbour may therefore occur more
/// than once when the pair shares several constraints; those occurrences are
/// distinct structural contributions and may carry different arities.
pub trait RelatedVariables: Problem {
    /// Appends the variables sharing a constraint with `variable`, each paired
    /// with that constraint's full arity.
    ///
    /// The method never clears `out`. Output order is deterministic and part of
    /// the replay contract. Implementations append nothing for a variable
    /// outside their vocabulary. Unary constraints contribute no relationship
    /// because they have no other variable. Every appended occurrence carries
    /// a full arity of at least two.
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>);
}
