//! Pinned, finite reference comparisons and their guarded field edits.
use crate::{Mode, Patch, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use viz_lang_compiler::{
    CHECKER, Diagnostic, Evidence, Program, Report, VizResult, editor, parse, render, stdlib,
};
pub use viz_runtime::pair::{ComparisonEvidence, ComparisonFixture};
use viz_runtime::pair::{check, check_cached};

pub const MAX_COMPARISON_FIXTURES: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonGuard {
    pub name: String,
    pub checker: String,
    pub fixture: String,
    pub datasets: [String; 2],
    /// Earlier packets did not carry the inspected per-chart requirements.
    /// The base-to-head check remains mandatory in either format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart_requirements: Option<[String; 2]>,
    pub before: [String; 2],
    pub after: [String; 2],
    #[serde(default)]
    pub allow_peer_rebase: bool,
}

#[derive(Debug, Serialize)]
pub struct ComparisonTransition {
    pub name: String,
    pub inspected: [String; 2],
    pub head_before: [String; 2],
    pub checked_after: [String; 2],
}

#[derive(Debug, Serialize)]
pub struct Packet {
    pub format: &'static str,
    pub name: String,
    pub revision: i64,
    pub checker: String,
    pub source: String,
    pub fields: BTreeMap<String, Vec<editor::Field>>,
    pub fixture_json: String,
    pub chart_requirements: [String; 2],
    pub evidence: ComparisonEvidence,
}

fn bad(name: &str, message: &str) -> Diagnostic {
    Diagnostic::new("E_COMPARE_FIXTURE", message).at(name)
}

pub(crate) fn check_all(
    program: &Program,
    report: &Report,
    rules: &BTreeMap<String, ComparisonFixture>,
    cache: &impl Evidence,
) -> VizResult<BTreeMap<String, ComparisonEvidence>> {
    if rules.len() > MAX_COMPARISON_FIXTURES {
        return Err(Diagnostic::new(
            "E_LIMIT",
            "at most 16 comparison fixtures per project",
        ));
    }
    rules
        .iter()
        .map(|(name, fixture)| {
            check_cached(program, report, name, fixture, cache)
                .map(|evidence| (name.clone(), evidence))
        })
        .collect()
}

/// Re-evaluate the paired fixtures against a freshly checked local report.
pub fn verified(
    snapshot: &Snapshot,
    report: &Report,
) -> VizResult<BTreeMap<String, ComparisonEvidence>> {
    check_all(
        &snapshot.program,
        report,
        &snapshot.comparison_fixtures,
        &(),
    )
}

pub fn packet(snapshot: &Snapshot, name: &str) -> VizResult<Packet> {
    if snapshot.checker != *CHECKER {
        return Err(Diagnostic::new(
            "E_STALE",
            "recheck the project before opening its comparison",
        )
        .at(name));
    }
    let fixture = snapshot
        .comparison_fixtures
        .get(name)
        .ok_or_else(|| bad(name, "unknown project comparison fixture"))?;
    let report = Report {
        facts: snapshot.facts.clone(),
        ..Report::default()
    };
    let evidence = check(&snapshot.program, &report, name, fixture)?;
    let mut program = Program::new();
    let mut fields = BTreeMap::new();
    for chart in fixture.charts() {
        program.extend(stdlib::closure(&snapshot.program, chart)?);
        fields.insert(
            chart.to_owned(),
            editor::fields(&snapshot.program, &snapshot.facts, chart)?,
        );
    }
    let source = render(&program);
    if parse(&source)? != program {
        return Err(Diagnostic::new("E_STALE", "comparison source no longer round-trips").at(name));
    }
    let fixture_json =
        serde_json::to_string(fixture).map_err(|error| bad(name, &error.to_string()))?;
    Ok(Packet {
        format: "viz-project-comparison-1",
        name: name.into(),
        revision: snapshot.revision,
        checker: snapshot.checker.clone(),
        source,
        fields,
        fixture_json,
        chart_requirements: fixture.charts().map(|chart| snapshot.chart_rules_id(chart)),
        evidence,
    })
}

pub(crate) fn validate_scope(
    patch: &Patch,
    name: &str,
    fixture: &ComparisonFixture,
) -> VizResult<()> {
    if patch.studio.is_some()
        || patch.mode != Mode::Implementation
        || patch.fields.is_empty()
        || patch
            .fields
            .keys()
            .any(|target| !fixture.charts().contains(&target.as_str()))
        || !patch.comparison_fixtures.is_empty()
        || !patch.visual_rules.is_empty()
        || patch.architecture.is_some()
    {
        return Err(Diagnostic::new(
            "E_PATCH",
            "comparison guards apply only to typed edits of the pinned left or right chart",
        )
        .at(name));
    }
    Ok(())
}

impl ComparisonGuard {
    pub(crate) fn validate_base(
        &self,
        patch: &Patch,
        base: &Snapshot,
        head: &Snapshot,
    ) -> VizResult<()> {
        let name = &self.name;
        let stale = |message, details: Value| {
            Diagnostic::new("E_STALE", message)
                .at(name)
                .details(json!({"base":base.revision,"head":head.revision,"comparison":details}))
        };
        let base_fixture = base.comparison_fixtures.get(name);
        let head_fixture = head.comparison_fixtures.get(name);
        let identity =
            |fixture: Option<&ComparisonFixture>| fixture.map(ComparisonFixture::identity);
        let (Some(base_fixture), Some(head_fixture)) = (base_fixture, head_fixture) else {
            return Err(stale(
                "pinned comparison fixture was removed or absent",
                json!({"fixture":self.fixture}),
            ));
        };
        if identity(Some(base_fixture)).as_ref() != Some(&self.fixture)
            || identity(Some(head_fixture)).as_ref() != Some(&self.fixture)
            || base_fixture.dataset_ids() != self.datasets
        {
            return Err(stale(
                "pinned comparison fixture or datasets changed",
                json!({"expected_fixture":self.fixture,"head_fixture":head_fixture.identity(),
                    "expected_datasets":self.datasets,"head_datasets":head_fixture.dataset_ids()}),
            ));
        }
        if self.checker != *CHECKER || self.checker != base.checker || self.checker != head.checker
        {
            return Err(stale(
                "comparison checker changed",
                json!({"expected":self.checker,"current":*CHECKER}),
            ));
        }
        validate_scope(patch, name, base_fixture)?;
        for (i, chart) in base_fixture.charts().into_iter().enumerate() {
            let before = base.facts.get(chart).map(|fact| &fact.id);
            let now = head.facts.get(chart).map(|fact| &fact.id);
            let touched = patch.fields.contains_key(chart);
            if before != Some(&self.before[i])
                || (!touched && self.after[i] != self.before[i])
                || ((touched || !self.allow_peer_rebase) && now != before)
            {
                return Err(stale(
                    "pinned comparison chart changed",
                    json!({"chart":chart,"expected":self.before[i],"observed":now,"edited":touched}),
                ));
            }
            // Preserve per-view and architecture requirements on both sides.
            let base_rules = base.chart_rules_id(chart);
            let head_rules = head.chart_rules_id(chart);
            let inspected = self.chart_requirements.as_ref().map(|ids| &ids[i]);
            if base_rules != head_rules || inspected.is_some_and(|id| *id != base_rules) {
                return Err(stale(
                    "comparison chart requirements changed",
                    json!({"chart":chart, "inspected":inspected, "base":base_rules, "head":head_rules}),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn checked_transition(
        &self,
        patch: &Patch,
        head: &Snapshot,
        evidence: &BTreeMap<String, ComparisonEvidence>,
    ) -> VizResult<ComparisonTransition> {
        let current = &evidence[&self.name];
        let head_before = current
            .charts
            .clone()
            .map(|chart| head.facts[&chart].id.clone());
        for (i, chart) in current.charts.iter().enumerate() {
            let expected = if patch.fields.contains_key(chart) {
                &self.after[i]
            } else {
                &head_before[i]
            };
            if &current.definitions[i] != expected {
                return Err(Diagnostic::new(
                    "E_PREVIEW",
                    "checked comparison differs from its guarded field preview",
                )
                .at(&self.name)
                .details(
                    json!({"chart":chart,"expected":expected,"actual":current.definitions[i]}),
                ));
            }
        }
        Ok(ComparisonTransition {
            name: self.name.clone(),
            inspected: self.before.clone(),
            head_before,
            checked_after: current.definitions.clone(),
        })
    }
}
