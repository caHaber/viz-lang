use std::process::Command;
use viz_lang_compiler::{emit_scalar_wasm, parse};

fn node(bytes: &[u8], script: &str) -> String {
    let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let out = Command::new("node")
        .args(["-e", script, &hex])
        .output()
        .expect("Node.js is required for WebAssembly parity tests");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn i64_checked_arithmetic_matches_bigint_range() {
    let p = parse(
        r#"
        pub fn plus(x:i64,y:i64)->i64 { x+y }
        pub fn minus(x:i64,y:i64)->i64 { x-y }
        pub fn times(x:i64,y:i64)->i64 { x*y }
        pub fn quotient(x:i64,y:i64)->i64 { x/y }
        pub fn remainder(x:i64,y:i64)->i64 { x%y }
    "#,
    )
    .unwrap();
    let bytes = emit_scalar_wasm(&p, &[]).unwrap();
    let out = node(
        &bytes,
        r#"
      const b=Buffer.from(process.argv[1],'hex');
      const e=new WebAssembly.Instance(new WebAssembly.Module(b)).exports;
      const lo=-(1n<<63n), hi=(1n<<63n)-1n;
      function exact(op,a,c) {
        if ((op==='quotient'||op==='remainder') && c===0n) return 'trap';
        if ((op==='quotient'||op==='remainder') && a===lo && c===-1n) return 'trap';
        const v=op==='plus'?a+c:op==='minus'?a-c:op==='times'?a*c:op==='quotient'?a/c:a%c;
        return v<lo||v>hi?'trap':String(v);
      }
      const cases={plus:[[hi,1n],[lo,-1n],[hi,-1n],[lo,1n]],
        minus:[[lo,1n],[hi,-1n],[hi,1n],[lo,-1n]],
        times:[[lo,-1n],[hi,2n],[lo,1n],[3037000499n,3037000499n]],
        quotient:[[lo,-1n],[lo,1n],[hi,-1n],[7n,0n]],
        remainder:[[lo,-1n],[lo,1n],[hi,-1n],[-19n,7n]]};
      let seed=0x5eed1234n;
      for(let i=0;i<350;i++) { seed=(seed*6364136223846793005n+1442695040888963407n)&((1n<<64n)-1n);
        const a=BigInt.asIntN(64,seed); seed=(seed*6364136223846793005n+1442695040888963407n)&((1n<<64n)-1n);
        const c=BigInt.asIntN(64,seed); for(const k of Object.keys(cases)) cases[k].push([a,c]); }
      const result={};
      for(const [op, xs] of Object.entries(cases)) result[op]=xs.map(([a,c])=>{
        let got; try { got=String(e[op](a,c)); } catch { got='trap'; }
        const want=exact(op,a,c); if(got!==want) throw Error(`${op} ${a} ${c}: ${got} != ${want}`);
        return got;
      });
      process.stdout.write(JSON.stringify(result));
    "#,
    );
    assert!(!out.is_empty());
}

#[test]
fn calls_contracts_control_flow_builtins_and_float_guards() {
    let p = parse(
        r#"
        fn bump(x:i64)->i64 { x+1 }
        fn twice(x:i64)->i64 { bump(bump(x)) }
        pub fn guarded(x:i64)->i64 requires x >= 0 ensures result == x+1 { bump(x) }
        pub fn branch(x:i64)->bool { let y=x+1; if y>0 { true } else { false } }
        pub fn lazy_and(x:i64)->bool { x != 0 && (1/x == 2) }
        pub fn lazy_or(x:i64)->bool { x == 0 || (1/x == 2) }
        pub fn root(x:f64)->f64 { sqrt(x) }
        pub fn floor_it(x:f64)->f64 { floor(x) }
        pub fn ceil_it(x:f64)->f64 { ceil(x) }
        pub fn abs_it(x:f64)->f64 { fabs(x) }
        pub fn min_it(x:f64,y:f64)->f64 { fmin(x,y) }
        pub fn max_it(x:f64,y:f64)->f64 { fmax(x,y) }
        pub fn convert(x:i64)->f64 { to_float(x) }
        pub fn overflow_float(x:f64)->f64 { x*x }
        pub fn finite_input(x:f64)->f64 { x }
        rust fn adapter() -> i64 needs [Host] = crate::adapter;
    "#,
    )
    .unwrap();
    let bytes = emit_scalar_wasm(&p, &[]).unwrap();
    assert_eq!(bytes, emit_scalar_wasm(&p, &[]).unwrap());
    let out = node(
        &bytes,
        r#"
      const b=Buffer.from(process.argv[1],'hex');
      const e=new WebAssembly.Instance(new WebAssembly.Module(b)).exports;
      const names=Object.keys(e).sort();
      if(names.includes('adapter')||names.includes('twice')) throw Error('unexpected export '+names);
      if(e.guarded(4n)!==5n || e.branch(0n)!==1 || e.branch(-2n)!==0) throw Error('scalar calls/branches');
      if(e.lazy_and(0n)!==0 || e.lazy_or(0n)!==1 || e.lazy_and(1n)!==0 || e.lazy_or(1n)!==0) throw Error('short circuit');
      for(const f of [()=>e.guarded(-1n),()=>e.root(-1),()=>e.finite_input(NaN),()=>e.finite_input(Infinity),()=>e.overflow_float(1e308)]) {
        let trapped=false; try { f(); } catch { trapped=true; } if(!trapped) throw Error('expected checked trap');
      }
      if(e.root(9)!==3 || e.floor_it(2.8)!==2 || e.ceil_it(2.2)!==3 || e.abs_it(-3.5)!==3.5 || e.min_it(4,2)!==2 || e.max_it(4,2)!==4 || e.convert(9n)!==9) throw Error('builtin mismatch');
      process.stdout.write(names.join(','));
    "#,
    );
    assert!(out.contains("guarded") && out.contains("root"));
}
