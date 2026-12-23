// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Deserializer};

use super::{
    PredecisionRunStartAuthority, PredecisionSearchConfigurationDomain, PredecisionStateRef,
};

#[derive(Deserialize)]
struct Wire {
    state: PredecisionStateRef,
    configurations: PredecisionSearchConfigurationDomain,
}

impl<'de> Deserialize<'de> for PredecisionRunStartAuthority {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = Wire::deserialize(deserializer)?;
        let authority = Self {
            state: wire.state,
            configurations: wire.configurations,
        };
        authority.validate().map_err(serde::de::Error::custom)?;
        Ok(authority)
    }
}
