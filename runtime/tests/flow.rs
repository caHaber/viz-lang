use serde_json::json;
use viz_gpu::Runtime;
use viz_lang_compiler::{FlowField, Program, parse, run};

const SOURCE: &str = include_str!("../../viz/examples/flow.viz");

fn reference(p: &Program, names: [&str; 2], pt: [f64; 2], time: f64, dt: f64) -> [f64; 3] {
    let velocity = |[x, y]: [f64; 2], t| {
        names.map(|name| {
            run(p, name, vec![json!(x), json!(y), json!(t)])
                .unwrap()
                .as_f64()
                .unwrap()
        })
    };
    let advance =
        |[u, v]: [f64; 2], h: f64| [(pt[0] + h * u).clamp(0., 2.), (pt[1] + h * v).clamp(0., 1.)];
    let mid = advance(velocity(pt, time), dt / 2.);
    let v = velocity(mid, time + dt / 2.);
    let [x, y] = advance(v, dt);
    [x, y, v[0].hypot(v[1])]
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn retained_flow_matches_interpreted_midpoints_including_ring_wrap_and_walls() {
    let gpu = pollster::block_on(Runtime::new()).unwrap();
    eprintln!("{} {:?}", gpu.adapter.name, gpu.adapter.backend);
    let p = parse(SOURCE).unwrap();
    for names in [["gyre_u", "gyre_v"], ["cell_u", "cell_v"]] {
        let field = FlowField::compile(&p, names).unwrap();
        let mut seeds = vec![
            [0., 0.],
            [2., 1.],
            [0., 0.34],
            [1.78, 0.],
            [0.1, 0.7],
            [1.55, 0.85],
            [1., 0.5],
        ];
        for i in 0..250 {
            seeds.push([0.04 + (i % 24) as f32 * 0.08, 0.05 + (i / 24) as f32 * 0.09]);
        }
        for bad in [[f32::NAN, 0.], [1., f32::INFINITY], [2.1, 0.], [0., -0.1]] {
            assert!(gpu.start_flow(&field, &[bad], 4, [130, 65]).is_err());
        }
        let mut live = gpu.start_flow(&field, &seeds, 8, [390, 195]).unwrap();
        let handle = live.state().clone();
        assert_eq!(live.plan().state_bytes, 257 * 8 * 16);
        assert_eq!(live.plan().automatic_readback_bytes, 0);
        assert!(live.draw().is_err());
        assert!(live.advance(f32::INFINITY, 0.01).is_err());
        assert!(live.advance(0., 0.251).is_err());
        assert!(live.advance(0., -0.01).is_err());
        assert_eq!(live.head(), 0);
        assert_eq!(gpu.flow_particle(&live, 256, 0).unwrap()[..2], seeds[256]);
        assert!(gpu.flow_particle(&live, 257, 0).is_err());
        assert!(gpu.flow_particle(&live, 0, 1).is_err());
        let dt = 0.025_f32;
        for step in 0..24 {
            live.advance(step as f32 * dt, dt).unwrap();
        }
        assert_eq!(live.head(), 0);
        assert_eq!(handle, *live.state());
        assert!(gpu.read_flow_rgba(&live).is_err());
        live.draw().unwrap();
        gpu.wait().unwrap();
        assert_eq!(gpu.flow_failures(&live).unwrap(), 0);
        assert!(gpu.flow_particle(&live, 0, 8).is_err());
        let mut max_error = 0.0_f64;
        for index in [0, 1, 2, 3, 4, 5, 6, 127, 256] {
            let [x, y] = seeds[index];
            let mut pt = [f64::from(x), f64::from(y)];
            for step in 0..24 {
                let expected = reference(&p, names, pt, f64::from(step as f32 * dt), f64::from(dt));
                pt = [expected[0], expected[1]];
                if [16, 20, 23].contains(&step) {
                    let actual = gpu.flow_particle(&live, index as u32, 23 - step).unwrap();
                    assert_eq!(actual[3], 1.);
                    for (a, b) in actual.into_iter().zip(expected) {
                        assert!(a.is_finite());
                        max_error = max_error.max((a as f64 - b).abs());
                    }
                }
            }
        }
        eprintln!("{names:?} max abs error {max_error}");
        assert!(max_error < 0.00002);
        let pixels = gpu.read_flow_rgba(&live).unwrap();
        assert_eq!(pixels.len(), 390 * 195 * 4);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|v| v[1] > 75)
                .count()
                > 400
        );
        live.draw().unwrap();
        assert_eq!(pixels, gpu.read_flow_rgba(&live).unwrap());
        live.advance(0.6, dt).unwrap();
        assert!(gpu.read_flow_rgba(&live).is_err());
    }
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn failed_arithmetic_stays_hidden_and_counts_one_failure_per_seed() {
    let p = parse("kernel broken(x:f64,y:f64,t:f64)->f64{1.0 / (x-x)}").unwrap();
    let field = FlowField::compile(&p, ["broken"; 2]).unwrap();
    let gpu = pollster::block_on(Runtime::new()).unwrap();
    let mut live = gpu
        .start_flow(&field, &[[0.5, 0.25]; 65], 3, [128, 64])
        .unwrap();
    live.advance_batch(&[[0.0, 0.125]; 5]).unwrap();
    live.draw().unwrap();
    assert_eq!(gpu.flow_failures(&live).unwrap(), 65);
    assert_eq!(gpu.flow_particle(&live, 64, 0).unwrap()[3], 0.);
    let pixels = gpu.read_flow_rgba(&live).unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel == &pixels[..4])
    );
    let other = pollster::block_on(Runtime::new()).unwrap();
    assert!(other.flow_failures(&live).is_err());
    assert!(other.read_flow_rgba(&live).is_err());
    assert!(other.flow_particle(&live, 0, 0).is_err());
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn batch_reuses_the_two_slot_ring_and_rejects_invalid_clocks_before_change() {
    let gpu = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(SOURCE).unwrap();
    let field = FlowField::compile(&program, ["gyre_u", "gyre_v"]).unwrap();
    let seeds = [[0.3, 0.5], [0.8, 0.1], [1.5, 0.76]];
    let mut scalar = gpu.start_flow(&field, &seeds, 2, [128, 64]).unwrap();
    let mut batch = gpu.start_flow(&field, &seeds, 2, [128, 64]).unwrap();
    let clocks = FlowField::clock(0.3125, 0.025, 119).unwrap();
    let ring = batch.state().clone();
    assert!(batch.advance_batch(&clocks.steps).is_err());
    assert!(
        batch
            .advance_batch(&[[0.0, 0.025], [f32::NAN, 0.025]])
            .is_err()
    );
    batch.advance_batch(&[]).unwrap();
    assert_eq!(batch.head(), 0);
    assert!(batch.draw().is_err());
    for &[time, dt] in &clocks.steps {
        scalar.advance(time, dt).unwrap();
    }
    for frames in clocks.steps.chunks(batch.plan().batch_steps as usize) {
        batch.advance_batch(frames).unwrap();
    }
    assert_eq!(batch.state(), &ring);
    assert_eq!(batch.head(), scalar.head());
    let mut snapshot = Vec::new();
    for i in 0..seeds.len() as u32 {
        for age in 0..2 {
            let expected = gpu.flow_particle(&scalar, i, age).unwrap();
            let actual = gpu.flow_particle(&batch, i, age).unwrap();
            assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
            snapshot.push(actual);
        }
    }
    scalar.draw().unwrap();
    batch.draw().unwrap();
    assert_eq!(
        gpu.read_flow_rgba(&batch).unwrap(),
        gpu.read_flow_rgba(&scalar).unwrap()
    );
    assert_eq!(gpu.flow_failures(&batch).unwrap(), 0);
    eprintln!(
        "FLOW_RING_JSON={}",
        json!({"seeds":seeds,"slots":2,"start":0.3125,"dt":0.025,
        "steps":clocks.steps.len(),"points":snapshot,"adapter":gpu.adapter.name})
    );
}

#[test]
#[ignore = "requires a WebGPU adapter"]
fn authored_advance_changes_device_path_and_invalid_result_is_hidden() {
    let gpu = pollster::block_on(Runtime::new()).unwrap();
    let authored = |expression| {
        parse(&format!(
            "{SOURCE}\nfn authored(position:f64,velocity:f64,step:f64,upper:f64)->f64{{{expression}}}"
        ))
        .unwrap()
    };
    let names = ["cell_u", "cell_v"];
    let program = authored("fmin(upper, fmax(0.0, position + 0.5 * step * velocity))");
    let slow = FlowField::compile_with_advance(&program, names, "authored").unwrap();
    let normal = FlowField::compile(&program, names).unwrap();
    let first = [0.23, 0.39];
    let step = 0.125;
    let draw = |field: &FlowField| {
        let mut live = gpu.start_flow(field, &[first], 4, [128, 64]).unwrap();
        live.advance(0.0, step).unwrap();
        live.draw().unwrap();
        let failures = gpu.flow_failures(&live).unwrap();
        (gpu.flow_particle(&live, 0, 0).unwrap(), failures)
    };
    let (actual, failures) = draw(&slow);
    let (stock, stock_failures) = draw(&normal);
    assert_eq!((failures, stock_failures), (0, 0));
    assert_eq!(actual[3], 1.0);
    assert_ne!(actual[..2], stock[..2]);
    let expected = reference(
        &program,
        names,
        first.map(f64::from),
        0.0,
        0.5 * f64::from(step),
    );
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (f64::from(a) - b).abs() < 2e-5)
    );

    let invalid = FlowField::compile_with_advance(&authored("3.0"), names, "authored").unwrap();
    let (particle, failures) = draw(&invalid);
    assert_eq!(failures, 1);
    assert_eq!(particle[3], 0.0);

    let edge = parse("kernel gust(x:f64,y:f64,t:f64)->f64 { 1152921504606846976.0 }").unwrap();
    let gust = FlowField::compile(&edge, ["gust"; 2]).unwrap();
    let (particle, failures) = draw(&gust);
    assert_eq!(failures, 0);
    assert_eq!([particle[0], particle[1], particle[3]], [2.0, 1.0, 1.0]);
}
