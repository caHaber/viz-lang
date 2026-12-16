use std::{
    io::Write,
    process::{Command, Stdio},
};
use viz_lang_compiler::*;

fn checked(src: &str, name: &str) -> GpuKernel {
    let p = parse(src).unwrap();
    let r = verify(&p).unwrap();
    gpu_kernel(&p, &r.facts, name).unwrap()
}

#[test]
fn actual_modules_validate_and_dispatch_into_the_versioned_import() {
    let mut programs = vec![];
    for (source, name, stage) in [
        (
            include_str!("../../viz/examples/summary.viz"),
            "summary",
            Stage::Reduce,
        ),
        (
            include_str!("../../viz/examples/terrain.viz"),
            "terrain",
            Stage::Project,
        ),
        (
            include_str!("../../examples/statistics/latency.viz"),
            "capped_ms",
            Stage::Map,
        ),
    ] {
        let k = checked(source, name);
        assert_eq!(k.stage, stage);
        let wasm = k.wasm().unwrap_or_else(|e| panic!("{name}: {e}"));
        programs.push(serde_json::json!({"artifact":wasm,"abi":k.abi(),"wgsl":k.wgsl}));
    }
    let mut cmd=Command::new("node").args(["-e",r#"
    const assert=require("node:assert/strict");
    for(const {artifact,abi,wgsl} of JSON.parse(require("fs").readFileSync(0,"utf8"))){
      const module=new WebAssembly.Module(Uint8Array.from(artifact))
      assert.deepEqual(WebAssembly.Module.imports(module),[{module:abi.abi,name:"submit",kind:"function"}])
      assert.deepEqual(JSON.parse(new TextDecoder().decode(WebAssembly.Module.customSections(module,"viz-lang.webgpu")[0])),abi)
      let calls=0
      const reduce=abi.stage==="reduce"
      const {memory,reserve,dispatch}=new WebAssembly.Instance(module,{[abi.abi]:{submit(s,len,x,n,y,m,g){
        assert.equal(new TextDecoder().decode(new Uint8Array(memory.buffer,s,len)),wgsl)
        assert.equal(x%16,0)
        assert.ok(s+len<=x)
        assert.equal(n,24999*abi.input_stride)
        assert.equal(y,x+n)
        assert.equal(m,(reduce?3:24999)*abi.output_stride)
        assert.ok(y+m<=memory.buffer.byteLength)
        assert.equal(g,reduce?3:Math.ceil(24999/64))
        calls++
        return 27
      }}}).exports
      assert.equal(dispatch(5),-1)
      assert.equal(reserve(-1,1),-1)
      assert.equal(reserve(0,1),-1)
      assert.equal(reserve(abi.max_rows+1,1),-1)
      if(reduce){assert.equal(reserve(3,0),-1);assert.equal(reserve(3,4),-1)}
      assert.ok(reserve(24999,3)>0)
      assert.equal(dispatch(200),-1)
      assert.equal(dispatch(24999),27)
      assert.equal(dispatch(24999),-1)
      assert.equal(calls,1)
    }"#]).stdin(Stdio::piped()).spawn().unwrap();
    cmd.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&programs).unwrap())
        .unwrap();
    assert!(cmd.wait().unwrap().success());
}

#[test]
fn reusable_std_kernels_roundtrip_and_validate() {
    // A parsed module contains the transitive closure of its imports. Only
    // definitions declared in that module can be addressed through its path.
    let catalogue = stdlib::catalog().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for entry in catalogue["definitions"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        let source = entry["import"].as_str().unwrap();
        assert!(seen.insert(name.to_owned()), "duplicate export {source}");
        let p = parse(source).unwrap();
        assert_eq!(verify(&p).unwrap().facts[name].id, entry["id"]);
        assert_eq!(parse(&render(&p)).unwrap(), p, "{source}");
        match p[name].body {
            Body::Chart(_) => continue,
            Body::Kernel(_) => {
                let k = checked(source, name);
                assert_eq!(k.stage, Stage::Map);
                k.wasm().unwrap();
            }
            Body::Fn(_) => (),
            _ => panic!("unexpected standard export {source}"),
        }
        emit_scalar_wasm(&p, &[name.to_owned()]).unwrap();
    }
    assert_eq!(seen, stdlib::program().unwrap().into_keys().collect());
    assert!(parse("use std::flow::wave_turn;").is_err());
    for source in [
        "kernel mixed(x:f64)->i64{1}",
        "kernel empty()->i64{1}",
        "kernel effect(x:f64)->f64 needs [Host]{x}",
    ] {
        assert_eq!(
            verify(&parse(source).unwrap()).unwrap_err().code,
            "E_KERNEL"
        );
    }
    assert!(parse("use std::geom::rubbish;").is_err());
}

#[test]
fn reflection_rejects_abi_drift() {
    let mut k = checked(include_str!("../../viz/examples/terrain.viz"), "terrain");
    k.wgsl = k.wgsl.replace("workgroup_size(64)", "workgroup_size(32)");
    assert_eq!(k.wasm().unwrap_err().code, "E_GPU_ABI");
    k.shader_hash = hash(&k.wgsl);
    assert_eq!(k.wasm().unwrap_err().code, "E_WGSL");
}

#[test]
fn device_grid_accepts_rectangles_in_either_axis_order() {
    validate_mesh().unwrap();
    let src = include_str!("../../viz/examples/terrain.viz");
    let p = parse(src).unwrap();
    let k = checked(src, "terrain");
    for rows in [
        [0., 0., 0., 1., 1., 0., 1., 1.],
        [0., 0., 1., 0., 0., 1., 1., 1.],
    ] {
        let packed = rows.map(f32::to_bits);
        assert_eq!(
            surface_grid(&p["terrain"], &k, &packed).unwrap().triangles,
            2
        );
        assert!(surface_grid(&p["terrain"], &k, &packed[..6]).is_none());
    }
}
