use serde_json::{Value, json};
use std::{collections::BTreeMap, env, hint::black_box, time::Instant};
use viz_gpu::Runtime;
use viz_lang_compiler::{gpu_kernel, parse, surface_grid, verify};
use viz_runtime::input::Frame;

fn percentile95(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s[((s.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)]
}
fn metric(v: Vec<f64>, unit: &str) -> Value {
    let mut s = v.clone();
    s.sort_by(f64::total_cmp);
    let median = if s.len().is_multiple_of(2) {
        (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0
    } else {
        s[s.len() / 2]
    };
    json!({"unit":unit,"raw":v,"median":median,"p95":percentile95(&v),"max":v.iter().copied().fold(f64::NEG_INFINITY,f64::max)})
}
fn ms<F: FnMut()>(n: usize, mut f: F) -> Vec<f64> {
    (0..n)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect()
}
fn wait(rt: &Runtime) -> Result<(), String> {
    rt.wait().map_err(|e| e.to_string())
}
fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().collect();
    let n = args
        .windows(2)
        .find(|x| x[0] == "--samples")
        .map(|x| x[1].parse::<usize>().unwrap_or(5))
        .unwrap_or(5);
    if n == 0 {
        return Err("--samples must be positive".into());
    }
    let src = include_str!("../viz/examples/terrain.viz");
    let prog = parse(src).map_err(|e| e.to_string())?;
    let mut metrics: BTreeMap<String, Value> = BTreeMap::new();
    metrics.insert(
        "native.parse".into(),
        metric(
            ms(n, || {
                black_box(parse(black_box(src)).unwrap());
            }),
            "ms",
        ),
    );
    let report = verify(&prog).map_err(|e| e.to_string())?;
    metrics.insert(
        "native.typecheck".into(),
        metric(
            ms(n, || {
                black_box(verify(black_box(&prog)).unwrap());
            }),
            "ms",
        ),
    );
    let wasm_exports = vec!["peak".to_string()];
    metrics.insert(
        "native.emit".into(),
        metric(
            ms(n, || {
                black_box(
                    viz_lang_compiler::emit_scalar_wasm(black_box(&prog), &wasm_exports).unwrap(),
                );
            }),
            "ms",
        ),
    );
    metrics.insert(
        "native.compile_and_emit".into(),
        metric(
            ms(n, || {
                black_box(viz_lang_compiler::compile(black_box(src)).unwrap());
            }),
            "ms",
        ),
    );
    let arrows = include_bytes!("../arrow/fixtures/terrain.arrows");
    let frame = Frame::arrow(prog.get("terrain").ok_or("terrain def missing")?, arrows)
        .map_err(|e| e.to_string())?;
    let mut ds = serde_json::Map::new();
    ds.insert(
        "terrain_source".into(),
        json!({"path":"viz/examples/terrain.viz","bytes":src.len()}),
    );
    ds.insert(
        "terrain_arrows".into(),
        json!({"path":"arrow/fixtures/terrain.arrows","bytes":arrows.len(),"rows":frame.count}),
    );
    let side = 256usize;
    let mut words = Vec::with_capacity(side * side * 2);
    for y in 0..side {
        for x in 0..side {
            words.extend([
                (-3.0 + 6.0 * x as f32 / (side - 1) as f32).to_bits(),
                (-3.0 + 6.0 * y as f32 / (side - 1) as f32).to_bits(),
            ]);
        }
    }
    ds.insert("generated_grid".into(),json!({"width":side,"height":side,"rows":side*side,"columns":2,"bytes":words.len()*4,"range":[-3,3]}));
    let kernel = gpu_kernel(&prog, &report.facts, "terrain").map_err(|e| e.to_string())?;
    let grid = surface_grid(prog.get("terrain").unwrap(), &kernel, &words)
        .ok_or("generated grid failed terrain grid detection")?;
    let mut rt = pollster::block_on(Runtime::new()).map_err(|e| e.to_string())?;
    let adapter = rt.adapter.clone();
    let input = rt
        .upload(&words, kernel.columns)
        .map_err(|e| e.to_string())?;
    // Warm pipeline creation and verify deterministic nonempty output before timed samples.
    let resident = rt
        .dispatch_uploaded(&kernel, &input, None)
        .map_err(|e| e.to_string())?;
    wait(&rt)?;
    let check = rt.read(&resident).map_err(|e| e.to_string())?;
    if check.len() != side * side || check.iter().any(|r| f32::from_bits(r[3]) < 0.0) {
        return Err(format!(
            "GPU correctness guard failed (rows {}, expected {}; first status {:?})",
            check.len(),
            side * side,
            check.first().map(|r| f32::from_bits(r[3]))
        ));
    }
    metrics.insert(
        "native.gpu.dispatch_completion".into(),
        metric(
            ms(n, || {
                rt.dispatch_uploaded(&kernel, &input, None).unwrap();
                wait(&rt).unwrap()
            }),
            "ms",
        ),
    );
    let surf = rt
        .surface(&resident, &grid, 512, 512, 0.7, 0.5)
        .map_err(|e| e.to_string())?;
    wait(&rt)?;
    metrics.insert(
        "native.gpu.render_completion".into(),
        metric(
            ms(n, || {
                let s = rt.surface(&resident, &grid, 512, 512, 0.7, 0.5).unwrap();
                black_box(s);
                wait(&rt).unwrap()
            }),
            "ms",
        ),
    );
    metrics.insert(
        "native.gpu.redraw_completion".into(),
        metric(
            ms(n, || {
                rt.redraw_surface(&surf, 0.7, 0.5).unwrap();
                wait(&rt).unwrap()
            }),
            "ms",
        ),
    );
    let mut read_ms = Vec::new();
    let mut read_bytes = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        let px = rt.read_rgba(&surf).map_err(|e| e.to_string())?;
        read_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        if px.len() != 512 * 512 * 4 {
            return Err("pixel readback size mismatch".into());
        }
        read_bytes.push(px.len() as f64)
    }
    metrics.insert("native.gpu.pixel_readback".into(), metric(read_ms, "ms"));
    metrics.insert(
        "native.gpu.export_bytes".into(),
        metric(read_bytes, "bytes"),
    );
    let rustc = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .map(|x| String::from_utf8_lossy(&x.stdout).trim().to_owned())
        .unwrap_or_else(|| "unavailable".into());
    let env = json!({"os":env::consts::OS,"arch":env::consts::ARCH,"rustc":rustc,"adapter":{"name":adapter.name,"backend":format!("{:?}",adapter.backend),"device_type":format!("{:?}",adapter.device_type),"vendor":adapter.vendor,"device":adapter.device}});
    println!(
        "{}",
        json!({"schema_version":1,"environment":env,"datasets":ds,"metrics":metrics,"notes":["Same-process native timings use one Runtime, adapter, device, queue, uploaded typed input, and verified terrain kernel.","Dispatch timing includes host encode/submit and device completion; render timing includes offscreen surface setup/encode/submit and completion.","Pixel readback/export is separately measured and excluded from render timing. Pipeline is warmed before GPU samples.","Generated grid is deterministic 256 by 256 f32 x/y terrain input. Correctness guard checks output length and guarded status."]})
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("bench_gpu: {e}");
        std::process::exit(1)
    }
}
