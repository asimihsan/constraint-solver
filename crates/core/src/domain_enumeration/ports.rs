// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical rectangular faces and exact rational port positions.

#![expect(
    clippy::min_ident_chars,
    reason = "the public contract deliberately names the port count k"
)]
#![expect(
    clippy::integer_division,
    reason = "exact rational normalization uses integer arithmetic"
)]
#![expect(
    clippy::integer_division_remainder_used,
    reason = "Euclidean gcd requires exact remainder arithmetic"
)]
#![expect(
    clippy::big_endian_bytes,
    reason = "canonical bytes are explicitly fixed-width big-endian"
)]

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Boundary faces in the stable canonical order north, south, east, west.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum BoundaryFace {
    /// Top rectangular boundary.
    North,
    /// Bottom rectangular boundary.
    South,
    /// Right rectangular boundary.
    East,
    /// Left rectangular boundary.
    West,
}

/// A reduced non-negative exact rational value with fixed-width components.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ExactRational {
    /// Reduced numerator.
    pub numerator: u32,
    /// Positive reduced denominator.
    pub denominator: u32,
}

impl Ord for ExactRational {
    fn cmp(&self, other: &Self) -> Ordering {
        (u64::from(self.numerator) * u64::from(other.denominator))
            .cmp(&(u64::from(other.numerator) * u64::from(self.denominator)))
    }
}

impl PartialOrd for ExactRational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl ExactRational {
    /// Constructs and reduces a rational, rejecting a zero denominator.
    pub const fn new(numerator: u32, denominator: u32) -> Result<Self, FacePortError> {
        if denominator == 0 {
            return Err(FacePortError::ZeroDenominator);
        }
        let divisor = gcd(numerator, denominator);
        Ok(Self {
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        })
    }

    /// Returns a fixed-width big-endian canonical representation.
    #[must_use]
    pub const fn canonical_bytes(self) -> [u8; 8] {
        let numerator = self.numerator.to_be_bytes();
        let denominator = self.denominator.to_be_bytes();
        [
            numerator[0],
            numerator[1],
            numerator[2],
            numerator[3],
            denominator[0],
            denominator[1],
            denominator[2],
            denominator[3],
        ]
    }
}

/// One canonical port position, retaining ordinal and requested `k`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CanonicalPortPosition {
    /// Selected rectangular boundary face.
    pub face: BoundaryFace,
    /// Number of ports requested for this face.
    pub k: u32,
    /// One-based stable requested ordinal.
    pub ordinal: u32,
    /// Reduced exact position along the face.
    pub value: ExactRational,
}

/// Independent port counts for the four rectangular boundary faces.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct FacePortCounts {
    /// Number of north-face ports.
    pub north: u32,
    /// Number of south-face ports.
    pub south: u32,
    /// Number of east-face ports.
    pub east: u32,
    /// Number of west-face ports.
    pub west: u32,
}

impl FacePortCounts {
    /// Constructs independent counts in canonical north, south, east, west order.
    #[must_use]
    pub const fn new(north: u32, south: u32, east: u32, west: u32) -> Self {
        Self {
            north,
            south,
            east,
            west,
        }
    }

    /// Returns the requested count for one face.
    #[must_use]
    pub const fn count(self, face: BoundaryFace) -> u32 {
        match face {
            BoundaryFace::North => self.north,
            BoundaryFace::South => self.south,
            BoundaryFace::East => self.east,
            BoundaryFace::West => self.west,
        }
    }
}

/// Errors from checked exact face/port construction.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum FacePortError {
    /// A denominator was zero.
    #[error("rational denominator must be non-zero")]
    ZeroDenominator,
    /// `k + 1` overflowed fixed-width arithmetic.
    #[error("port count overflowed while computing k + 1")]
    PortCountOverflow,
    /// The requested ordinal is outside `1..=k`.
    #[error("port ordinal {ordinal} is invalid for k = {k}")]
    InvalidOrdinal {
        /// Requested one-based ordinal.
        ordinal: u32,
        /// Number of requested ports.
        k: u32,
    },
}

/// Returns canonical positions for every face in stable face/ordinal order.
pub fn canonical_port_positions_all_faces(
    k: u32,
) -> Result<Vec<CanonicalPortPosition>, FacePortError> {
    canonical_port_positions_by_face(FacePortCounts::new(k, k, k, k))
}

/// Returns positions for independent per-face counts in stable face/ordinal order.
pub fn canonical_port_positions_by_face(
    counts: FacePortCounts,
) -> Result<Vec<CanonicalPortPosition>, FacePortError> {
    let mut positions = Vec::new();
    for face in [
        BoundaryFace::North,
        BoundaryFace::South,
        BoundaryFace::East,
        BoundaryFace::West,
    ] {
        positions.extend(canonical_port_positions(face, counts.count(face))?);
    }
    Ok(positions)
}

/// Returns canonical positions on one selected face.
///
/// ```
/// use constraint_solver_core::{BoundaryFace, canonical_port_positions};
///
/// let ports = canonical_port_positions(BoundaryFace::North, 2)?;
/// assert_eq!((ports[0].ordinal, ports[0].value.numerator), (1, 1));
/// assert_eq!(ports[0].value.denominator, 3);
/// # Ok::<(), constraint_solver_core::FacePortError>(())
/// ```
pub fn canonical_port_positions(
    face: BoundaryFace,
    k: u32,
) -> Result<Vec<CanonicalPortPosition>, FacePortError> {
    k.checked_add(1).ok_or(FacePortError::PortCountOverflow)?;
    (1..=k)
        .map(|ordinal| canonical_port_position(face, k, ordinal))
        .collect()
}

/// Validates and constructs one ordinal without producing partial output.
pub fn canonical_port_position(
    face: BoundaryFace,
    k: u32,
    ordinal: u32,
) -> Result<CanonicalPortPosition, FacePortError> {
    if ordinal == 0 || ordinal > k {
        return Err(FacePortError::InvalidOrdinal { ordinal, k });
    }
    let denominator = k.checked_add(1).ok_or(FacePortError::PortCountOverflow)?;
    Ok(CanonicalPortPosition {
        face,
        k,
        ordinal,
        value: ExactRational::new(ordinal, denominator)?,
    })
}

const fn gcd(mut left: u32, mut right: u32) -> u32 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    if left == 0 { 1 } else { left }
}
