use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use viz_lang_compiler::*;

fn scalar(name: &str, expr: Expr, ty: Type) -> Def {
    Def {
        name: name.into(),
        public: true,
        params: vec![Param {
            name: "x".into(),
            ty: Type::I64,
            range: None,
        }],
        ret: ty,
        needs: BTreeSet::new(),
        requires: vec![],
        ensures: vec![],
        body: Body::Fn(expr),
    }
}

#[test]
fn emits_valid_core_module_with_scalar_function() {
    let mut p = BTreeMap::new();
    p.insert(
        "inc".into(),
        scalar(
            "inc",
            Expr::Binary(
                "+".into(),
                Box::new(Expr::Var("x".into())),
                Box::new(Expr::Int(1)),
            ),
            Type::I64,
        ),
    );
    let bytes = emit_scalar_wasm(&p, &[]).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    let encoded = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let output = Command::new("node")
        .args(["-e", "const b=Buffer.from(process.argv[1],'hex'); const {inc}=new WebAssembly.Instance(new WebAssembly.Module(b)).exports; process.stdout.write(String(inc(41n)))", &encoded])
        .output().expect("Node.js is required for WebAssembly execution tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42");
}
