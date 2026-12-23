// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::{
    EntityId, EvaluationStatus, FeatureKey, MoveKey, MultiLevelScore, RepeatStateReport,
    ScoreSchema, StateFingerprint, TabuKey, TabuReport, ViolationKey,
};

use super::{LnsMemoryReport, LnsMemoryReportField, LnsMemoryValidationContext};

fn score(value: i64) -> crate::EvaluatedScore {
    let schema = ScoreSchema::new("memory", 1, ["cost"]).expect("schema");
    MultiLevelScore::from_values(schema, [value])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible)
}

fn context<'fixture>(
    pre: &'fixture StateFingerprint,
    post: &'fixture StateFingerprint,
    current: &'fixture crate::EvaluatedScore,
    candidate: &'fixture crate::EvaluatedScore,
    best: &'fixture crate::EvaluatedScore,
) -> LnsMemoryValidationContext<'fixture> {
    LnsMemoryValidationContext::builder()
        .pre_fingerprint(Some(pre))
        .post_fingerprint(Some(post))
        .current_score(current)
        .candidate_score(candidate)
        .best_score(best)
        .build()
}

fn entity(value: &str) -> TabuKey {
    TabuKey::Entity(EntityId::from(value))
}

#[test]
fn validates_repeat_and_duplicate_preserving_tabu_projection() {
    let pre = StateFingerprint::from("state:pre");
    let post = StateFingerprint::from("state:post");
    let current = score(10);
    let candidate = score(11);
    let best = score(9);
    let first = entity("entity:a");
    let second = entity("entity:b");
    let report = LnsMemoryReport {
        pre_fingerprint: Some(pre.clone()),
        post_fingerprint: Some(post.clone()),
        repeat: Some(RepeatStateReport {
            repeat_window: 4,
            fingerprint: post.clone(),
            previous_iteration: None,
            current_score: current.clone(),
            candidate_score: candidate.clone(),
            best_score: best.clone(),
            repeated: false,
        }),
        tabu: Some(TabuReport {
            tenure: 3,
            keys: vec![first.clone(), second, first.clone()],
            hit_keys: vec![first.clone(), first],
            aspiration: false,
            rejected: true,
        }),
    };
    report
        .validate_against(context(&pre, &post, &current, &candidate, &best))
        .expect("valid report");
}

#[test]
fn rejects_repeat_history_and_tabu_projection_mutations() {
    let pre = StateFingerprint::from("state:pre");
    let post = StateFingerprint::from("state:post");
    let current = score(10);
    let candidate = score(11);
    let best = score(9);
    let first = entity("entity:a");
    let second = entity("entity:b");
    let mut report = LnsMemoryReport {
        pre_fingerprint: Some(pre.clone()),
        post_fingerprint: Some(post.clone()),
        repeat: Some(RepeatStateReport {
            repeat_window: 4,
            fingerprint: post.clone(),
            previous_iteration: Some(2),
            current_score: current.clone(),
            candidate_score: candidate.clone(),
            best_score: best.clone(),
            repeated: false,
        }),
        tabu: None,
    };
    assert_eq!(
        report
            .validate_against(context(&pre, &post, &current, &candidate, &best))
            .expect_err("invalid prior occurrence")
            .field(),
        LnsMemoryReportField::RepeatPreviousIteration
    );

    report.repeat = None;
    report.tabu = Some(TabuReport {
        tenure: 3,
        keys: vec![first.clone(), second.clone(), first.clone()],
        hit_keys: vec![first.clone(), first, second],
        aspiration: false,
        rejected: true,
    });
    assert_eq!(
        report
            .validate_against(context(&pre, &post, &current, &candidate, &best))
            .expect_err("invalid order")
            .field(),
        LnsMemoryReportField::TabuHitKeys
    );
}

#[test]
fn rejects_empty_payload_for_every_tabu_key_family() {
    let pre = StateFingerprint::from("state:pre");
    let post = StateFingerprint::from("state:post");
    let current = score(10);
    let candidate = score(11);
    let best = score(9);
    let empty_keys = [
        TabuKey::Entity(EntityId::from("")),
        TabuKey::Move(MoveKey::from("")),
        TabuKey::Feature(FeatureKey::from("")),
        TabuKey::Violation(ViolationKey::from("")),
        TabuKey::State(StateFingerprint::from("")),
    ];
    for key in empty_keys {
        let report = LnsMemoryReport {
            pre_fingerprint: None,
            post_fingerprint: None,
            repeat: None,
            tabu: Some(TabuReport {
                tenure: 1,
                keys: vec![key],
                hit_keys: Vec::new(),
                aspiration: false,
                rejected: false,
            }),
        };
        assert_eq!(
            report
                .validate_against(context(&pre, &post, &current, &candidate, &best))
                .expect_err("empty key")
                .field(),
            LnsMemoryReportField::TabuKeys
        );
    }
}

#[test]
fn rejects_empty_and_mutated_repeat_tabu_authorities() {
    let pre = StateFingerprint::from("state:pre");
    let post = StateFingerprint::from("state:post");
    let current = score(10);
    let candidate = score(11);
    let best = score(9);
    let validation_context = || context(&pre, &post, &current, &candidate, &best);
    let repeat = RepeatStateReport {
        repeat_window: 4,
        fingerprint: post.clone(),
        previous_iteration: None,
        current_score: current.clone(),
        candidate_score: candidate.clone(),
        best_score: best.clone(),
        repeated: false,
    };
    let base = LnsMemoryReport {
        pre_fingerprint: Some(pre.clone()),
        post_fingerprint: Some(post.clone()),
        repeat: Some(repeat),
        tabu: Some(TabuReport {
            tenure: 3,
            keys: vec![entity("entity:a")],
            hit_keys: Vec::new(),
            aspiration: false,
            rejected: false,
        }),
    };

    let empty = LnsMemoryReport {
        pre_fingerprint: None,
        post_fingerprint: None,
        repeat: None,
        tabu: None,
    };
    assert_eq!(
        empty
            .validate_against(validation_context())
            .expect_err("empty")
            .field(),
        LnsMemoryReportField::Empty
    );

    let mut missing_post = base.clone();
    missing_post.post_fingerprint = None;
    assert_eq!(
        missing_post
            .validate_against(validation_context())
            .expect_err("post")
            .field(),
        LnsMemoryReportField::RepeatFingerprint
    );

    let mut window = base.clone();
    window.repeat.as_mut().expect("repeat").repeat_window = 0;
    assert_eq!(
        window
            .validate_against(validation_context())
            .expect_err("window")
            .field(),
        LnsMemoryReportField::RepeatWindow
    );

    let mut repeated_score = base.clone();
    repeated_score.repeat.as_mut().expect("repeat").best_score = current.clone();
    assert_eq!(
        repeated_score
            .validate_against(validation_context())
            .expect_err("score")
            .field(),
        LnsMemoryReportField::RepeatScore(super::LnsMemoryScoreRole::Best)
    );

    let mut tenure = base.clone();
    tenure.tabu.as_mut().expect("tabu").tenure = 0;
    assert_eq!(
        tenure
            .validate_against(validation_context())
            .expect_err("tenure")
            .field(),
        LnsMemoryReportField::TabuTenure
    );

    let mut decision = base;
    decision.tabu.as_mut().expect("tabu").rejected = true;
    assert_eq!(
        decision
            .validate_against(validation_context())
            .expect_err("decision")
            .field(),
        LnsMemoryReportField::TabuDecision
    );
}

#[test]
fn public_memory_error_enum_covers_every_closed_field() {
    use super::{LnsMemoryReportValidationError as Error, LnsMemoryScoreRole as Role};

    for (error, field) in [
        (Error::Empty, LnsMemoryReportField::Empty),
        (Error::PreFingerprint, LnsMemoryReportField::PreFingerprint),
        (
            Error::PostFingerprint,
            LnsMemoryReportField::PostFingerprint,
        ),
        (Error::RepeatWindow, LnsMemoryReportField::RepeatWindow),
        (
            Error::RepeatFingerprint,
            LnsMemoryReportField::RepeatFingerprint,
        ),
        (
            Error::RepeatPreviousIteration,
            LnsMemoryReportField::RepeatPreviousIteration,
        ),
        (
            Error::RepeatScore(Role::Current),
            LnsMemoryReportField::RepeatScore(Role::Current),
        ),
        (
            Error::RepeatScore(Role::Candidate),
            LnsMemoryReportField::RepeatScore(Role::Candidate),
        ),
        (
            Error::RepeatScore(Role::Best),
            LnsMemoryReportField::RepeatScore(Role::Best),
        ),
        (Error::TabuTenure, LnsMemoryReportField::TabuTenure),
        (Error::TabuKeys, LnsMemoryReportField::TabuKeys),
        (Error::TabuHitKeys, LnsMemoryReportField::TabuHitKeys),
        (Error::TabuDecision, LnsMemoryReportField::TabuDecision),
    ] {
        assert_eq!(error.field(), field);
    }
}
