// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use super::{ValidationError, ValidationState};

pub(super) fn validate_selected_operator<S, Q>(
    selected_operator: Option<&crate::SelectedOperatorEvidence>,
    state: &mut ValidationState<S, Q>,
) -> Result<(), ValidationError> {
    let Some(selected) = selected_operator else {
        return Ok(());
    };
    if selected.portfolio.is_empty() {
        return Err(ValidationError::SelectedPortfolioEmpty);
    }
    let mut first_ordinals = BTreeMap::new();
    for (ordinal_index, name) in selected.portfolio.iter().enumerate() {
        let Ok(ordinal) = u32::try_from(ordinal_index) else {
            return Err(ValidationError::SelectedOperatorOrdinal {
                ordinal: u32::MAX,
                operator_count: selected.portfolio.len(),
            });
        };
        if name.is_empty() {
            return Err(ValidationError::SelectedOperatorNameEmpty { ordinal });
        }
        if let Some(&first_ordinal) = first_ordinals.get(name.as_str()) {
            return Err(ValidationError::SelectedPortfolioDuplicateName {
                name: name.clone(),
                first_ordinal,
                duplicate_ordinal: ordinal,
            });
        }
        first_ordinals.insert(name.as_str(), ordinal);
    }
    let index = usize::try_from(selected.ordinal).map_err(|_conversion_error| {
        ValidationError::SelectedOperatorOrdinal {
            ordinal: selected.ordinal,
            operator_count: selected.portfolio.len(),
        }
    })?;
    let Some(expected_name) = selected.portfolio.get(index) else {
        return Err(ValidationError::SelectedOperatorOrdinal {
            ordinal: selected.ordinal,
            operator_count: selected.portfolio.len(),
        });
    };
    if expected_name != &selected.operator {
        return Err(ValidationError::SelectedOperatorName {
            expected: expected_name.clone(),
            observed: selected.operator.clone(),
        });
    }
    match &state.portfolio {
        Some(expected) if expected != &selected.portfolio => {
            return Err(ValidationError::SelectedPortfolioMismatch);
        }
        None => state.portfolio = Some(selected.portfolio.clone()),
        Some(_) => {}
    }
    match (selected.portfolio.len(), selected.selection_rng.as_ref()) {
        (1, None) => Ok(()),
        (1, Some(_)) | (_, None) => Err(ValidationError::SelectedOperatorRngPresence),
        (_, Some(observed)) => {
            if observed.algorithm != state.selection_rng.algorithm
                || observed.seed != state.selection_rng.seed
                || observed.stream_id != state.selection_rng.stream_id
            {
                return Err(ValidationError::SelectedOperatorRngStream);
            }
            if observed.draws <= state.selection_draws {
                return Err(ValidationError::SelectedOperatorRngDraw {
                    previous: state.selection_draws,
                    observed: observed.draws,
                });
            }
            state.selection_draws = observed.draws;
            Ok(())
        }
    }
}
