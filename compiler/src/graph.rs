//! Resolve named calls before checking. Dependency order is independent of source order.
use crate::*;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

// Build-time fingerprints keep compiler sources out of the browser binary.
// The source tree, proof model and host ABI are tracked by compiler/build.rs.
pub static CHECKER: LazyLock<String> = LazyLock::new(|| env!("VIZ_LANG_CHECKER").into());

pub fn hash(value: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(value).expect("serializable viz-lang data");
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fact {
    pub id: String,
    pub signature: String,
    pub calls: BTreeSet<String>,
    pub opaque: bool,
    pub check_key: String,
    pub depth: usize,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct Report {
    pub facts: BTreeMap<String, Fact>,
    pub checked: Vec<String>,
    pub reused: Vec<String>,
    pub laws: BTreeMap<String, LawEvidence>,
    /// Successful backend checks, tied to the compiler, host validation
    /// capability and transitive definition identities.
    #[serde(default)]
    pub portability: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LawEvidence {
    pub cases: usize,
    pub reused: bool,
    pub key: String,
}

/// An evidence cache must only assert facts from successful, trusted checks.
pub trait Evidence {
    fn contains(&self, key: &str) -> VizResult<bool>;
}
impl Evidence for () {
    fn contains(&self, _: &str) -> VizResult<bool> {
        Ok(false)
    }
}

/// Visit call sites including those in the requirements. Ok and Err are constructors.
fn visit(e: &mut Expr, f: &mut impl FnMut(&mut String)) {
    match e {
        Expr::Call(n, args) => {
            if n != "Ok" && n != "Err" && builtin(n).is_none() {
                f(n);
            }
            for a in args {
                visit(a, f);
            }
        }
        Expr::Let(_, a, b) | Expr::Binary(_, a, b) => {
            visit(a, f);
            visit(b, f);
        }
        Expr::Unary(_, x) | Expr::Try(x) => visit(x, f),
        Expr::If(c, a, b) => {
            visit(c, f);
            visit(a, f);
            visit(b, f);
        }
        _ => (),
    }
}
impl Def {
    pub fn map_calls(&mut self, mut f: impl FnMut(&mut String)) {
        for c in self.requires.iter_mut().chain(&mut self.ensures) {
            visit(c, &mut f);
        }
        if let Body::Chart(c) = &mut self.body {
            if let Some(links) = &mut c.links
                && !links.bin.is_empty()
            {
                f(&mut links.bin);
                f(&mut links.selection);
                if let Some(normalization) = &mut links.normalization {
                    f(normalization);
                }
            }
            if let Some(bounds) = &mut c.uncertainty {
                for bound in bounds {
                    visit(bound, &mut f);
                }
            }
            for mark in &mut c.marks {
                for e in mark.coordinates.iter_mut().chain(&mut mark.when) {
                    visit(e, &mut f);
                }
            }
        }
        if let Body::Fn(e) | Body::Kernel(e) | Body::Spec(e) | Body::Law(e) = &mut self.body {
            visit(e, &mut f);
        }
    }
    pub fn calls(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        self.clone().map_calls(|n| {
            set.insert(n.clone());
        });
        set
    }
    pub fn signature(&self) -> String {
        let tys: Vec<_> = self.params.iter().map(|p| p.ty.to_string()).collect();
        let mut s = format!("({}) -> {}", tys.join(", "), self.ret);
        if !self.needs.is_empty() {
            s.push_str(&format!(
                " needs [{}]",
                self.needs.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        s
    }
    pub fn kind(&self) -> &'static str {
        match self.body {
            Body::Chart(_) => "chart",
            Body::Kernel(_) => "kernel",
            Body::Fn(_) => "fn",
            Body::Spec(_) => "spec",
            Body::Rust(_) => "rust",
            Body::Law(_) => "law",
        }
    }
}

pub fn verify(p: &Program) -> VizResult<Report> {
    verify_with(p, &())
}

pub fn verify_with(p: &Program, cache: &impl Evidence) -> VizResult<Report> {
    check_program(p, cache, None)
}

/// The data kept by an incremental checker. Read-only access through a
/// Checkpoint keeps previously resolved facts paired with their exact AST.
pub struct Resolution {
    pub program: Program,
    pub report: Report,
}

/// An in-process, non-serializable checkpoint. Only a successful check can
/// create one. No caller-owned report can supply semantic IDs on a new edit.
pub struct Checkpoint(Resolution);

impl Checkpoint {
    pub fn check(
        program: Program,
        cache: &impl Evidence,
        previous: Option<&Self>,
    ) -> VizResult<Self> {
        let report = check_program(&program, cache, previous.map(Self::resolution))?;
        Ok(Self(Resolution { program, report }))
    }
    pub fn resolution(&self) -> &Resolution {
        &self.0
    }
}

fn check_program(
    p: &Program,
    cache: &impl Evidence,
    previous: Option<&Resolution>,
) -> VizResult<Report> {
    if p.is_empty() {
        return Err(Diagnostic::new("E_EMPTY", "no definitions"));
    }
    let mut report = Report::default();
    let mut active = Vec::new();
    for n in p.keys() {
        resolve(p, n, &mut report, &mut active, cache, previous)?;
    }
    let kernels: Vec<_> = p
        .values()
        .filter(|d| matches!(d.body, Body::Kernel(_)))
        .map(|d| d.name.clone())
        .collect();
    if !kernels.is_empty() {
        // Scalar Wasm exports form a single validated module. A change to
        // any member requires a fresh module check. WGSL is per definition.
        let exports = kernels
            .iter()
            .map(|n| (n, &report.facts[n].id))
            .collect::<Vec<_>>();
        let closure = wasm::export_closure(p, &kernels, &report)?;
        let policies =
            numeric_ir::numeric_policy_dependencies_of(closure.into_iter().map(|name| &p[name]))?;
        let key = if policies.is_empty() {
            hash(&("wasm-exports", &*CHECKER, exports))
        } else {
            hash(&("wasm-exports", &*CHECKER, exports, policies))
        };
        if !cache.contains(&key)? {
            wasm::emit_checked(p, &kernels, &report)?;
        }
        report.portability.insert("wasm:exports".into(), key);
    }
    for (n, d) in p {
        let contract = matches!(&d.body, Body::Chart(plot) if plot.performance.is_some() || plot.links.is_some());
        if contract || matches!(d.body, Body::Kernel(_)) {
            let key = hash(&(
                "gpu-portability",
                &*CHECKER,
                cfg!(target_arch = "wasm32"),
                n,
                &report.facts[n].id,
                gpu_lowering_policy_id()?,
                stdlib::device_reduction_helpers(d)?,
            ));
            if !cache.contains(&key)? {
                let k = gpu_kernel(p, &report.facts, n).map_err(|e| {
                    if contract {
                        Diagnostic::new("E_PERFORMANCE", e.to_string()).at(n)
                    } else {
                        e
                    }
                })?;
                validate_performance(d, Some(&k), None)?;
                #[cfg(not(target_arch = "wasm32"))]
                webgpu::validate_wgsl(&k).map_err(|e| e.at(n))?;
            }
            report.portability.insert(format!("gpu:{n}"), key);
        }
        if matches!(d.body, Body::Law(_)) {
            let key = hash(&("law", &*CHECKER, &report.facts[n].id));
            let reused = cache.contains(&key)?;
            let cases = if reused {
                law_cases(d)?
            } else {
                check_law(p, n)?
            };
            report
                .laws
                .insert(n.clone(), LawEvidence { key, cases, reused });
        }
    }
    Ok(report)
}

const MAX_DEPTH: usize = 48;

fn resolve<'a>(
    p: &'a Program,
    n: &'a str,
    report: &mut Report,
    active: &mut Vec<&'a str>,
    cache: &impl Evidence,
    previous: Option<&Resolution>,
) -> VizResult<()> {
    if report.facts.contains_key(n) {
        return Ok(());
    }
    if active.contains(&n) {
        return Err(Diagnostic::new(
            "E_CYCLE",
            format!("recursive dependency {} -> {n}", active.join(" -> ")),
        )
        .at(n)
        .hint("Use an acyclic helper or a Rust adapter"));
    }
    let depth_error =
        || Diagnostic::new("E_LIMIT", format!("dependency depth exceeds {MAX_DEPTH}")).at(n);
    if active.len() >= MAX_DEPTH {
        return Err(depth_error());
    }
    active.push(n);
    let d = &p[n];
    let prior = previous.filter(|prior| prior.program.get(n) == Some(d));
    let calls = prior.map_or_else(|| d.calls(), |prior| prior.report.facts[n].calls.clone());
    let mut depth = 1;
    let mut opaque = matches!(d.body, Body::Rust(_));
    for callee in &calls {
        let Some((target, _)) = p.get_key_value(callee) else {
            return Err(
                Diagnostic::new("E_UNKNOWN", format!("unknown function {callee}"))
                    .at(n)
                    .hint("Query definitions or include the missing function in this proposal"),
            );
        };
        resolve(p, target, report, active, cache, previous)?;
        let fact = &report.facts[target];
        opaque |= fact.opaque;
        depth = depth.max(fact.depth + 1);
    }
    if depth > MAX_DEPTH {
        return Err(depth_error());
    }
    active.pop();
    // Still traverse every reachable edge. Reuse resolution only after the
    // dependency checks, so cycles, new overloads and changes to a grandchild
    // cannot leave an old ID on an apparently unchanged caller.
    if let Some(prior) = prior
        && calls
            .iter()
            .all(|callee| report.facts[callee].id == prior.report.facts[callee].id)
    {
        let mut fact = prior.report.facts[n].clone();
        fact.depth = depth;
        fact.opaque = opaque;
        report.facts.insert(n.to_owned(), fact);
        report.reused.push(n.to_owned());
        return Ok(());
    }
    let mut shape = d.clone();
    shape.name.clear();
    shape.map_calls(|n| *n = format!("{} {}", p[n].kind(), report.facts[n].signature));
    let check_key = hash(&("type", &*CHECKER, &shape));
    if cache.contains(&check_key)? {
        report.reused.push(n.to_string());
    } else {
        check::check_definition(p, d).map_err(|e| e.at(n))?;
        report.checked.push(n.to_string());
    }
    let mut canonical = d.clone();
    canonical.name.clear();
    canonical.map_calls(|n| *n = report.facts[n].id.clone());
    let id = hash(&("viz-lang-1", canonical));
    report.facts.insert(
        n.to_owned(),
        Fact {
            id,
            signature: d.signature(),
            calls,
            opaque,
            check_key,
            depth,
        },
    );
    Ok(())
}
