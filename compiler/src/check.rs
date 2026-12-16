//! Bidirectional type checking for the closed expression language.
use crate::*;

type Scope = BTreeMap<String, Type>;

pub(crate) fn check_definition(p: &Program, d: &Def) -> VizResult<()> {
    if matches!(d.body, Body::Spec(_)) {
        for n in d.calls() {
            if !matches!(p[&n].body, Body::Spec(_)) {
                return Err(Diagnostic::new(
                    "E_SPEC",
                    format!("specification helpers can only call other spec functions, found {n}"),
                ));
            }
        }
    }
    if matches!(d.body, Body::Kernel(_))
        && (!d.needs.is_empty()
            || d.params.is_empty()
            || !matches!(d.ret, Type::I64 | Type::F64)
            || d.params.iter().any(|p| p.ty != d.ret))
    {
        return Err(Diagnostic::new(
            "E_KERNEL",
            "a kernel must be pure with one or more inputs of its numeric return type",
        )
        .hint("Use i64 for guarded exact arithmetic or f64 for an approximate f32 device path"));
    }
    let mut scope = Scope::new();
    for arg in &d.params {
        if scope.insert(arg.name.clone(), arg.ty.clone()).is_some() {
            return Err(Diagnostic::new(
                "E_BIND",
                format!("duplicate parameter {}", arg.name),
            ));
        }
    }
    let pure = Context {
        program: p,
        effects: &BTreeSet::new(),
        returns: None,
    };
    for e in &d.requires {
        pure.expr(e, &mut scope, Some(&Type::Bool))?;
    }
    match &d.body {
        Body::Rust(_) if d.needs.is_empty() => {
            return Err(
                Diagnostic::new("E_EFFECT", "Rust imports require an explicit capability")
                    .hint("Declare needs [Host] or a more specific service"),
            );
        }
        Body::Rust(_) => (),
        Body::Fn(e) | Body::Kernel(e) | Body::Spec(e) => {
            Context {
                program: p,
                effects: &d.needs,
                returns: Some(&d.ret),
            }
            .expr(e, &mut scope, Some(&d.ret))?;
        }
        Body::Chart(plot) => {
            if plot.kind.diagram()
                && (plot.gpu || plot.performance.is_some() || plot.summary.is_some())
            {
                return Err(Diagnostic::new("E_DIAGRAM",
                    "flow, sankey and matrix require ungrouped edge rows and reference layout")
                    .hint("Pass one source, target and weight triple per edge without a GPU or performance declaration"));
            }
            plot.check_units()?;
            plot.check_sampling(&d.params)?;
            plot.check_line_layers(&d.params)?;
            plot.check_interaction_with_params(&d.params)?;
            if let Some(links) = &plot.links {
                links.check(d, plot)?;
            }
            if d.params.is_empty()
                || d.params
                    .iter()
                    .any(|p| matches!(p.ty, Type::Result(_, _) | Type::Chart(_)))
            {
                return Err(Diagnostic::new(
                    "E_CHART",
                    "expected one or more scalar chart columns",
                ));
            }
            if let Some(summary) = &plot.summary {
                if plot.gpu
                    && summary
                        .aggregates
                        .iter()
                        .any(|op| matches!(op.kind, Statistic::Quantile(_)))
                {
                    return Err(Diagnostic::new(
                        "E_SUMMARY",
                        "quantile(column, probability) uses a CPU summary",
                    )
                    .hint("Remove compute gpu from this chart"));
                }
                scope = summary.check(&scope, plot.missing)?;
            }
            if let Some(bounds) = &plot.uncertainty {
                for expression in bounds {
                    pure.expr(expression, &mut scope, Some(&Type::F64))?;
                }
            }
            for mark in &plot.marks {
                for e in &mark.coordinates {
                    pure.expr(e, &mut scope, Some(&Type::F64))?;
                }
                if let Some(guard) = &mark.when {
                    pure.expr(guard, &mut scope, Some(&Type::Bool))?;
                }
            }
        }
        Body::Law(e) => {
            law_cases(d)?;
            pure.expr(e, &mut scope, Some(&Type::Bool))?;
        }
    }
    scope.insert("result".into(), d.ret.clone());
    for e in &d.ensures {
        pure.expr(e, &mut scope, Some(&Type::Bool))?;
    }
    Ok(())
}

struct Context<'a> {
    program: &'a Program,
    effects: &'a BTreeSet<String>,
    returns: Option<&'a Type>,
}

fn mismatch(want: &Type, got: &Type) -> Diagnostic {
    Diagnostic::new("E_TYPE", format!("expected {want}, found {got}"))
        .details(serde_json::json!({"expected":want.to_string(),"actual":got.to_string()}))
}

impl Context<'_> {
    fn expr(&self, e: &Expr, env: &mut Scope, want: Option<&Type>) -> VizResult<Type> {
        use Type::{Bool, F64, I64};
        let ty = match e {
            Expr::Int(_) => I64,
            Expr::Float(bits) => {
                if !f64::from_bits(*bits).is_finite() {
                    return Err(Diagnostic::new("E_TYPE", "expected a finite f64"));
                }
                F64
            }
            Expr::Bool(_) => Bool,
            Expr::Str(_) => Type::String,
            Expr::Var(n) => env
                .get(n)
                .cloned()
                .ok_or_else(|| Diagnostic::new("E_BIND", format!("unknown variable {n}")))?,
            Expr::Let(name, value, body) => {
                if env.contains_key(name) {
                    return Err(Diagnostic::new("E_BIND", format!("cannot shadow {name}")));
                }
                let ty = self.expr(value, env, None)?;
                env.insert(name.clone(), ty);
                let res = self.expr(body, env, want)?;
                env.remove(name);
                res
            }
            Expr::If(c, a, b) => {
                self.expr(c, env, Some(&Bool))?;
                let branch = self.expr(a, env, want)?;
                self.expr(b, env, Some(&branch))?
            }
            Expr::Binary(op, a, b) => {
                let arg = self.expr(a, env, None)?;
                let output = match op.as_str() {
                    "+" | "-" | "*" | "/" | "%" => numeric(&arg)?,
                    "<" | "<=" | ">" | ">=" => {
                        numeric(&arg)?;
                        Bool
                    }
                    "==" | "!=" => Bool,
                    "&&" | "||" if arg == Bool => Bool,
                    "&&" | "||" => return Err(mismatch(&Bool, &arg)),
                    _ => return Err(Diagnostic::new("E_OPERATOR", op)),
                };
                self.expr(b, env, Some(&arg))?;
                output
            }
            Expr::Unary(op, a) => match op.as_str() {
                "!" => self.expr(a, env, Some(&Bool))?,
                "-" => numeric(&self.expr(a, env, None)?)?,
                _ => return Err(Diagnostic::new("E_OPERATOR", op)),
            },
            Expr::Call(name, args) if builtin(name).is_some() => {
                let params = builtin(name).unwrap();
                if args.len() != params.len() {
                    return Err(arity(name, params.len(), args.len()));
                }
                for (arg, t) in args.iter().zip(params) {
                    self.expr(arg, env, Some(t))?;
                }
                F64
            }
            Expr::Call(name, args) if name == "Ok" || name == "Err" => {
                let Some(Type::Result(ok, err)) = want else {
                    return Err(Diagnostic::new("E_INFER",format!("{name} requires an expected Result type")).hint("Return it directly, pass it as a typed argument, or place it on the right of =="));
                };
                let [arg] = args.as_slice() else {
                    return Err(arity(name, 1, args.len()));
                };
                self.expr(arg, env, Some(if name == "Ok" { ok } else { err }))?;
                Type::Result(ok.clone(), err.clone())
            }
            Expr::Call(n, args) => {
                let callee = &self.program[n]; // graph resolution precedes type checking
                if matches!(callee.body, Body::Chart(_)) {
                    return Err(Diagnostic::new(
                        "E_CHART",
                        "a chart consumes a dataset and cannot be called as a function",
                    ));
                }
                if matches!(callee.body, Body::Law(_)) {
                    return Err(Diagnostic::new(
                        "E_LAW_CALL",
                        format!("{n} is a law, not a function"),
                    ));
                }
                if args.len() != callee.params.len() {
                    return Err(arity(n, callee.params.len(), args.len()));
                }
                if !callee.needs.is_subset(self.effects) {
                    let missing: Vec<_> = callee.needs.difference(self.effects).cloned().collect();
                    return Err(Diagnostic::new(
                        "E_EFFECT",
                        format!("calling {n} requires {}", missing.join(", ")),
                    )
                    .hint(if self.returns.is_none() {
                        "Laws and contracts can only call pure functions"
                    } else {
                        "Declare the missing capabilities in needs or isolate the call in the host"
                    }));
                }
                for (arg, param) in args.iter().zip(&callee.params) {
                    self.expr(arg, env, Some(&param.ty))?;
                }
                callee.ret.clone()
            }
            Expr::Try(a) => {
                let Some(Type::Result(_, expected)) = self.returns else {
                    return Err(Diagnostic::new(
                        "E_TRY",
                        "? requires a function returning Result",
                    ));
                };
                let Type::Result(ok, err) = self.expr(a, env, None)? else {
                    return Err(Diagnostic::new("E_TRY", "? requires a Result operand"));
                };
                if &err != expected {
                    return Err(mismatch(expected, &err));
                }
                *ok
            }
        };
        if let Some(t) = want
            && t != &ty
        {
            return Err(mismatch(t, &ty));
        }
        Ok(ty)
    }
}
fn arity(n: &str, want: usize, got: usize) -> Diagnostic {
    Diagnostic::new(
        "E_ARITY",
        format!("{n} expects {want} arguments, found {got}"),
    )
}

fn numeric(t: &Type) -> VizResult<Type> {
    if matches!(t, Type::I64 | Type::F64) {
        Ok(t.clone())
    } else {
        Err(Diagnostic::new(
            "E_TYPE",
            format!("expected i64 or f64, found {t}"),
        ))
    }
}
