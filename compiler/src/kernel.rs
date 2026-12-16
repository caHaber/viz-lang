//! Reproducible execution plans. Proof receipts are supplied only by the
//! trusted native build. Recomputing the binding detects stale evidence,
//! but is neither authentication nor a proof of the WGSL implementation.
use crate::{
    prove::{MODEL, ProofEvidence, obligation},
    *,
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Precision {
    I32,
    F32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Project,
    Map,
    Reduce,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuKernel {
    pub id: String,
    pub chart_id: String,
    pub shader_hash: String,
    pub checker: String,
    pub precision: Precision,
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_program: Option<LinkedProgram>,
    pub columns: usize,
    pub marks: usize,
    pub workgroup: usize,
    pub obligations: BTreeSet<String>,
    pub wgsl: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub kernel: String,
    pub model: String,
    pub solver: String,
    pub proved: BTreeMap<String, ProofEvidence>,
}

// A process runs one immutable ABI. Avoid rehashing the full host source
// for every definition on every edit. The digest remains part of every ID.
static HOST_ABI: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| env!("VIZ_LANG_WEBGPU_ABI").into());

mod lowering;
pub(crate) use lowering::SYMBOL as GPU_LOWERING_SYMBOL;

/// Identity of the sealed standard definition that selects the GPU lowering route.
pub fn gpu_lowering_policy_id() -> VizResult<&'static str> {
    Ok(lowering::policy()?.id.as_str())
}

pub fn gpu_kernel(p: &Program, facts: &BTreeMap<String, Fact>, name: &str) -> VizResult<GpuKernel> {
    let Some(d) = p.get(name) else {
        return Err(Diagnostic::new("E_UNKNOWN", "no such chart").at(name));
    };
    use lowering::Route;
    let policy = lowering::policy()?;
    let route = policy.classify(&d.body, d.params.iter().all(|p| p.ty == Type::I64));
    let (stage, marks, columns, precision, wgsl) = match (route, &d.body) {
        (Route::Interaction, _) => {
            return Err(Diagnostic::new(
                "E_GPU_PRECISION",
                "Interactive charts use the materialized reference path",
            )
            .at(name));
        }
        (Route::ReferencePrecision, _) => {
            return Err(Diagnostic::new(
                "E_GPU_PRECISION",
                "Reference f64 arithmetic is selected unless the chart requests compute gpu",
            )
            .at(name));
        }
        (Route::Unsupported, _) => {
            return Err(Diagnostic::new("E_CHART", "expected a chart or kernel").at(name));
        }
        (Route::FloatReduce, Body::Chart(plot)) => {
            let summary = plot.summary.as_ref().ok_or_else(|| policy_mismatch(name))?;
            (
                Stage::Reduce,
                summary.aggregates.len(),
                summary.measures().len() + 1,
                Precision::F32,
                summary.wgsl().map_err(|e| e.at(name))?,
            )
        }
        (Route::IntegerMap | Route::FloatMap, Body::Kernel(_)) => {
            let (precision, wgsl) = numeric_shader(p, name, route == Route::IntegerMap)?;
            (Stage::Map, 1, d.params.len(), precision, wgsl)
        }
        (Route::IntegerProject | Route::FloatProject, Body::Chart(plot)) => {
            let (precision, wgsl) = numeric_shader(p, name, route == Route::IntegerProject)?;
            (
                Stage::Project,
                plot.marks.len(),
                d.params.len(),
                precision,
                wgsl,
            )
        }
        _ => return Err(policy_mismatch(name)),
    };
    let mut obligations = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut pending = if stage == Stage::Reduce {
        vec![]
    } else {
        vec![name]
    };
    while let Some(n) = pending.pop() {
        if !seen.insert(n) {
            continue;
        }
        if p[n].ret == Type::I64 {
            obligations.insert(n.to_owned());
        }
        pending.extend(facts[n].calls.iter().map(String::as_str));
    }
    let linked_program = match &d.body {
        Body::Chart(plot) => plot.links.as_ref().map(|l| l.compile(p)).transpose()?,
        _ => None,
    };
    let shader_hash = hash(&wgsl);
    let chart_id = facts[name].id.clone();
    let workgroup = webgpu::WORKGROUP;
    let id = hash(&(
        webgpu::HOST_MODULE,
        &*HOST_ABI,
        &*CHECKER,
        &*MODEL,
        &chart_id,
        &policy.id,
        &shader_hash,
        &linked_program,
        stage,
        precision,
        columns,
        marks,
        workgroup,
    ));
    Ok(GpuKernel {
        id,
        chart_id,
        checker: CHECKER.clone(),
        shader_hash,
        linked_program,
        stage,
        precision,
        columns,
        marks,
        workgroup,
        obligations,
        wgsl,
    })
}

fn numeric_shader(p: &Program, name: &str, integer: bool) -> VizResult<(Precision, String)> {
    if integer {
        Ok((Precision::I32, lower_integer_gpu(p, name)?))
    } else {
        Ok((Precision::F32, lower_gpu(p, name)?))
    }
}

fn policy_mismatch(name: &str) -> Diagnostic {
    Diagnostic::new(
        "E_GPU_POLICY",
        "lowering route does not match the checked body",
    )
    .at(name)
}

impl GpuKernel {
    /// Use a native build receipt only if all reachable integer proofs still
    /// match, including solver identity, SMT query, model, types and code.
    pub fn accepts(&self, p: &Program, facts: &BTreeMap<String, Fact>, r: &Receipt) -> bool {
        self.id == r.kernel
            && r.model == *MODEL
            && r.solver.starts_with("Z3 version ")
            && self.obligations.len() == r.proved.len()
            && self.obligations.iter().all(|n| {
                let Some(e) = r.proved.get(n) else {
                    return false;
                };
                obligation(p, facts, n, &r.solver).is_ok_and(|mut current| {
                    current.reused = e.reused;
                    current == *e
                })
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn receipt(
        &self,
        p: &Program,
        facts: &BTreeMap<String, Fact>,
        report: &prove::ProofReport,
    ) -> VizResult<Option<Receipt>> {
        if self.obligations.is_empty() {
            return Ok(None);
        }
        let error = || {
            Diagnostic::new(
                "E_PROOF_BINDING",
                "missing or stale proof for this GPU kernel",
            )
        };
        let r = Receipt {
            kernel: self.id.clone(),
            model: report.model.clone().ok_or_else(error)?,
            solver: report.solver.clone().ok_or_else(error)?,
            proved: report
                .proved
                .iter()
                .filter(|(n, _)| self.obligations.contains(*n))
                .map(|(n, e)| (n.clone(), e.clone()))
                .collect(),
        };
        if !self.accepts(p, facts, &r) {
            return Err(error());
        }
        Ok(Some(r))
    }
}
