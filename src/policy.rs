//! Project policy deliberately lives outside the language type checker.
use crate::Snapshot;
use crate::VisualRule;
use crate::architecture::{ArchitectureChange, ArchitecturePolicy};
use crate::multiview::{ComparisonFixture, ComparisonGuard};
use crate::store::{dependency_group_keys, graph_at, graph_status};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::*;
use viz_runtime::expectation::fields::AssertionEdit;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Implementation,
    Requirements,
    Boundary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub base: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub studio: Option<StudioGuard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<ArchitectureChange>,
    #[serde(default)]
    pub read: BTreeSet<String>,
    #[serde(default)]
    pub put: String,
    #[serde(default)]
    pub bodies: BTreeMap<String, String>,
    #[serde(default)]
    pub remove: BTreeSet<String>,
    #[serde(default)]
    pub rename: BTreeMap<String, String>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub visual_rules: BTreeMap<String, Option<VisualRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assertion_edits: Option<AssertionEdits>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comparison_fixtures: BTreeMap<String, Option<ComparisonFixture>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<ComparisonGuard>,
    #[serde(default)]
    pub channels: Vec<ChannelEdit>,
    #[serde(default)]
    pub compute: BTreeMap<String, ComputeChoice>,
    #[serde(default)]
    pub fields: BTreeMap<String, Vec<editor::FieldEdit>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssertionEdits {
    pub chart: String,
    pub before: String,
    pub checker: String,
    pub rules: String,
    pub data_id: String,
    pub fixture: String,
    pub rule_id: String,
    pub edits: Vec<AssertionEdit>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComputeChoice {
    Gpu,
    Reference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelEdit {
    pub chart: String,
    pub series: String,
    pub channel: String,
    pub expression: String,
}

/// The browser can describe its inspected transition but never attest to
/// proof or data evidence. Both identities are checked inside the store.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudioGuard {
    pub name: String,
    pub before: String,
    pub after: String,
    pub checker: String,
    pub rules: String,
    /// Binds a later data-bearing review to the same fixture. An ordinary
    /// preview/apply only checks the program and stored visual rules.
    pub data_id: String,
}

impl Snapshot {
    pub fn chart_rules_id(&self, name: &str) -> String {
        let rules = hash(
            &self
                .rules
                .iter()
                .filter(|(_, r)| r.chart == name)
                .collect::<BTreeMap<_, _>>(),
        );
        let rules = self.architecture.as_ref().map_or_else(
            || rules.clone(),
            |policy| hash(&("studio-rules", &rules, policy.id())),
        );
        let comparisons: BTreeMap<_, _> = self
            .comparison_fixtures
            .iter()
            .filter(|(_, fixture)| fixture.charts().contains(&name))
            .map(|(label, fixture)| (label, fixture.identity()))
            .collect();
        if comparisons.is_empty() {
            rules
        } else {
            hash(&("studio-pair-rules-1", rules, comparisons))
        }
    }
}

impl Patch {
    pub(crate) fn proposed_architecture(&self, current: &Snapshot) -> Option<ArchitecturePolicy> {
        match &self.architecture {
            Some(ArchitectureChange::Set(policy)) => Some(policy.clone()),
            Some(ArchitectureChange::Remove) => None,
            None => current.architecture.clone(),
        }
    }

    pub(crate) fn check_preview(&self, report: &Report) -> VizResult<()> {
        if let Some(guard) = &self.studio
            && report.facts.get(&guard.name).map(|f| &f.id) != Some(&guard.after)
        {
            return Err(Diagnostic::new(
                "E_PREVIEW",
                "checked candidate differs from the inspected Studio preview",
            )
            .at(&guard.name)
            .details(serde_json::json!({"expected":guard.after,
                    "observed":report.facts.get(&guard.name).map(|f| &f.id)})));
        }
        Ok(())
    }

    pub fn put(base: i64, source: impl Into<String>) -> Self {
        Self {
            base,
            studio: None,
            architecture: None,
            read: BTreeSet::new(),
            put: source.into(),
            bodies: BTreeMap::new(),
            remove: BTreeSet::new(),
            rename: BTreeMap::new(),
            mode: Mode::Implementation,
            reason: String::new(),
            visual_rules: BTreeMap::new(),
            assertion_edits: None,
            comparison_fixtures: BTreeMap::new(),
            comparison: None,
            channels: Vec::new(),
            compute: BTreeMap::new(),
            fields: BTreeMap::new(),
        }
    }

    pub(crate) fn candidate(
        &self,
        base: &Snapshot,
        current: &Snapshot,
        replace: bool,
    ) -> VizResult<Program> {
        if self.assertion_edits.is_some() && self.mode != Mode::Requirements {
            return Err(Diagnostic::new(
                "E_POLICY",
                "assertion edits need requirements mode",
            ));
        }
        if let Some(guard) = &self.comparison {
            guard.validate_base(self, base, current)?;
        }
        if !self.comparison_fixtures.is_empty() && self.mode != Mode::Requirements {
            return Err(Diagnostic::new(
                "E_POLICY",
                "comparison fixtures need requirements mode",
            ));
        }
        if let Some(guard) = &self.studio {
            let name = &guard.name;
            if self.fields.len() != 1
                || !matches!(
                    base.program.get(name).map(|d| &d.body),
                    Some(Body::Chart(_))
                )
            {
                return Err(
                    Diagnostic::new("E_PATCH", "Studio preview must target one chart").at(name),
                );
            }
            // The snapshot contains exactly one chart and its dependencies.
            // Never let an inspected edit change a caller the editor could
            // not see, including a new caller added after the export.
            let target = self.fields.keys().next().unwrap();
            let closure = stdlib::closure(&base.program, name)?;
            for member in closure.keys() {
                unchanged(member, base, current)?;
            }
            if target != name {
                if !matches!(
                    closure.get(target).map(|d| &d.body),
                    Some(Body::Fn(_) | Body::Kernel(_))
                ) {
                    return Err(Diagnostic::new(
                        "E_PATCH",
                        "Studio target is outside the inspected chart",
                    )
                    .at(target));
                }
                for snapshot in [base, current] {
                    let outside: Vec<_> = snapshot
                        .callers(target, true)
                        .into_iter()
                        .filter(|n| !closure.contains_key(n))
                        .collect();
                    if !outside.is_empty() {
                        return Err(Diagnostic::new(
                            if snapshot.revision == base.revision {
                                "E_PREVIEW_SCOPE"
                            } else {
                                "E_STALE"
                            },
                            "helper has callers outside the inspected chart",
                        )
                        .at(target)
                        .details(serde_json::json!({"callers": outside}))
                        .hint("Use a native project proposal to review all affected callers"));
                    }
                }
            }
            if guard.data_id.len() != 64 || !guard.data_id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(
                    Diagnostic::new("E_PATCH", "invalid Studio dataset fingerprint").at(name),
                );
            }
            // A read-only export may have freshly rechecked an older store.
            // Reproduce the base transition under this checker before reuse.
            if guard.checker != *CHECKER
                || (base.checker != *CHECKER
                    && verify(&base.program)?.facts.get(name).map(|f| &f.id) != Some(&guard.before))
                || base.facts.get(name).map(|f| &f.id) != Some(&guard.before)
                || base.chart_rules_id(name) != guard.rules
                || current.chart_rules_id(name) != guard.rules
            {
                return Err(Diagnostic::new(
                    "E_STALE",
                    "Studio checker, chart or visual requirements changed",
                )
                .at(name)
                .details(
                    serde_json::json!({"base":base.revision,"head":current.revision,
                        "expected":guard.before,"observed":current.facts.get(name).map(|f|&f.id)}),
                )
                .hint("Open a fresh studio-db snapshot and preview the change again"));
            }
        }
        if self.mode != Mode::Implementation && self.reason.trim().is_empty() {
            return Err(Diagnostic::new(
                "E_REASON",
                "a requirements or boundary change needs a reason",
            ));
        }
        if base.revision != current.revision
            && (replace || self.mode != Mode::Implementation || !self.rename.is_empty())
        {
            return Err(stale("whole snapshot", base, current));
        }
        if base.architecture != current.architecture {
            return Err(stale("project architecture", base, current));
        }
        if self.architecture.is_some() && self.mode != Mode::Requirements {
            return Err(Diagnostic::new(
                "E_POLICY",
                "project architecture changes need requirements mode",
            ));
        }
        if !self.visual_rules.is_empty() && self.mode != Mode::Requirements {
            return Err(Diagnostic::new(
                "E_POLICY",
                "visual requirements need requirements mode",
            ));
        }
        if !self.channels.is_empty()
            && (!self.put.is_empty()
                || !self.bodies.is_empty()
                || !self.remove.is_empty()
                || !self.rename.is_empty()
                || !self.compute.is_empty()
                || self.mode != Mode::Implementation)
        {
            return Err(Diagnostic::new(
                "E_PATCH",
                "channel edits must be standalone implementation edits",
            ));
        }
        for n in &self.read {
            if !base.program.contains_key(n) {
                return Err(Diagnostic::new("E_UNKNOWN", "read assumption absent at base").at(n));
            }
            unchanged(n, base, current)?;
        }
        if !self.fields.is_empty() {
            if self.mode != Mode::Implementation
                || replace
                || !self.channels.is_empty()
                || !self.compute.is_empty()
                || !self.bodies.is_empty()
                || !self.put.is_empty()
                || !self.remove.is_empty()
                || !self.rename.is_empty()
            {
                return Err(Diagnostic::new(
                    "E_PATCH",
                    "field edits must be standalone implementation edits",
                ));
            }
            let mut out = current.program.clone();
            for (name, edits) in &self.fields {
                unchanged(name, base, current)?;
                if edits.is_empty() {
                    return Err(Diagnostic::new("E_PATCH", "empty field edit").at(name));
                }
                out = editor::edit(&out, &current.facts, name, edits).map_err(|e| e.at(name))?;
                let inspected = self
                    .studio
                    .as_ref()
                    .map(|g| stdlib::closure(&base.program, &g.name))
                    .transpose()?;
                for dep in out[name].calls() {
                    if inspected.as_ref().is_some_and(|p| !p.contains_key(&dep)) {
                        return Err(Diagnostic::new(
                            "E_PREVIEW_SCOPE",
                            "new dependency was not inspected in Studio",
                        )
                        .at(&dep));
                    }
                    unchanged(&dep, base, current)?;
                }
            }
            return Ok(out);
        }
        if !self.channels.is_empty() {
            return channel_candidate(self, base, current);
        }
        if !self.compute.is_empty() {
            if !self.put.is_empty()
                || !self.bodies.is_empty()
                || !self.remove.is_empty()
                || !self.rename.is_empty()
                || self.mode != Mode::Implementation
                || replace
            {
                return Err(Diagnostic::new(
                    "E_PATCH",
                    "compute edits must be standalone implementation edits",
                ));
            }
            let mut out = current.program.clone();
            for (name, choice) in &self.compute {
                unchanged(name, base, current)?;
                let d = out.get_mut(name).ok_or_else(|| {
                    Diagnostic::new("E_UNKNOWN", "compute target missing").at(name)
                })?;
                let Body::Chart(plot) = &mut d.body else {
                    return Err(
                        Diagnostic::new("E_PATCH", "compute target is not a chart").at(name)
                    );
                };
                plot.gpu = matches!(choice, ComputeChoice::Gpu);
            }
            return Ok(out);
        }
        if !self.rename.is_empty() {
            if !self.remove.is_empty()
                || !self.put.is_empty()
                || !self.bodies.is_empty()
                || self.mode != Mode::Implementation
                || replace
            {
                return Err(Diagnostic::new(
                    "E_PATCH",
                    "rename must be a standalone implementation operation",
                ));
            }
            return rename(&current.program, &self.rename);
        }
        let mut edits = if self.put.is_empty() {
            Program::new()
        } else {
            parse(&self.put)?
        };
        for (n, body) in &self.bodies {
            unchanged(n, base, current)?;
            let mut d =
                current.program.get(n).cloned().ok_or_else(|| {
                    Diagnostic::new("E_UNKNOWN", "cannot replace missing body").at(n)
                })?;
            if !matches!(d.body, Body::Fn(_) | Body::Kernel(_)) || self.mode != Mode::Implementation
            {
                return Err(Diagnostic::new(
                    "E_POLICY",
                    "bodies can only replace viz-lang implementations",
                )
                .at(n));
            }
            let mut parsed =
                parse(&format!("fn proposed() -> bool {{\n{body}\n}}")).map_err(|mut e| {
                    if let Some((line, col)) = e.location {
                        e.location = Some((line.saturating_sub(1).max(1), col));
                    }
                    e.at(n)
                })?;
            if parsed.len() != 1 {
                return Err(Diagnostic::new("E_PATCH", "expected only a function body").at(n));
            }
            let Body::Fn(value) = parsed.remove("proposed").unwrap().body else {
                return Err(Diagnostic::new("E_PATCH", "expected a function body"));
            };
            d.body = if matches!(d.body, Body::Kernel(_)) {
                Body::Kernel(value)
            } else {
                Body::Fn(value)
            };
            if edits.insert(n.clone(), d).is_some() {
                return Err(Diagnostic::new("E_PATCH", "multiple edits for one function").at(n));
            }
        }
        let mut remove = self.remove.clone();
        if replace {
            remove.extend(
                current
                    .program
                    .keys()
                    .filter(|n| !edits.contains_key(*n))
                    .cloned(),
            );
        }
        let mut candidate = current.program.clone();
        for n in remove {
            if edits.contains_key(&n) {
                return Err(Diagnostic::new("E_PATCH", "cannot both put and remove").at(&n));
            }
            unchanged(&n, base, current)?;
            let old = candidate.remove(&n).ok_or_else(|| {
                Diagnostic::new("E_UNKNOWN", "cannot remove absent definition").at(&n)
            })?;
            policy(self.mode, Some(&old), None).map_err(|e| e.at(&n))?;
        }
        for (n, d) in &edits {
            unchanged(n, base, current)?;
            // Old dependencies are covered by the target's resolved id. New
            // dependencies must be compared as well, even for a brand-new target.
            for dep in d.calls() {
                unchanged(&dep, base, current)?;
            }
            let old = current.program.get(n);
            if old != Some(d) {
                policy(self.mode, old, Some(d)).map_err(|e| e.at(n))?;
                candidate.insert(n.clone(), d.clone());
            }
        }
        Ok(candidate)
    }
}

fn channel_shape(snapshot: &Snapshot, name: &str) -> Option<Def> {
    let mut definition = snapshot.program.get(name)?.clone();
    let Body::Chart(plot) = &mut definition.body else {
        return None;
    };
    for mark in &mut plot.marks {
        mark.coordinates.fill(Expr::Float(0));
    }
    Some(definition)
}

struct ChannelGraphs {
    before: VizResult<Option<VisualGraph>>,
    head: VizResult<Option<VisualGraph>>,
}

fn channel_node(snapshot: &Snapshot, edit: &ChannelEdit) -> Option<String> {
    let Body::Chart(plot) = &snapshot.program.get(&edit.chart)?.body else {
        return None;
    };
    let mark = plot
        .marks
        .iter()
        .position(|mark| mark.name == edit.series)?;
    Some(format!("marks/{mark}/{}", edit.channel))
}

fn stale_channel(
    mut diagnostic: Diagnostic,
    edit: &ChannelEdit,
    base: &Snapshot,
    current: &Snapshot,
    graphs: &ChannelGraphs,
) -> Diagnostic {
    let describe = |graph: &VizResult<Option<VisualGraph>>, snapshot| {
        let mut status = graph_status(graph);
        if let Ok(Some(graph)) = graph {
            status["dependency_groups"] = serde_json::json!(dependency_group_keys(graph));
            let id = channel_node(snapshot, edit);
            let hash = id
                .as_ref()
                .and_then(|id| graph.nodes.get(id))
                .map(|node| &node.hash);
            status["node"] = serde_json::json!({"id":id,"hash":hash});
        }
        status
    };
    let details = diagnostic
        .details
        .get_or_insert_with(|| Box::new(serde_json::json!({})));
    details["channel"] = serde_json::json!({
        "chart":edit.chart,"series":edit.series,"channel":edit.channel,
        "before":describe(&graphs.before, base),
        "head":describe(&graphs.head, current),
    });
    diagnostic
}

fn channel_candidate(patch: &Patch, base: &Snapshot, current: &Snapshot) -> VizResult<Program> {
    let mut out = current.program.clone();
    let mut touched = BTreeSet::new();
    let mut observed = BTreeMap::new();
    for edit in &patch.channels {
        if !touched.insert((
            edit.chart.clone(),
            edit.series.clone(),
            edit.channel.clone(),
        )) {
            return Err(Diagnostic::new("E_PATCH", "duplicate channel edit").at(&edit.chart));
        }
        let graphs = (base.revision != current.revision).then(|| {
            observed
                .entry(edit.chart.clone())
                .or_insert_with(|| ChannelGraphs {
                    before: graph_at(&base.program, &base.facts, &edit.chart),
                    head: graph_at(&current.program, &current.facts, &edit.chart),
                })
        });
        let channel_diagnostic = |error| match graphs.as_deref() {
            Some(graphs) => stale_channel(error, edit, base, current, graphs),
            None => error,
        };
        if let Some(graphs) = graphs.as_deref() {
            // Axis edits can rebase across a sibling axis edit, but only while
            // the chart schema and all non-axis semantics are still identical.
            let Some(prior) = channel_shape(base, &edit.chart) else {
                return Err(channel_diagnostic(stale(&edit.chart, base, current)));
            };
            if channel_shape(current, &edit.chart).as_ref() != Some(&prior) {
                return Err(channel_diagnostic(stale(&edit.chart, base, current)));
            }
            for dependency in prior.calls() {
                unchanged(&dependency, base, current).map_err(channel_diagnostic)?;
            }
            if let Some(id) = channel_node(base, edit) {
                let before = graphs
                    .before
                    .as_ref()
                    .map_err(|error| channel_diagnostic(error.clone()))?;
                let head = graphs
                    .head
                    .as_ref()
                    .map_err(|error| channel_diagnostic(error.clone()))?;
                if before
                    .as_ref()
                    .and_then(|g| g.nodes.get(&id))
                    .map(|node| &node.hash)
                    != head
                        .as_ref()
                        .and_then(|g| g.nodes.get(&id))
                        .map(|node| &node.hash)
                {
                    return Err(channel_diagnostic(stale(&edit.chart, base, current)));
                }
            }
        }
        let d = out
            .get_mut(&edit.chart)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "chart missing").at(&edit.chart))?;
        let Body::Chart(plot) = &mut d.body else {
            return Err(Diagnostic::new("E_PATCH", "channel target is not a chart").at(&edit.chart));
        };
        if plot.marks.iter().filter(|m| m.name == edit.series).count() != 1 {
            return Err(Diagnostic::new("E_PATCH", "series name is ambiguous").at(&edit.series));
        }
        let mark = plot
            .marks
            .iter_mut()
            .find(|m| m.name == edit.series)
            .ok_or_else(|| {
                Diagnostic::new("E_PATCH", "series name does not match a chart mark")
                    .at(&edit.series)
            })?;
        let idx = match edit.channel.as_str() {
            "x" => Some(0),
            "y" => Some(1),
            "z" => Some(2),
            "when" => None,
            _ => {
                return Err(
                    Diagnostic::new("E_PATCH", "channel must be x, y, z, or when")
                        .at(&edit.channel),
                );
            }
        };
        let sig = d
            .params
            .iter()
            .map(|x| format!("{}:{}", x.name, x.ty))
            .collect::<Vec<_>>()
            .join(",");
        let parsed = parse(&format!(
            "fn __channel({sig})->bool {{{}}}",
            edit.expression
        ))?;
        let Body::Fn(expr) = parsed.get("__channel").unwrap().body.clone() else {
            unreachable!()
        };
        let deps = parsed.get("__channel").unwrap().calls();
        for dep in deps {
            unchanged(&dep, base, current).map_err(channel_diagnostic)?;
        }
        if let Some(i) = idx {
            if i >= mark.coordinates.len() {
                return Err(
                    Diagnostic::new("E_PATCH", "chart has no such coordinate").at(&edit.channel)
                );
            }
            mark.coordinates[i] = expr;
        } else {
            mark.when = Some(expr);
        }
    }
    Ok(out)
}

fn stale_witness(name: &str, base: &Snapshot, current: &Snapshot) -> Option<serde_json::Value> {
    const MAX_PATH: usize = 16;
    let mut path = vec![name];
    let mut member = name;
    loop {
        let before = base.program.get(member);
        let now = current.program.get(member);
        let kind = match (before, now) {
            (None, None) => return None,
            (None, Some(_)) => "added",
            (Some(_), None) => "removed",
            (Some(a), Some(b)) if a != b => "definition_changed",
            _ if path.len() == MAX_PATH => "path_limit",
            _ => {
                let dependency = base.facts[member].calls.iter().find(|dependency| {
                    base.program.get(*dependency) != current.program.get(*dependency)
                        || base.facts.get(*dependency).map(|fact| &fact.id)
                            != current.facts.get(*dependency).map(|fact| &fact.id)
                });
                if let Some(dependency) = dependency {
                    path.push(dependency);
                    member = dependency;
                    continue;
                }
                "identity_changed"
            }
        };
        return Some(serde_json::json!({
            "kind":kind,"path":path,
            "before":base.facts.get(member).map(|fact|&fact.id),
            "now":current.facts.get(member).map(|fact|&fact.id),
        }));
    }
}

fn stale(n: &str, base: &Snapshot, current: &Snapshot) -> Diagnostic {
    let mut details = serde_json::json!({
        "base":base.revision, "head":current.revision,
        "before":base.facts.get(n).map(|f|&f.id), "now":current.facts.get(n).map(|f|&f.id)
    });
    if let Some(witness) = stale_witness(n, base, current) {
        details["witness"] = witness;
    } else if n == "project architecture" {
        details["witness"] = serde_json::json!({
            "kind":"architecture_changed",
            "before":base.architecture.as_ref().map(ArchitecturePolicy::id),
            "now":current.architecture.as_ref().map(ArchitecturePolicy::id),
        });
    }
    Diagnostic::new(
        "E_STALE",
        format!(
            "assumption changed since revision {} (head {})",
            base.revision, current.revision
        ),
    )
    .at(n)
    .details(details)
    .hint("Read the current definition and its callers, then revise the proposal against head")
}
fn unchanged(n: &str, base: &Snapshot, current: &Snapshot) -> VizResult<()> {
    if base.revision != current.revision
        && (base.program.get(n) != current.program.get(n)
            || base.facts.get(n).map(|f| &f.id) != current.facts.get(n).map(|f| &f.id))
    {
        return Err(stale(n, base, current));
    }
    Ok(())
}

fn policy(mode: Mode, old: Option<&Def>, new: Option<&Def>) -> VizResult<()> {
    let protected = |msg: &str| Diagnostic::new("E_POLICY", msg);
    if let Some(a) = old
        && a.public
        && !new.is_some_and(|b| b.public && a.signature() == b.signature())
    {
        return Err(protected("published signatures and capabilities are fixed")
            .hint("Add a versioned function and migrate callers incrementally"));
    }
    if let (Some(a), Some(b)) = (old, new)
        && a.kind() != b.kind()
    {
        return Err(protected("cannot change definition kind in place"));
    }
    let d = old.or(new).unwrap();
    match &d.body {
        Body::Law(_) | Body::Spec(_) if mode != Mode::Requirements => Err(protected(
            "laws and spec helpers need a separate requirements change",
        )),
        Body::Rust(_) if mode != Mode::Boundary => {
            Err(protected("Rust imports need a separate boundary change"))
        }
        Body::Chart(plot) => {
            let after = new.and_then(|d| {
                if let Body::Chart(other) = &d.body {
                    Some(other)
                } else {
                    None
                }
            });
            if mode == Mode::Requirements {
                if let (Some(a), Some(b), Some(other)) = (old, new, after) {
                    let mut before = a.clone();
                    if let Body::Chart(ref mut p) = before.body {
                        p.performance = other.performance.clone();
                    }
                    if before == *b {
                        return Ok(());
                    }
                }
                return Err(protected(
                    "requirements may only modify a chart's performance clauses",
                ));
            }
            if mode != Mode::Implementation {
                return Err(protected("chart changes belong in implementation mode"));
            }
            if old.is_some()
                && plot.performance.as_ref() != after.and_then(|p| p.performance.as_ref())
            {
                return Err(protected(
                    "preserve chart performance requirements or use a separate requirements change",
                ));
            }
            Ok(())
        }
        Body::Fn(_) | Body::Kernel(_) if mode == Mode::Boundary => {
            Err(protected("boundary changes may only modify Rust imports"))
        }
        Body::Fn(_) | Body::Kernel(_) if mode == Mode::Requirements => {
            if let (Some(a), Some(b)) = (old, new) {
                let mut before = a.clone();
                before.requires = b.requires.clone();
                before.ensures = b.ensures.clone();
                if before == *b {
                    return Ok(());
                }
            }
            Err(protected(
                "requirements may only modify laws and contract clauses",
            ))
        }
        Body::Fn(_) | Body::Kernel(_) => {
            if let Some(a) = old
                && (!a.requires.is_empty() || !a.ensures.is_empty())
                && !new.is_some_and(|b| {
                    a.params == b.params
                        && a.ret == b.ret
                        && a.requires == b.requires
                        && a.ensures == b.ensures
                })
            {
                return Err(protected(
                    "preserve existing contracts and their parameter bindings",
                ));
            }
            if let (Some(a), Some(b)) = (old, new)
                && (a.requires != b.requires || a.ensures != b.ensures)
            {
                return Err(protected(
                    "edit existing contracts separately in requirements mode",
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn rename(p: &Program, mapping: &BTreeMap<String, String>) -> VizResult<Program> {
    for (from, to) in mapping {
        let d = p
            .get(from)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "rename target missing").at(from))?;
        if d.public || !matches!(d.body, Body::Fn(_) | Body::Kernel(_)) {
            return Err(
                Diagnostic::new("E_POLICY", "only private functions can be renamed").at(from),
            );
        }
        if !valid_name(to) || (p.contains_key(to) && !mapping.contains_key(to)) {
            return Err(Diagnostic::new("E_PATCH", "invalid or occupied name").at(to));
        }
    }
    let mut out = Program::new();
    for mut d in p.values().cloned() {
        if let Some(to) = mapping.get(&d.name) {
            d.name.clone_from(to);
        }
        d.map_calls(|n| {
            if let Some(to) = mapping.get(n) {
                n.clone_from(to);
            }
        });
        if out.insert(d.name.clone(), d).is_some() {
            return Err(Diagnostic::new("E_PATCH", "duplicate rename destination"));
        }
    }
    Ok(out)
}
