use crate::{
    Artifact, BuildEvidence, Patch, VisualEvidence, VisualRule, artifacts::check_targets,
    check_rules,
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};
use viz_lang_compiler::*;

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
}

#[derive(Serialize, Debug)]
pub struct Receipt {
    pub base: i64,
    pub head_before: i64,
    pub committed: Option<i64>,
    pub edited: Vec<String>,
    pub affected: Vec<String>,
    pub typechecked: Vec<String>,
    pub reused_types: usize,
    pub laws: BTreeMap<String, LawEvidence>,
    pub proofs: prove::ProofReport,
    pub rust_imports: Vec<String>,
    pub visual_evidence: BTreeMap<String, VisualEvidence>,
    pub targets: BuildEvidence,
    pub visual_changes: BTreeMap<String, Vec<NodeChange>>,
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
    if revision <= 0 || revision > head(conn)? {
        return Err(
            Diagnostic::new("E_REVISION", format!("unknown revision {revision}"))
                .hint("Initialize the store with viz init or check viz history"),
        );
    }
    let mut stmt=conn.prepare("SELECT name, binding.id, ast, refs, fact FROM binding JOIN object USING(id) WHERE rev=?1 ORDER BY name").map_err(db)?;
    let mut rows = stmt.query([revision]).map_err(db)?;
    let mut program = Program::new();
    let mut facts = BTreeMap::new();
    while let Some(row) = rows.next().map_err(db)? {
        let name: String = row.get(0).map_err(db)?;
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
    Ok(Snapshot {
        revision,
        program,
        facts,
        checker,
        rules,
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

    pub fn snapshot(&self, rev: Option<i64>) -> VizResult<Snapshot> {
        load(&self.0, rev.unwrap_or(head(&self.0)?))
    }

    /// Resolve a proposal for read-only comparisons without publishing it.
    pub fn proposal(&self, patch: &Patch) -> VizResult<Snapshot> {
        let rev = head(&self.0)?;
        let current = load(&self.0, rev)?;
        let base = if patch.base == rev {
            &current
        } else {
            &load(&self.0, patch.base)?
        };
        let program = patch.candidate(base, &current, false)?;
        let report = verify(&program)?;
        let mut rules = current.rules;
        for (name, rule) in &patch.visual_rules {
            if let Some(rule) = rule {
                rules.insert(name.clone(), rule.clone());
            } else {
                rules.remove(name);
            }
        }
        Ok(Snapshot {
            revision: rev,
            checker: CHECKER.clone(),
            program,
            facts: report.facts,
            rules,
        })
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
        let rev = head(&tx)?;
        let (current, candidate, kind) = if action == Action::Init {
            if rev != 0 {
                return Err(Diagnostic::new("E_EXISTS", "store already initialized"));
            }
            (Snapshot::default(), parse(&patch.put)?, "init".to_owned())
        } else {
            let current = load(&tx, rev)?;
            let base = if patch.base == rev {
                &current
            } else {
                &load(&tx, patch.base)?
            };
            let candidate = patch.candidate(base, &current, action == Action::Import)?;
            let kind = if action == Action::Import {
                "import".into()
            } else {
                json!(patch.mode).as_str().unwrap().into()
            };
            (current, candidate, kind)
        };
        if candidate.is_empty() {
            return Err(Diagnostic::new(
                "E_EMPTY",
                "a snapshot must contain at least one definition",
            ));
        }
        let mut rules = current.rules.clone();
        for (n, r) in &patch.visual_rules {
            if let Some(rule) = r {
                rules.insert(n.clone(), rule.clone());
            } else {
                rules.remove(n);
            }
        }
        let report = verify_with(&candidate, &Cache(&tx))?;
        let visual_evidence = check_rules(&candidate, &report.facts, &rules, &Cache(&tx))?;
        let proofs = prove::chart_gate(&candidate, &report.facts, &Cache(&tx))?;
        let previous = EvidenceIndex::load(&tx, rev)?;
        let next = EvidenceIndex::for_revision(&report, &proofs, &visual_evidence);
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
        let targets = check_targets(&tx, &candidate, &report.facts, !preview)?;
        if !edited.is_empty() || current.checker != *CHECKER {
            check_projection(&tx, &candidate, !preview)?;
        }
        let charts = current
            .program
            .keys()
            .chain(candidate.keys())
            .filter(|n| {
                current.facts.get(*n).map(|f| &f.id) != report.facts.get(*n).map(|f| &f.id)
                    && (matches!(
                        current.program.get(*n).map(|d| &d.body),
                        Some(Body::Chart(_))
                    ) || matches!(candidate.get(*n).map(|d| &d.body), Some(Body::Chart(_))))
            })
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut visual_changes = BTreeMap::new();
        for n in charts {
            if let (Ok(a), Ok(b)) = (
                visual_graph(&current.program, &current.facts, &n),
                visual_graph(&candidate, &report.facts, &n),
            ) {
                visual_changes.insert(n, classify_changes(&a, &b));
            }
        }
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
        let committed = if preview || (edited.is_empty() && rules == current.rules) {
            None
        } else {
            persist(
                &tx,
                rev + 1,
                patch,
                &kind,
                &candidate,
                &report.facts,
                &rules,
            )?;
            next.save(&tx, rev + 1, &new_keys)?;
            tx.commit().map_err(db)?;
            Some(rev + 1)
        };
        Ok(Receipt {
            base: patch.base,
            head_before: rev,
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
            visual_changes,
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
        })
    }
}

#[derive(PartialEq)]
enum Action {
    Init,
    Preview,
    Apply,
    Import,
}

fn persist(
    tx: &Connection,
    rev: i64,
    patch: &Patch,
    kind: &str,
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    rules: &BTreeMap<String, VisualRule>,
) -> VizResult<()> {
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
    let mut vr = tx
        .prepare("INSERT INTO visual_rule(rev,name,rule) VALUES (?,?,?)")
        .map_err(db)?;
    for (n, r) in rules {
        vr.execute(params![rev, n, encode(r)?]).map_err(db)?;
    }
    for (n, d) in p {
        let fact = &facts[n];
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
