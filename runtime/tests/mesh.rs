use viz_gpu::Runtime;
use viz_lang_compiler::{Grid, gpu_kernel, parse, verify};

#[test]
#[ignore = "requires a working wgpu adapter; run with --include-ignored"]
fn resident_surface_draws_all_coastal_bands() {
    let source = "pub kernel normalize(x:f64,max:f64)->f64{x/max} pub chart terrain(x:f64,y:f64,z:f64){compute gpu;missing reject; rows |> mutate(height=normalize(z,100.0)) |> surface(x,y,height);}";
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "terrain").unwrap();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!(
        "wgpu {:?} · {}",
        runtime.adapter.backend, runtime.adapter.name
    );

    let (w, h) = (33usize, 33usize);
    let mut words = Vec::with_capacity(w * h * 3);
    for row in 0..h {
        for col in 0..w {
            words.extend([
                col as f32 / (w - 1) as f32,
                row as f32 / (h - 1) as f32,
                ((col * 7 + row * 11) % 101) as f32,
            ]);
        }
    }
    let resident = runtime
        .dispatch(
            &kernel,
            &words.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            None,
        )
        .unwrap();
    let grid = Grid {
        width: w,
        height: h,
        wire_step: w.max(h).div_ceil(17),
        points: w * h,
        triangles: 2 * (w - 1) * (h - 1),
    };
    let surface = runtime
        .surface(&resident, &grid, 480, 360, 0.7, 0.55)
        .unwrap();
    let pixels = runtime.read_rgba(&surface).unwrap();
    assert_eq!(pixels.len(), 480 * 360 * 4);
    let paper = [247, 246, 241, 255];
    assert!(
        pixels.as_chunks::<4>().0.iter().any(|p| p != &paper),
        "render contains only the background"
    );
    for hex in ["202D85", "A6E6DB", "D99E73", "DE4500"] {
        let rgb: Vec<u8> = (0..3)
            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
            .collect();
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|p| p[..3] == rgb),
            "missing coastal band #{hex}"
        );
    }
}
