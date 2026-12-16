//! File targets share the same native proof gate as checked transactions.
use super::{io_error, result, source};
use serde_json::{Value, json};
use std::fs;
use viz_lang_compiler::{
    prove::{ProofReport, chart_gate},
    *,
};

pub struct Unit {
    pub program: Program,
    pub report: Report,
    pub proofs: ProofReport,
    pub revision: Option<i64>,
    pub target: Option<(String, viz_lang::Artifact)>,
}

impl Unit {
    pub fn load(file: &str) -> VizResult<Self> {
        let program = parse(&source(file)?)?;
        let report = verify(&program)?;
        let proofs = chart_gate(&program, &report.facts, &())?;
        Ok(Self {
            program,
            report,
            proofs,
            revision: None,
            target: None,
        })
    }
    pub fn stored(store: &viz_lang::Store, name: &str) -> VizResult<Self> {
        let (snapshot, proofs) = super::executable(store)?;
        let artifact = store.target(&snapshot, name)?;
        Ok(Self {
            report: Report {
                facts: snapshot.facts,
                ..Default::default()
            },
            program: snapshot.program,
            proofs,
            revision: Some(snapshot.revision),
            target: Some((name.into(), artifact)),
        })
    }
    pub fn cache_status(&self) -> Value {
        match &self.target {
            Some((_, t)) => json!({"source":"sqlite","target":t.key,"reused":t.reused}),
            None => json!({"source":"file","reused":false}),
        }
    }
    pub fn module(&self, k: &GpuKernel) -> VizResult<Vec<u8>> {
        if let Some((_, target)) = &self.target
            && target.kernel.as_ref().is_ok_and(|stored| stored.id == k.id)
        {
            return Ok(target.wasm.clone());
        }
        k.wasm()
    }
    pub fn kernel(&self, name: &str) -> VizResult<(GpuKernel, Option<Receipt>)> {
        let kernel = match &self.target {
            Some((n, t)) if n == name => t.kernel.clone()?,
            _ => gpu_kernel(&self.program, &self.report.facts, name)?,
        };
        let receipt = kernel.receipt(&self.program, &self.report.facts, &self.proofs)?;
        Ok((kernel, receipt))
    }
    pub fn describe(&self, name: &str) -> VizResult<Value> {
        let (k, r) = self.kernel(name)?;
        let wasm = self.module(&k)?;
        Ok(
            json!({"name":name,"cache":self.cache_status(),"kernel":k,"abi":k.abi(),"receipt":r,
            "validation":{"wgsl":"naga","wasm":"wasmparser","bytes":wasm.len(),"module_hash":hash(&wasm)}}),
        )
    }
}

pub fn emit(file: &str, name: &str, dest: &str, gpu: bool) -> VizResult<String> {
    let unit = Unit::load(file)?;
    let d = unit
        .program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?;
    let (bytes, target, extra) = if gpu || matches!(d.body, Body::Chart(_)) {
        let (k, r) = unit.kernel(name)?;
        (
            k.wasm()?,
            "wasm32-webgpu",
            json!({"abi":k.abi(),"receipt":r}),
        )
    } else {
        (
            emit_scalar_wasm(&unit.program, &[name.to_string()])?,
            "wasm32",
            json!({}),
        )
    };
    if file == dest {
        return Err(Diagnostic::new(
            "E_USAGE",
            "output must differ from the source path",
        ));
    }
    fs::write(dest, &bytes).map_err(io_error)?;
    Ok(result(
        json!({"name":name,"id":unit.report.facts[name].id,"target":target,"output":dest,
        "bytes":bytes.len(),"module_hash":hash(&bytes),"details":extra}),
    ))
}
