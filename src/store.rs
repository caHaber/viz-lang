use crate::architecture::{self, ArchitecturePolicy};
use crate::multiview::{
    self, ComparisonEvidence, ComparisonFixture, ComparisonGuard, ComparisonTransition,
};
use crate::{
    Artifact, BuildEvidence, Patch, ReviewArtifact, VisualEvidence, VisualRule,
    artifacts::check_targets, check_rules, visual_rules::check_rule,
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};
use viz_lang_compiler::*;

mod requirement_review;

const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS revision(
    rev INTEGER PRIMARY KEY, base INTEGER NOT NULL, kind TEXT NOT NULL, reason TEXT NOT NULL,
    checker TEXT NOT NULL, created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS projection_cost(key TEXT PRIMARY KEY, bytes INTEGER NOT NULL, tokens INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS target_cache(key TEXT PRIMARY KEY, descriptor TEXT NOT NULL, module BLOB NOT NULL, digest TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS object(id TEXT PRIMARY KEY, ast TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS binding(
    rev INTEGER NOT NULL REFERENCES revision(rev), name TEXT NOT NULL,
    id TEXT NOT NULL REFERENCES object(id), refs TEXT NOT NULL, fact TEXT NOT NULL,
    PRIMARY KEY(rev,name));
CREATE TABLE IF NOT EXISTS evidence(key TEXT PRIMARY KEY, rev INTEGER NOT NULL REFERENCES revision(rev));
CREATE TABLE IF NOT EXISTS revision_evidence(
    rev INTEGER PRIMARY KEY REFERENCES revision(rev), manifest TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS architecture_policy(rev INTEGER PRIMARY KEY REFERENCES revision(rev), policy TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS comparison_fixture(rev INTEGER NOT NULL REFERENCES revision(rev), name TEXT NOT NULL, fixture TEXT NOT NULL, PRIMARY KEY(rev,name));
CREATE TABLE IF NOT EXISTS visual_rule(rev INTEGER NOT NULL REFERENCES revision(rev), name TEXT NOT NULL, rule TEXT NOT NULL, PRIMARY KEY(rev,name));
";

pub struct Store(Connection);

#[derive(Default, Debug)]
pub struct Snapshot {
    pub revision: i64,
    pub checker: String,
    pub program: Program,
    pub facts: BTreeMap<String, Fact>,
    pub rules: BTreeMap<String, VisualRule>,
    pub comparison_fixtures: BTreeMap<String, ComparisonFixture>,
    pub architecture: Option<ArchitecturePolicy>,
}

#[derive(Serialize, Debug)]
pub struct Receipt {
    pub base: i64,
    pub head_before: i64,
    pub committed: Option<i64>,
    /// Policy identities before and after checking this candidate.
    pub architecture_before: Option<String>,
    pub architecture_after: Option<String>,
    pub edited: Vec<String>,
    pub affected: Vec<String>,
    pub typechecked: Vec<String>,
    pub reused_types: usize,
    pub laws: BTreeMap<String, LawEvidence>,
    pub proofs: prove::ProofReport,
    pub rust_imports: Vec<String>,
    pub visual_evidence: BTreeMap<String, VisualEvidence>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub comparison_evidence: BTreeMap<String, ComparisonEvidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_transition: Option<ComparisonTransition>,
    pub targets: BuildEvidence,
    pub visual_changes: BTreeMap<String, Vec<NodeChange>>,
    pub dependency_group_changes: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub visual_graph_diagnostics: BTreeMap<String, Value>,
    pub visual_fixture_key_changes: BTreeMap<String, Value>,
    /// Resolved dependency edges for changed definitions, keyed by definition.
    pub semantic_dependencies: BTreeMap<String, BTreeMap<String, String>>,
    /// Type-check evidence keys that no longer match changed definitions.
    pub invalidated_evidence: Vec<String>,
    /// Requirements-backed device plans before and after the proposal.
    pub device_plan_changes: BTreeMap<String, Value>,
    /// Public signatures and semantic identities for changed definitions.
    pub definition_changes: BTreeMap<String, Value>,
    /// Contracts, performance clauses, and attached visual requirements touched.
    pub invalidated_requirements: BTreeMap<String, Value>,
    /// Proof-bearing kernels whose semantic identities changed.
    pub invalidated_proofs: Vec<String>,
    /// Evidence identifiers available again in the proposed snapshot, and old
    /// identifiers that the proposal no longer carries.
    pub evidence_reuse: Vec<String>,
    pub evidence_dropped: Vec<String>,
    pub evidence_added: Vec<String>,
    /// Dependency edges whose resolved target identity changed.
    pub changed_dependencies: BTreeMap<String, Value>,
    /// Existing callers affected by a changed definition and their API status.
    pub client_compatibility: BTreeMap<String, Value>,
    /// Old and proposed law/proof evidence keys, keyed by evidence owner.
    pub law_evidence_changes: BTreeMap<String, Value>,
    pub proof_evidence_changes: BTreeMap<String, Value>,
}

// The global cache tracks the first successful check. A revision manifest
// records which keys that snapshot actually uses, including reused keys.
// Type keys already live on the immutable bindings.
#[derive(Default, Serialize, serde::Deserialize)]
struct EvidenceIndex {
    laws: BTreeMap<String, String>,
    proofs: BTreeMap<String, String>,
    visual: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    comparisons: BTreeMap<String, String>,
    portability: BTreeMap<String, String>,
}
impl EvidenceIndex {
    fn save(&self, tx: &Connection, rev: i64, keys: &BTreeSet<String>) -> VizResult<()> {
        tx.execute(
            "INSERT INTO revision_evidence(rev,manifest) VALUES (?,?)",
            params![rev, encode(self)?],
        )
        .map_err(db)?;
        let mut check = tx
            .prepare("INSERT OR IGNORE INTO evidence(key,rev) VALUES (?,?)")
            .map_err(db)?;
        for key in keys {
            check.execute(params![key, rev]).map_err(db)?;
        }
        Ok(())
    }

    fn load(tx: &Connection, rev: i64) -> VizResult<Self> {
        if rev == 0 {
            return Ok(Self::default());
        }
        let row = tx.query_row(
            "SELECT manifest FROM revision_evidence WHERE rev=?1",
            [rev],
            |r| r.get(0),
        );
        match row {
            Ok(data) => decode(data),
            // Snapshots written before manifests only carry type keys.
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Self::default()),
            Err(e) => Err(db(e)),
        }
    }
    fn for_revision(
        report: &Report,
        proofs: &prove::ProofReport,
        visual: &BTreeMap<String, VisualEvidence>,
        comparisons: &BTreeMap<String, ComparisonEvidence>,
    ) -> Self {
        Self {
            laws: report
                .laws
                .iter()
                .map(|(name, e)| (name.clone(), e.key.clone()))
                .collect(),
            proofs: proofs
                .proved
                .iter()
                .map(|(name, e)| (name.clone(), e.key.clone()))
                .collect(),
            visual: visual
                .iter()
                .map(|(name, e)| (name.clone(), e.key.clone()))
                .collect(),
            comparisons: comparisons
                .iter()
                .map(|(name, evidence)| (name.clone(), evidence.key.clone()))
                .collect(),
            portability: report.portability.clone(),
        }
    }
    fn keys(&self, facts: &BTreeMap<String, Fact>) -> BTreeSet<String> {
        facts
            .values()
            .map(|v| &v.check_key)
            .chain(self.laws.values())
            .chain(self.proofs.values())
            .chain(self.visual.values())
            .chain(self.comparisons.values())
            .chain(self.portability.values())
            .cloned()
            .collect()
    }
}
fn key_changes(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> BTreeMap<String, Value> {
    before
        .keys()
        .chain(after.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|n| before.get(*n) != after.get(*n))
        .map(|n| {
            (
                n.clone(),
                json!({"before":before.get(n),"after":after.get(n)}),
            )
        })
        .collect()
}

#[derive(Default, Debug)]
pub struct VisualChanges {
    pub nodes: BTreeMap<String, Vec<NodeChange>>,
    pub groups: BTreeMap<String, BTreeMap<String, Value>>,
    pub diagnostics: BTreeMap<String, Value>,
}

pub(crate) fn graph_at(
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    name: &str,
) -> VizResult<Option<VisualGraph>> {
    match program.get(name).map(|def| &def.body) {
        Some(Body::Chart(_) | Body::Fn(_) | Body::Kernel(_)) => {
            visual_graph(program, facts, name).map(Some)
        }
        _ => Ok(None),
    }
}

pub(crate) fn dependency_group_keys(graph: &VisualGraph) -> BTreeMap<String, String> {
    graph
        .dependency_groups
        .as_ref()
        .map_or_else(BTreeMap::new, |groups| {
            [
                ("data", &groups.data.key),
                ("layout", &groups.layout.key),
                ("eligible_device", &groups.eligible_device.dependencies.key),
                ("presentation", &groups.presentation.key),
            ]
            .into_iter()
            .map(|(name, key)| (name.into(), key.clone()))
            .collect()
        })
}

pub(crate) fn graph_status(graph: &VizResult<Option<VisualGraph>>) -> Value {
    match graph {
        Ok(Some(_)) => json!({"status":"available"}),
        Ok(None) => json!({"status":"missing"}),
        Err(error) => json!({"status":"unavailable","diagnostic":error}),
    }
}

fn optional_nodes(before: Option<&VisualGraph>, after: Option<&VisualGraph>) -> Vec<NodeChange> {
    match (before, after) {
        (Some(before), Some(after)) => classify_changes(before, after),
        (Some(graph), None) => graph
            .nodes
            .values()
            .map(|node| NodeChange {
                id: node.id.clone(),
                change: ChangeKind::Removed,
                before: Some(node.hash.clone()),
                after: None,
            })
            .collect(),
        (None, Some(graph)) => graph
            .nodes
            .values()
            .map(|node| NodeChange {
                id: node.id.clone(),
                change: ChangeKind::Added,
                before: None,
                after: Some(node.hash.clone()),
            })
            .collect(),
        (None, None) => Vec::new(),
    }
}

struct Cache<'a>(&'a Connection);
impl Evidence for Cache<'_> {
    fn contains(&self, key: &str) -> VizResult<bool> {
        self.0
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM evidence WHERE key=?1)",
                [key],
                |r| r.get(0),
            )
            .map_err(db)
    }
}

fn db(e: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("E_STORE", e.to_string())
}
fn decode<T: DeserializeOwned>(s: String) -> VizResult<T> {
    serde_json::from_str(&s).map_err(db)
}
fn encode(value: &impl Serialize) -> VizResult<String> {
    serde_json::to_string(value).map_err(db)
}

fn head(conn: &Connection) -> VizResult<i64> {
    conn.query_row("SELECT coalesce(max(rev),0) FROM revision", [], |r| {
        r.get(0)
    })
    .map_err(db)
}

fn load(conn: &Connection, revision: i64) -> VizResult<Snapshot> {
    load_snapshot(conn, revision, None)
}

fn load_snapshot(
    conn: &Connection,
    revision: i64,
    validated: Option<&Snapshot>,
) -> VizResult<Snapshot> {
    if revision <= 0 || revision > head(conn)? {
        return Err(
            Diagnostic::new("E_REVISION", format!("unknown revision {revision}"))
                .hint("Initialize the store with viz init or check viz history"),
        );
    }
    // In a rebase, both snapshots come from the same read transaction. Reuse
    // only byte-identical binding metadata attached to the same immutable
    // object. A matching semantic ID alone does not bind call names or facts.
    let mut stmt = conn
        .prepare(if validated.is_some() {
            "SELECT base.name, base.id,
            CASE WHEN known.name IS NULL THEN object.ast END,
            CASE WHEN known.name IS NULL THEN base.refs END,
            CASE WHEN known.name IS NULL THEN base.fact END,
            known.name IS NOT NULL
         FROM binding AS base JOIN object ON object.id=base.id
         LEFT JOIN binding AS known ON known.rev=?2 AND known.name=base.name
            AND known.id=base.id AND known.refs=base.refs AND known.fact=base.fact
         WHERE base.rev=?1 ORDER BY base.name"
        } else {
            "SELECT name, binding.id, ast, refs, fact, 0
         FROM binding JOIN object USING(id) WHERE rev=?1 ORDER BY name"
        })
        .map_err(db)?;
    let mut rows = match validated {
        Some(snapshot) => stmt.query([revision, snapshot.revision]),
        None => stmt.query([revision]),
    }
    .map_err(db)?;
    let mut program = Program::new();
    let mut facts = BTreeMap::new();
    while let Some(row) = rows.next().map_err(db)? {
        let name: String = row.get(0).map_err(db)?;
        if row.get::<_, bool>(5).map_err(db)? {
            let snapshot = validated.expect("reused binding belongs to validated snapshot");
            program.insert(name.clone(), snapshot.program[&name].clone());
            facts.insert(name.clone(), snapshot.facts[&name].clone());
            continue;
        }
        let id: String = row.get(1).map_err(db)?;
        let mut d: Def = decode(row.get(2).map_err(db)?)?;
        let refs: Vec<String> = decode(row.get(3).map_err(db)?)?;
        let fact: Fact = decode(row.get(4).map_err(db)?)?;
        if hash(&("viz-lang-1", &d)) != id || fact.id != id {
            return Err(db("object identity mismatch").at(&name));
        }
        d.name.clone_from(&name);
        let mut it = refs.into_iter();
        d.map_calls(|n| *n = it.next().unwrap_or_default());
        if it.next().is_some() || d.calls() != fact.calls {
            return Err(db("inconsistent call references").at(&name));
        }
        facts.insert(name.clone(), fact);
        program.insert(name, d);
    }
    let checker = conn
        .query_row(
            "SELECT checker FROM revision WHERE rev=?1",
            [revision],
            |r| r.get(0),
        )
        .map_err(db)?;
    let mut rules = BTreeMap::new();
    let mut stmt = conn
        .prepare("SELECT name,rule FROM visual_rule WHERE rev=?1 ORDER BY name")
        .map_err(db)?;
    let rows = stmt
        .query_map([revision], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db)?;
    for row in rows {
        let (n, v) = row.map_err(db)?;
        rules.insert(n, decode(v)?);
    }
    let mut comparison_fixtures = BTreeMap::new();
    let mut stmt = conn
        .prepare("SELECT name,fixture FROM comparison_fixture WHERE rev=?1 ORDER BY name")
        .map_err(db)?;
    for row in stmt
        .query_map([revision], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db)?
    {
        let (name, raw) = row.map_err(db)?;
        comparison_fixtures.insert(name, decode(raw)?);
    }
    let architecture = conn
        .query_row(
            "SELECT policy FROM architecture_policy WHERE rev=?1",
            [revision],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?
        .map(decode)
        .transpose()?;
    Ok(Snapshot {
        architecture,
        revision,
        program,
        facts,
        checker,
        rules,
        comparison_fixtures,
    })
}

impl Snapshot {
    pub fn callers(&self, n: &str, recursive: bool) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        loop {
            let size = out.len();
            for (other, fact) in &self.facts {
                if fact.calls.contains(n) || (recursive && !fact.calls.is_disjoint(&out)) {
                    out.insert(other.clone());
                }
            }
            if size == out.len() || !recursive {
                return out;
            }
        }
    }

    pub fn changes(
        &self,
        new: &Program,
        facts: &BTreeMap<String, Fact>,
    ) -> (Vec<String>, Vec<String>) {
        let names: BTreeSet<_> = self.program.keys().chain(new.keys()).collect();
        let mut edited = Vec::new();
        let mut affected = Vec::new();
        for n in names {
            if self.program.get(n) != new.get(n) {
                edited.push(n.clone());
            }
            if self.facts.get(n).map(|f| &f.id) != facts.get(n).map(|f| &f.id) {
                affected.push(n.clone());
            }
        }
        (edited, affected)
    }

    /// Compare graph identities using the current compiler and bundled operations
    /// for both sides. Persisted fixture keys have their own historical query.
    pub fn visual_changes(
        &self,
        program: &Program,
        facts: &BTreeMap<String, Fact>,
        affected: &[String],
    ) -> VisualChanges {
        let mut changes = VisualChanges::default();
        for name in affected {
            let before = graph_at(&self.program, &self.facts, name);
            let after = graph_at(program, facts, name);
            let (Ok(before), Ok(after)) = (&before, &after) else {
                changes.diagnostics.insert(
                    name.clone(),
                    json!({"before":graph_status(&before),"after":graph_status(&after)}),
                );
                continue;
            };
            let nodes = optional_nodes(before.as_ref(), after.as_ref());
            if !nodes.is_empty() {
                changes.nodes.insert(name.clone(), nodes);
            }
            let before_keys = before
                .as_ref()
                .map(dependency_group_keys)
                .unwrap_or_default();
            let after_keys = after
                .as_ref()
                .map(dependency_group_keys)
                .unwrap_or_default();
            let mut groups = key_changes(&before_keys, &after_keys);
            for change in groups.values_mut() {
                change["change"] = json!(if change["before"].is_null() {
                    ChangeKind::Added
                } else if change["after"].is_null() {
                    ChangeKind::Removed
                } else {
                    ChangeKind::Changed
                });
            }
            if !groups.is_empty() {
                changes.groups.insert(name.clone(), groups);
            }
        }
        changes
    }
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> VizResult<Self> {
        let mut conn = Connection::open(path).map_err(db)?;
        // SQLite's default busy backoff can leave every other agent asleep
        // after a small commit. Keep a bounded delay for short write queues.
        conn.busy_handler(Some(|attempt| {
            if attempt >= 5000 {
                return false;
            }
            std::thread::sleep(Duration::from_micros(1_000 + (attempt as u64 % 5) * 1_000));
            true
        }))
        .map_err(db)?;
        conn.execute_batch("PRAGMA foreign_keys=ON;").map_err(db)?;
        conn.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self(conn))
    }

    /// Open an initialized project without schema or evidence writes.
    pub fn open_read_only(path: impl AsRef<Path>) -> VizResult<Self> {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map(Self)
            .map_err(db)
    }

    pub fn snapshot(&self, rev: Option<i64>) -> VizResult<Snapshot> {
        load(&self.0, rev.unwrap_or(head(&self.0)?))
    }

    /// Compare the fixture evidence actually recorded on two checked revisions.
    pub fn visual_fixture_key_changes(
        &self,
        before: i64,
        after: i64,
    ) -> VizResult<BTreeMap<String, Value>> {
        let head = head(&self.0)?;
        for revision in [before, after] {
            if !(1..=head).contains(&revision) {
                return Err(Diagnostic::new(
                    "E_REVISION",
                    format!("unknown revision {revision}"),
                ));
            }
        }
        let before = EvidenceIndex::load(&self.0, before)?;
        let after = EvidenceIndex::load(&self.0, after)?;
        Ok(key_changes(&before.visual, &after.visual))
    }

    /// Resolve an exact, fully previewed candidate without publishing.
    pub fn proposal(&self, patch: &Patch) -> VizResult<Snapshot> {
        Ok(self.checked_proposal(patch)?.1)
    }

    /// Compute both snapshots under the same read transaction and full
    /// publication gates, without writing to the store or evidence cache.
    pub fn checked_proposal(&self, patch: &Patch) -> VizResult<(Snapshot, Snapshot)> {
        let tx = self.0.unchecked_transaction().map_err(db)?;
        let result = Self::submit_transaction(tx, patch, Action::Preview, None)?;
        Ok((result.before, result.after))
    }

    /// Run the full publication preview and retain its selected target and proofs for drawing.
    pub fn checked_review(&self, patch: &Patch, chart: &str) -> VizResult<CheckedReview> {
        let tx = self.0.unchecked_transaction().map_err(db)?;
        let result = Self::submit_transaction(tx, patch, Action::Preview, Some(chart))?;
        Ok(CheckedReview {
            before: result.before,
            after: result.after,
            candidate_proofs: result.receipt.proofs,
            candidate_targets: result.receipt.targets,
            candidate_artifact: result.selected_target,
        })
    }

    /// Revalidate a baseline from an older checker before using any artifacts.
    pub fn review_baseline(&self, snapshot: &mut Snapshot) -> VizResult<prove::ProofReport> {
        if snapshot.checker != *CHECKER {
            let cache = Cache(&self.0);
            let report = verify_with(&snapshot.program, &cache)?;
            check_rules(&snapshot.program, &report.facts, &snapshot.rules, &cache)?;
            multiview::check_all(
                &snapshot.program,
                &report,
                &snapshot.comparison_fixtures,
                &cache,
            )?;
            snapshot.facts = report.facts;
            snapshot.checker = CHECKER.clone();
        }
        architecture::enforce(
            snapshot.revision,
            &snapshot.program,
            &snapshot.facts,
            snapshot.architecture.as_ref(),
        )?;
        self.proofs(snapshot)
    }

    /// Select an artifact for an already checked snapshot without publishing it.
    pub fn review_artifact(
        &self,
        snapshot: &Snapshot,
        name: &str,
        cold: bool,
    ) -> VizResult<ReviewArtifact> {
        if snapshot.checker != *CHECKER {
            return Err(db(
                "review artifact requires a snapshot checked by this compiler",
            ));
        }
        if !cold && let Some(artifact) = Artifact::load_cached(&self.0, &snapshot.facts, name)? {
            return Ok(ReviewArtifact {
                artifact,
                source: "sqlite_cache",
                cold_ms: None,
            });
        }
        ReviewArtifact::build(&snapshot.program, &snapshot.facts, name, "targeted_build")
    }

    /// Review the current requirements of one chart against a candidate.
    /// This scope covers named native fixtures and does not run all gates.
    pub fn review_fixtures(&self, patch: &Patch, chart: &str) -> VizResult<Value> {
        if patch.mode != crate::Mode::Implementation {
            return Err(Diagnostic::new(
                "E_POLICY",
                "fixture review requires an implementation proposal",
            ));
        }
        if let Some(guard) = &patch.studio
            && guard.name != chart
        {
            return Err(Diagnostic::new(
                "E_PREVIEW_DATA",
                "fixture review needs the same chart as the Studio preview",
            )
            .at(chart)
            .details(json!({"expected_chart":guard.name,"observed_chart":chart})));
        }
        let tx = self.0.unchecked_transaction().map_err(db)?;
        let current = load(&tx, head(&tx)?)?;
        if !matches!(
            current.program.get(chart).map(|def| &def.body),
            Some(Body::Chart(_))
        ) {
            return Err(Diagnostic::new("E_CHART", "expected an existing chart").at(chart));
        }
        let candidate = resolve_candidate(&tx, patch, &current, false)?;
        let (report, _) = check_candidate(
            &tx,
            patch,
            &current,
            &candidate,
            current.architecture.as_ref(),
        )?;
        let rechecked = (current.checker != *CHECKER)
            .then(|| verify_with(&current.program, &Cache(&tx)))
            .transpose()?;
        let before_facts = rechecked
            .as_ref()
            .map_or(&current.facts, |report| &report.facts);
        let mut fixtures = BTreeMap::new();
        for (name, rule) in current.rules.iter().filter(|(_, rule)| rule.chart == chart) {
            let lane = |result: VizResult<VisualEvidence>| match result {
                Ok(evidence) => json!({"status":"passed","evidence":evidence}),
                Err(error) => json!({"status":"failed","diagnostic":error}),
            };
            fixtures.insert(name, json!({
                "rule_id":rule.identity(), "dataset_hash":crate::visual_dataset_hash(&rule.rows, &rule.categories),
                "before":lane(check_rule(&current.program, before_facts, name, rule, &())),
                "after":lane(check_rule(&candidate, &report.facts, name, rule, &())),
            }));
        }
        let status = if fixtures.is_empty() {
            "no_fixtures"
        } else if fixtures.values().any(|lanes| {
            lanes["before"]["status"] == "failed" || lanes["after"]["status"] == "failed"
        }) {
            "failed"
        } else {
            "passed"
        };
        Ok(json!({
            "scope":"named_native_visual_fixtures", "status":status, "chart":chart,
            "base":patch.base, "head_before":current.revision, "checker":&*CHECKER,
            "definition":{"before":before_facts[chart].id,"after":report.facts.get(chart).map(|f| &f.id)},
            "rules":current.chart_rules_id(chart), "fixtures":fixtures, "committed":Value::Null,
        }))
    }

    /// Seal a typed pair edit against the exact head on which it passed preview.
    pub fn guard_comparison(
        &mut self,
        name: &str,
        patch: &Patch,
        allow_peer_rebase: bool,
    ) -> VizResult<Patch> {
        if patch.comparison.is_some() {
            return Err(
                Diagnostic::new("E_PATCH", "comparison proposal already has a guard").at(name),
            );
        }
        let before = self.snapshot(Some(patch.base))?;
        let fixture = before.comparison_fixtures.get(name).ok_or_else(|| {
            Diagnostic::new("E_COMPARE_FIXTURE", "unknown pinned comparison").at(name)
        })?;
        multiview::validate_scope(patch, name, fixture)?;
        if before.checker != *CHECKER {
            return Err(Diagnostic::new(
                "E_STALE",
                "recheck the project before guarding a comparison",
            )
            .at(name));
        }
        let preview = self.preview(patch)?;
        if preview.head_before != patch.base {
            return Err(Diagnostic::new(
                "E_STALE",
                "preview must start from the inspected comparison revision",
            )
            .at(name)
            .details(json!({"base":patch.base,"head":preview.head_before})));
        }
        let after = &preview.comparison_evidence[name];
        let mut patch = patch.clone();
        patch.comparison = Some(ComparisonGuard {
            name: name.to_owned(),
            checker: before.checker.clone(),
            fixture: after.fixture.clone(),
            datasets: after.datasets.clone(),
            chart_requirements: Some(fixture.charts().map(|chart| before.chart_rules_id(chart))),
            before: after
                .charts
                .clone()
                .map(|chart| before.facts[&chart].id.clone()),
            after: after.definitions.clone(),
            allow_peer_rebase,
        });
        Ok(patch)
    }

    /// Validate integer chart kernels under the current solver before using
    /// a checked snapshot. Reading a snapshot never publishes new evidence.
    pub fn proofs(&self, snapshot: &Snapshot) -> VizResult<prove::ProofReport> {
        prove::chart_gate(&snapshot.program, &snapshot.facts, &Cache(&self.0))
    }

    /// Return the checked module without emitting WGSL or Wasm again.
    pub fn target(&self, snapshot: &Snapshot, name: &str) -> VizResult<Artifact> {
        if snapshot.checker != *CHECKER {
            return Err(db(
                "recheck this snapshot with the current compiler before loading targets",
            ));
        }
        Artifact::load(&self.0, &snapshot.program, &snapshot.facts, name)
    }

    pub fn history(&self) -> VizResult<Vec<Value>> {
        let mut stmt = self
            .0
            .prepare("SELECT rev,base,kind,reason,checker,created FROM revision ORDER BY rev DESC")
            .map_err(db)?;
        stmt.query_map([], |r| {
            Ok(json!({
                "revision":r.get::<_,i64>(0)?, "base":r.get::<_,i64>(1)?,
                "kind":r.get::<_,String>(2)?, "reason":r.get::<_,String>(3)?,
                "checker":r.get::<_,String>(4)?, "utc":r.get::<_,String>(5)?
            }))
        })
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)
    }

    pub fn init(&mut self, source: &str) -> VizResult<Receipt> {
        self.submit(&Patch::put(0, source), Action::Init)
    }

    pub fn preview(&mut self, patch: &Patch) -> VizResult<Receipt> {
        self.submit(patch, Action::Preview)
    }

    pub fn apply(&mut self, patch: &Patch) -> VizResult<Receipt> {
        self.submit(patch, Action::Apply)
    }

    pub fn import(&mut self, base: i64, source: &str) -> VizResult<Receipt> {
        self.submit(&Patch::put(base, source), Action::Import)
    }

    fn submit(&mut self, patch: &Patch, action: Action) -> VizResult<Receipt> {
        // Hold the writer reservation across rebase, validation and publication.
        // Previews use a read transaction and never write evidence.
        let preview = action == Action::Preview;
        let behavior = if preview {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        };
        let tx = self.0.transaction_with_behavior(behavior).map_err(db)?;
        Ok(Self::submit_transaction(tx, patch, action, None)?.receipt)
    }

    fn submit_transaction(
        tx: Transaction<'_>,
        patch: &Patch,
        action: Action,
        review_chart: Option<&str>,
    ) -> VizResult<Submission> {
        let preview = action == Action::Preview;
        let rev = head(&tx)?;
        let (current, candidate, kind, assertion_edit) = if action == Action::Init {
            if rev != 0 {
                return Err(Diagnostic::new("E_EXISTS", "store already initialized"));
            }
            (
                Snapshot::default(),
                parse(&patch.put)?,
                "init".to_owned(),
                None,
            )
        } else {
            let current = load(&tx, rev)?;
            let assertion_edit = requirement_review::materialize_assertion_edit(patch, &current)?;
            let candidate = resolve_candidate(&tx, patch, &current, action == Action::Import)?;
            let kind = if action == Action::Import {
                "import".into()
            } else {
                json!(patch.mode).as_str().unwrap().into()
            };
            (current, candidate, kind, assertion_edit)
        };
        let mut rules = current.rules.clone();
        for (n, r) in &patch.visual_rules {
            if let Some(rule) = r {
                rules.insert(n.clone(), rule.clone());
            } else {
                rules.remove(n);
            }
        }
        let has_assertion_edit = assertion_edit.is_some();
        if let Some((name, rule)) = assertion_edit {
            rules.insert(name, rule);
        }
        let architecture = patch.proposed_architecture(&current);
        let architecture_before = current.architecture.as_ref().map(ArchitecturePolicy::id);
        let (report, architecture_after) =
            check_candidate(&tx, patch, &current, &candidate, architecture.as_ref())?;
        let visual_evidence = check_rules(&candidate, &report.facts, &rules, &Cache(&tx))?;
        let comparison_fixtures = next_comparisons(&current, patch);
        let comparison_evidence =
            multiview::check_all(&candidate, &report, &comparison_fixtures, &Cache(&tx))?;
        let comparison_transition = patch
            .comparison
            .as_ref()
            .map(|guard| guard.checked_transition(patch, &current, &comparison_evidence))
            .transpose()?;
        let proofs = prove::chart_gate(&candidate, &report.facts, &Cache(&tx))?;
        let previous = EvidenceIndex::load(&tx, rev)?;
        let next =
            EvidenceIndex::for_revision(&report, &proofs, &visual_evidence, &comparison_evidence);
        let (edited, affected) = current.changes(&candidate, &report.facts);
        let semantic_dependencies = affected
            .iter()
            .filter_map(|n| {
                report.facts.get(n).map(|f| {
                    (
                        n.clone(),
                        f.calls
                            .iter()
                            .filter_map(|dep| {
                                report.facts.get(dep).map(|d| (dep.clone(), d.id.clone()))
                            })
                            .collect(),
                    )
                })
            })
            .collect();
        let mut invalidated_evidence = Vec::new();
        let new_keys = next.keys(&report.facts);
        let old_keys = previous.keys(&current.facts);
        for n in &affected {
            if let Some(f) = current.facts.get(n)
                && !new_keys.contains(&f.check_key)
            {
                invalidated_evidence.push(f.check_key.clone());
            }
        }
        invalidated_evidence.sort();
        invalidated_evidence.dedup();
        let evidence_reuse = old_keys.intersection(&new_keys).cloned().collect();
        let evidence_dropped = old_keys.difference(&new_keys).cloned().collect();
        let evidence_added = new_keys.difference(&old_keys).cloned().collect();
        let mut changed_dependencies = BTreeMap::new();
        let mut client_compatibility = BTreeMap::new();
        let law_evidence_changes = key_changes(&previous.laws, &next.laws);
        let proof_evidence_changes = key_changes(&previous.proofs, &next.proofs);
        for n in &affected {
            let before = current
                .facts
                .get(n)
                .map(|f| {
                    f.calls
                        .iter()
                        .filter_map(|d| current.facts.get(d).map(|f| (d.clone(), f.id.clone())))
                        .collect::<BTreeMap<_, _>>()
                })
                .unwrap_or_default();
            let after = report
                .facts
                .get(n)
                .map(|f| {
                    f.calls
                        .iter()
                        .filter_map(|d| report.facts.get(d).map(|f| (d.clone(), f.id.clone())))
                        .collect::<BTreeMap<_, _>>()
                })
                .unwrap_or_default();
            if before != after {
                changed_dependencies.insert(n.clone(), json!({"before":before,"after":after}));
            }
            if current.program.contains_key(n) {
                let old_sig = current.facts.get(n).map(|f| &f.signature);
                let new_sig = report.facts.get(n).map(|f| &f.signature);
                client_compatibility.insert(
                    n.clone(),
                    json!({
                        "exists_before": true,
                        "exists_after": candidate.contains_key(n),
                        "signature_before": old_sig,
                        "signature_after": new_sig,
                        "compatible": candidate.contains_key(n) && old_sig == new_sig
                    }),
                );
            }
        }
        let (targets, selected_target) =
            check_targets(&tx, &candidate, &report.facts, !preview, review_chart)?;
        if !edited.is_empty() || current.checker != *CHECKER {
            check_projection(&tx, &candidate, !preview)?;
        }
        let mut visual = current.visual_changes(&candidate, &report.facts, &affected);
        visual.nodes.retain(|name, _| {
            matches!(
                current.program.get(name).map(|d| &d.body),
                Some(Body::Chart(_))
            ) || matches!(candidate.get(name).map(|d| &d.body), Some(Body::Chart(_)))
        });
        let visual_fixture_key_changes = key_changes(&previous.visual, &next.visual);
        let mut device_plan_changes = BTreeMap::new();
        let definition_changes = edited.iter().map(|n| (n.clone(), json!({
            "before":current.facts.get(n).map(|f|json!({"signature":f.signature,"id":f.id})),
            "after":report.facts.get(n).map(|f|json!({"signature":f.signature,"id":f.id}))
        }))).collect();
        let invalidated_requirements = affected.iter().map(|n| {
            let before=current.program.get(n); let after=candidate.get(n);
            (n.clone(),json!({
                "before_contracts":before.map(|d|json!({"requires":d.requires,"ensures":d.ensures})),
                "after_contracts":after.map(|d|json!({"requires":d.requires,"ensures":d.ensures})),
                "before_performance":before.and_then(|d|if let Body::Chart(p)=&d.body{p.performance.as_ref()}else{None}),
                "after_performance":after.and_then(|d|if let Body::Chart(p)=&d.body{p.performance.as_ref()}else{None}),
                "visual_rules":current.rules.iter().filter(|(_,r)|r.chart==*n).map(|(k,_)|k).collect::<Vec<_>>()
            }))
        }).collect();
        let invalidated_proofs = proof_evidence_changes
            .keys()
            .filter(|name| previous.proofs.contains_key(*name))
            .cloned()
            .collect();
        for (key, rule) in &current.rules {
            if affected.iter().any(|n| n == &rule.chart) {
                let before = crate::device_plan(&current.program, &current.facts, rule).ok();
                let after = crate::device_plan(&candidate, &report.facts, rule).ok();
                device_plan_changes.insert(key.clone(), json!({"before":before,"after":after}));
            }
        }
        let rules_changed = has_assertion_edit
            || patch.visual_rules.keys().any(|name| {
                rules.get(name).map(VisualRule::identity)
                    != current.rules.get(name).map(VisualRule::identity)
            });
        let comparisons_changed = patch.comparison_fixtures.keys().any(|name| {
            comparison_fixtures
                .get(name)
                .map(ComparisonFixture::identity)
                != current
                    .comparison_fixtures
                    .get(name)
                    .map(ComparisonFixture::identity)
        });
        let changed = !edited.is_empty()
            || rules_changed
            || comparisons_changed
            || current.architecture != architecture;
        let revalidated = !changed
            && action == Action::Apply
            && (current.checker != *CHECKER || old_keys != new_keys);
        let committed = if preview || !(changed || revalidated) {
            None
        } else {
            persist(
                &tx,
                patch,
                if revalidated { "recheck" } else { &kind },
                &candidate,
                &report.facts,
                &rules,
                &current,
            )?;
            if let Some(policy) = architecture.as_ref() {
                tx.execute(
                    "INSERT INTO architecture_policy(rev,policy) VALUES (?,?)",
                    params![rev + 1, encode(policy)?],
                )
                .map_err(db)?;
            }
            {
                let mut put = tx
                    .prepare("INSERT INTO comparison_fixture(rev,name,fixture) VALUES (?,?,?)")
                    .map_err(db)?;
                for (name, fixture) in &comparison_fixtures {
                    put.execute(params![rev + 1, name, encode(fixture)?])
                        .map_err(db)?;
                }
            }
            next.save(&tx, rev + 1, &new_keys)?;
            tx.commit().map_err(db)?;
            Some(rev + 1)
        };
        let receipt = Receipt {
            base: patch.base,
            head_before: rev,
            architecture_before,
            architecture_after,
            committed,
            edited,
            affected,
            typechecked: report.checked,
            reused_types: report.reused.len(),
            targets,
            laws: report.laws,
            proofs,
            rust_imports: candidate
                .values()
                .filter(|d| matches!(d.body, Body::Rust(_)))
                .map(|d| d.name.clone())
                .collect(),
            visual_evidence,
            comparison_evidence,
            comparison_transition,
            visual_changes: visual.nodes,
            dependency_group_changes: visual.groups,
            visual_graph_diagnostics: visual.diagnostics,
            visual_fixture_key_changes,
            semantic_dependencies,
            invalidated_evidence,
            device_plan_changes,
            definition_changes,
            invalidated_requirements,
            invalidated_proofs,
            evidence_reuse,
            evidence_dropped,
            evidence_added,
            changed_dependencies,
            client_compatibility,
            law_evidence_changes,
            proof_evidence_changes,
        };
        let after = Snapshot {
            revision: rev,
            checker: CHECKER.clone(),
            program: candidate,
            facts: report.facts,
            rules,
            comparison_fixtures,
            architecture,
        };
        Ok(Submission {
            receipt,
            before: current,
            after,
            selected_target,
        })
    }
}

struct Submission {
    receipt: Receipt,
    before: Snapshot,
    after: Snapshot,
    selected_target: Option<ReviewArtifact>,
}

pub struct CheckedReview {
    pub before: Snapshot,
    pub after: Snapshot,
    pub candidate_proofs: prove::ProofReport,
    pub candidate_targets: BuildEvidence,
    pub candidate_artifact: Option<ReviewArtifact>,
}

fn resolve_candidate(
    connection: &Connection,
    patch: &Patch,
    current: &Snapshot,
    replace: bool,
) -> VizResult<Program> {
    let base = if patch.base == current.revision {
        current
    } else {
        &load_snapshot(connection, patch.base, Some(current))?
    };
    patch.candidate(base, current, replace)
}

fn check_candidate(
    connection: &Connection,
    patch: &Patch,
    current: &Snapshot,
    candidate: &Program,
    architecture: Option<&ArchitecturePolicy>,
) -> VizResult<(Report, Option<String>)> {
    if candidate.is_empty() {
        return Err(Diagnostic::new(
            "E_EMPTY",
            "a snapshot must contain at least one definition",
        ));
    }
    let report = verify_with(candidate, &Cache(connection))?;
    patch.check_preview(&report)?;
    let architecture =
        architecture::enforce(current.revision, candidate, &report.facts, architecture)?;
    Ok((report, architecture))
}

#[derive(PartialEq)]
enum Action {
    Init,
    Preview,
    Apply,
    Import,
}

fn next_comparisons(current: &Snapshot, patch: &Patch) -> BTreeMap<String, ComparisonFixture> {
    let mut comparisons = current.comparison_fixtures.clone();
    for (name, fixture) in &patch.comparison_fixtures {
        if let Some(fixture) = fixture {
            comparisons.insert(name.clone(), fixture.clone());
        } else {
            comparisons.remove(name);
        }
    }
    comparisons
}

fn persist(
    tx: &Connection,
    patch: &Patch,
    kind: &str,
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    rules: &BTreeMap<String, VisualRule>,
    current: &Snapshot,
) -> VizResult<()> {
    let rev = current.revision + 1;
    tx.execute(
        "INSERT INTO revision(rev,base,kind,reason,checker) VALUES (?,?,?,?,?)",
        params![rev, patch.base, kind, patch.reason, &*CHECKER],
    )
    .map_err(db)?;
    let mut object = tx
        .prepare("INSERT OR IGNORE INTO object(id,ast) VALUES (?,?)")
        .map_err(db)?;
    let mut binding = tx
        .prepare("INSERT INTO binding(rev,name,id,refs,fact) VALUES (?,?,?,?,?)")
        .map_err(db)?;
    let mut copy_binding = tx
        .prepare_cached(
            "INSERT INTO binding(rev,name,id,refs,fact)
             SELECT ?1,name,id,refs,fact FROM binding WHERE rev=?2 AND name=?3",
        )
        .map_err(db)?;
    let mut vr = tx
        .prepare("INSERT INTO visual_rule(rev,name,rule) VALUES (?,?,?)")
        .map_err(db)?;
    for (n, r) in rules {
        vr.execute(params![rev, n, encode(r)?]).map_err(db)?;
    }
    for (n, d) in p {
        let fact = &facts[n];
        if current.checker == *CHECKER
            && current.program.get(n) == Some(d)
            && current.facts.get(n) == Some(fact)
        {
            let copied = copy_binding
                .execute(params![rev, current.revision, n])
                .map_err(db)?;
            if copied != 1 {
                return Err(db("previous binding is missing").at(n));
            }
            continue;
        }
        let mut ast = d.clone();
        ast.name.clear();
        let mut refs = Vec::new();
        ast.map_calls(|target| {
            refs.push(target.clone());
            target.clone_from(&facts[target].id);
        });
        object
            .execute(params![fact.id, encode(&ast)?])
            .map_err(db)?;
        binding
            .execute(params![rev, n, fact.id, encode(&refs)?, encode(fact)?])
            .map_err(db)?;
    }
    Ok(())
}

fn check_projection(tx: &Connection, program: &Program, publish: bool) -> VizResult<()> {
    use rusqlite::OptionalExtension;
    let mut total = (program.len().saturating_sub(1), 0usize);
    let mut get = tx
        .prepare_cached("SELECT bytes,tokens FROM projection_cost WHERE key=?")
        .map_err(db)?;
    let mut insert = tx
        .prepare_cached("INSERT INTO projection_cost VALUES(?,?,?)")
        .map_err(db)?;
    for d in program.values() {
        let key = hash(&("projection-v1", &*CHECKER, d));
        let cached = get
            .query_row([&key], |row| {
                Ok((
                    row.get::<_, u32>(0)? as usize,
                    row.get::<_, u32>(1)? as usize,
                ))
            })
            .optional()
            .map_err(db)?;
        let cost = if let Some(cost) = cached {
            cost
        } else {
            let pair = projection_cost(d)?;
            if publish {
                insert
                    .execute(params![&key, pair.0 as i64, pair.1 as i64])
                    .map_err(db)?;
            }
            pair
        };
        total.0 = total.0.saturating_add(cost.0);
        total.1 = total.1.saturating_add(cost.1);
        check_projection_cost(total.0, total.1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebase_binding_reuse_checks_names_and_fact_metadata() {
        let mut store = Store::open(":memory:").unwrap();
        store.init("fn first()->i64 {1} fn second()->i64 {1} pub fn caller()->i64 {first()} fn other()->i64 {2}").unwrap();
        store.apply(&Patch::put(1, "fn other()->i64 {3}")).unwrap();
        let head = store.snapshot(None).unwrap();
        assert_eq!(head.facts["first"].id, head.facts["second"].id);

        // The same object identity can be associated with a different call
        // alias. Its persisted binding and stale witness must still differ.
        let mut alias = head.facts["caller"].clone();
        alias.calls = BTreeSet::from(["second".into()]);
        store
            .0
            .execute(
                "UPDATE binding SET refs=?1,fact=?2 WHERE rev=1 AND name='caller'",
                params!["[\"second\"]", encode(&alias).unwrap()],
            )
            .unwrap();
        let historical = store.snapshot(Some(1)).unwrap();
        assert_eq!(historical.facts["caller"].id, head.facts["caller"].id);
        assert_ne!(historical.program["caller"], head.program["caller"]);
        let mut patch = Patch::put(1, "fn extra()->i64 {4}");
        patch.read.insert("caller".into());
        let stale = store.preview(&patch).unwrap_err();
        assert_eq!(stale.code, "E_STALE");
        assert_eq!(stale.definition.as_deref(), Some("caller"));

        // A corrupted binding would fail a normal load and must also fail
        // before rebase guards or evidence reuse can proceed.
        store
            .0
            .execute(
                "UPDATE binding SET refs='[]' WHERE rev=1 AND name='caller'",
                [],
            )
            .unwrap();
        let failed_load = store.snapshot(Some(1)).unwrap_err();
        assert_eq!(failed_load.code, "E_STORE");
        assert_eq!(store.preview(&patch).unwrap_err(), failed_load);
        assert_eq!(store.snapshot(None).unwrap().revision, 2);
    }

    #[test]
    fn explicit_apply_revalidates_an_older_checker_without_source_changes() {
        let mut store = Store::open(":memory:").unwrap();
        store.init("pub fn reading()->i64 {3}").unwrap();
        store
            .0
            .execute(
                "UPDATE revision SET checker = 'previous-checker' WHERE rev = 1",
                [],
            )
            .unwrap();
        let patch = Patch::put(1, "");
        let preview = store.preview(&patch).unwrap();
        assert_eq!(preview.committed, None);
        assert_eq!(store.snapshot(None).unwrap().checker, "previous-checker");

        let applied = store.apply(&patch).unwrap();
        assert_eq!(applied.committed, Some(2));
        assert!(applied.edited.is_empty());
        let previous = store.snapshot(Some(1)).unwrap();
        let current = store.snapshot(None).unwrap();
        assert_eq!(previous.checker, "previous-checker");
        assert_eq!(current.checker, *CHECKER);
        assert_eq!(current.program, previous.program);
        assert_eq!(store.apply(&Patch::put(2, "")).unwrap().committed, None);
        let history = store.history().unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0]["kind"], "recheck");
    }

    #[test]
    fn explicit_apply_refreshes_changed_visual_evidence_once() {
        let mut store = Store::open(":memory:").unwrap();
        store
            .init("chart trace(x:f64, y:f64) { missing reject; line(x,y); }")
            .unwrap();
        let mut requirements = Patch::put(1, "");
        requirements.mode = crate::Mode::Requirements;
        requirements.reason = "Pin the inspected layout viewport".into();
        let rule: VisualRule = serde_json::from_value(json!({
            "chart":"trace","rows":[[0, 0],[1, 1]],"kind":"line"
        }))
        .unwrap();
        requirements
            .visual_rules
            .insert("layout".into(), Some(rule));
        let published = store.apply(&requirements).unwrap();
        let current_key = &published.visual_evidence["layout"].key;

        // Represent a revision produced with a previous compiled layout helper.
        let old_key = "0".repeat(64);
        let mut previous = EvidenceIndex::load(&store.0, 2).unwrap();
        previous.visual.insert("layout".into(), old_key.clone());
        store
            .0
            .execute(
                "UPDATE revision_evidence SET manifest = ?1 WHERE rev = 2",
                [encode(&previous).unwrap()],
            )
            .unwrap();
        store
            .0
            .execute("DELETE FROM evidence WHERE key = ?1", [current_key])
            .unwrap();

        let empty = Patch::put(2, "");
        assert!(
            store
                .preview(&empty)
                .unwrap()
                .evidence_added
                .contains(current_key)
        );
        assert!(!Cache(&store.0).contains(current_key).unwrap());
        let refreshed = store.apply(&empty).unwrap();
        assert_eq!(refreshed.committed, Some(3));
        assert!(refreshed.edited.is_empty());
        assert!(refreshed.dependency_group_changes.is_empty());
        assert_eq!(
            refreshed.visual_fixture_key_changes["layout"],
            json!({"before":old_key,"after":current_key}),
        );
        assert_eq!(
            store.visual_fixture_key_changes(2, 3).unwrap(),
            refreshed.visual_fixture_key_changes,
        );
        assert!(refreshed.evidence_dropped.contains(&old_key));
        assert!(refreshed.evidence_added.contains(current_key));
        assert!(Cache(&store.0).contains(current_key).unwrap());
        assert_eq!(store.history().unwrap()[0]["kind"], "recheck");
        assert_eq!(store.apply(&Patch::put(3, "")).unwrap().committed, None);
    }
}
