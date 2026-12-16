//! Content-addressed evidence for a local, checked snapshot.
use crate::{Artifact, Snapshot, check_rules, prove};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    sync::OnceLock,
};
use viz_lang_compiler::{Body, CHECKER, Diagnostic, VizResult, hash, verify};

const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub revision: i64,
    pub evidence: PortableEvidence,
    pub native: NativeFingerprint,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableEvidence {
    pub checker: String,
    pub definitions: BTreeMap<String, DefinitionEvidence>,
    pub laws: BTreeMap<String, FiniteLaw>,
    pub solver: Option<SolverEvidence>,
    pub checked_only: BTreeSet<String>,
    pub fixtures: BTreeMap<String, FixtureEvidence>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comparisons: BTreeMap<String, PairedFixtureEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    pub portability_checks: BTreeMap<String, String>,
    pub targets: BTreeMap<String, TargetEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionEvidence {
    pub id: String,
    pub type_check: String,
    pub dependencies: BTreeMap<String, String>,
    pub opaque: bool,
    pub requires: usize,
    pub ensures: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiniteLaw {
    pub key: String,
    pub cases: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverEvidence {
    pub version: Option<String>,
    pub reported_version_fingerprint: String,
    pub model: String,
    pub proved: BTreeMap<String, SolverCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverCheck {
    pub key: String,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureEvidence {
    pub chart: String,
    pub rule: String,
    pub dataset: String,
    pub key: String,
    pub checks: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_helper: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout_helpers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data_helpers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairedFixtureEvidence {
    pub key: String,
    pub fixture: String,
    pub charts: [String; 2],
    pub definitions: [String; 2],
    pub datasets: [String; 2],
    pub membership: String,
    pub matched: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetEvidence {
    Validated {
        key: String,
        kernel: String,
        shader: String,
        wasm_sha256: String,
    },
    Reference {
        key: String,
        reason_code: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFingerprint {
    pub architecture: String,
    pub os: String,
    pub executable_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeComparison {
    SameFingerprint,
    NotComparable,
}

#[derive(Debug, Serialize)]
pub struct ReplayReport {
    pub manifest_digest: String,
    pub source_revision: i64,
    pub local_revision: i64,
    pub evidence_digest: String,
    pub native: NativeComparison,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub native_differences: Vec<&'static str>,
}

impl Manifest {
    fn digest(&self) -> String {
        hash(&(
            "viz-evidence-manifest",
            self.version,
            self.revision,
            &self.evidence,
            &self.native,
        ))
    }
}

fn native_fingerprint() -> VizResult<NativeFingerprint> {
    static NATIVE: OnceLock<VizResult<NativeFingerprint>> = OnceLock::new();
    NATIVE.get_or_init(hash_running_executable).clone()
}

fn hash_running_executable() -> VizResult<NativeFingerprint> {
    let failure = |e: std::io::Error| {
        Diagnostic::new(
            "E_REPLAY_NATIVE",
            format!("cannot fingerprint the running executable: {}", e.kind()),
        )
    };
    #[cfg(target_os = "linux")]
    let path = std::path::PathBuf::from("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let path = std::env::current_exe().map_err(failure)?;
    let mut file = File::open(path).map_err(failure)?;
    let mut digest = Sha256::new();
    let mut bytes = [0; 32 * 1024];
    loop {
        let count = file.read(&mut bytes).map_err(failure)?;
        if count == 0 {
            break;
        }
        digest.update(&bytes[..count]);
    }
    Ok(NativeFingerprint {
        architecture: std::env::consts::ARCH.into(),
        os: std::env::consts::OS.into(),
        executable_sha256: format!("{:x}", digest.finalize()),
    })
}

fn local_evidence(snapshot: &Snapshot) -> VizResult<PortableEvidence> {
    if snapshot.revision < 1 {
        return Err(Diagnostic::new(
            "E_REPLAY_STALE",
            "evidence requires a positive checked revision",
        ));
    }
    if snapshot.checker != *CHECKER {
        return Err(Diagnostic::new(
            "E_REPLAY_STALE",
            "snapshot was checked by a different compiler",
        )
        .details(json!({"snapshot_checker": snapshot.checker, "local_checker": *CHECKER})));
    }
    let program = &snapshot.program;
    let checked = verify(program)?;
    let facts = &checked.facts;
    if facts != &snapshot.facts {
        return Err(Diagnostic::new(
            "E_REPLAY_STALE",
            "stored definition facts differ from freshly checked facts",
        ));
    }
    let definitions = facts
        .iter()
        .map(|(name, fact)| {
            let definition = &program[name];
            (
                name.clone(),
                DefinitionEvidence {
                    id: fact.id.clone(),
                    type_check: fact.check_key.clone(),
                    dependencies: fact
                        .calls
                        .iter()
                        .map(|n| (n.clone(), facts[n].id.clone()))
                        .collect(),
                    opaque: fact.opaque,
                    requires: definition.requires.len(),
                    ensures: definition.ensures.len(),
                },
            )
        })
        .collect();
    let comparisons = crate::multiview::verified(snapshot, &checked)?
        .into_iter()
        .map(|(name, evidence)| {
            (
                name,
                PairedFixtureEvidence {
                    key: evidence.key,
                    fixture: evidence.fixture,
                    charts: evidence.charts,
                    definitions: evidence.definitions,
                    datasets: evidence.datasets,
                    membership: evidence.membership,
                    matched: evidence.matched,
                },
            )
        })
        .collect();
    let laws = checked
        .laws
        .into_iter()
        .map(|(name, law)| {
            (
                name,
                FiniteLaw {
                    key: law.key,
                    cases: law.cases,
                },
            )
        })
        .collect();

    let proofs = prove::chart_gate(program, facts, &())?;
    let solver = proofs
        .solver
        .zip(proofs.model)
        .map(|(version, model)| SolverEvidence {
            version: version
                .strip_prefix("Z3 version ")
                .and_then(|report| report.split_whitespace().next())
                .filter(|version| version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                .map(str::to_owned),
            reported_version_fingerprint: hash(&version),
            model,
            proved: proofs
                .proved
                .into_iter()
                .map(|(name, proof)| {
                    (
                        name,
                        SolverCheck {
                            key: proof.key,
                            query: proof.query,
                        },
                    )
                })
                .collect(),
        });
    let fixtures = check_rules(program, facts, &snapshot.rules, &())?
        .into_iter()
        .map(|(name, check)| {
            let rule = snapshot.rules[&name].identity();
            (
                name,
                FixtureEvidence {
                    chart: check.chart,
                    rule,
                    dataset: check.dataset_hash,
                    key: check.key,
                    checks: check.checks,
                    layout_helper: check.layout_helper,
                    layout_helpers: check.layout_helpers,
                    data_helpers: check.data_helpers,
                },
            )
        })
        .collect();
    let mut targets = BTreeMap::new();
    for (name, definition) in program {
        if !matches!(definition.body, Body::Chart(_) | Body::Kernel(_)) {
            continue;
        }
        let artifact = Artifact::build(program, facts, name)?;
        let target = match artifact.kernel {
            Ok(kernel) => TargetEvidence::Validated {
                key: artifact.key,
                kernel: kernel.id,
                shader: kernel.shader_hash,
                wasm_sha256: format!("{:x}", Sha256::digest(&artifact.wasm)),
            },
            Err(reason) => TargetEvidence::Reference {
                key: artifact.key,
                reason_code: reason.code,
            },
        };
        targets.insert(name.clone(), target);
    }
    let architecture = crate::architecture::enforce(
        snapshot.revision,
        program,
        facts,
        snapshot.architecture.as_ref(),
    )?;
    Ok(PortableEvidence {
        architecture,
        checker: CHECKER.clone(),
        definitions,
        laws,
        solver,
        checked_only: proofs.checked_only,
        fixtures,
        comparisons,
        portability_checks: checked.portability,
        targets,
    })
}

/// Rebuild evidence locally without reading or writing cached conclusions.
pub fn manifest(snapshot: &Snapshot) -> VizResult<Manifest> {
    let mut result = Manifest {
        version: VERSION,
        revision: snapshot.revision,
        evidence: local_evidence(snapshot)?,
        native: native_fingerprint()?,
        digest: String::new(),
    };
    result.digest = result.digest();
    Ok(result)
}

/// Compare transport to fresh local checks. Revision numbers are store-local.
pub fn replay(snapshot: &Snapshot, claimed: &Manifest) -> VizResult<ReplayReport> {
    if claimed.version != VERSION || claimed.digest != claimed.digest() {
        return Err(Diagnostic::new(
            "E_REPLAY_MANIFEST",
            "unsupported evidence format or manifest checksum mismatch",
        ));
    }
    let executable_digest = &claimed.native.executable_sha256;
    if claimed.revision < 1
        || executable_digest.len() != 64
        || !executable_digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(Diagnostic::new(
            "E_REPLAY_MANIFEST",
            "expected a positive source revision and a lowercase executable SHA-256",
        ));
    }
    if claimed.evidence.checker != *CHECKER {
        return Err(Diagnostic::new(
            "E_REPLAY_STALE",
            "manifest was produced by a different compiler",
        ));
    }
    let actual = local_evidence(snapshot)?;
    let expected = &claimed.evidence;
    let evidence_digest = hash(&actual);
    if expected != &actual {
        let section = [
            ("definitions", expected.definitions != actual.definitions),
            ("fixtures", expected.fixtures != actual.fixtures),
            ("comparisons", expected.comparisons != actual.comparisons),
            ("architecture", expected.architecture != actual.architecture),
            ("finite laws", expected.laws != actual.laws),
            (
                "solver",
                expected.solver != actual.solver || expected.checked_only != actual.checked_only,
            ),
            (
                "portability",
                expected.portability_checks != actual.portability_checks,
            ),
            ("targets", expected.targets != actual.targets),
        ]
        .into_iter()
        .find_map(|(section, differs)| differs.then_some(section))
        .unwrap_or("portable evidence");
        return Err(Diagnostic::new(
            "E_REPLAY_STALE",
            format!("locally reconstructed evidence differs in {section}"),
        )
        .details(
            json!({"section": section, "claimed": hash(expected), "local": evidence_digest}),
        ));
    }
    let local = native_fingerprint()?;
    let native_differences: Vec<_> = [
        (
            "architecture",
            claimed.native.architecture != local.architecture,
        ),
        ("os", claimed.native.os != local.os),
        (
            "executable_sha256",
            claimed.native.executable_sha256 != local.executable_sha256,
        ),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect();
    let native = if native_differences.is_empty() {
        NativeComparison::SameFingerprint
    } else {
        NativeComparison::NotComparable
    };
    Ok(ReplayReport {
        manifest_digest: claimed.digest.clone(),
        source_revision: claimed.revision,
        local_revision: snapshot.revision,
        evidence_digest,
        native,
        native_differences,
    })
}
