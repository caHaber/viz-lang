use super::{Clock, Engine, NumericPlan, Report, diagnostic, workload};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::ExitCode, rc::Rc};
use viz_lang_compiler::{CHECKER, Diagnostic, numeric_plan, parse};

fn samples(text: &str) -> Result<usize, String> {
    text.parse::<usize>()
        .ok()
        .filter(|n| (1..=10_000).contains(n))
        .ok_or_else(|| "samples must be an integer in 1..=10000".to_owned())
}

pub(super) fn frontend(source: &str, name: &str) -> Result<(Rc<NumericPlan>, Value), String> {
    let mut clock = Clock::start();
    let program = parse(source).map_err(diagnostic)?;
    clock.lap("parse");
    let plan = numeric_plan(&program, name).map_err(diagnostic)?;
    clock.lap("check_and_plan");
    let timing = clock.finish();
    Ok((Rc::new(plan), timing))
}

fn run(args: &[String]) -> Report {
    let [action, backend, file, name, options @ ..] = args else {
        return Err("expected run|bench|object cranelift|llvm FILE.viz NAME ...".into());
    };
    let engine = Engine::new(backend).map_err(diagnostic)?;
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
            let (kernel,jit)=engine.jit(Rc::clone(&plan)).map_err(diagnostic)?;
            let value=kernel.evaluate(&input).map_err(diagnostic)?;
            json!({"jit":jit,"value":value,"bits":format!("{:016x}",value.to_bits())})
        },
        ("bench",[count,compiles])=>workload::bench(engine,&plan,&source,samples(count)?,samples(compiles)?)?,
        ("object",[triple,output,count])=>{
            let n=samples(count)?;
            let (bytes,first)=engine.object(&plan,triple).map_err(diagnostic)?;
            let mut compiled=Vec::new();
            for _ in 0..n{
                let (next,sample)=engine.object(&plan,triple).map_err(diagnostic)?;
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
    record["host"] = json!(Engine::host_target());
    record["checker"] = json!(&*CHECKER);
    record["definition"] = json!(plan.definition_id());
    record["steps"] = json!(plan.steps().len());
    record["frontend"] = times;
    record["memory_before"] = info;
    Ok(record)
}

#[doc(hidden)]
pub fn lab_main() -> ExitCode {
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
