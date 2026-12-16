use super::{Snapshot, Store, check_rule, db, head, load};
use crate::{AssertionEdits, Mode, Patch, VisualRule, visual_dataset_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::{Body, CHECKER, Diagnostic, VizResult, hash};
use viz_runtime::expectation::{dataset_id, fields};

impl Store {
    /// Describe the editable leaves of one checked fixture, without exporting
    /// its rows. A caller fills the empty edit list using the returned hashes.
    pub fn requirement_fields(&self, chart: &str, fixture: &str) -> VizResult<Value> {
        let snapshot = self.snapshot(None)?;
        if snapshot.checker != *CHECKER {
            return Err(Diagnostic::new(
                "E_STALE",
                "fixture fields need a revision checked by the current compiler",
            )
            .at(chart)
            .hint("Refresh the project before inspecting fixture fields"));
        }
        if !matches!(
            snapshot.program.get(chart).map(|def| &def.body),
            Some(Body::Chart(_))
        ) {
            return Err(Diagnostic::new("E_CHART", "expected an existing chart").at(chart));
        }
        let fact = snapshot.facts.get(chart).ok_or_else(|| {
            Diagnostic::new("E_STORE", "checked chart is missing its semantic fact").at(chart)
        })?;
        let rule = snapshot
            .rules
            .get(fixture)
            .filter(|rule| rule.chart == chart)
            .ok_or_else(|| {
                Diagnostic::new("E_FIXTURE", "expected a named fixture for this chart")
                    .at(fixture)
                    .hint("Use viz show to find the chart's visual_rules")
            })?;
        let guard = AssertionEdits {
            chart: chart.into(),
            before: fact.id.clone(),
            checker: snapshot.checker.clone(),
            rules: snapshot.chart_rules_id(chart),
            data_id: dataset_id(&rule.rows, &rule.categories),
            fixture: fixture.into(),
            rule_id: rule.identity(),
            edits: Vec::new(),
        };
        let fields = fields::describe(&rule.portable_expectations(), &guard.rule_id);
        Ok(json!({
            "format":"viz-lang:requirement-fields@1", "base":snapshot.revision,
            "assertion_edits":guard, "fields":fields,
        }))
    }

    /// Compare a chart's proposed fixture changes against its checked revision.
    pub fn review_requirements(&self, patch: &Patch, chart: &str) -> VizResult<Value> {
        validate_scope(patch, chart)?;

        let tx = self.0.unchecked_transaction().map_err(db)?;
        let revision = head(&tx)?;
        if revision != patch.base {
            return Err(Diagnostic::new(
                "E_STALE",
                "requirement review needs the current revision",
            )
            .at(chart)
            .details(json!({"base":patch.base,"head":revision}))
            .hint("Inspect the current rules and prepare a new requirements proposal"));
        }
        let mut current = load(&tx, revision)?;
        if current.checker != *CHECKER {
            return Err(Diagnostic::new(
                "E_STALE",
                "requirement review needs a revision checked by the current compiler",
            )
            .at(chart)
            .details(json!({"checked":current.checker,"current":&*CHECKER}))
            .hint("Refresh the checked project before reviewing its requirements"));
        }
        if !matches!(
            current.program.get(chart).map(|def| &def.body),
            Some(Body::Chart(_))
        ) {
            return Err(Diagnostic::new("E_CHART", "expected an existing chart").at(chart));
        }
        let fact = current.facts.get(chart).ok_or_else(|| {
            Diagnostic::new("E_STORE", "checked chart is missing its semantic fact").at(chart)
        })?;

        let materialized = materialize_assertion_edit(patch, &current)?;
        let typed_rules;
        let visual_rules = if let Some((name, rule)) = materialized {
            typed_rules = BTreeMap::from([(name, Some(rule))]);
            &typed_rules
        } else {
            &patch.visual_rules
        };

        // Validate every entry before running any fixture, including unchanged
        // entries that could otherwise hide an unrelated proposed change.
        let mut changes = Vec::new();
        for (name, after) in visual_rules {
            let before = current.rules.get(name);
            let after = after.as_ref();
            for rule in [before, after].into_iter().flatten() {
                if rule.chart != chart {
                    return Err(Diagnostic::new(
                        "E_POLICY",
                        "fixture belongs to a different chart",
                    )
                    .at(name)
                    .details(json!({"review_chart":chart,"fixture_chart":rule.chart})));
                }
            }
            if before.is_none() && after.is_none() {
                return Err(
                    Diagnostic::new("E_PATCH", "cannot remove a missing visual fixture").at(name),
                );
            }
            if before.map(VisualRule::identity) != after.map(VisualRule::identity) {
                changes.push((name, before, after));
            }
        }
        if changes.is_empty() {
            return Err(
                Diagnostic::new("E_PATCH", "proposal makes no visual requirement changes")
                    .at(chart),
            );
        }

        let definition = json!({"id":fact.id,"check_key":fact.check_key});
        let rules_before = current.chart_rules_id(chart);
        let mut failed = false;
        let mut fixtures = BTreeMap::new();
        for (name, before, after) in changes {
            let mut lane = |rule: Option<&VisualRule>| {
                let Some(rule) = rule else {
                    return json!({"status":"absent"});
                };
                let mut report = json!({
                    "rule_id": rule.identity(),
                    "dataset_hash": visual_dataset_hash(&rule.rows, &rule.categories),
                    "rows": rule.rows.len(),
                    "category_count": rule.categories.len(),
                    "viewport": rule.viewport,
                });
                match check_rule(&current.program, &current.facts, name, rule, &()) {
                    Ok(evidence) => {
                        report["status"] = json!("passed");
                        report["evidence"] = json!(evidence);
                    }
                    Err(error) => {
                        failed = true;
                        report["status"] = json!("failed");
                        report["diagnostic"] = json!(error);
                    }
                }
                report
            };
            fixtures.insert(
                name,
                json!({
                    "change": change_kind(before, after),
                    "before": lane(before),
                    "after": lane(after),
                    "assertion_changes": assertion_changes(before, after),
                }),
            );
        }
        for (name, rule) in visual_rules {
            if let Some(rule) = rule {
                current.rules.insert(name.clone(), rule.clone());
            } else {
                current.rules.remove(name);
            }
        }
        Ok(json!({
            "format":"viz-lang:requirement-review@1",
            "scope":"named_native_requirement_changes",
            "status":if failed {"failed"} else {"passed"},
            "chart":chart, "base":patch.base, "head_before":revision, "checker":&*CHECKER,
            "definition":definition, "reason":patch.reason,
            "rules":{"before":rules_before,"after":current.chart_rules_id(chart)},
            "fixtures":fixtures, "committed":Value::Null,
        }))
    }
}

/// Resolve the typed edit from the exact checked snapshot. Both read-only review
/// and publication use this path before applying the ordinary visual checks.
pub(super) fn materialize_assertion_edit(
    patch: &Patch,
    current: &Snapshot,
) -> VizResult<Option<(String, VisualRule)>> {
    let Some(guard) = &patch.assertion_edits else {
        return Ok(None);
    };
    validate_scope(patch, &guard.chart)?;
    let stale = |field: &str, expected: &str, observed: Option<&str>| {
        Diagnostic::new("E_STALE", "visual assertion guard changed")
            .at(&guard.chart)
            .details(json!({"guard":field,"expected":expected,"observed":observed}))
            .hint("Inspect the current fixture before proposing assertion edits")
    };
    if patch.base != current.revision {
        return Err(
            Diagnostic::new("E_STALE", "assertion edits require the exact live base")
                .at(&guard.chart)
                .details(json!({"base":patch.base,"head":current.revision})),
        );
    }
    if guard.checker != *CHECKER || current.checker != *CHECKER {
        return Err(stale("checker", &guard.checker, Some(&current.checker)));
    }
    let id = current.facts.get(&guard.chart).map(|fact| fact.id.as_str());
    if id != Some(&guard.before)
        || !matches!(
            current.program.get(&guard.chart).map(|d| &d.body),
            Some(Body::Chart(_))
        )
    {
        return Err(stale("chart", &guard.before, id));
    }
    let rules = current.chart_rules_id(&guard.chart);
    if rules != guard.rules {
        return Err(stale("rules", &guard.rules, Some(&rules)));
    }
    let rule = current
        .rules
        .get(&guard.fixture)
        .filter(|rule| rule.chart == guard.chart)
        .ok_or_else(|| stale("fixture", &guard.rule_id, None))?;
    let rule_id = rule.identity();
    if rule_id != guard.rule_id {
        return Err(stale("rule_id", &guard.rule_id, Some(&rule_id)));
    }
    let data = dataset_id(&rule.rows, &rule.categories);
    if data != guard.data_id {
        return Err(stale("dataset", &guard.data_id, Some(&data)));
    }
    let mut expected = rule.portable_expectations();
    fields::edit(&mut expected, &rule_id, &guard.edits)?;
    let mut rule = rule.clone();
    rule.points = expected.points;
    rule.selections = expected.selections;
    if let Some(layout) = expected.layout {
        rule.axis_ranges = layout.axis_ranges;
        rule.hit_extent = layout.hit_extent;
    }
    Ok(Some((guard.fixture.clone(), rule)))
}

fn validate_scope(patch: &Patch, chart: &str) -> VizResult<()> {
    if patch.mode != Mode::Requirements {
        return Err(Diagnostic::new(
            "E_POLICY",
            "requirement review needs a requirements proposal",
        ));
    }
    if patch.reason.trim().is_empty() {
        return Err(Diagnostic::new(
            "E_REASON",
            "a requirements change needs a reason",
        ));
    }
    let conflicts: Vec<_> = [
        ("put", !patch.put.is_empty()),
        ("bodies", !patch.bodies.is_empty()),
        ("remove", !patch.remove.is_empty()),
        ("rename", !patch.rename.is_empty()),
        ("channels", !patch.channels.is_empty()),
        ("compute", !patch.compute.is_empty()),
        ("fields", !patch.fields.is_empty()),
        ("architecture", patch.architecture.is_some()),
        ("comparison_fixtures", !patch.comparison_fixtures.is_empty()),
        ("comparison", patch.comparison.is_some()),
        ("studio", patch.studio.is_some()),
        (
            "read",
            patch.read.iter().any(|name| name != chart)
                || (patch.assertion_edits.is_some() && !patch.read.is_empty()),
        ),
        (
            "visual_rules",
            patch.assertion_edits.is_some() && !patch.visual_rules.is_empty(),
        ),
        (
            "assertion_edits.chart",
            patch
                .assertion_edits
                .as_ref()
                .is_some_and(|guard| guard.chart != chart),
        ),
    ]
    .into_iter()
    .filter_map(|(field, conflicts)| conflicts.then_some(field))
    .collect();
    if !conflicts.is_empty() {
        return Err(Diagnostic::new(
            "E_POLICY",
            "requirement review accepts only visual fixture changes for the named chart",
        )
        .at(chart)
        .details(json!({"conflicting_fields":conflicts})));
    }
    if patch.visual_rules.is_empty() && patch.assertion_edits.is_none() {
        return Err(
            Diagnostic::new("E_PATCH", "proposal contains no visual fixture entries").at(chart),
        );
    }
    Ok(())
}

fn change_kind<T>(before: Option<T>, after: Option<T>) -> &'static str {
    match (before, after) {
        (None, _) => "added",
        (_, None) => "removed",
        _ => "changed",
    }
}

fn assertions(rule: Option<&VisualRule>) -> BTreeMap<String, Value> {
    let Some(rule) = rule else {
        return BTreeMap::new();
    };
    let VisualRule {
        chart: _,
        rows: _,
        categories: _,
        viewport: _,
        device,
        axes,
        units,
        axis_units,
        kind,
        missing,
        dropped_rows,
        retained_rows,
        group_counts,
        expected_categories,
        series_counts,
        gaps,
        points,
        data_bounds,
        axis_ranges,
        selections,
        fixed_domains,
        hit_extent,
        camera_hit_extent,
        provenance,
    } = rule;
    // Empty default collections assert nothing. An explicitly supplied empty
    // retained_rows or expected_categories still asserts an exact empty list.
    [
        ("device", json!(device)),
        ("axes", json!(axes)),
        ("units", json!(units)),
        ("axis_units", json!(axis_units)),
        ("kind", json!(kind)),
        ("missing", json!(missing)),
        ("dropped_rows", json!(dropped_rows)),
        ("retained_rows", json!(retained_rows)),
        ("group_counts", json!(group_counts)),
        ("expected_categories", json!(expected_categories)),
        (
            "series_counts",
            json!((!series_counts.is_empty()).then_some(series_counts)),
        ),
        ("gaps", json!((!gaps.is_empty()).then_some(gaps))),
        ("points", json!((!points.is_empty()).then_some(points))),
        ("data_bounds", json!(data_bounds)),
        (
            "axis_ranges",
            json!((!axis_ranges.is_empty()).then_some(axis_ranges)),
        ),
        (
            "selections",
            json!((!selections.is_empty()).then_some(selections)),
        ),
        ("fixed_domains", json!(fixed_domains)),
        ("hit_extent", json!(hit_extent)),
        ("camera_hit_extent", json!(camera_hit_extent)),
        ("provenance", json!(provenance)),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_null())
    .map(|(name, value)| (name.into(), value))
    .collect()
}

fn assertion_changes(
    before: Option<&VisualRule>,
    after: Option<&VisualRule>,
) -> BTreeMap<String, Value> {
    let before = assertions(before);
    let after = assertions(after);
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let old = before.get(key);
            let new = after.get(key);
            // Compare canonical serialization, which distinguishes signed zero.
            (old.map(hash) != new.map(hash)).then(|| {
                (
                    key.clone(),
                    json!({"change":change_kind(old,new),"before":old,"after":new}),
                )
            })
        })
        .collect()
}
