// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::error::Error;

use constraint_solver_lns::{ChangedValue, OrderedValues, RelationEdge, RelationEdges};

use super::{ScheduleCell, SchedulePhaseFailure, ScheduleRequest};
use crate::Shift;

fn assert_source<E>(failure: &(dyn Error + 'static), expected: &E)
where
    E: Error + Eq + 'static,
{
    let source = failure
        .source()
        .expect("typed phase cause is an error source");
    assert_eq!(source.downcast_ref::<E>(), Some(expected));
}

#[test]
fn nested_schedule_causes_remain_typed_error_sources() {
    let cell = ScheduleCell {
        employee: 0,
        day: 0,
    };
    let duplicate_cells = OrderedValues::try_new(vec![cell, cell]).unwrap_err();
    let request = ScheduleRequest {
        employee: 0,
        day: 0,
    };
    assert_source(
        &SchedulePhaseFailure::DependencyScopeInvalid {
            request,
            cause: duplicate_cells.clone(),
        },
        &duplicate_cells,
    );

    let requested = OrderedValues::singleton(request);
    let realized = OrderedValues::singleton(cell);
    let requested_relation = RelationEdges::try_new(
        vec![RelationEdge::new(
            request,
            ScheduleCell {
                employee: 1,
                day: 0,
            },
        )],
        &requested,
        &realized,
    )
    .unwrap_err();
    assert_source(
        &SchedulePhaseFailure::RequestedRelationInvalid {
            request,
            cause: requested_relation.clone(),
        },
        &requested_relation,
    );

    let unchanged = ChangedValue::try_new(cell, Shift::Early, Shift::Early).unwrap_err();
    assert_source(
        &SchedulePhaseFailure::ChangedValueInvalid {
            cell,
            cause: unchanged.clone(),
        },
        &unchanged,
    );

    let changed = ChangedValue::try_new(cell, Shift::Early, Shift::Late).unwrap();
    let duplicate_changed_cells = OrderedValues::try_new(vec![cell, cell]).unwrap_err();
    assert_source(
        &SchedulePhaseFailure::MaterializationScopeInvalid {
            cause: duplicate_changed_cells.clone(),
        },
        &duplicate_changed_cells,
    );

    let changed_values = OrderedValues::singleton(changed.clone());
    let changed_relation = RelationEdges::try_new(
        vec![RelationEdge::new(
            changed,
            ScheduleCell {
                employee: 1,
                day: 0,
            },
        )],
        &changed_values,
        &realized,
    )
    .unwrap_err();
    assert_source(
        &SchedulePhaseFailure::ChangedRelationInvalid {
            cause: changed_relation.clone(),
        },
        &changed_relation,
    );
}
