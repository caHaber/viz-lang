//! Finite, pinned comparisons shared by native project checks and Studio.
use crate::compare::{Comparison, Spec, compare};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use viz_lang_compiler::{CHECKER, Diagnostic, Evidence, Program, Report, VizResult, hash};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonFixture {
    pub datasets: [String; 2],
    pub spec: Spec,
    /// Exact expected output unit tokens, in x and y order.
    pub units: [String; 2],
    /// Strictly sorted, distinct keys. Every key must be visible on both sides.
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComparisonEvidence {
    pub key: String,
    pub fixture: String,
    pub charts: [String; 2],
    pub definitions: [String; 2],
    pub datasets: [String; 2],
    pub membership: String,
    pub matched: usize,
    pub units: [String; 2],
    pub scope: &'static str,
    pub reused: bool,
}

fn bad(name: &str, message: &str) -> Diagnostic {
    Diagnostic::new("E_COMPARE_FIXTURE", message).at(name)
}

fn valid_label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

impl ComparisonFixture {
    pub fn identity(&self) -> String {
        hash(&("comparison-fixture-1", self))
    }
    pub fn charts(&self) -> [&str; 2] {
        [&self.spec.left.chart, &self.spec.right.chart]
    }
    pub fn dataset_ids(&self) -> [String; 2] {
        [&self.spec.left, &self.spec.right].map(|input| hash(&("viz-comparison-table-1", input)))
    }
}

fn evidence_for(
    report: &Report,
    name: &str,
    fixture: &ComparisonFixture,
) -> VizResult<ComparisonEvidence> {
    if !valid_label(name, 128)
        || fixture.datasets.iter().any(|name| !valid_label(name, 128))
        || fixture.datasets[0] == fixture.datasets[1]
        || fixture.spec.left.chart == fixture.spec.right.chart
        || fixture.spec.shared != [true; 2]
    {
        return Err(bad(
            name,
            "comparison fixtures require two named datasets, distinct charts and two shared axes",
        ));
    }
    if fixture.keys.is_empty()
        || fixture.keys.len() > 25_000
        || fixture.keys.iter().any(|key| !valid_label(key, 256))
        || !fixture.keys.windows(2).all(|pair| pair[0] < pair[1])
    {
        return Err(bad(
            name,
            "give a nonempty, strictly sorted list of expected paired keys",
        ));
    }
    if fixture
        .charts()
        .into_iter()
        .any(|chart| !report.facts.contains_key(chart))
    {
        return Err(bad(name, "both comparison charts must be checked"));
    }
    let definitions = fixture.charts().map(|chart| report.facts[chart].id.clone());
    let fixture_id = fixture.identity();
    Ok(ComparisonEvidence {
        key: hash(&(
            "multiview-evidence-1",
            &*CHECKER,
            env!("VIZ_PAIR_IMPLEMENTATION"),
            &fixture_id,
            &definitions,
        )),
        fixture: fixture_id,
        charts: fixture.charts().map(str::to_owned),
        definitions,
        datasets: fixture.dataset_ids(),
        membership: hash(&("comparison-membership-1", &fixture.keys)),
        matched: fixture.keys.len(),
        units: fixture.units.clone(),
        scope: "finite_keyed_reference_pair",
        reused: false,
    })
}

pub fn evaluate(
    program: &Program,
    report: &Report,
    name: &str,
    fixture: &ComparisonFixture,
) -> VizResult<(ComparisonEvidence, Comparison)> {
    let evidence = evidence_for(report, name, fixture)?;
    let result = check_projection(program, report, name, fixture)?;
    Ok((evidence, result))
}

fn check_projection(
    program: &Program,
    report: &Report,
    name: &str,
    fixture: &ComparisonFixture,
) -> VizResult<Comparison> {
    let result = compare(program, report, &fixture.spec).map_err(|error| error.at(name))?;
    if result.left.units != fixture.units {
        return Err(Diagnostic::new(
            "E_COMPARE_UNIT",
            "paired charts changed the pinned axis units",
        )
        .at(name)
        .details(json!({"expected":fixture.units,"actual":result.left.units})));
    }
    let paired = result
        .left
        .peer
        .iter()
        .zip(&result.left.keys)
        .filter_map(|(peer, key)| peer.is_some().then_some(key.as_str()))
        .collect::<BTreeSet<_>>();
    if result.only_left != 0
        || result.only_right != 0
        || !paired
            .iter()
            .copied()
            .eq(fixture.keys.iter().map(String::as_str))
    {
        return Err(bad(
            name,
            "visible keys must match the pinned membership on both sides",
        )
        .details(json!({
            "expected_count":fixture.keys.len(), "matched":result.matched,
            "only_left":result.only_left,"only_right":result.only_right,
            "first_missing":fixture.keys.iter().find(|key| !paired.contains(key.as_str())),
            "first_unexpected":paired.iter().find(|key| fixture.keys.binary_search_by(|value| value.as_str().cmp(key)).is_err()),
        })));
    }
    Ok(result)
}

pub fn check(
    program: &Program,
    report: &Report,
    name: &str,
    fixture: &ComparisonFixture,
) -> VizResult<ComparisonEvidence> {
    check_cached(program, report, name, fixture, &())
}

/// The evidence cache must come from completed checks in the local store.
pub fn check_cached(
    program: &Program,
    report: &Report,
    name: &str,
    fixture: &ComparisonFixture,
    cache: &impl Evidence,
) -> VizResult<ComparisonEvidence> {
    let mut evidence = evidence_for(report, name, fixture)?;
    evidence.reused = cache.contains(&evidence.key)?;
    if !evidence.reused {
        check_projection(program, report, name, fixture)?;
    }
    Ok(evidence)
}
