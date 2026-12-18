//! Opt-in native code generation for compiler-checked numeric plans.
//! This crate accepts no serialized IR or foreign object code.
mod cli;
#[cfg(feature = "cranelift")]
mod clif;
#[cfg(feature = "llvm")]
mod libllvm;
#[cfg(feature = "llvm")]
mod llvm;
#[cfg(test)]
mod tests;
mod workload;

#[doc(hidden)]
pub use cli::lab_main;

use serde_json::{Value, json};
use std::{rc::Rc, time::Instant};
use viz_lang_compiler::{Diagnostic, NumericPlan, VizResult, hash};

#[cfg(not(any(feature = "cranelift", feature = "llvm")))]
compile_error!("enable cranelift or llvm");
#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
compile_error!("the comparison host requires Linux ARM64 or x86-64");

type Entry = unsafe extern "C" fn(*const f64, *mut f64) -> u32;
type Report = Result<Value, String>;

/// Compile-stage nanoseconds in the lab report's existing JSON format.
pub type Timing = Value;
/// Generator, target and codegen identity in a serializable JSON record.
pub type BackendInfo = Value;

/// No logging or heap activity between timestamps. Different backends expose
/// different stage boundaries. Always compare the outer interval as well.
struct Clock {
    start: Instant,
    last: Instant,
    parts: Vec<(&'static str, u64)>,
}
impl Clock {
    fn start() -> Self {
        let parts = Vec::with_capacity(10);
        let start = Instant::now();
        Self {
            start,
            last: start,
            parts,
        }
    }
    fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        self.parts.push((name, (now - self.last).as_nanos() as u64));
        self.last = now;
    }
    fn finish(self) -> Timing {
        let total = self.start.elapsed().as_nanos() as u64;
        let mut stages = serde_json::Map::new();
        for (name, ns) in self.parts {
            stages.insert(name.into(), ns.into());
        }
        json!({"total_ns":total,"stages_ns":stages})
    }
}

/// Selected native generator. Callers must name an enabled backend.
#[derive(Clone, Copy)]
pub struct Engine(Backend);

#[derive(Clone, Copy)]
enum Backend {
    #[cfg(feature = "cranelift")]
    Cranelift,
    /// Holding the table is proof that libLLVM loaded and reported LLVM 19.
    #[cfg(feature = "llvm")]
    Llvm(&'static libllvm::Api),
}

enum Executable {
    #[cfg(feature = "cranelift")]
    Cranelift(clif::Jit),
    #[cfg(feature = "llvm")]
    Llvm(llvm::Jit),
}

/// Executable machine code pinned to the immutable plan which produced it.
pub struct Jit {
    plan: Rc<NumericPlan>,
    owner: Executable,
}

impl Jit {
    pub fn plan(&self) -> &NumericPlan {
        &self.plan
    }

    fn entry(&self) -> Entry {
        match &self.owner {
            #[cfg(feature = "cranelift")]
            Executable::Cranelift(j) => j.entry(),
            #[cfg(feature = "llvm")]
            Executable::Llvm(j) => j.entry(),
        }
    }
    fn invoke(&self, args: &[f64], output: &mut f64) -> VizResult<u32> {
        if args.len() != self.plan.arity() {
            return Err(self
                .plan
                .evaluate(args)
                .expect_err("the checked plan rejects mismatched arity"));
        }
        // SAFETY: the immutable plan that generated this code fixes its ABI.
        // The arguments have the correct length. The live owner pins the
        // code, and output is writable, aligned and disjoint from args.
        Ok(unsafe { (self.entry())(args.as_ptr(), output) })
    }

    /// Invoke the checked ABI and recover the interpreter's exact diagnostic.
    pub fn evaluate(&self, args: &[f64]) -> VizResult<f64> {
        let mut output = f64::NAN;
        let status = self.invoke(args, &mut output)?;
        if status == 0 && output.is_finite() {
            return Ok(output);
        }
        Err(self
            .plan
            .diagnostic(status)
            .unwrap_or_else(|| backend_error("invalid machine result").at(self.plan.name())))
    }
}

fn backend_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_CPU_LAB", message)
}

impl Engine {
    /// Naming llvm opens libLLVM the first time in this process. No other
    /// name or call loads it.
    pub fn new(name: &str) -> VizResult<Self> {
        let backend = match name {
            #[cfg(feature = "cranelift")]
            "cranelift" => Backend::Cranelift,
            #[cfg(feature = "llvm")]
            "llvm" => Backend::Llvm(
                libllvm::api()
                    .map_err(|reason| backend_error(format!("llvm is unavailable: {reason}")))?,
            ),
            _ => {
                return Err(backend_error(format!(
                    "backend {name} is unavailable in this build"
                )));
            }
        };
        Ok(Self(backend))
    }

    pub fn host_target() -> String {
        target_lexicon::Triple::host().to_string()
    }

    /// Metadata for versioning native artifacts, independent of the plan.
    /// Bind the checked definition and host compatibility separately.
    pub fn info(self, triple: &str) -> VizResult<BackendInfo> {
        if !matches!(
            triple,
            "aarch64-unknown-linux-gnu" | "x86_64-unknown-linux-gnu"
        ) {
            return Err(backend_error(format!("unsupported native target {triple}")));
        }
        let (name, version, policy, lowering) = match self.0 {
            #[cfg(feature = "cranelift")]
            Backend::Cranelift => (
                "cranelift",
                "0.138.1".to_owned(),
                "ISA defaults with speed optimization",
                include_str!("clif.rs"),
            ),
            #[cfg(feature = "llvm")]
            Backend::Llvm(api) => (
                "llvm",
                llvm::version(api),
                "generic baseline with default<O2>",
                // The C API table fixes the enumerator values passed to LLVM.
                concat!(include_str!("llvm.rs"), include_str!("libllvm.rs")),
            ),
        };
        let abi = "viz-lang:numeric-entry-f64@1";
        let id = hash(&(
            abi,
            name,
            &version,
            triple,
            policy,
            lowering,
            include_str!("../Cargo.toml"),
        ));
        Ok(
            json!({"backend":name,"version":version,"target":triple,"abi":abi,
            "codegen_id":id,"policy":policy,"object_format":"ELF64","symbol":"viz_entry"}),
        )
    }

    pub fn jit(self, plan: Rc<NumericPlan>) -> VizResult<(Jit, Timing)> {
        let mut clock = Clock::start();
        let owner = match self.0 {
            #[cfg(feature = "cranelift")]
            Backend::Cranelift => {
                Executable::Cranelift(clif::jit(&plan, &mut clock).map_err(backend_error)?)
            }
            #[cfg(feature = "llvm")]
            Backend::Llvm(api) => {
                Executable::Llvm(llvm::jit(api, &plan, &mut clock).map_err(backend_error)?)
            }
        };
        Ok((Jit { plan, owner }, clock.finish()))
    }

    /// Emit a relocatable object exporting a single checked `viz_entry`.
    pub fn object(self, plan: &NumericPlan, triple: &str) -> VizResult<(Vec<u8>, Timing)> {
        let mut clock = Clock::start();
        let bytes = match self.0 {
            #[cfg(feature = "cranelift")]
            Backend::Cranelift => clif::object(plan, triple, &mut clock),
            #[cfg(feature = "llvm")]
            Backend::Llvm(api) => llvm::object(api, plan, triple, &mut clock),
        }
        .map_err(backend_error)?;
        Ok((bytes, clock.finish()))
    }
}

fn diagnostic(error: Diagnostic) -> String {
    json!(error).to_string()
}
