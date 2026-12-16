use naga::valid::{Capabilities, ValidationFlags, Validator};
use serde_json::json;
use viz_lang_compiler::{LinkedProgram, gpu_kernel, hash, parse, verify};

#[test]
fn indexed_scatter_has_a_checked_opt_in_binding() {
    let source = "pub chart cloud(a:f64,b:f64,c:f64) { compute gpu; missing reject; link { projection x,y; histogram z, 4; } scatter3d(a,b,c); }";
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let plan = kernel.plan(&program["cloud"], &[0; 9], 0, true).unwrap();
    let linked = plan.linked_program.unwrap();
    let recipe = linked.compaction_recipe_with_bins(4).unwrap();
    assert_eq!(
        serde_json::to_value(&recipe).unwrap()["sourceIndex"],
        json!({
            "abi": "viz-lang:compaction-source-index@1",
            "shaderHash": hash(&recipe.compact_wgsl),
            "rowBytes": 8,
            "forward": "zeroBasedSourceOrdinal",
            "inverse": "oneBasedCompactedOrdinalOrZero",
            "pass": {
                "entry": "scatter_indexed",
                "shader": "compact",
                "bindings": [[0,"projection"],[1,"offsets"],[2,"selection"],[3,"rows"],[8,"sourceIndex"]],
                "dispatch": "blocks"
            }
        })
    );
    assert!(
        recipe
            .passes
            .iter()
            .all(|pass| pass.entry != recipe.source_index.pass.entry)
    );
    let module = naga::front::wgsl::parse_str(recipe.compact_wgsl).unwrap();
    let checked = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    for pass in recipe
        .passes
        .iter()
        .filter(|pass| pass.shader == "compact")
        .chain(std::iter::once(&recipe.source_index.pass))
    {
        let index = module
            .entry_points
            .iter()
            .position(|p| p.name == pass.entry)
            .unwrap();
        let entry = &module.entry_points[index];
        let mut bindings: Vec<_> = module
            .global_variables
            .iter()
            .filter(|(handle, _)| !checked.get_entry_point(index)[*handle].is_empty())
            .filter_map(|(_, variable)| variable.binding.as_ref().map(|binding| binding.binding))
            .collect();
        bindings.sort_unstable();
        assert_eq!(
            bindings,
            pass.bindings
                .iter()
                .map(|(binding, _)| *binding)
                .collect::<Vec<_>>()
        );
        if pass.entry.starts_with("scatter_") {
            assert_eq!(entry.workgroup_size, [recipe.workgroup_rows, 1, 1]);
        }
    }
    let storage = module
        .global_variables
        .iter()
        .find(|(_, variable)| variable.name.as_deref() == Some("source_index"))
        .unwrap()
        .1;
    assert!(
        matches!(storage.space, naga::AddressSpace::Storage { access } if access == naga::StorageAccess::LOAD | naga::StorageAccess::STORE)
    );
    assert!(matches!(
        module.types[storage.ty].inner,
        naga::TypeInner::Array {
            size: naga::ArraySize::Dynamic,
            stride: 4,
            ..
        }
    ));
    assert_eq!(
        LinkedProgram::source_index_recipe().unwrap().shader_hash,
        recipe.source_index.shader_hash
    );
}
