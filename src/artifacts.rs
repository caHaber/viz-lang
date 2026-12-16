//! Validated target modules belong to a checked definition and its compiler,
//! independent of viewport, dataset and the machine doing the drawing.
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use viz_lang_compiler::*;

pub struct Artifact {
    pub key: String,
    pub kernel: VizResult<GpuKernel>,
    pub wasm: Vec<u8>,
    pub reused: bool,
}

/// A selected target for a native review, with timing only for an actual build.
pub struct ReviewArtifact {
    pub artifact: Artifact,
    pub source: &'static str,
    pub cold_ms: Option<f64>,
}

impl ReviewArtifact {
    pub(crate) fn build(
        p: &Program,
        facts: &BTreeMap<String, Fact>,
        name: &str,
        source: &'static str,
    ) -> VizResult<Self> {
        let started = Instant::now();
        let artifact = Artifact::build(p, facts, name)?;
        Ok(Self {
            artifact,
            source,
            cold_ms: Some(started.elapsed().as_secs_f64() * 1000.0),
        })
    }
}
#[derive(Serialize, Debug, Default)]
pub struct BuildEvidence {
    pub built: Vec<String>,
    pub reused: Vec<String>,
    pub reference: Vec<String>,
}

fn err(e: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("E_ARTIFACT", e.to_string())
}

// The ID covers the resolved body. Proof receipts also reference semantic
// names, so include the reachable names, but no unrelated namespace entries.
fn key(facts: &BTreeMap<String, Fact>, n: &str) -> VizResult<String> {
    let mut pending = vec![n];
    let mut refs = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if !refs.insert(name) {
            continue;
        }
        let fact = facts
            .get(name)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "unknown target").at(name))?;
        pending.extend(fact.calls.iter().map(String::as_str));
    }
    Ok(hash(&("viz-lang-target-v1", &*CHECKER, &facts[n].id, refs)))
}
impl Artifact {
    pub fn build(p: &Program, facts: &BTreeMap<String, Fact>, n: &str) -> VizResult<Self> {
        let key = key(facts, n)?;
        let kernel = gpu_kernel(p, facts, n);
        let wasm = match &kernel {
            Ok(k) => k.wasm()?,
            Err(e)
                if matches!(
                    e.code.as_str(),
                    "E_GPU_SUBSET" | "E_GPU_PRECISION" | "E_GPU_LIMIT"
                ) =>
            {
                vec![]
            }
            Err(e) => return Err(e.clone()),
        };
        Ok(Self {
            key,
            kernel,
            wasm,
            reused: false,
        })
    }
    fn digest(key: &str, descriptor: &str, wasm: &[u8]) -> String {
        format!(
            "{:x}",
            Sha256::new()
                .chain_update(key)
                .chain_update(descriptor)
                .chain_update(wasm)
                .finalize()
        )
    }
    fn save(&self, conn: &Connection) -> VizResult<()> {
        let descriptor = serde_json::to_string(&self.kernel).map_err(err)?;
        conn.execute(
            "INSERT INTO target_cache(key,descriptor,module,digest) VALUES(?,?,?,?)",
            params![
                &self.key,
                descriptor,
                &self.wasm,
                Self::digest(&self.key, &descriptor, &self.wasm)
            ],
        )
        .map_err(err)?;
        Ok(())
    }
    pub(crate) fn load(
        conn: &Connection,
        p: &Program,
        facts: &BTreeMap<String, Fact>,
        n: &str,
    ) -> VizResult<Self> {
        if let Some(target) = Self::load_cached(conn, facts, n)? {
            return Ok(target);
        }
        Self::build(p, facts, n)
    }

    pub(crate) fn load_cached(
        conn: &Connection,
        facts: &BTreeMap<String, Fact>,
        n: &str,
    ) -> VizResult<Option<Self>> {
        let key = key(facts, n)?;
        let row = conn
            .query_row(
                "SELECT descriptor,module,digest FROM target_cache WHERE key=?",
                [&key],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(err)?;
        let Some((descriptor, wasm, digest)) = row else {
            return Ok(None);
        };
        if Self::digest(&key, &descriptor, &wasm) != digest {
            return Err(err("cached target checksum mismatch").at(n));
        }
        let kernel: VizResult<GpuKernel> = serde_json::from_str(&descriptor).map_err(err)?;
        if let Ok(k) = &kernel
            && (k.chart_id != facts[n].id
                || k.checker != *CHECKER
                || k.shader_hash != hash(&k.wgsl))
        {
            return Err(err("cached program, shader or checker identity mismatch").at(n));
        }
        Ok(Some(Self {
            key,
            kernel,
            wasm,
            reused: true,
        }))
    }
}
pub(crate) fn check_targets(
    conn: &Connection,
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    publish: bool,
    capture: Option<&str>,
) -> VizResult<(BuildEvidence, Option<ReviewArtifact>)> {
    let mut evidence = BuildEvidence::default();
    let mut selected = None;
    let mut lookup = conn
        .prepare_cached("SELECT length(module)=0 FROM target_cache WHERE key=?")
        .map_err(err)?;
    for (name, def) in p {
        if !matches!(def.body, Body::Chart(_) | Body::Kernel(_)) {
            continue;
        }
        let key = key(facts, name)?;
        if let Some(host) = lookup
            .query_row([&key], |r| r.get::<_, bool>(0))
            .optional()
            .map_err(err)?
        {
            evidence.reused.push(name.clone());
            if host {
                evidence.reference.push(name.clone())
            }
            continue;
        }
        let captured = (capture == Some(name.as_str()))
            .then(|| ReviewArtifact::build(p, facts, name, "candidate_gate_build"))
            .transpose()?;
        let built;
        let target = if let Some(captured) = &captured {
            &captured.artifact
        } else {
            built = Artifact::build(p, facts, name)?;
            &built
        };
        if target.kernel.is_err() {
            evidence.reference.push(name.clone())
        }
        evidence.built.push(name.clone());
        if publish {
            target.save(conn)?;
        }
        if captured.is_some() {
            selected = captured;
        }
    }
    Ok((evidence, selected))
}
