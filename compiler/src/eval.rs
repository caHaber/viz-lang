//! Interpreter for the pure, type-checked fragment. No Rust code is executed.
use crate::{Body, Def, Diagnostic, Expr, Program, Type, VizResult};
use serde_json::Value as Json;
use std::{collections::BTreeMap, rc::Rc};

/// Maximum size of the entire Cartesian product, including boolean parameters.
pub const MAX_CASES: usize = 100_000;
// One budget for a whole run or law, so nested calls cannot reset the counter.
const MAX_STEPS: usize = 10_000_000;
const MAX_DEPTH: usize = 96;

/// Run a pure function with JSON arguments. A Result is a single-key object
/// tagged with Ok or Err. Callers should verify the program before execution.
pub fn run(program: &Program, name: &str, args: Vec<Json>) -> VizResult<Json> {
    let def = program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_ARG", "unknown function").at(name))?;
    if matches!(def.body, Body::Chart(_)) {
        return Err(Diagnostic::new("E_CHART", "use viz plot for a chart definition").at(name));
    }
    if matches!(def.body, Body::Law(_)) {
        return Err(Diagnostic::new("E_ARG", "a law cannot be called as a function").at(name));
    }
    if args.len() != def.params.len() {
        return Err(arity(def, args.len()));
    }
    let values = def
        .params
        .iter()
        .zip(&args)
        .map(|(p, arg)| {
            Val::decode(arg, &p.ty).ok_or_else(|| {
                Diagnostic::new("E_ARG", format!("argument {} must be {}", p.name, p.ty))
                    .at(name)
                    .hint("Pass a JSON value, using a single Ok or Err key for each Result")
            })
        })
        .collect::<VizResult<Vec<_>>>()?;
    Interpreter::new(program)
        .invoke(def, &values, 0)
        .map(|v| v.json())
}

fn arity(def: &Def, count: usize) -> Diagnostic {
    Diagnostic::new(
        "E_ARG",
        format!("expected {} arguments, received {count}", def.params.len()),
    )
    .at(&def.name)
}

/// Count a finite law domain without executing its predicate.
pub fn law_cases(def: &Def) -> VizResult<usize> {
    if !matches!(def.body, Body::Law(_)) {
        return Err(Diagnostic::new("E_LAW", "expected a law").at(&def.name));
    }
    let mut cases = 1i128; // even the full inclusive i64 interval fits
    for param in &def.params {
        cases *= match (&param.ty, param.range) {
            (Type::Bool, None) => 2,
            (Type::I64, Some((lo, hi))) if lo <= hi => i128::from(hi) - i128::from(lo) + 1,
            _ => {
                return Err(Diagnostic::new(
                    "E_LAW",
                    format!("invalid or empty domain for {}", param.name),
                )
                .at(&def.name)
                .hint("Use bool or i64 with a nonempty inclusive range"));
            }
        };
        if cases > MAX_CASES as i128 {
            return Err(
                Diagnostic::new("E_LIMIT", format!("law exceeds {MAX_CASES} cases"))
                    .at(&def.name)
                    .hint("Reduce the Cartesian product or split the law"),
            );
        }
    }
    Ok(cases as usize)
}

/// Enumerate in parameter order, with the last parameter changing fastest.
/// Even a law without parameters checks its predicate exactly once.
pub fn check_law(program: &Program, name: &str) -> VizResult<usize> {
    let def = program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_LAW", "unknown law").at(name))?;
    let count = law_cases(def)?;
    let mut interpreter = Interpreter::new(program);
    let mut args = Vec::with_capacity(def.params.len());
    for index in 0..count {
        args.clear();
        let mut stride = count;
        for p in &def.params {
            // law_cases checked every interval and the product before narrowing.
            args.push(if let Some((lo, hi)) = p.range {
                let width = (hi - lo + 1) as usize;
                stride /= width;
                Val::Int(lo + ((index / stride) % width) as i64)
            } else {
                stride /= 2;
                Val::Bool((index / stride) % 2 == 1)
            });
        }
        let mut error = match interpreter.invoke(def, &args, 0) {
            Ok(Val::Bool(true)) => continue,
            Ok(Val::Bool(false)) => Diagnostic::new("E_LAW", "predicate was false"),
            Ok(_) => Diagnostic::new("E_EVAL", "law did not return bool"),
            Err(error) => error,
        };
        let inputs: Json = def
            .params
            .iter()
            .zip(&args)
            .map(|(p, v)| (p.name.clone(), v.json()))
            .collect();
        let origin = error
            .definition
            .as_deref()
            .filter(|n| *n != name)
            .map(|n| format!(" in {n}"))
            .unwrap_or_default();
        error.message = format!("case {} {inputs}{origin}: {}", index + 1, error.message);
        let details =
            serde_json::json!({"case":index+1, "inputs":inputs, "origin":error.definition});
        return Err(error.at(name).details(details));
    }
    Ok(count)
}

// Strings are immutable in the language. Borrowing the source or input bytes
// and sharing wrapped values keeps variable reads cheap, even for large inputs.
#[derive(Clone, PartialEq)]
enum Val<'a> {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(&'a str),
    Ok(Rc<Self>),
    Err(Rc<Self>),
}

impl<'a> Val<'a> {
    fn decode(json: &'a Json, ty: &Type) -> Option<Self> {
        match ty {
            Type::Chart(_) => None,
            Type::I64 => json.as_i64().map(Self::Int),
            Type::F64 => json.as_f64().filter(|v| v.is_finite()).map(Self::Float),
            Type::Bool => json.as_bool().map(Self::Bool),
            Type::String => json.as_str().map(Self::Text),
            Type::Result(ok, err) => {
                let object = json.as_object()?;
                if object.len() != 1 {
                    return None;
                }
                if let Some(v) = object.get("Ok") {
                    Some(Self::Ok(Rc::new(Self::decode(v, ok)?)))
                } else {
                    Some(Self::Err(Rc::new(Self::decode(object.get("Err")?, err)?)))
                }
            }
        }
    }

    fn json(&self) -> Json {
        match self {
            Self::Int(n) => (*n).into(),
            Self::Float(n) => (*n).into(),
            Self::Bool(b) => (*b).into(),
            Self::Text(s) => (*s).into(),
            Self::Ok(v) => Json::from_iter([("Ok".to_owned(), v.json())]),
            Self::Err(v) => Json::from_iter([("Err".to_owned(), v.json())]),
        }
    }

    fn boolean(&self) -> VizResult<bool> {
        match self {
            Self::Bool(b) => Ok(*b),
            _ => Err(Diagnostic::new("E_EVAL", "expected bool")),
        }
    }

    fn integer(&self) -> VizResult<i64> {
        match self {
            Self::Int(n) => Ok(*n),
            _ => Err(Diagnostic::new("E_EVAL", "expected i64")),
        }
    }
}

// An early return via ? exits exactly one function. It is a regular error
// value for the function's postconditions, distinct from an interpreter trap.
enum Stop<'a> {
    ReturnErr(Rc<Val<'a>>),
    Fault(Box<Diagnostic>),
}

impl From<Diagnostic> for Stop<'_> {
    fn from(error: Diagnostic) -> Self {
        Self::Fault(Box::new(error))
    }
}

type Env<'a> = BTreeMap<&'a str, Val<'a>>;

struct Interpreter<'a> {
    program: &'a Program,
    remaining: usize,
}

impl<'a> Interpreter<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            remaining: MAX_STEPS,
        }
    }

    fn invoke(&mut self, def: &'a Def, args: &[Val<'a>], depth: usize) -> VizResult<Val<'a>> {
        self.call(def, args, depth).map_err(|e| {
            if e.definition.is_none() {
                e.at(&def.name)
            } else {
                e
            }
        })
    }

    fn call(&mut self, def: &'a Def, args: &[Val<'a>], depth: usize) -> VizResult<Val<'a>> {
        let body = match &def.body {
            Body::Fn(body) | Body::Kernel(body) | Body::Spec(body) | Body::Law(body)
                if def.needs.is_empty() =>
            {
                body
            }
            _ => {
                return Err(Diagnostic::new(
                    "E_EFFECT",
                    "the interpreter only runs pure viz-lang code",
                )
                .hint("Build and test Rust imports and effectful functions through Cargo"));
            }
        };
        if def.params.len() != args.len() {
            return Err(arity(def, args.len()));
        }
        let mut env: Env = def
            .params
            .iter()
            .zip(args)
            .map(|(p, v)| (p.name.as_str(), v.clone()))
            .collect();
        self.contracts(&def.requires, "requires", "E_REQUIRES", &mut env, depth)?;
        let result = match self.eval(body, &mut env, depth) {
            Ok(value) => value,
            Err(Stop::ReturnErr(e)) => Val::Err(e),
            Err(Stop::Fault(d)) => return Err(*d),
        };
        if !def.ensures.is_empty() {
            env.insert("result", result.clone());
            self.contracts(&def.ensures, "ensures", "E_ENSURES", &mut env, depth)?;
        }
        Ok(result)
    }

    fn contracts(
        &mut self,
        predicates: &'a [Expr],
        kind: &str,
        code: &str,
        env: &mut Env<'a>,
        depth: usize,
    ) -> VizResult<()> {
        for (index, expr) in predicates.iter().enumerate() {
            match self.eval(expr, env, depth) {
                Ok(Val::Bool(true)) => (),
                Ok(Val::Bool(false)) => {
                    return Err(Diagnostic::new(
                        code,
                        format!("{kind} clause {} failed", index + 1),
                    ));
                }
                Err(Stop::Fault(mut d)) => {
                    d.message = format!(
                        "evaluating {kind} clause {} failed: {}",
                        index + 1,
                        d.message
                    );
                    return Err(*d);
                }
                _ => return Err(Diagnostic::new("E_EVAL", "contract did not return bool")),
            }
        }
        Ok(())
    }

    fn eval(
        &mut self,
        expr: &'a Expr,
        env: &mut Env<'a>,
        depth: usize,
    ) -> Result<Val<'a>, Stop<'a>> {
        if depth >= MAX_DEPTH {
            return Err(Diagnostic::new(
                "E_LIMIT",
                format!("evaluation depth exceeds {MAX_DEPTH}"),
            )
            .into());
        }
        self.remaining = self.remaining.checked_sub(1).ok_or_else(|| {
            Diagnostic::new("E_LIMIT", format!("evaluation exceeds {MAX_STEPS} steps"))
        })?;
        let next = depth + 1;
        Ok(match expr {
            Expr::Int(n) => Val::Int(*n),
            Expr::Float(bits) => finite(f64::from_bits(*bits), "literal")?,
            Expr::Bool(b) => Val::Bool(*b),
            Expr::Str(s) => Val::Text(s),
            Expr::Var(name) => env
                .get(name.as_str())
                .cloned()
                .ok_or_else(|| Diagnostic::new("E_MISSING", format!("unbound variable {name}")))?,
            Expr::Let(name, value, body) => {
                let value = self.eval(value, env, next)?;
                env.insert(name, value);
                let result = self.eval(body, env, next);
                env.remove(name.as_str());
                result?
            }
            Expr::If(c, a, b) => {
                let branch = if self.eval(c, env, next)?.boolean()? {
                    a
                } else {
                    b
                };
                self.eval(branch, env, next)?
            }
            Expr::Try(x) => match self.eval(x, env, next)? {
                Val::Ok(v) => (*v).clone(),
                Val::Err(e) => return Err(Stop::ReturnErr(e)),
                _ => return Err(Diagnostic::new("E_EVAL", "? requires a Result").into()),
            },
            Expr::Call(name, args) if name == "Ok" || name == "Err" => {
                let [expr] = args.as_slice() else {
                    return Err(
                        Diagnostic::new("E_EVAL", "Result constructor expects one value").into(),
                    );
                };
                let v = Rc::new(self.eval(expr, env, next)?);
                if name == "Ok" {
                    Val::Ok(v)
                } else {
                    Val::Err(v)
                }
            }
            Expr::Call(name, args) if crate::builtin(name).is_some() => {
                let mut inputs = Vec::with_capacity(args.len());
                for arg in args {
                    inputs.push(self.eval(arg, env, next)?);
                }
                let x = match (name.as_str(), inputs.as_slice()) {
                    ("sqrt", [Val::Float(x)]) => x.sqrt(),
                    ("floor", [Val::Float(x)]) => x.floor(),
                    ("ceil", [Val::Float(x)]) => x.ceil(),
                    ("fabs", [Val::Float(x)]) => x.abs(),
                    ("fmin", [Val::Float(x), Val::Float(y)]) => {
                        if x <= y {
                            *x
                        } else {
                            *y
                        }
                    }
                    ("fmax", [Val::Float(x), Val::Float(y)]) => {
                        if x >= y {
                            *x
                        } else {
                            *y
                        }
                    }
                    ("to_float", [Val::Int(x)]) => *x as f64,
                    _ => {
                        return Err(
                            Diagnostic::new("E_EVAL", "unexpected numeric arguments").into()
                        );
                    }
                };
                finite(x, name)?
            }
            Expr::Call(name, args) => {
                let def = self
                    .program
                    .get(name)
                    .ok_or_else(|| Diagnostic::new("E_EVAL", format!("unknown function {name}")))?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, env, next)?);
                }
                self.invoke(def, &values, next)?
            }
            Expr::Unary(op, arg) => {
                let v = self.eval(arg, env, next)?;
                match op.as_str() {
                    "!" => Val::Bool(!v.boolean()?),
                    "-" => match v {
                        Val::Float(x) => Val::Float(-x),
                        _ => checked(v.integer()?.checked_neg(), op)?,
                    },
                    _ => {
                        return Err(Diagnostic::new(
                            "E_EVAL",
                            format!("unknown unary operator {op}"),
                        )
                        .into());
                    }
                }
            }
            Expr::Binary(op, lhs, rhs) => {
                let a = self.eval(lhs, env, next)?;
                match op.as_str() {
                    "&&" => Val::Bool(a.boolean()? && self.eval(rhs, env, next)?.boolean()?),
                    "||" => Val::Bool(a.boolean()? || self.eval(rhs, env, next)?.boolean()?),
                    _ => binary(op, a, self.eval(rhs, env, next)?)?,
                }
            }
        })
    }
}

fn finite(x: f64, op: &str) -> VizResult<Val<'static>> {
    if x.is_finite() {
        Ok(Val::Float(x))
    } else {
        Err(Diagnostic::new(
            "E_TRAP",
            format!("non-finite f64 result in {op}"),
        ))
    }
}

fn checked(value: Option<i64>, op: &str) -> VizResult<Val<'static>> {
    value
        .map(Val::Int)
        .ok_or_else(|| Diagnostic::new("E_TRAP", format!("i64 overflow in {op}")))
}

fn binary(op: &str, left: Val<'_>, right: Val<'_>) -> VizResult<Val<'static>> {
    match op {
        "==" => return Ok(Val::Bool(left == right)),
        "!=" => return Ok(Val::Bool(left != right)),
        _ => (),
    }
    if let (Val::Float(a), Val::Float(b)) = (&left, &right) {
        return match op {
            "<" => Ok(Val::Bool(a < b)),
            "<=" => Ok(Val::Bool(a <= b)),
            ">" => Ok(Val::Bool(a > b)),
            ">=" => Ok(Val::Bool(a >= b)),
            "+" => finite(a + b, op),
            "-" => finite(a - b, op),
            "*" => finite(a * b, op),
            "/" if *b == 0.0 => Err(Diagnostic::new("E_TRAP", "division by zero")),
            "%" if *b == 0.0 => Err(Diagnostic::new("E_TRAP", "remainder by zero")),
            "/" => finite(a / b, op),
            "%" => finite(a % b, op),
            _ => Err(Diagnostic::new("E_EVAL", "unknown floating point operator")),
        };
    }
    let (a, b) = (left.integer()?, right.integer()?);
    match op {
        "<" => Ok(Val::Bool(a < b)),
        "<=" => Ok(Val::Bool(a <= b)),
        ">" => Ok(Val::Bool(a > b)),
        ">=" => Ok(Val::Bool(a >= b)),
        "+" => checked(a.checked_add(b), op),
        "-" => checked(a.checked_sub(b), op),
        "*" => checked(a.checked_mul(b), op),
        "/" if b == 0 => Err(Diagnostic::new("E_TRAP", "division by zero")),
        "%" if b == 0 => Err(Diagnostic::new("E_TRAP", "remainder by zero")),
        "/" => checked(a.checked_div(b), op),
        "%" => checked(a.checked_rem(b), op),
        _ => Err(Diagnostic::new(
            "E_EVAL",
            format!("unknown binary operator {op}"),
        )),
    }
}

/// Apply the declared missing-data policy before evaluating any mark.
pub fn project(
    program: &Program,
    name: &str,
    rows: &[Json],
) -> VizResult<Vec<Vec<Option<[f64; 3]>>>> {
    let d = program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let data = crate::prepare_table(d, rows)?;
    project_table(program, name, &data)
}

pub fn project_table(
    program: &Program,
    name: &str,
    table: &crate::Table,
) -> VizResult<Vec<Vec<Option<[f64; 3]>>>> {
    let d = program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let Body::Chart(plot) = &d.body else {
        return Err(Diagnostic::new("E_CHART", "expected a chart").at(name));
    };
    let params = plot.summary.as_ref().map(|s| s.columns());
    let columns = params.as_deref().unwrap_or(&d.params);
    let mut series = plot
        .marks
        .iter()
        .map(|_| Vec::with_capacity(table.rows.len()))
        .collect::<Vec<_>>();
    let mut interpreter = Interpreter::new(program);
    for (i, row) in table.rows.iter().enumerate() {
        let error = |message: String| {
            Diagnostic::new("E_ROW", format!("row {i}: {message}"))
                .at(name)
                .details(serde_json::json!({"row":i}))
        };
        if row.is_empty() {
            for output in &mut series {
                output.push(None);
            }
            continue;
        }
        if row.len() != columns.len() {
            return Err(error("wrong column count".into()));
        }
        let mut env = Env::new();
        for (cell, p) in row.iter().zip(columns) {
            if !cell.is_null() {
                let v = Val::decode(cell, &p.ty)
                    .ok_or_else(|| error(format!("column {} must be {}", p.name, p.ty)))?;
                env.insert(p.name.as_str(), v);
            }
        }
        for (mark, out) in plot.marks.iter().zip(&mut series) {
            let result = (|| -> Result<Option<[f64; 3]>, Stop<'_>> {
                if let Some(g) = &mark.when
                    && !interpreter.eval(g, &mut env, 0)?.boolean()?
                {
                    return Ok(None);
                }
                let mut point = [0.0; 3];
                for (coord, e) in point.iter_mut().zip(&mark.coordinates) {
                    let Val::Float(f) = interpreter.eval(e, &mut env, 0)? else {
                        return Err(error("expected f64 coordinate".into()).into());
                    };
                    *coord = f;
                }
                Ok(Some(point))
            })();
            match result {
                Ok(p) => out.push(p),
                Err(Stop::Fault(e)) if e.code == "E_MISSING" => out.push(None),
                Err(Stop::Fault(e)) => {
                    let origin = e.definition.clone();
                    return Err(e
                        .at(name)
                        .details(serde_json::json!({"row":i,"series":mark.name,"origin":origin})));
                }
                Err(Stop::ReturnErr(_)) => return Err(error("unexpected Result in mark".into())),
            }
        }
    }
    Ok(series)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_spans_calls_contracts_and_repeated_cases() {
        let p = crate::parse(
            "fn valid() -> bool requires true ensures result { true } law example() { valid() }",
        )
        .unwrap();
        // Call expression, precondition, body, postcondition. No budget remains
        // for a second case evaluating the very same expression.
        let mut vm = Interpreter {
            program: &p,
            remaining: 4,
        };
        let law = &p["example"];
        assert!(matches!(vm.invoke(law, &[], 0), Ok(Val::Bool(true))));
        let Err(error) = vm.invoke(law, &[], 0) else {
            panic!("expected exhaustion")
        };
        assert_eq!(error.code, "E_LIMIT");
    }
}
