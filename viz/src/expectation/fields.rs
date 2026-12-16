//! Numeric edits to existing reference fixture assertions.
use super::{Expectations, HitExtent};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use viz_lang_compiler::{Diagnostic, VizResult, hash};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssertionEdit {
    pub id: String,
    pub hash: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssertionField {
    pub id: String,
    pub hash: String,
    pub label: String,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

fn pin(rule_id: &str, id: &str, value: f64) -> String {
    hash(&("viz-lang:assertion-field@1", rule_id, id, value.to_bits()))
}

fn visit(expected: &mut Expectations, mut field: impl FnMut(String, String, &mut f64, bool)) {
    for (index, point) in expected.points.iter_mut().enumerate() {
        field(
            format!("points/{index}/tolerance"),
            format!("Point {} in {} tolerance", point.index, point.series),
            &mut point.tolerance,
            true,
        );
    }
    for (index, selection) in expected.selections.iter_mut().enumerate() {
        for (axis, name) in ["x", "y"].into_iter().enumerate() {
            for (endpoint, end) in ["low", "high"].into_iter().enumerate() {
                field(
                    format!("selections/{index}/{name}_{end}"),
                    format!(
                        "Selection {} in {} {name} {end}",
                        index + 1,
                        selection.series
                    ),
                    &mut selection.rectangle.bounds[axis][endpoint],
                    false,
                );
            }
        }
    }
    let hit = if let Some(layout) = &mut expected.layout {
        for (index, axis) in layout.axis_ranges.iter_mut().enumerate() {
            let name = axis.axis.name();
            for (endpoint, end) in ["low", "high"].into_iter().enumerate() {
                field(
                    format!("axis_ranges/{index}/{end}"),
                    format!("Axis {name} range {end}"),
                    &mut axis.range[endpoint],
                    false,
                );
            }
            field(
                format!("axis_ranges/{index}/tolerance"),
                format!("Axis {name} range tolerance"),
                &mut axis.tolerance,
                true,
            );
        }
        layout.hit_extent.as_mut()
    } else {
        expected.hit_extent.as_mut().map(|hit| &mut hit.extent)
    };
    if let Some(HitExtent { frame: _, bounds }) = hit {
        for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
            for (endpoint, end) in ["low", "high"].into_iter().enumerate() {
                field(
                    format!("hit_extent/{name}_{end}"),
                    format!("Hit extent {name} {end}"),
                    &mut bounds[axis][endpoint],
                    false,
                );
            }
        }
    }
}

/// Hash the portable structure with exactly the editable numeric slots
/// masked. Positions, labels, predicates, expected indices and units remain.
pub fn structure_id(expected: &Expectations) -> String {
    let mut masked = expected.clone();
    visit(&mut masked, |_, _, value, _| *value = 0.0);
    hash(&("viz-lang:assertion-structure@1", masked))
}

pub fn describe(expected: &Expectations, rule_id: &str) -> Vec<AssertionField> {
    let mut result = Vec::new();
    visit(&mut expected.clone(), |id, label, value, tolerance| {
        result.push(AssertionField {
            hash: pin(rule_id, &id, *value),
            id,
            label,
            value: *value,
            min: tolerance.then_some(0.0),
            max: None,
        });
    });
    result
}

pub fn edit(expected: &mut Expectations, rule_id: &str, edits: &[AssertionEdit]) -> VizResult<()> {
    if edits.is_empty() {
        return Err(Diagnostic::new(
            "E_ASSERTION_EDIT",
            "at least one assertion edit is required",
        ));
    }
    let mut edits_by_id = BTreeMap::new();
    for edit in edits {
        if !edit.value.is_finite() {
            return Err(
                Diagnostic::new("E_ASSERTION_EDIT", "assertion value must be finite").at(&edit.id),
            );
        }
        if edits_by_id.insert(edit.id.as_str(), edit).is_some() {
            return Err(
                Diagnostic::new("E_ASSERTION_EDIT", "duplicate assertion field").at(&edit.id),
            );
        }
    }
    let mut candidate = expected.clone();
    let mut invalid = None;
    visit(&mut candidate, |id, _, value, tolerance| {
        let Some(edit) = edits_by_id.remove(id.as_str()) else {
            return;
        };
        let expected_hash = pin(rule_id, &id, *value);
        let error = if edit.hash != expected_hash {
            Some(
                Diagnostic::new("E_STALE", "assertion field guard changed")
                    .details(json!({"expected":edit.hash,"observed":expected_hash})),
            )
        } else if edit.value.to_bits() == value.to_bits() {
            Some(Diagnostic::new(
                "E_ASSERTION_EDIT",
                "assertion value is unchanged",
            ))
        } else if tolerance && edit.value < 0.0 {
            Some(Diagnostic::new(
                "E_ASSERTION_EDIT",
                "assertion tolerance must be nonnegative",
            ))
        } else {
            *value = edit.value;
            None
        };
        if let Some(error) = error {
            invalid.get_or_insert_with(|| error.at(&id));
        }
    });
    if let Some(error) = invalid {
        return Err(error);
    }
    if let Some((id, _)) = edits_by_id.first_key_value() {
        return Err(Diagnostic::new("E_ASSERTION_EDIT", "unknown assertion field").at(id));
    }
    if !candidate.points.iter().all(|p| p.valid())
        || !candidate.selections.iter().all(|s| s.valid())
        || candidate
            .layout
            .as_ref()
            .is_some_and(|layout| !layout.valid())
        || candidate
            .hit_extent
            .as_ref()
            .is_some_and(|hit| !hit.valid())
    {
        return Err(Diagnostic::new(
            "E_ASSERTION_EDIT",
            "edited assertion has invalid bounds or tolerance",
        ));
    }
    *expected = candidate;
    Ok(())
}
