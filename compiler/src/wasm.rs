//! Direct WebAssembly Core scalar code generation. Load with no imports.
//! Checked failures trap. The interpreter retains the full diagnostic.
use crate::*;
use I::*;
use std::collections::{BTreeMap, BTreeSet};
use wasm_encoder::{
    BlockType, CodeSection, ExportKind, ExportSection, Function, FunctionSection, Instruction as I,
    Module, TypeSection, ValType,
};

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_WASM", message)
}
fn scalar(t: &Type) -> VizResult<ValType> {
    match t {
        Type::I64 => Ok(ValType::I64),
        Type::F64 => Ok(ValType::F64),
        Type::Bool => Ok(ValType::I32),
        _ => Err(error("Wasm scalar exports use i64, f64 or bool")),
    }
}

/// Export only the requested roots and the transitive closure required to
/// implement them. Unrelated adapters and Rust-only types stay out of Wasm.
pub fn emit_scalar_wasm(p: &Program, names: &[String]) -> VizResult<Vec<u8>> {
    let report = verify(p)?;
    emit_checked(p, names, &report)
}

impl Checkpoint {
    /// Emit from an immutable, already checked AST and its own resolution.
    /// Callers cannot pair arbitrary facts with a different program.
    pub fn scalar_wasm(&self, name: &str) -> VizResult<Vec<u8>> {
        let checked = self.resolution();
        emit_checked(&checked.program, &[name.to_owned()], &checked.report)
    }
}

pub(crate) fn emit_checked(p: &Program, names: &[String], report: &Report) -> VizResult<Vec<u8>> {
    let exports: BTreeSet<_> = if names.is_empty() {
        p.values()
            .filter(|d| {
                d.public
                    && matches!(d.body, Body::Fn(_) | Body::Kernel(_))
                    && d.needs.is_empty()
                    && scalar(&d.ret).is_ok()
                    && d.params.iter().all(|a| scalar(&a.ty).is_ok())
            })
            .map(|d| d.name.clone())
            .collect()
    } else {
        names.iter().cloned().collect()
    };
    if exports.is_empty() {
        return Err(error("no scalar exports selected"));
    }
    let needed = export_closure(p, &exports, report)?;
    let indices = needed
        .iter()
        .enumerate()
        .map(|(i, n)| ((*n).clone(), i as u32))
        .collect();
    let mut types = TypeSection::new();
    let mut functions = FunctionSection::new();
    let mut visible = ExportSection::new();
    let mut code = CodeSection::new();
    for (index, name) in needed.into_iter().enumerate() {
        let def = &p[name];
        let params = def
            .params
            .iter()
            .map(|a| scalar(&a.ty))
            .collect::<VizResult<Vec<_>>>()
            .map_err(|e| e.at(name))?;
        let ret = scalar(&def.ret).map_err(|e| e.at(name))?;
        types.ty().function(params.iter().copied(), [ret]);
        functions.function(index as u32);
        if exports.contains(name) {
            visible.export(name, ExportKind::Func, index as u32);
        }
        let mut g = Gen {
            p,
            indices: &indices,
            env: BTreeMap::new(),
            locals: Vec::new(),
            params: params.len(),
            ops: Vec::new(),
        };
        for (i, (a, t)) in def.params.iter().zip(params).enumerate() {
            let id = i as u32;
            g.env.insert(a.name.clone(), (id, t));
            match t {
                ValType::F64 => g.require_finite(id),
                ValType::I32 => {
                    g.emit([LocalGet(id), I32Const(1), I32GtU]);
                    g.trap_if();
                }
                _ => {}
            }
        }
        let body = g.function(def).map_err(|e| e.at(name))?;
        code.function(&body);
    }
    let mut module = Module::new();
    module
        .section(&types)
        .section(&functions)
        .section(&visible)
        .section(&code);
    let wasm = module.finish();
    #[cfg(not(target_arch = "wasm32"))]
    wasmparser::Validator::new()
        .validate_all(&wasm)
        .map_err(|e| error(e.to_string()))?;
    Ok(wasm)
}

/// Match the emitter's actual transitive export scope when binding artifact
/// dependencies. The report has already resolved and checked these calls.
pub(crate) fn export_closure<'a>(
    p: &Program,
    exports: impl IntoIterator<Item = &'a String>,
    report: &'a Report,
) -> VizResult<BTreeSet<&'a String>> {
    let mut pending = exports.into_iter().collect::<Vec<_>>();
    let mut needed = BTreeSet::new();
    while let Some(n) = pending.pop() {
        if !needed.insert(n) {
            continue;
        }
        let d = p
            .get(n)
            .ok_or_else(|| error("unknown scalar export").at(n))?;
        if !matches!(d.body, Body::Fn(_) | Body::Kernel(_) | Body::Spec(_)) || !d.needs.is_empty() {
            return Err(error("expected a pure viz-lang scalar function").at(n));
        }
        pending.extend(&report.facts[n].calls);
    }
    Ok(needed)
}

struct Gen<'a> {
    p: &'a Program,
    indices: &'a BTreeMap<String, u32>,
    env: BTreeMap<String, (u32, ValType)>,
    locals: Vec<ValType>,
    params: usize,
    ops: Vec<I<'static>>,
}
impl Gen<'_> {
    fn emit<const N: usize>(&mut self, ops: [I<'static>; N]) {
        self.ops.extend(ops);
    }
    fn local(&mut self, t: ValType) -> u32 {
        let id = (self.params + self.locals.len()) as u32;
        self.locals.push(t);
        id
    }
    fn trap_if(&mut self) {
        self.emit([If(BlockType::Empty), Unreachable, End]);
    }
    fn require_finite(&mut self, id: u32) {
        // abs(x) <= MAX rejects both infinities and NaN.
        self.emit([
            LocalGet(id),
            F64Abs,
            F64Const(f64::MAX.into()),
            F64Le,
            I32Eqz,
        ]);
        self.trap_if();
    }
    fn finite_top(&mut self) {
        let id = self.local(ValType::F64);
        self.emit([LocalTee(id)]);
        self.require_finite(id);
    }
    fn clauses(&mut self, clauses: &[Expr]) -> VizResult<()> {
        for clause in clauses {
            self.expr(clause)?;
            self.emit([I32Eqz]);
            self.trap_if();
        }
        Ok(())
    }
    fn function(mut self, d: &Def) -> VizResult<Function> {
        let (Body::Fn(body) | Body::Kernel(body) | Body::Spec(body)) = &d.body else {
            unreachable!()
        };
        if let Some(code) = numeric_ir::NumericCode::lower(d) {
            self.numeric(&code)?;
        } else {
            self.clauses(&d.requires)?;
            let typ = self.expr(body)?;
            if !d.ensures.is_empty() {
                let id = self.local(typ);
                self.emit([LocalTee(id)]);
                self.env.insert("result".into(), (id, typ));
                self.clauses(&d.ensures)?;
            }
        }
        self.emit([End]);
        let mut f = Function::new_with_locals_types(self.locals);
        for op in self.ops {
            f.instruction(&op);
        }
        Ok(f)
    }
    fn arithmetic(&mut self, kind: Arithmetic, guard: bool) {
        self.emit([match kind {
            Arithmetic::Add => F64Add,
            Arithmetic::Subtract => F64Sub,
            Arithmetic::Multiply => F64Mul,
            Arithmetic::Divide => F64Div,
        }]);
        if guard {
            self.finite_top();
        }
    }

    fn pair(&mut self, pair: OrderedPair) {
        let (x, y) = (self.local(ValType::F64), self.local(ValType::F64));
        // Preserve the first operand on signed-zero ties.
        self.emit([
            LocalSet(y),
            LocalSet(x),
            LocalGet(x),
            LocalGet(y),
            LocalGet(x),
            LocalGet(y),
            match pair {
                OrderedPair::Minimum => F64Le,
                OrderedPair::Maximum => F64Ge,
            },
            Select,
        ]);
    }

    // The common IR has tree postorder. Wasm can consume the values from
    // its operand stack. Only a postcondition needs an extra result local.
    fn numeric(&mut self, code: &numeric_ir::NumericCode) -> VizResult<()> {
        let guards = code.finite_guards()?;
        let mut result = None;
        for (slot, step) in code.steps.iter().enumerate() {
            if slot == code.result + 1 {
                let id = self.local(ValType::F64);
                self.emit([LocalTee(id)]);
                result = Some(id);
            }
            match step.op {
                NumericOp::Argument { index } => self.emit([LocalGet(index as u32)]),
                NumericOp::Literal { value } => self.emit([F64Const(value.into())]),
                NumericOp::Result { .. } => {
                    self.emit([LocalGet(result.expect("result precedes ensures"))])
                }
                NumericOp::Negate { .. } => self.emit([F64Neg]),
                NumericOp::Binary { kind, .. } => {
                    self.arithmetic(kind, guards.as_ref().is_none_or(|g| g.needs_guard(slot)))
                }
                NumericOp::Select { kind, .. } => self.pair(kind),
                NumericOp::Guard { test, .. } => {
                    self.emit([
                        match test {
                            Comparison::Equal => F64Eq,
                            Comparison::NotEqual => F64Ne,
                            Comparison::Less => F64Lt,
                            Comparison::LessEqual => F64Le,
                            Comparison::Greater => F64Gt,
                            Comparison::GreaterEqual => F64Ge,
                        },
                        I32Eqz,
                    ]);
                    self.trap_if();
                }
            }
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> VizResult<ValType> {
        use ValType::{F64, I32, I64};
        Ok(match e {
            Expr::Int(n) => {
                self.emit([I64Const(*n)]);
                I64
            }
            Expr::Float(bits) => {
                self.emit([F64Const(f64::from_bits(*bits).into())]);
                F64
            }
            Expr::Bool(b) => {
                self.emit([I32Const(*b as i32)]);
                I32
            }
            Expr::Var(n) => {
                let (id, t) = self.env[n];
                self.emit([LocalGet(id)]);
                t
            }
            Expr::Let(n, init, body) => {
                let t = self.expr(init)?;
                let id = self.local(t);
                self.emit([LocalSet(id)]);
                self.env.insert(n.clone(), (id, t));
                let out = self.expr(body)?;
                self.env.remove(n);
                out
            }
            Expr::Unary(op, x) => {
                let t = self.expr(x)?;
                match (op.as_str(), t) {
                    ("!", I32) => self.emit([I32Eqz]),
                    ("-", F64) => self.emit([F64Neg]),
                    ("-", I64) => {
                        let id = self.local(I64);
                        self.emit([LocalTee(id), I64Const(i64::MIN), I64Eq]);
                        self.trap_if();
                        self.emit([I64Const(0), LocalGet(id), I64Sub]);
                    }
                    _ => return Err(error("unsupported unary operation")),
                }
                t
            }
            Expr::If(c, a, b) => {
                self.expr(c)?;
                let slot = self.ops.len();
                self.emit([If(BlockType::Empty)]);
                let t = self.expr(a)?;
                self.ops[slot] = If(BlockType::Result(t));
                self.emit([Else]);
                self.expr(b)?;
                self.emit([End]);
                t
            }
            Expr::Binary(op, a, b) if op == "&&" || op == "||" => {
                self.expr(a)?;
                if op == "||" {
                    self.emit([I32Eqz]);
                }
                self.emit([If(BlockType::Result(I32))]);
                self.expr(b)?;
                self.emit([Else, I32Const(i32::from(op == "||")), End]);
                I32
            }
            Expr::Binary(op, a, b) => {
                let t = self.expr(a)?;
                self.expr(b)?;
                match (t, op.as_str()) {
                    (I64, "+" | "-" | "*" | "%") => {
                        self.checked_int(op);
                        I64
                    }
                    (I64, "/") => {
                        self.emit([I64DivS]);
                        I64
                    } // traps on zero and MIN/-1
                    (F64, op) if let Some(kind) = Arithmetic::parse(op) => {
                        self.arithmetic(kind, true);
                        F64
                    }
                    (F64, "%") => {
                        return Err(error("f64 remainder has no direct Core Wasm operation"));
                    }
                    (_, cmp) => {
                        self.emit([match (t, cmp) {
                            (I64, "==") => I64Eq,
                            (I64, "!=") => I64Ne,
                            (I64, "<") => I64LtS,
                            (I64, "<=") => I64LeS,
                            (I64, ">") => I64GtS,
                            (I64, ">=") => I64GeS,
                            (F64, "==") => F64Eq,
                            (F64, "!=") => F64Ne,
                            (F64, "<") => F64Lt,
                            (F64, "<=") => F64Le,
                            (F64, ">") => F64Gt,
                            (F64, ">=") => F64Ge,
                            (I32, "==") => I32Eq,
                            (I32, "!=") => I32Ne,
                            _ => return Err(error("unsupported binary operator")),
                        }]);
                        I32
                    }
                }
            }
            Expr::Call(n, args) => {
                for a in args {
                    self.expr(a)?;
                }
                if let Some(i) = self.indices.get(n) {
                    self.emit([Call(*i)]);
                    scalar(&self.p[n].ret)?
                } else {
                    match n.as_str() {
                        "sqrt" => {
                            self.emit([F64Sqrt]);
                            self.finite_top();
                        }
                        "floor" => self.emit([F64Floor]),
                        "ceil" => self.emit([F64Ceil]),
                        "fabs" => self.emit([F64Abs]),
                        "to_float" => self.emit([F64ConvertI64S]),
                        name if let Some(pair) = OrderedPair::builtin(name) => self.pair(pair),
                        _ => return Err(error(format!("unsupported call {n}"))),
                    }
                    F64
                }
            }
            Expr::Try(_) | Expr::Str(_) => {
                return Err(error("strings and Result need a Rust adapter"));
            }
        })
    }

    fn checked_int(&mut self, op: &str) {
        let a = self.local(ValType::I64);
        let b = self.local(ValType::I64);
        self.emit([LocalSet(b), LocalSet(a)]);
        if op == "%" {
            // Wasm returns 0 for MIN % -1, whereas viz-lang rejects it.
            self.emit([
                LocalGet(a),
                I64Const(i64::MIN),
                I64Eq,
                LocalGet(b),
                I64Const(-1),
                I64Eq,
                I32And,
            ]);
            self.trap_if();
            self.emit([LocalGet(a), LocalGet(b), I64RemS]);
            return;
        }
        let r = self.local(ValType::I64);
        self.emit([
            LocalGet(a),
            LocalGet(b),
            match op {
                "+" => I64Add,
                "-" => I64Sub,
                _ => I64Mul,
            },
            LocalTee(r),
        ]);
        if op == "*" {
            // An overflowing product cannot recover the original operand
            // by signed division. MIN / -1 traps exactly when required.
            self.emit([
                LocalGet(b),
                I64Eqz,
                I32Eqz,
                If(BlockType::Empty),
                LocalGet(r),
                LocalGet(b),
                I64DivS,
                LocalGet(a),
                I64Ne,
            ]);
            self.trap_if();
            self.emit([End]);
        } else {
            let (x, y) = if op == "+" { (r, b) } else { (b, a) };
            self.emit([
                LocalGet(a),
                LocalGet(x),
                I64Xor,
                LocalGet(y),
                LocalGet(r),
                I64Xor,
                I64And,
                I64Const(0),
                I64LtS,
            ]);
            self.trap_if();
        }
    }
}
