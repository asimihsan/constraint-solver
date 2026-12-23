// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{LnsConfigPath, LnsConfigPathSegment as Segment};
use crate::{LnsEvidenceKind, MultiLevelAcceptancePolicyConfig};

pub(super) const ACCEPTANCE_PATH: [&str; 2] = ["trajectory", "acceptance"];
pub(super) const ACCEPTANCE_VARIANTS: [&str; 3] = ["Greedy", "NotWorse", "Late"];
pub(super) const EVIDENCE_KIND_PATH: [&str; 2] = ["evidence", "kind"];
pub(super) const EVIDENCE_KIND_VARIANTS: [&str; 2] = ["SyntheticFixture", "RealRuntime"];

pub(super) fn field_path(names: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(names.iter().map(|name| Segment::field(*name)))
}

pub(super) fn variant_path(owner: &[&str], variant: &str, payload: &[&str]) -> LnsConfigPath {
    let mut segments = field_path(owner).segments().to_vec();
    segments.push(Segment::variant(variant));
    segments.extend(payload.iter().map(|name| Segment::field(*name)));
    LnsConfigPath::new(segments)
}

pub(super) const fn acceptance_label(value: &MultiLevelAcceptancePolicyConfig) -> &'static str {
    match value {
        MultiLevelAcceptancePolicyConfig::Greedy => ACCEPTANCE_VARIANTS[0],
        MultiLevelAcceptancePolicyConfig::NotWorse => ACCEPTANCE_VARIANTS[1],
        MultiLevelAcceptancePolicyConfig::Late { .. } => ACCEPTANCE_VARIANTS[2],
    }
}

pub(super) const fn evidence_kind_label(value: LnsEvidenceKind) -> &'static str {
    match value {
        LnsEvidenceKind::SyntheticFixture => EVIDENCE_KIND_VARIANTS[0],
        LnsEvidenceKind::RealRuntime => EVIDENCE_KIND_VARIANTS[1],
    }
}
