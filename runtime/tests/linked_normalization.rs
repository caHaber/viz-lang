use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{gpu_kernel, parse, verify};

#[test]
#[ignore = "requires a working wgpu adapter"]
fn linked_quotients_preserve_endpoints_ties_and_empty_counted_domains() {
    let mut rt = pollster::block_on(Runtime::new()).unwrap();
    for explicit in [false, true] {
        let clause = if explicit {
            "using linked_bin, linked_selected, equivalent;"
        } else {
            ""
        };
        let program = parse(&format!(
            "use std::links::linked_bin; use std::links::linked_selected;
            fn equivalent(offset:f64,span:f64)->f64
                requires 0.0<=offset && offset<=span && 0.0<span
                ensures 0.0<=result && result<=1.0 {{fmin(1.0,fmax(0.0,offset/span))}}
            chart cloud(x:f64,y:f64,z:f64) {{compute gpu; missing reject;
                link {{projection x,y; histogram z,8; {clause}}} scatter3d(x,y,z);}}"
        ))
        .unwrap();
        let kernel = gpu_kernel(&program, &verify(&program).unwrap().facts, "cloud").unwrap();
        let plan = kernel.plan_linked_rows(&program["cloud"], 4).unwrap();
        let rows: Vec<u32> = [-0.0_f32, 1.0, 2.0, 4.0]
            .into_iter()
            .flat_map(|p| [p, 1.0, p].map(f32::to_bits))
            .collect();
        let projected = rt.dispatch(&kernel, &rows, None).unwrap();
        let direct = rt
            .render_linked_plan(&projected, &plan, [160, 128], [0.5, 0.4])
            .unwrap();
        rt.set_linked_brush(&direct, [0.0, 0.0, 0.5, 1.0]).unwrap();
        let counts = rt.linked_histogram(&direct).unwrap();
        assert_eq!(&counts[4..12], &[1, 0, 1, 0, 1, 0, 0, 1]);
        assert_eq!(&counts[12..20], &[1, 0, 1, 0, 1, 0, 0, 0]);

        let projected = rt
            .dispatch_linked_projection(&kernel, &plan, &rows)
            .unwrap();
        let mut counted = rt
            .prepare_linked_compaction(&projected, [160, 128], [0.5, 0.4])
            .unwrap();
        rt.select_linked_compaction(
            &mut counted,
            SelectionBox {
                min: [0.0; 3],
                max: [4.0; 3],
            },
        )
        .unwrap();
        rt.set_linked_brush(counted.surface().unwrap(), [0.0, 0.0, 0.5, 1.0])
            .unwrap();
        assert_eq!(
            rt.linked_histogram(counted.surface().unwrap()).unwrap(),
            counts
        );
        rt.select_linked_compaction(
            &mut counted,
            SelectionBox {
                min: [10.0; 3],
                max: [11.0; 3],
            },
        )
        .unwrap();
        assert_eq!(rt.linked_stats(counted.surface().unwrap()).unwrap(), [0, 0]);
        assert_eq!(counted.plan().automatic_readback_bytes, 0);
    }
}
