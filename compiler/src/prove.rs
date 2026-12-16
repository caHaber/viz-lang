//! Translate a pure scalar function, including reached contracts and traps,
//! to two independent SMT queries. Only a nonempty, counterexample-free
//! domain yields success. Native chart acceptance requires this evidence for
//! every reachable pure i64-returning function over i64 and bool parameters.
use crate::*;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write as _, sync::LazyLock};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    ffi::OsString,
    io::Write as _,
    process::{Command, Stdio},
};

const MIN: &str = "(- 9223372036854775808)";
const MAX: &str = "9223372036854775807";
const SUPPORTED: &str = "proofs support pure functions over i64 and bool";
const TIMEOUT_MS: u64 = 5000;

fn unsupported() -> Diagnostic {
    Diagnostic::new("E_PROOF_SUBSET", SUPPORTED)
}
fn sort(ty: &Type) -> VizResult<&'static str> {
    match ty {
        Type::I64 => Ok("Int"),
        Type::Bool => Ok("Bool"),
        _ => Err(unsupported()),
    }
}
fn in_range(v: &str) -> String {
    format!("(and (<= {MIN} {v}) (<= {v} {MAX}))")
}

#[derive(Clone)]
struct Term {
    value: String,
    safe: String,
    sort: &'static str,
}
type Env = BTreeMap<String, Term>;

impl Term {
    fn literal(value: impl ToString, sort: &'static str) -> Self {
        Self {
            value: value.to_string(),
            safe: "true".into(),
            sort,
        }
    }
}

struct Encoder<'a> {
    program: &'a Program,
    declarations: String,
    next: usize,
}

impl<'a> Encoder<'a> {
    fn bind(&mut self, sort: &str, expression: &str) -> String {
        let id = format!("t{}", self.next);
        self.next += 1;
        writeln!(
            self.declarations,
            "(define-fun {id} () {sort} {expression})"
        )
        .unwrap();
        id
    }

    fn term(&mut self, value: String, safe: String, sort: &'static str) -> Term {
        Term {
            value: self.bind(sort, &value),
            safe: self.bind("Bool", &safe),
            sort,
        }
    }

    // Evaluation of false requirements short-circuits all later clauses.
    fn contract(&mut self, clauses: &[Expr], env: &mut Env, depth: usize) -> VizResult<Term> {
        let mut guard = Term::literal(true, "Bool");
        for clause in clauses {
            let b = self.expr(clause, env, depth)?;
            guard = self.binary("&&", guard, b);
        }
        Ok(guard)
    }

    fn function(&mut self, d: &Def, env: &mut Env, depth: usize) -> VizResult<(Term, Term)> {
        let (Body::Fn(body) | Body::Kernel(body) | Body::Spec(body)) = &d.body else {
            return Err(unsupported());
        };
        if !d.needs.is_empty() {
            return Err(unsupported());
        }
        sort(&d.ret)?;
        let pre = self.contract(&d.requires, env, depth)?;
        let value = self.expr(body, env, depth)?;
        env.insert("result".into(), Term::literal(&value.value, value.sort));
        let post = self.contract(&d.ensures, env, depth)?;
        let safe = self.bind(
            "Bool",
            &format!("(and {} {} {})", value.safe, post.safe, post.value),
        );
        Ok((pre, Term { safe, ..value }))
    }

    fn expr(&mut self, e: &Expr, env: &mut Env, depth: usize) -> VizResult<Term> {
        if self.next > 20000 || depth > 96 {
            return Err(Diagnostic::new("E_LIMIT", "SMT inlining budget exceeded"));
        }
        let next = depth + 1;
        Ok(match e {
            Expr::Int(n) if *n < 0 => Term::literal(format!("(- {})", n.unsigned_abs()), "Int"),
            Expr::Int(n) => Term::literal(n, "Int"),
            Expr::Bool(v) => Term::literal(v, "Bool"),
            Expr::Var(n) => env[n].clone(),
            Expr::Float(_) | Expr::Str(_) | Expr::Try(_) => return Err(unsupported()),
            Expr::Unary(op, input) => {
                let a = self.expr(input, env, next)?;
                if op == "!" {
                    self.term(format!("(not {})", a.value), a.safe, "Bool")
                } else {
                    self.term(
                        format!("(- {})", a.value),
                        format!("(and {} (distinct {} {MIN}))", a.safe, a.value),
                        "Int",
                    )
                }
            }
            Expr::Let(n, v, body) => {
                let arg = self.expr(v, env, next)?;
                env.insert(n.clone(), Term::literal(&arg.value, arg.sort));
                let b = self.expr(body, env, next)?;
                env.remove(n);
                let safe = self.bind("Bool", &format!("(and {} {})", arg.safe, b.safe));
                Term { safe, ..b }
            }
            Expr::Binary(op, a, b) => {
                let left = self.expr(a, env, next)?;
                let right = self.expr(b, env, next)?;
                self.binary(op, left, right)
            }
            Expr::If(cond, a, b) => {
                let c = self.expr(cond, env, next)?;
                let left = self.expr(a, env, next)?;
                let right = self.expr(b, env, next)?;
                self.term(
                    format!("(ite {} {} {})", c.value, left.value, right.value),
                    format!(
                        "(and {} (ite {} {} {}))",
                        c.safe, c.value, left.safe, right.safe
                    ),
                    left.sort,
                )
            }
            Expr::Call(n, args) => {
                let d = self.program.get(n).ok_or_else(unsupported)?;
                let mut inner = Env::new();
                let mut valid = Vec::new();
                for (arg, param) in args.iter().zip(&d.params) {
                    let v = self.expr(arg, env, next)?;
                    valid.push(v.safe);
                    inner.insert(param.name.clone(), Term::literal(v.value, sort(&param.ty)?));
                }
                let (pre, out) = self.function(d, &mut inner, next)?;
                valid.extend([pre.safe, pre.value, out.safe]);
                let safe = self.bind("Bool", &format!("(and {})", valid.join(" ")));
                Term { safe, ..out }
            }
        })
    }

    fn binary(&mut self, op: &str, left: Term, right: Term) -> Term {
        let (a, b) = (&left.value, &right.value);
        let safe = format!("(and {} {})", left.safe, right.safe);
        match op {
            "&&" | "||" => {
                let (operator, guard) = if op == "&&" {
                    ("and", a.clone())
                } else {
                    ("or", format!("(not {a})"))
                };
                self.term(
                    format!("({operator} {a} {b})"),
                    format!("(and {} (=> {guard} {}))", left.safe, right.safe),
                    "Bool",
                )
            }
            "+" | "-" | "*" => {
                let value = self.bind("Int", &format!("({op} {a} {b})"));
                let safe = self.bind("Bool", &format!("(and {safe} {})", in_range(&value)));
                Term {
                    value,
                    safe,
                    sort: "Int",
                }
            }
            "/" | "%" => {
                // SMT-LIB div on nonnegative magnitudes, then truncate toward zero.
                // A zero denominator is explicitly unsafe even though SMT div is total.
                let mag = self.bind(
                    "Int",
                    &format!("(div (ite (< {a} 0) (- {a}) {a}) (ite (< {b} 0) (- {b}) {b}))"),
                );
                let q = self.bind(
                    "Int",
                    &format!("(ite (= (< {a} 0) (< {b} 0)) {mag} (- {mag}))"),
                );
                let value = if op == "/" {
                    q
                } else {
                    format!("(- {a} (* {q} {b}))")
                };
                self.term(
                    value,
                    format!(
                        "(and {safe} (distinct {b} 0) (not (and (= {a} {MIN}) (= {b} (- 1)))))"
                    ),
                    "Int",
                )
            }
            _ => {
                let cmp = match op {
                    "==" => "=",
                    "!=" => "distinct",
                    other => other,
                };
                self.term(format!("({cmp} {a} {b})"), safe, "Bool")
            }
        }
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct Queries {
    prefix: String,
    possible: String,
    failure: String,
    params: Vec<String>,
    id: String,
}

impl Queries {
    fn new(program: &Program, facts: &BTreeMap<String, Fact>, name: &str) -> VizResult<Self> {
        let def = program
            .get(name)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such function").at(name))?;
        let mut env = Env::new();
        let mut params = Vec::new();
        let mut enc = Encoder {
            program,
            declarations: format!("(set-option :timeout {TIMEOUT_MS})\n(set-logic QF_NIA)\n"),
            next: 0,
        };
        for (i, p) in def.params.iter().enumerate() {
            let symbol = format!("p{i}");
            let sort = sort(&p.ty)?;
            writeln!(
                enc.declarations,
                "; {}\n(declare-const {symbol} {sort})",
                p.name
            )
            .unwrap();
            if sort == "Int" {
                writeln!(enc.declarations, "(assert {})", in_range(&symbol)).unwrap();
            }
            env.insert(p.name.clone(), Term::literal(&symbol, sort));
            params.push(symbol);
        }
        let (pre, out) = enc.function(def, &mut env, 0)?;
        Ok(Self {
            prefix: enc.declarations,
            params,
            possible: format!("(and {} {})", pre.safe, pre.value),
            failure: format!(
                "(or (not {}) (and {} (not {})))",
                pre.safe, pre.value, out.safe
            ),
            id: facts[name].id.clone(),
        })
    }
    fn script(&self) -> String {
        format!(
            "{}; Admissible input exists?\n(push)\n(assert {})\n(check-sat)\n(pop)\n; Trap or violated contract?\n(assert {})\n(check-sat)\n",
            self.prefix, self.possible, self.failure
        )
    }
}

pub fn smt(program: &Program, name: &str) -> VizResult<String> {
    Queries::new(program, &verify(program)?.facts, name)
        .map(|q| q.script())
        .map_err(|e| e.at(name))
}

#[cfg(not(target_arch = "wasm32"))]
fn solver_error(e: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("E_SOLVER", e.to_string())
        .hint("Provide z3 on PATH or set VIZ_Z3 to its executable")
}
#[cfg(not(target_arch = "wasm32"))]
struct Solver {
    path: OsString,
    version: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl Solver {
    fn detect() -> VizResult<Self> {
        let path = std::env::var_os("VIZ_Z3").unwrap_or_else(|| "z3".into());
        let output = Command::new(&path)
            .arg("-version")
            .output()
            .map_err(solver_error)?;
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() || !version.starts_with("Z3 version ") {
            return Err(solver_error("unable to identify the Z3 version"));
        }
        Ok(Self { path, version })
    }

    fn query(&self, input: &str) -> VizResult<String> {
        let path = &self.path;
        let mut child = Command::new(path)
            .args(["-in", "-smt2", "-T:15"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(solver_error)?;
        let sent = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().map_err(solver_error)?;
        sent.map_err(solver_error)?;
        let text = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err(solver_error(format!(
                "{text}{}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        Ok(text.trim().into())
    }

    fn solve(&self, program: &Program, name: &str, q: &Queries, script: &str) -> VizResult<()> {
        let status = self.query(script)?;
        let answers = status.split_whitespace().collect::<Vec<_>>();
        match answers.as_slice() {
            ["sat", "unsat"] => Ok(()),
            [_, "sat"] => {
                let args = if q.params.is_empty() {
                    Vec::new()
                } else {
                    let witness = self.query(&format!(
                        "{}(assert {})\n(check-sat)\n(get-value ({}))\n",
                        q.prefix,
                        q.failure,
                        q.params.join(" ")
                    ))?;
                    parse_model(&q.params, &witness)?
                };
                let replay = run(program, name, args.clone()).err();
                Err(Diagnostic::new(
                    "E_COUNTEREXAMPLE",
                    "a contract or checked operation can fail",
                )
                .details(json!({"arguments":args,"replay":replay})))
            }
            ["unsat", "unsat"] => Err(Diagnostic::new(
                "E_VACUOUS",
                "no input satisfies the preconditions",
            )),
            _ => Err(Diagnostic::new(
                "E_INCONCLUSIVE",
                format!("solver did not establish the contract: {status}"),
            )),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn prove(program: &Program, name: &str) -> VizResult<Value> {
    let q = Queries::new(program, &verify(program)?.facts, name).map_err(|e| e.at(name))?;
    let script = q.script();
    let solver = Solver::detect().map_err(|e| e.at(name))?;
    solver
        .solve(program, name, &q, &script)
        .map_err(|e| e.at(name))?;
    Ok(
        json!({"status":"proved","function":name,"id":q.id,"solver":solver.version,
        "model":&*MODEL,"checker":&*CHECKER,"query":hash(&script),
        "preconditions_satisfiable":true,"postconditions":program[name].ensures.len()}),
    )
}

// get-value produces bool or decimal integer constants, with negatives as (- n).
#[cfg(not(target_arch = "wasm32"))]
fn parse_model(params: &[String], model: &str) -> VizResult<Vec<Value>> {
    let text = model.replace("(- ", "-").replace(['(', ')'], " ");
    let mut tokens = text.split_whitespace();
    let err = || solver_error("unrecognized solver witness");
    if tokens.next() != Some("sat") {
        return Err(err());
    }
    let mut args = Vec::new();
    for n in params {
        if tokens.next() != Some(n) {
            return Err(err());
        }
        args.push(match tokens.next().ok_or_else(err)? {
            "true" => json!(true),
            "false" => json!(false),
            i => json!(i.parse::<i64>().map_err(|_| err())?),
        });
    }
    if tokens.next().is_some() {
        return Err(err());
    }
    Ok(args)
}

pub(crate) static MODEL: LazyLock<String> = LazyLock::new(|| env!("VIZ_LANG_PROOF_MODEL").into());

/// Per-kernel evidence. The id already includes every resolved dependency,
/// including calls in preconditions, postconditions and specification helpers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProofEvidence {
    pub id: String,
    pub key: String,
    pub query: String,
    pub reused: bool,
    pub preconditions: usize,
    pub postconditions: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProofReport {
    pub proved: BTreeMap<String, ProofEvidence>,
    pub checked_only: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solver: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Rebuild the obligation from the *current* parsed graph. This function is
/// shared with Wasm. Only the native solver gate can establish the answer.
pub(crate) fn obligation(
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    name: &str,
    solver: &str,
) -> VizResult<ProofEvidence> {
    let q = Queries::new(program, facts, name).map_err(|e| e.at(name))?;
    Ok(evidence(&program[name], &q, solver, &q.script()))
}
fn evidence(d: &Def, q: &Queries, solver: &str, script: &str) -> ProofEvidence {
    let query = hash(&script);
    let key = hash(&("chart-proof-1", &*CHECKER, &*MODEL, solver, &q.id, &query));
    ProofEvidence {
        id: q.id.clone(),
        key,
        query,
        reused: false,
        preconditions: d.requires.len(),
        postconditions: d.ensures.len(),
    }
}

/// Enforce the scalar proof policy on an already-checked program. This walks
/// the entire reachable graph even through ineligible callers (e.g. a float
/// conversion around an integer helper). A filter cannot hide an obligation.
#[cfg(not(target_arch = "wasm32"))]
pub fn chart_gate(
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    cache: &impl Evidence,
) -> VizResult<ProofReport> {
    let mut report = ProofReport::default();
    let mut solver = None;
    let mut reached = BTreeSet::new();
    let mut pending: Vec<_> = program
        .values()
        .filter(|d| matches!(d.body, Body::Chart(_)))
        .flat_map(|d| facts[&d.name].calls.iter())
        .collect();
    pending.extend(
        program
            .values()
            .filter(|d| matches!(d.body, Body::Kernel(_)))
            .map(|d| &d.name),
    );
    while let Some(n) = pending.pop() {
        if !reached.insert(n) {
            continue;
        }
        pending.extend(&facts[n].calls);
    }
    for name in reached {
        let d = &program[name];
        if !matches!(d.body, Body::Fn(_) | Body::Kernel(_) | Body::Spec(_))
            || !d.needs.is_empty()
            || d.ret != Type::I64
            || !d
                .params
                .iter()
                .all(|p| matches!(p.ty, Type::I64 | Type::Bool))
        {
            report.checked_only.insert(name.clone());
            continue;
        }
        let q = Queries::new(program, facts, name).map_err(|e| e.at(name))?;
        if solver.is_none() {
            let detected = Solver::detect().map_err(|e| e.at(name))?;
            report.model = Some(MODEL.clone());
            report.solver = Some(detected.version.clone());
            solver = Some(detected);
        }
        let solver = solver.as_ref().unwrap();
        let script = q.script();
        let mut evidence = evidence(d, &q, &solver.version, &script);
        evidence.reused = cache.contains(&evidence.key)?;
        if !evidence.reused {
            solver
                .solve(program, name, &q, &script)
                .map_err(|e| e.at(name))?;
        }
        report.proved.insert(name.clone(), evidence);
    }
    Ok(report)
}
