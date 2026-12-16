//! Project policy deliberately lives outside the language type checker.
use crate::Snapshot;
use crate::VisualRule;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::*;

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
    #[serde(default)]
    pub channels: Vec<ChannelEdit>,
    #[serde(default)]
    pub compute: BTreeMap<String, ComputeChoice>,
    #[serde(default)]
    pub fields: BTreeMap<String, Vec<editor::FieldEdit>>,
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

impl Patch {
    pub fn put(base: i64, source: impl Into<String>) -> Self {
        Self {
            base,
            read: BTreeSet::new(),
            put: source.into(),
            bodies: BTreeMap::new(),
            remove: BTreeSet::new(),
            rename: BTreeMap::new(),
            mode: Mode::Implementation,
            reason: String::new(),
            visual_rules: BTreeMap::new(),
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
                for dep in out[name].calls() {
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

fn channel_candidate(patch: &Patch, base: &Snapshot, current: &Snapshot) -> VizResult<Program> {
    let mut out = current.program.clone();
    let mut touched = BTreeSet::new();
    for edit in &patch.channels {
        if !touched.insert((
            edit.chart.clone(),
            edit.series.clone(),
            edit.channel.clone(),
        )) {
            return Err(Diagnostic::new("E_PATCH", "duplicate channel edit").at(&edit.chart));
        }
        if base.revision != current.revision {
            // Axis edits can rebase across a sibling axis edit, but only while
            // the chart schema and all non-axis semantics are still identical.
            let old_plot = base.program.get(&edit.chart).and_then(|d| {
                if let Body::Chart(p) = &d.body {
                    Some(p)
                } else {
                    None
                }
            });
            let now_plot = current.program.get(&edit.chart).and_then(|d| {
                if let Body::Chart(p) = &d.body {
                    Some(p)
                } else {
                    None
                }
            });
            let structurally_same = old_plot.zip(now_plot).is_some_and(|(a, b)| {
                a.kind == b.kind
                    && a.missing == b.missing
                    && a.gpu == b.gpu
                    && a.summary == b.summary
                    && a.title == b.title
                    && a.axes == b.axes
                    && a.bins == b.bins
                    && a.marks.len() == b.marks.len()
                    && a.marks.iter().zip(&b.marks).all(|(x, y)| {
                        x.name == y.name
                            && x.when == y.when
                            && x.coordinates.len() == y.coordinates.len()
                    })
            });
            if !structurally_same {
                return Err(stale(&edit.chart, base, current));
            }
            let node = match edit.channel.as_str() {
                "x" => "x",
                "y" => "y",
                "z" => "z",
                "when" => "when",
                _ => "",
            };
            let mark_index = base.program.get(&edit.chart).and_then(|d| {
                if let Body::Chart(p) = &d.body {
                    p.marks.iter().position(|m| m.name == edit.series)
                } else {
                    None
                }
            });
            let current_mark_index = current.program.get(&edit.chart).and_then(|d| {
                if let Body::Chart(p) = &d.body {
                    p.marks.iter().position(|m| m.name == edit.series)
                } else {
                    None
                }
            });
            if mark_index != current_mark_index {
                return Err(stale(&edit.chart, base, current));
            }
            let id = mark_index.map(|i| format!("marks/{i}/{node}"));
            let before = id.as_deref().and_then(|id| {
                viz_lang_compiler::visual_graph(&base.program, &base.facts, &edit.chart)
                    .ok()?
                    .nodes
                    .get(id)
                    .map(|n| n.hash.clone())
            });
            let now = id.as_deref().and_then(|id| {
                viz_lang_compiler::visual_graph(&current.program, &current.facts, &edit.chart)
                    .ok()?
                    .nodes
                    .get(id)
                    .map(|n| n.hash.clone())
            });
            if before != now {
                return Err(stale(&edit.chart, base, current));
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
            unchanged(&dep, base, current)?;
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

fn stale(n: &str, base: &Snapshot, current: &Snapshot) -> Diagnostic {
    Diagnostic::new(
        "E_STALE",
        format!(
            "assumption changed since revision {} (head {})",
            base.revision, current.revision
        ),
    )
    .at(n)
    .details(
        serde_json::json!({"base":base.revision, "head":current.revision,
            "before":base.facts.get(n).map(|f|&f.id), "now":current.facts.get(n).map(|f|&f.id)}),
    )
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
