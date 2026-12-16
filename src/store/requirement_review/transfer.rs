//! Reconcile numeric assertion proposals from a single project. The two
//! guarded reviews and the intervening diff share one SQLite read snapshot.
use super::*;

fn editable(rule: Option<&VisualRule>) -> BTreeMap<String, fields::AssertionField> {
    rule.into_iter()
        .flat_map(|rule| fields::describe(&rule.portable_expectations(), &rule.identity()))
        .map(|field| (field.id.clone(), field))
        .collect()
}

fn fixed(rule: Option<&VisualRule>) -> BTreeMap<String, Value> {
    let mut groups = assertions(rule);
    if let Some(rule) = rule {
        groups.insert("viewport".into(), json!(rule.viewport));
        groups.insert("chart".into(), json!(rule.chart));
    }
    viz_runtime::expectation::context::leaves(groups)
}

fn named_changes(base: &Snapshot, current: &Snapshot, chart: &str) -> BTreeMap<String, Value> {
    let names: BTreeSet<_> = base.rules.keys().chain(current.rules.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let before = base.rules.get(name).filter(|r| r.chart == chart);
            let after = current.rules.get(name).filter(|r| r.chart == chart);
            let old = before.map(VisualRule::identity);
            let new = after.map(VisualRule::identity);
            (old != new).then(|| {
                (
                    name.clone(),
                    json!({
                        "change":change_kind(before,after), "before":old, "after":new,
                        "assertion_changes":assertion_changes(before,after),
                    }),
                )
            })
        })
        .collect()
}

impl Store {
    /// Preserve the original draft and return a new, separately reviewable
    /// proposal only if no drafted leaf drifted and both native reviews pass.
    pub fn transfer_requirements(&self, patch: &Patch, chart: &str) -> VizResult<Value> {
        validate_scope(patch, chart)?;
        let guard = patch.assertion_edits.as_ref().ok_or_else(|| {
            Diagnostic::new(
                "E_POLICY",
                "transfer needs a guarded numeric assertion edit",
            )
            .at(chart)
        })?;
        let tx = self.0.unchecked_transaction().map_err(db)?;
        let revision = head(&tx)?;
        let base = load(&tx, patch.base)?;
        let current = load(&tx, revision)?;
        // Capture deltas while the historical snapshot is borrowed. review_at
        // consumes it and validates the original pins before any report escapes.
        let original = base.rules.get(&guard.fixture);
        let target = current
            .rules
            .get(&guard.fixture)
            .filter(|r| r.chart == chart);
        let fields_before = editable(original);
        let fields_after = editable(target);
        let mut conflicts = Vec::new();
        let mut require = |ok: bool, reason: &str| {
            if !ok {
                conflicts.push(json!({"reason":reason}));
            }
        };
        require(revision > patch.base, "newer_revision_required");
        require(current.checker == guard.checker, "checker_changed");
        let definition = current.facts.get(chart).map(|fact| &fact.id);
        require(definition == Some(&guard.before), "chart_changed");
        let context = original.map(VisualRule::context_id);
        let next_context = target.map(VisualRule::context_id);
        let data = target.map(|r| dataset_id(&r.rows, &r.categories));
        if target.is_none() {
            require(false, "fixture_unavailable");
        } else {
            require(data.as_ref() == Some(&guard.data_id), "data_changed");
            require(context == next_context, "context_changed");
            require(
                fields_before.keys().eq(fields_after.keys()),
                "field_ids_changed",
            );
        }

        let edits: BTreeMap<_, _> = guard
            .edits
            .iter()
            .map(|edit| (&edit.id, edit.value))
            .collect();
        let ids: BTreeSet<_> = fields_before.keys().chain(fields_after.keys()).collect();
        let mut deltas = BTreeMap::new();
        for id in ids {
            let old = fields_before.get(id).map(|f| f.value);
            let new = fields_after.get(id).map(|f| f.value);
            let proposed = edits.get(id);
            let changed = old.map(f64::to_bits) != new.map(f64::to_bits);
            let overlap = changed && proposed.is_some();
            if overlap {
                conflicts.push(json!({"reason":"overlap","id":id}));
            }
            if changed || proposed.is_some() {
                deltas.insert(
                    id,
                    json!({"base":old, "head":new, "draft":proposed,
                    "changed":changed,"overlap":overlap}),
                );
            }
        }
        let rules = current.chart_rules_id(chart);
        // The existing context guard remains authoritative. Explain the
        // difference only when necessary and never include the input rows.
        let context_changes = if context != next_context {
            value_changes(fixed(original), fixed(target))
        } else {
            BTreeMap::new()
        };
        let changes = named_changes(&base, &current, chart);
        let source_review = Self::review_at(base, patch, chart)?;
        if source_review["status"] != "passed" {
            conflicts.push(json!({"reason":"source_review_failed"}));
        }
        let mut report = json!({
            "format":"viz-lang:requirement-transfer@1", "status":"blocked",
            "chart":chart, "fixture":guard.fixture, "base":patch.base, "head":revision,
            "definition":{"before":guard.before,"after":definition},
            "data_id":{"before":guard.data_id,"after":data},
            "context_id":{"before":context,"after":next_context},
            "rules":{"before":guard.rules,"after":rules},
            "context_changes":context_changes,"fixture_changes":changes,"fields":deltas,
            "source_review":source_review, "review":null, "proposal":null, "committed":null,
        });
        if conflicts.is_empty() {
            let mut remapped = guard.clone();
            remapped.rules = rules;
            remapped.rule_id = target.expect("checked fixture").identity();
            for edit in &mut remapped.edits {
                edit.hash.clone_from(&fields_after[&edit.id].hash);
            }
            let candidate = Patch {
                base: revision,
                assertion_edits: Some(remapped),
                ..patch.clone()
            };
            match Self::review_at(current, &candidate, chart) {
                Ok(review) => {
                    if review["status"] == "passed" {
                        report["status"] = json!("ready");
                        report["proposal"] = json!({
                            "base":revision, "mode":candidate.mode, "reason":candidate.reason,
                            "assertion_edits":candidate.assertion_edits,
                        });
                    } else {
                        conflicts.push(json!({"reason":"candidate_review_failed"}));
                    }
                    report["review"] = review;
                }
                // Two individually valid extrema may be reversed together.
                Err(error) if error.code == "E_ASSERTION_EDIT" => {
                    conflicts.push(json!({"reason":"invalid_combination","diagnostic":error}));
                }
                Err(error) => return Err(error),
            }
        }
        report["conflicts"] = json!(conflicts);
        Ok(report)
    }
}
