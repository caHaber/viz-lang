//! Optional, out-of-workspace comparison of native code generators.
//! Only the compiler can construct a NumericPlan. This tool accepts .viz
//! source and never loads object code or instruction streams from a caller.
#[cfg(feature = "cranelift")]
mod clif;
#[cfg(feature = "llvm")]
mod llvm;
#[cfg(test)]
mod tests;
mod workload;

use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::ExitCode, time::Instant};
use viz_lang_compiler::{CHECKER, Diagnostic, NumericPlan, numeric_plan, parse};

#[cfg(not(any(feature = "cranelift", feature = "llvm")))]
compile_error!("enable cranelift or llvm");
#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
compile_error!("the comparison host requires Linux ARM64 or x86-64");

type Entry = unsafe extern "C" fn(*const f64, *mut f64) -> u32;
type Report = Result<Value, String>;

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
    fn finish(self) -> Value {
        let total = self.start.elapsed().as_nanos() as u64;
        let mut stages = serde_json::Map::new();
        for (name, ns) in self.parts {
            stages.insert(name.into(), ns.into());
        }
        json!({"total_ns":total,"stages_ns":stages})
    }
}

#[derive(Clone, Copy)]
enum Engine {
    #[cfg(feature = "cranelift")]
    Cranelift,
    #[cfg(feature = "llvm")]
    Llvm,
}

enum Executable {
    #[cfg(feature = "cranelift")]
    Cranelift(clif::Jit),
    #[cfg(feature = "llvm")]
    Llvm(llvm::Jit),
}

struct Kernel<'a> {
    plan: &'a NumericPlan,
    owner: Executable,
}

impl Kernel<'_> {
    fn entry(&self) -> Entry {
        match &self.owner {
            #[cfg(feature = "cranelift")]
            Executable::Cranelift(j) => j.entry(),
            #[cfg(feature = "llvm")]
            Executable::Llvm(j) => j.entry(),
        }
    }
    fn invoke(&self, args: &[f64], output: &mut f64) -> Result<u32, String> {
        if args.len() != self.plan.arity() {
            return Err(format!("expected {} arguments", self.plan.arity()));
        }
        // SAFETY: the immutable plan that generated this code fixes its ABI.
        // The arguments have the correct length. The live owner pins the
        // code, and output is writable, aligned and disjoint from args.
        Ok(unsafe { (self.entry())(args.as_ptr(), output) })
    }
    fn evaluate(&self, args: &[f64]) -> Result<f64, String> {
        let mut output = f64::NAN;
        let status = self.invoke(args, &mut output)?;
        if status == 0 && output.is_finite() {
            return Ok(output);
        }
        Err(self
            .plan
            .diagnostic(status)
            .map(diagnostic)
            .unwrap_or_else(|| "invalid machine result".to_owned()))
    }
}

impl Engine {
    fn new(name: &str) -> Result<Self, String> {
        match name {
            #[cfg(feature = "cranelift")]
            "cranelift" => Ok(Self::Cranelift),
            #[cfg(feature = "llvm")]
            "llvm" => Ok(Self::Llvm),
            _ => Err(format!("backend {name} is unavailable in this build")),
        }
    }
    fn jit(self, plan: &NumericPlan) -> Result<(Kernel<'_>, Value), String> {
        let mut clock = Clock::start();
        let owner = match self {
            #[cfg(feature = "cranelift")]
            Self::Cranelift => Executable::Cranelift(clif::jit(plan, &mut clock)?),
            #[cfg(feature = "llvm")]
            Self::Llvm => Executable::Llvm(llvm::jit(plan, &mut clock)?),
        };
        Ok((Kernel { plan, owner }, clock.finish()))
    }
    fn object(self, plan: &NumericPlan, triple: &str) -> Result<(Vec<u8>, Value), String> {
        let mut clock = Clock::start();
        let bytes = match self {
            #[cfg(feature = "cranelift")]
            Self::Cranelift => clif::object(plan, triple, &mut clock)?,
            #[cfg(feature = "llvm")]
            Self::Llvm => llvm::object(plan, triple, &mut clock)?,
        };
        Ok((bytes, clock.finish()))
    }
}

fn diagnostic(error: Diagnostic) -> String {
    json!(error).to_string()
}

fn samples(text: &str) -> Result<usize, String> {
    text.parse::<usize>()
        .ok()
        .filter(|n| (1..=10_000).contains(n))
        .ok_or_else(|| "samples must be an integer in 1..=10000".to_owned())
}

fn frontend(source: &str, name: &str) -> Result<(NumericPlan, Value), String> {
    let mut clock = Clock::start();
    let program = parse(source).map_err(diagnostic)?;
    clock.lap("parse");
    let plan = numeric_plan(&program, name).map_err(diagnostic)?;
    clock.lap("check_and_plan");
    Ok((plan, clock.finish()))
}

fn run(args: &[String]) -> Report {
    let [action, backend, file, name, options @ ..] = args else {
        return Err("expected run|bench|object cranelift|llvm FILE.viz NAME ...".into());
    };
    let engine = Engine::new(backend)?;
    if Path::new(file).extension().is_none_or(|ext| ext != "viz") {
        return Err("expected a .viz input".into());
    }
    let source = fs::read_to_string(file).map_err(|e| e.to_string())?;
    let (plan, times) = frontend(&source, name)?;
    let info = workload::memory();
    let mut record=match (action.as_str(), options){
        ("run",[args])=>{
            let input:Vec<f64>=serde_json::from_str(args).map_err(|e|e.to_string())?;
            if input.len()!=plan.arity(){return Err("wrong argument count".into())}
            let (kernel,jit)=engine.jit(&plan)?;
            let value=kernel.evaluate(&input)?;
            json!({"jit":jit,"value":value,"bits":format!("{:016x}",value.to_bits())})
        },
        ("bench",[count,compiles])=>workload::bench(engine,&plan,&source,samples(count)?,samples(compiles)?)?,
        ("object",[triple,output,count])=>{
            let n=samples(count)?;
            let (bytes,first)=engine.object(&plan,triple)?;
            let mut compiled=Vec::new();
            for _ in 0..n{
                let (next,sample)=engine.object(&plan,triple)?;
                if bytes!=next{return Err("non-deterministic object bytes".into())}
                compiled.push(sample);
            }
            // Never overwrite a previous artifact in a shared directory.
            let mut f=fs::File::create_new(output).map_err(|e|e.to_string())?;
            f.write_all(&bytes).map_err(|e|e.to_string())?;
            json!({"target":triple,"bytes":bytes.len(),"first_compile":first,
                "repeated":compiled,"memory_after":workload::memory()})
        },
        _=>return Err("expected run ... JSON_ARRAY, bench ... SAMPLES COMPILES, or object ... TRIPLE NEW_OBJECT COMPILES".into())
    };
    record["schema"] = json!("viz-lang:cpu-lab@1");
    record["backend"] = json!(backend);
    record["action"] = json!(action);
    record["name"] = json!(name);
    record["host"] = json!(target_lexicon::Triple::host().to_string());
    record["checker"] = json!(&*CHECKER);
    record["definition"] = json!(plan.definition_id());
    record["steps"] = json!(plan.steps().len());
    record["frontend"] = times;
    record["memory_before"] = info;
    Ok(record)
}

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            let diagnostic = serde_json::from_str::<Diagnostic>(&err)
                .map(|d| json!(d))
                .unwrap_or_else(|_| json!({"code":"E_CPU_LAB","message":err}));
            eprintln!("{diagnostic}");
            ExitCode::FAILURE
        }
    }
}
