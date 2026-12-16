//! Checked chart projection. One generator maintains evaluation order for
//! approximate f32 and range-guarded i32. A -1 status always means CPU retry.
use crate::{Arithmetic, NumericOp, numeric_ir::NumericCode};
use crate::{Body, Def, Diagnostic, Expr, Mark, OrderedPair, Program, Type, VizResult};
use std::{collections::BTreeMap, fmt::Write as _};

const MAX_NODES: usize = 4096;
const MAX_BYTES: usize = 256 * 1024;
const MAX_DEPTH: usize = 64;

// WGSL permits implementations to assume finite operands and results. Testing
// only the final output for NaN/Inf is insufficient. Constrain each operand to
// 0 or 2^-60..2^60 in magnitude so even products and ratios have headroom.
// On the first unsafe value substitute zero and set a sticky per-mark flag.
const STORAGE: &str = r#"@group(0) @binding(0) var<storage, read> inputs: array<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4f>;
"#;
const PRELUDE: &str = r#"var<private> failed: bool;

fn reject_value() -> f32 {
  failed = true;
  return 0.0f;
}

fn bounded(x: f32) -> f32 {
  let magnitude = bitcast<u32>(x) & 0x7fffffffu;
  if (magnitude > 0x5d800000u || (magnitude != 0u && magnitude < 0x21800000u)) {
    return reject_value();
  }
  return x;
}

fn divide(x: f32, y: f32) -> f32 {
  if (y == 0.0f) { return reject_value(); }
  return bounded(x / y);
}

fn remainder(x: f32, y: f32) -> f32 {
  if (y == 0.0f) { return reject_value(); }
  // WGSL remainder inherits precision from division and truncation.
  if (abs(x / y) > 1048576.0f) { return reject_value(); }
  let r = x % y;
  if (abs(r) >= abs(y) || (r != 0.0f && ((r < 0.0f) != (x < 0.0f)))) {
    return reject_value();
  }
  return bounded(r);
}

fn root(x: f32) -> f32 {
  if (x < 0.0f) { return reject_value(); }
  return bounded(sqrt(x));
}

"#;

/// Lower one previously verified chart. GPU output is explicitly approximate
/// and must never be used as evidence for viz-lang laws or contracts.
pub fn lower_gpu(p: &Program, name: &str) -> VizResult<String> {
    generate(p, name, false)
}

/// Generate the guarded integer subset. Use gpu_kernel for dispatch, which
/// additionally identifies exactly which proof obligations the shader needs.
pub fn lower_integer_gpu(p: &Program, name: &str) -> VizResult<String> {
    generate(p, name, true)
}

fn generate(p: &Program, name: &str, integer: bool) -> VizResult<String> {
    let d = p
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "unknown chart").at(name))?;
    let direct;
    let marks = match &d.body {
        Body::Chart(plot) if plot.interaction.is_some() => {
            return Err(
                unsupported("interactive charts require materialized reference geometry").at(name),
            );
        }
        Body::Chart(plot) if plot.summary.is_some() => {
            return Err(unsupported("summaries require a CPU reduction stage").at(name));
        }
        Body::Chart(plot) => plot.marks.as_slice(),
        Body::Kernel(_) => {
            let call = Expr::Call(
                name.into(),
                d.params.iter().map(|a| Expr::Var(a.name.clone())).collect(),
            );
            let value = if integer {
                Expr::Call("to_float".into(), vec![call])
            } else {
                call
            };
            direct = [Mark {
                name: name.into(),
                coordinates: vec![value],
                when: None,
            }];
            &direct[..]
        }
        _ => return Err(Diagnostic::new("E_CHART", "expected a chart or kernel").at(name)),
    };
    let chart = Shader {
        program: p,
        source: if integer {
            include_str!("checked.wgsl").to_owned()
        } else {
            [STORAGE, PRELUDE].concat()
        },
        integer,
        next: 0,
        remaining: MAX_NODES,
        columns: d.params.len(),
    };
    chart.generate(d, marks).map_err(|e| e.at(name))
}

/// Emit a storage-independent vector function. The same checked expression
/// generator, sticky arithmetic guards and size limits apply to projections
/// and to both velocity components. No source identifiers enter the shader.
pub(crate) fn lower_field(program: &Program, names: [&str; 2], advance: &str) -> VizResult<String> {
    let mut shader = Shader {
        program,
        source: PRELUDE.to_owned(),
        integer: false,
        next: 0,
        remaining: MAX_NODES,
        columns: 3,
    };
    shader
        .source
        .push_str("fn field_components(x:f32,y:f32,t:f32)->vec2f {\n");
    let args = ["x", "y", "t"].map(|id| Value {
        id: id.into(),
        ty: Number,
    });
    let [u, v] = names.map(|name| {
        let def = program
            .get(name)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "unknown velocity component").at(name))?;
        if !matches!(def.body, Body::Kernel(_))
            || def.ret != Type::F64
            || def.params.len() != 3
            || def.params.iter().any(|arg| arg.ty != Type::F64)
        {
            return Err(Diagnostic::new(
                "E_FLOW",
                "expected a velocity kernel (x: f64, y: f64, t: f64) -> f64",
            )
            .at(name));
        }
        shader.call(name, &args, 0).map_err(|e| e.at(name))
    });
    writeln!(shader.source, "  return vec2f({}, {});\n}}", u?.id, v?.id).unwrap();
    shader
        .source
        .push_str(&include_str!("flow.wgsl").replace("/*ADVANCE_AXIS*/", advance));
    if shader.source.len() > MAX_BYTES {
        return Err(limit());
    }
    Ok(shader.source)
}

fn unsupported(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GPU_SUBSET", message)
        .hint("Use CPU projection for this chart or isolate a pure numeric transformation")
}

fn limit() -> Diagnostic {
    Diagnostic::new(
        "E_GPU_LIMIT",
        "expanded shader exceeds the projection budget",
    )
    .hint("Use CPU projection or simplify the chart and its helpers")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scalar {
    Number,
    Boolean,
}
impl Scalar {
    fn wgsl(self, integer: bool) -> &'static str {
        match self {
            Self::Number if integer => "i32",
            Self::Number => "f32",
            Self::Boolean => "bool",
        }
    }
}
use Scalar::{Boolean, Number};

#[derive(Clone)]
struct Value {
    id: String,
    ty: Scalar,
}

#[derive(Clone)]
enum Binding {
    Column(usize),
    Local(Value),
}
type Scope = BTreeMap<String, Binding>;

struct Shader<'a> {
    program: &'a Program,
    source: String,
    next: usize,
    remaining: usize,
    columns: usize,
    integer: bool,
}
impl Shader<'_> {
    fn generate(mut self, d: &Def, marks: &[Mark]) -> VizResult<String> {
        let required = if self.integer { Type::I64 } else { Type::F64 };
        if self.columns == 0 || d.params.iter().any(|arg| arg.ty != required) {
            return Err(unsupported(format!(
                "GPU projection requires {required} input columns"
            )));
        }
        let count = marks.len();
        if !(1..=4).contains(&count) {
            return Err(unsupported("expected one to four marks"));
        }
        let mut env = d
            .params
            .iter()
            .enumerate()
            .map(|(i, arg)| (arg.name.clone(), Binding::Column(i)))
            .collect();
        for (i, m) in marks.iter().enumerate() {
            self.mark(i, m, &mut env)?;
        }
        writeln!(
            self.source,
            "@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {{
  let row = gid.x;
  if (row >= arrayLength(&inputs) / {}u) {{ return; }}
  let base = row * {count}u;",
            self.columns
        )
        .unwrap();
        let invalid = if self.integer {
            "vec4i(0i, 0i, 0i, -1i)"
        } else {
            "vec4f(0.0f, 0.0f, 0.0f, -1.0f)"
        };
        for i in 0..count {
            writeln!(
                self.source,
                "  failed = false;
  let point{i} = mark{i}(row);
  output[base + {i}u] = select(point{i}, {invalid}, failed);"
            )
            .unwrap();
        }
        self.source.push_str("}\n");
        if self.source.len() > MAX_BYTES {
            return Err(limit());
        }
        Ok(self.source)
    }

    fn mark(&mut self, i: usize, m: &Mark, env: &mut Scope) -> VizResult<()> {
        if !(1..=3).contains(&m.coordinates.len()) {
            return Err(unsupported("invalid mark dimension"));
        }
        let (vector, zero, one) = if self.integer {
            ("vec4i", "0i", "1i")
        } else {
            ("vec4f", "0.0f", "1.0f")
        };
        writeln!(self.source, "fn mark{i}(row: u32) -> {vector} {{").unwrap();
        if let Some(condition) = &m.when {
            let test = self.expr(condition, env, 0)?;
            if test.ty != Boolean {
                return Err(unsupported("expected a boolean guard"));
            }
            writeln!(
                self.source,
                "  if (!{}) {{ return {vector}({zero}); }}",
                test.id
            )
            .unwrap();
        }
        let mut xyz = Vec::new();
        for e in &m.coordinates {
            let v = if self.integer {
                self.integer_coordinate(e, env, 0)?
            } else {
                self.expr(e, env, 0)?
            };
            if v.ty != Number {
                return Err(unsupported("expected a numeric coordinate"));
            }
            xyz.push(v.id);
        }
        xyz.resize(3, zero.to_owned());
        writeln!(
            self.source,
            "  return {vector}({}, {one});\n}}\n",
            xyz.join(", ")
        )
        .unwrap();
        Ok(())
    }

    // Only the final conversion is erased. Every i32 is exactly
    // representable in f64. Float arithmetic must never become i32 arithmetic.
    fn integer_coordinate(&mut self, e: &Expr, env: &mut Scope, depth: usize) -> VizResult<Value> {
        if depth >= MAX_DEPTH || self.remaining == 0 {
            return Err(limit());
        }
        self.remaining -= 1;
        match e {
            Expr::Call(n, args) if n == "to_float" && args.len() == 1 => {
                self.expr(&args[0], env, depth + 1)
            }
            Expr::Let(n, init, body) => {
                let v = self.expr(init, env, depth + 1)?;
                if env.insert(n.clone(), Binding::Local(v)).is_some() {
                    return Err(unsupported("shadowed variable"));
                }
                let out = self.integer_coordinate(body, env, depth + 1)?;
                env.remove(n);
                Ok(out)
            }
            _ => Err(unsupported(
                "integer GPU coordinates must end with to_float(integer_expression)",
            )),
        }
    }

    fn fresh(&mut self) -> String {
        let n = self.next;
        self.next += 1;
        format!("v{n}")
    }

    fn bind(&mut self, ty: Scalar, rhs: impl std::fmt::Display) -> Value {
        let id = self.fresh();
        writeln!(self.source, "  let {id} = {rhs};").unwrap();
        Value { id, ty }
    }

    fn literal(&mut self, original: f64) -> Value {
        let narrow = original as f32;
        if !narrow.is_finite() || (narrow.abs() < f32::MIN_POSITIVE && original != 0.0) {
            self.bind(Number, "reject_value()")
        } else {
            self.bind(
                Number,
                format_args!("bounded(bitcast<f32>(0x{:08x}u))", narrow.to_bits()),
            )
        }
    }

    fn arithmetic(&mut self, kind: Arithmetic, x: &str, y: &str) -> Value {
        if kind == Arithmetic::Divide {
            self.bind(Number, format_args!("divide({x}, {y})"))
        } else {
            self.bind(Number, format_args!("bounded({x} {} {y})", kind.symbol()))
        }
    }

    fn pair(&mut self, pair: OrderedPair, x: &str, y: &str) -> Value {
        let op = pair.comparison();
        self.bind(Number, format_args!("select({y}, {x}, {x} {op} {y})"))
    }

    // Preserve the existing f32 profile, shader budgets and sticky fallback
    // when lowering the same instructions as the f64 interpreter and Wasm.
    fn numeric(&mut self, code: &NumericCode, args: &[Value], depth: usize) -> VizResult<Value> {
        let mut values = Vec::<Value>::with_capacity(code.steps.len());
        for step in &code.steps {
            if self.remaining == 0
                || depth + step.depth >= MAX_DEPTH
                || self.source.len() > MAX_BYTES
            {
                return Err(limit());
            }
            self.remaining -= 1;
            let v = match step.op {
                NumericOp::Argument { index } => args[index].clone(),
                NumericOp::Literal { value } => self.literal(value),
                NumericOp::Negate { input } => {
                    self.bind(Number, format_args!("-{}", values[input].id))
                }
                NumericOp::Binary { kind, left, right } => {
                    self.arithmetic(kind, &values[left].id, &values[right].id)
                }
                NumericOp::Select { kind, left, right } => {
                    self.pair(kind, &values[left].id, &values[right].id)
                }
                NumericOp::Guard { .. } | NumericOp::Result { .. } => {
                    return Err(unsupported(
                        "f32 helpers with contracts require reference execution",
                    ));
                }
            };
            values.push(v);
        }
        Ok(values.swap_remove(code.result))
    }

    // Emit straight-line statements in evaluation order. Use real control
    // flow for guards, if, && and || since even pure operations may trap.
    fn expr(&mut self, e: &Expr, env: &mut Scope, depth: usize) -> VizResult<Value> {
        if self.remaining == 0 || depth >= MAX_DEPTH || self.source.len() > MAX_BYTES {
            return Err(limit());
        }
        self.remaining -= 1;
        let next = depth + 1;
        Ok(match e {
            Expr::Int(n) if self.integer => {
                let v =
                    i32::try_from(*n).map_err(|_| unsupported("integer literal exceeds i32"))?;
                self.bind(Number, format!("bitcast<i32>(0x{:08x}u)", v as u32))
            }
            Expr::Float(_) if self.integer => {
                return Err(unsupported("mixed integer and floating-point operations"));
            }
            Expr::Float(bits) => self.literal(f64::from_bits(*bits)),
            Expr::Bool(b) => self.bind(Boolean, b),
            Expr::Var(n) => match env.get(n) {
                Some(Binding::Local(v)) => v.clone(),
                Some(Binding::Column(i)) if self.integer => {
                    self.bind(Number, format!("inputs[row * {}u + {i}u]", self.columns))
                }
                Some(Binding::Column(i)) => self.bind(
                    Number,
                    format!("bounded(inputs[row * {}u + {i}u])", self.columns),
                ),
                None => return Err(unsupported(format!("unknown column or variable {n}"))),
            },
            Expr::Let(n, init, body) => {
                let v = self.expr(init, env, next)?;
                if env.insert(n.clone(), Binding::Local(v)).is_some() {
                    return Err(unsupported("shadowed variable"));
                }
                let out = self.expr(body, env, next)?;
                env.remove(n);
                out
            }
            Expr::If(c, a, b) => {
                let test = self.expr(c, env, next)?;
                let id = self.fresh();
                let offset = self.source.len();
                writeln!(self.source, "  if ({}) {{", test.id).unwrap();
                let yes = self.expr(a, env, next)?;
                self.source.insert_str(
                    offset,
                    &format!("  var {id}: {};\n", yes.ty.wgsl(self.integer)),
                );
                writeln!(self.source, "    {id} = {};\n  }} else {{", yes.id).unwrap();
                let no = self.expr(b, env, next)?;
                writeln!(self.source, "    {id} = {};\n  }}", no.id).unwrap();
                Value { id, ty: yes.ty }
            }
            Expr::Unary(op, input) => {
                let arg = self.expr(input, env, next)?;
                match op.as_str() {
                    "-" if self.integer => self.bind(Number, format!("minus(0i, {})", arg.id)),
                    "-" => self.bind(Number, format_args!("-{}", arg.id)),
                    "!" => self.bind(Boolean, format_args!("!{}", arg.id)),
                    _ => return Err(unsupported("unsupported unary operator")),
                }
            }
            Expr::Binary(op, a, b) if op == "&&" || op == "||" => {
                let first = self.expr(a, env, next)?;
                let id = self.fresh();
                let neg = if op == "||" { "!" } else { "" };
                writeln!(
                    self.source,
                    "  var {id} = {};\n  if ({neg}{id}) {{",
                    first.id
                )
                .unwrap();
                let rhs = self.expr(b, env, next)?;
                writeln!(self.source, "    {id} = {};\n  }}", rhs.id).unwrap();
                Value { id, ty: Boolean }
            }
            Expr::Binary(op, a, b) => {
                let x = self.expr(a, env, next)?.id;
                let y = self.expr(b, env, next)?.id;
                match op.as_str() {
                    "+" | "-" | "*" if self.integer => {
                        let func = match op.as_str() {
                            "+" => "plus",
                            "-" => "minus",
                            _ => "times",
                        };
                        self.bind(Number, format!("{func}({x}, {y})"))
                    }
                    op if let Some(kind) = Arithmetic::parse(op) => self.arithmetic(kind, &x, &y),
                    "%" => self.bind(Number, format_args!("remainder({x}, {y})")),
                    "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                        self.bind(Boolean, format_args!("{x} {op} {y}"))
                    }
                    _ => return Err(unsupported("unsupported binary operator")),
                }
            }
            Expr::Call(n, args) => {
                let args = args
                    .iter()
                    .map(|arg| self.expr(arg, env, next))
                    .collect::<VizResult<Vec<_>>>()?;
                self.call(n, &args, next)?
            }
            Expr::Int(_) | Expr::Str(_) | Expr::Try(_) => {
                return Err(unsupported("expected pure f64 and bool expressions"));
            }
        })
    }

    fn guards(&mut self, clauses: &[Expr], env: &mut Scope, depth: usize) -> VizResult<()> {
        for e in clauses {
            let test = self.expr(e, env, depth)?;
            writeln!(self.source, "  if (!{}) {{ failed = true; }}", test.id).unwrap();
        }
        Ok(())
    }

    fn call(&mut self, n: &str, args: &[Value], depth: usize) -> VizResult<Value> {
        let value = match (n, args) {
            ("sqrt" | "fabs" | "floor" | "ceil", [a]) if !self.integer => {
                let f = match n {
                    "sqrt" => "root",
                    "fabs" => "abs",
                    _ => n,
                };
                self.bind(Number, format_args!("{f}({})", a.id))
            }
            (name, [a, b])
                if !self.integer
                    && let Some(pair) = OrderedPair::builtin(name) =>
            {
                self.pair(pair, &a.id, &b.id)
            }
            _ => {
                let d = self
                    .program
                    .get(n)
                    .ok_or_else(|| unsupported(format!("unsupported call {n}")))?;
                let (Body::Fn(body) | Body::Kernel(body) | Body::Spec(body)) = &d.body else {
                    return Err(unsupported(format!("{n} is not a pure viz-lang helper")));
                };
                if !d.needs.is_empty()
                    || (!self.integer && (!d.requires.is_empty() || !d.ensures.is_empty()))
                {
                    return Err(unsupported(format!(
                        "helper {n} has capabilities or contracts"
                    )));
                }
                let scalar = |ty: &Type| {
                    *ty == Type::Bool
                        || if self.integer {
                            *ty == Type::I64
                        } else {
                            *ty == Type::F64
                        }
                };
                if !scalar(&d.ret)
                    || d.params.len() != args.len()
                    || d.params.iter().any(|p| !scalar(&p.ty))
                {
                    return Err(unsupported(format!(
                        "helper {n} uses a type outside the selected GPU subset"
                    )));
                }
                if !self.integer
                    && let Some(code) = NumericCode::lower(d)
                {
                    return self.numeric(&code, args, depth);
                }
                let mut env = d
                    .params
                    .iter()
                    .zip(args)
                    .map(|(p, arg)| (p.name.clone(), Binding::Local(arg.clone())))
                    .collect();
                self.guards(&d.requires, &mut env, depth)?;
                let v = self.expr(body, &mut env, depth)?;
                env.insert("result".to_owned(), Binding::Local(v.clone()));
                self.guards(&d.ensures, &mut env, depth)?;
                v
            }
        };
        Ok(value)
    }
}
