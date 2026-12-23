// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License,
// v. 2.0. If a copy of the MPL was not distributed with this file, You can
// obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed adapter lifecycle and failure-injection seams for the proof fixture.

/// Injection boundary for proving adapter lifecycle and fail-closed behavior.
pub trait DiagramOracleAdapterHooks {
    /// Called exactly once by the adapter constructor.
    fn adapter_constructed(&self) -> Result<(), String>;

    /// Called by every adapter callback after construction.
    fn adapter_callback(&self) -> Result<(), String>;

    /// Called before generating and certifying a fresh action domain.
    fn domain_generation(&self) -> Result<(), String> {
        Ok(())
    }

    /// Called before cloning or restoring branch-local state and context.
    fn clone_or_restore(&self) -> Result<(), String> {
        Ok(())
    }

    /// Called before applying one certified action to a branch.
    fn action_application(&self) -> Result<(), String> {
        Ok(())
    }

    /// Called before serializing authoritative adapter evidence.
    fn serialization(&self) -> Result<(), String> {
        Ok(())
    }

    /// Called before independently checking a generated or applied assignment.
    fn checker(&self) -> Result<(), String> {
        Ok(())
    }
}

pub(super) struct NoopDiagramOracleAdapterHooks;

impl DiagramOracleAdapterHooks for NoopDiagramOracleAdapterHooks {
    fn adapter_constructed(&self) -> Result<(), String> {
        Ok(())
    }

    fn adapter_callback(&self) -> Result<(), String> {
        Ok(())
    }
}
