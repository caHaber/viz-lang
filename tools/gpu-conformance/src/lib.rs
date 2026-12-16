#![cfg(test)]

use bytemuck::{Pod, Zeroable};
use viz_lang_compiler::{gpu_kernel, parse, project, prove::chart_gate, verify};
use serde_json::json;
use std::sync::mpsc;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Out([i32; 4]);

struct Gpu { device: wgpu::Device, queue: wgpu::Queue, name: String, backend: wgpu::Backend }

impl Gpu {
    fn new() -> Self {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            }).await.expect("a real native GPU adapter is required");
            let info = adapter.get_info();
            assert_ne!(info.device_type, wgpu::DeviceType::Cpu, "software adapter rejected: {info:?}");
            #[cfg(target_os = "macos")]
            assert_eq!(info.backend, wgpu::Backend::Metal, "expected native Metal: {info:?}");
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    required_limits: wgpu::Limits {
                        // These compute-only tests do not use textures or inter-stage variables.
                        max_texture_dimension_1d: 1,
                        max_texture_dimension_2d: 1,
                        max_texture_dimension_3d: 1,
                        max_inter_stage_shader_variables: 0,
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .await
                .expect("request device");
            Self { device, queue, name: info.name, backend: info.backend }
        })
    }

    fn run(&self, wgsl: &str, input: &[u8], rows: usize, output_count: usize) -> Vec<Out> {
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-lang generated WGSL"), source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        let input_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("input rows"), contents: input, usage: wgpu::BufferUsages::STORAGE,
        });
        let zeroes = vec![Out::zeroed(); output_count];
        let output_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("projection readback"), contents: bytemuck::cast_slice(&zeroes),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mapped projection"), size: (output_count * 16) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("viz-lang projection"), layout: None, module: &module, entry_point: Some("main"),
            compilation_options: Default::default(), cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projection buffers"), layout: &pipeline.get_bind_group_layout(0), entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: input_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: output_buf.as_entire_binding() },
            ],
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        { let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
          pass.set_pipeline(&pipeline); pass.set_bind_group(0, &bind, &[]);
          pass.dispatch_workgroups((rows as u32 + 63) / 64, 1, 1); }
        encoder.copy_buffer_to_buffer(&output_buf, 0, &readback, 0, (output_count * 16) as u64);
        self.queue.submit([encoder.finish()]);
        let slice = readback.slice(..); let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).expect("device poll"); rx.recv().expect("map callback").expect("map readback");
        let values = bytemuck::cast_slice(&slice.get_mapped_range()).to_vec();
        readback.unmap(); values
    }
}

const LATENCY: &str = include_str!("../../../examples/statistics/latency.viz");
const TERRAIN: &str = include_str!("../../../viz/examples/terrain.viz");
const INTEGER_EDGES: &str = r#"
fn divrem(x:i64,y:i64)->i64 { if y==0 { 0 } else { x / y + x % y } }
fn positive(x:i64)->i64 requires x > 0 { x }
pub chart edges(x:i64,y:i64) { missing reject; line(to_float(x),to_float(divrem(x,y))); }
pub chart contract(x:i64) { missing reject; line(to_float(x),to_float(positive(x))); }
"#;
const CANCEL: &str = "fn cancel(x:i64)->i64 { (x + 1) - 1 } chart arithmetic(x:i64) { missing reject; line(to_float(x),to_float(cancel(x))); }";
const CONTRACT: &str = "fn positive(x:i64)->i64 requires x > 0 { x } chart contract(x:i64) { missing reject; line(to_float(x),to_float(positive(x))); }";
const FILTERED: &str = "chart filtered(x:i64) { missing reject; line(to_float(x),to_float(x)) when x > 0; }";

fn approved(src: &str, chart: &str) -> (viz_lang_compiler::Program, viz_lang_compiler::GpuKernel, viz_lang_compiler::prove::ProofReport) {
    let p = parse(src).unwrap(); let report = verify(&p).unwrap();
    let proofs = chart_gate(&p, &report.facts, &()).unwrap();
    let k = gpu_kernel(&p, &report.facts, chart).unwrap();
    if !k.obligations.is_empty() {
        let receipt = k.receipt(&p, &report.facts, &proofs).unwrap().unwrap();
        assert!(k.accepts(&p, &report.facts, &receipt));
    }
    (p, k, proofs)
}

#[test]
fn device_report() { let gpu = Gpu::new(); eprintln!("adapter={} backend={:?}", gpu.name, gpu.backend); }

#[test]
fn exhaustive_latency_i32_projection_in_bounded_chunks() {
    let gpu = Gpu::new(); let (p, k, _) = approved(LATENCY, "latency");
    assert_eq!(k.precision, viz_lang_compiler::Precision::I32);
    assert!(k.obligations.contains("capped_ms"));
    for lo in (0..=60_000i64).step_by(50_000) {
        let hi = (lo + 49_999).min(60_000); let rows: Vec<_> = (lo..=hi).map(|v| json!([v, v])).collect();
        let cpu = project(&p, "latency", &rows).unwrap();
        let mut input = Vec::with_capacity(rows.len()*8);
        for v in lo..=hi { input.extend_from_slice(&(v as i32).to_ne_bytes()); input.extend_from_slice(&(v as i32).to_ne_bytes()); }
        let actual = gpu.run(&k.wgsl, &input, rows.len(), rows.len());
        for (idx, result) in actual.iter().enumerate() {
            assert_eq!(result.0[3], 1, "GPU status at {}", lo + idx as i64);
            assert_eq!(result.0[1] as i64, cpu[0][idx].unwrap()[1] as i64, "latency {}", lo + idx as i64);
        }
    }
}

#[test]
fn approximate_terrain_runs_on_device() {
    let gpu = Gpu::new(); let (p,k,_)=approved(TERRAIN,"terrain"); let rows=vec![json!([0.0,0.0]),json!([1.1,0.5]),json!([-1.0,-0.7])];
    let cpu=project(&p,"terrain",&rows).unwrap(); let mut input=Vec::new();
    for r in &rows { for x in r.as_array().unwrap() { input.extend_from_slice(&(x.as_f64().unwrap() as f32).to_ne_bytes()); } }
    let actual=gpu.run(&k.wgsl,&input,rows.len(),rows.len());
    for i in 0..rows.len() { assert_eq!(f32::from_bits(actual[i].0[3] as u32),1.0); for axis in 0..3 { assert!((f64::from(f32::from_bits(actual[i].0[axis] as u32))-cpu[0][i].unwrap()[axis]).abs()<2e-4); } }
}

#[test]
fn integer_edges_short_circuit_and_contract_statuses() {
    let gpu=Gpu::new(); let p=parse(INTEGER_EDGES).unwrap(); let report=verify(&p).unwrap(); let k=gpu_kernel(&p,&report.facts,"edges").unwrap();
    let values=[(7,3),(-7,3),(7,-3),(-7,-3),(i32::MIN as i64,-1),(7,0)];
    let rows:Vec<_>=values.iter().map(|(x,y)|json!([x,y])).collect();
    let mut bytes=Vec::new(); for (x,y) in values { bytes.extend_from_slice(&(x as i32).to_ne_bytes()); bytes.extend_from_slice(&(y as i32).to_ne_bytes()); }
    let got=gpu.run(&k.wgsl,&bytes,rows.len(),rows.len()); let valid:Vec<_>=rows.iter().zip(values).filter(|(_, (x,y))| !(*x==i32::MIN as i64 && *y == -1)).map(|(r,_)|r.clone()).collect(); let cpu=project(&p,"edges",&valid).unwrap();
    for (i,(x,y)) in values.iter().enumerate() {
        let expected=if *x==i32::MIN as i64 && *y == -1 { -1 } else { 1 };
        assert_eq!(got[i].0[3],expected,"div/rem guarded lane {i}");
        if expected==1 { let ci=values[..i].iter().filter(|(a,b)| !(*a==i32::MIN as i64 && *b == -1)).count(); assert_eq!(got[i].0[1] as i64,cpu[0][ci].unwrap()[1] as i64,"signed division/remainder ({x},{y})"); }
    }

    let p=parse(CANCEL).unwrap(); let report=verify(&p).unwrap(); let k=gpu_kernel(&p,&report.facts,"arithmetic").unwrap(); let xs=[0i64,1,i32::MAX as i64,-1];
    let bytes:Vec<_>=xs.iter().flat_map(|x|(*x as i32).to_ne_bytes()).collect();
    let got=gpu.run(&k.wgsl,&bytes,xs.len(),xs.len());
    assert_eq!(got.iter().map(|v|v.0[3]).collect::<Vec<_>>(),[1,1,-1,1]);

    let (_,k,_)=approved(CONTRACT,"contract"); let xs=[1i64,0,-2]; let bytes:Vec<_>=xs.iter().flat_map(|x|(*x as i32).to_ne_bytes()).collect();
    let got=gpu.run(&k.wgsl,&bytes,xs.len(),xs.len());
    assert_eq!(got.iter().map(|v|v.0[3]).collect::<Vec<_>>(),[1,-1,-1]);

    let (_,k,_)=approved(FILTERED,"filtered"); let xs=[-1i64,0,1]; let bytes:Vec<_>=xs.iter().flat_map(|x|(*x as i32).to_ne_bytes()).collect();
    let got=gpu.run(&k.wgsl,&bytes,xs.len(),xs.len());
    assert_eq!(got.iter().map(|v|v.0[3]).collect::<Vec<_>>(),[0,0,1]);
}

#[test]
fn bounded_integer_histogram_bin_matches_cpu_and_guards_invalid_rows() {
    let source = r#"
        use std::stats::histogram_bin_i64;
        chart bins(x:i64, low:i64, high:i64, width:i64) {
            missing reject;
            line(to_float(x), to_float(histogram_bin_i64(x, low, high, width)));
        }
    "#;
    let (program, kernel, _) = approved(source, "bins");
    assert_eq!(kernel.precision, viz_lang_compiler::Precision::I32);
    assert!(kernel.obligations.contains("histogram_bin_i64"));
    let valid = [
        [-10, -10, 10, 5],
        [-6, -10, 10, 5],
        [-5, -10, 10, 5],
        [9, -10, 10, 5],
        [10, -10, 10, 5],
        [11, -10, 11, 5],
        [7, 7, 7, 5],
        [1_000_000_000, -1_000_000_000, 1_000_000_000, 1],
    ];
    let invalid = [[4, 0, 3, 1], [3, 0, 3, 0], [0, i32::MIN, i32::MAX, 1]];
    let rows = valid.iter().map(|row| json!(row)).collect::<Vec<_>>();
    let expected = project(&program, "bins", &rows).unwrap();
    let input = valid
        .iter()
        .chain(&invalid)
        .flatten()
        .flat_map(|value| value.to_ne_bytes())
        .collect::<Vec<_>>();
    let row_count = valid.len() + invalid.len();
    let actual = Gpu::new().run(&kernel.wgsl, &input, row_count, row_count);
    for (lane, output) in actual[..valid.len()].iter().enumerate() {
        assert_eq!(output.0[3], 1, "valid lane {lane}");
        assert_eq!(f64::from(output.0[1]), expected[0][lane].unwrap()[1]);
    }
    for output in &actual[valid.len()..] {
        assert_eq!(output.0[3], -1);
    }
}
