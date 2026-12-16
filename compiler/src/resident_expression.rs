//! Lower a pure scalar expression for fused device work without a host
//! retry. Each caller supplies the proven input bounds for its own ABI.
//! Intermediate bounds include slack for f32 rounding.
use crate::*;

pub(crate) fn lower(
    p: &Program,
    name: &str,
    args: &[&str],
    ret: Type,
    input_bound: impl Fn(&str) -> f64,
    diagnostic: &str,
) -> VizResult<String> {
    lower_with_arithmetic_limit(p, name, args, ret, input_bound, 1e18, diagnostic)
}

/// Flow admits velocity through 2^60. Keep its conservative expression
/// ceiling independent of the limits on the existing fused helpers.
pub(crate) fn lower_with_arithmetic_limit(
    p: &Program,
    name: &str,
    args: &[&str],
    ret: Type,
    input_bound: impl Fn(&str) -> f64,
    arithmetic_limit: f64,
    diagnostic: &str,
) -> VizResult<String> {
    let fail = |msg: &str| Diagnostic::new(diagnostic, msg).at(name);
    let d = p.get(name).ok_or_else(|| fail("unknown resident helper"))?;
    let (Body::Kernel(body) | Body::Fn(body)) = &d.body else {
        return Err(fail("resident helpers must be pure functions or kernels"));
    };
    if d.params.len() != args.len()
        || d.params.iter().any(|a| a.ty != Type::F64)
        || d.ret != ret
        || !d.needs.is_empty()
        || !d.requires.is_empty()
        || !d.ensures.is_empty()
    {
        return Err(fail(&format!(
            "expected a contract-free resident helper with {} f64 arguments returning {ret}",
            args.len()
        )));
    }
    fn emit(
        e: &Expr,
        d: &Def,
        args: &[&str],
        input_bound: &impl Fn(&str) -> f64,
        arithmetic_limit: f64,
    ) -> Option<(String, f64)> {
        let sub = |x| emit(x, d, args, input_bound, arithmetic_limit);
        let (source, bound) = match e {
            Expr::Var(n) => {
                let arg = args[d.params.iter().position(|param| param.name == *n)?];
                (arg.to_string(), input_bound(arg))
            }
            Expr::Float(bits) => {
                let value = f64::from_bits(*bits);
                let x = value as f32;
                if value != 0.0 && !x.is_normal() {
                    return None;
                }
                (
                    format!("bitcast<f32>(0x{:08x}u)", x.to_bits()),
                    f64::from(x.abs()),
                )
            }
            Expr::Bool(b) => (b.to_string(), 1.0),
            Expr::Unary(op, x) if matches!(op.as_str(), "-" | "!") => {
                let (a, bound) = sub(x)?;
                (format!("({op}{a})"), bound)
            }
            Expr::Binary(op, x, y) => {
                let (a, left) = sub(x)?;
                let (b, right) = sub(y)?;
                let bound = match op.as_str() {
                    "+" | "-" => 2.0 * (left + right),
                    "*" => 2.0 * left * right,
                    "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||" => 1.0,
                    _ => return None,
                };
                (format!("({a} {op} {b})"), bound)
            }
            Expr::Call(n, xs) => match (n.as_str(), xs.as_slice()) {
                ("floor" | "ceil", [x]) => {
                    let (a, bound) = sub(x)?;
                    (format!("{n}({a})"), bound.ceil())
                }
                (name, [x, y]) if let Some(op) = OrderedPair::builtin(name) => {
                    let (a, left) = sub(x)?;
                    let (b, right) = sub(y)?;
                    (format!("{}({a}, {b})", op.resident_op()), left.max(right))
                }
                _ => return None,
            },
            _ => return None,
        };
        // The volume shader compares uniformly scaled samples up to
        // 2^32 × 10^18. Only scalar loads may exceed the arithmetic cap.
        let limit = if matches!(e, Expr::Var(_)) {
            1e30
        } else {
            arithmetic_limit
        };
        (bound <= limit && source.len() <= 8192).then_some((source, bound))
    }
    // A conjunction of ordered comparisons on scalar parameters is pure
    // and total. Group the comparisons by operator into at most four lanes
    // per instruction, avoiding a divergent branch for each brush edge.
    // Edited expressions outside this pattern use scalar lowering below.
    fn comparisons<'a>(
        e: &'a Expr,
        d: &Def,
        args: &[&'a str],
        groups: &mut BTreeMap<&'a str, Vec<(&'a str, &'a str)>>,
    ) -> Option<()> {
        let Expr::Binary(op, x, y) = e else {
            return None;
        };
        if op == "&&" {
            comparisons(x, d, args, groups)?;
            return comparisons(y, d, args, groups);
        }
        if !matches!(op.as_str(), ">" | ">=" | "<" | "<=") {
            return None;
        }
        let param = |expr: &Expr| {
            let Expr::Var(name) = expr else { return None };
            Some(args[d.params.iter().position(|param| &param.name == name)?])
        };
        groups.entry(op).or_default().push((param(x)?, param(y)?));
        Some(())
    }
    if ret == Type::Bool {
        let mut groups = BTreeMap::new();
        if comparisons(body, d, args, &mut groups).is_some() {
            let mut clauses = Vec::new();
            for (op, pairs) in groups {
                for chunk in pairs.chunks(4) {
                    let n = chunk.len();
                    let (left, right): (Vec<_>, Vec<_>) = chunk.iter().copied().unzip();
                    let (a, b) = (left.join(", "), right.join(", "));
                    clauses.push(if n == 1 {
                        format!("({a} {op} {b})")
                    } else {
                        format!("all(vec{n}f({a}) {op} vec{n}f({b}))")
                    });
                }
            }
            let code = clauses.join(" & ");
            if code.len() <= 8192 {
                return Ok(code);
            }
        }
    }
    emit(body, d, args, &input_bound, arithmetic_limit).map(|(source,_)|source).ok_or_else(|| fail(
        "unsupported or unbounded resident expression: use comparisons, boolean operators, +, -, *, floor, ceil, fmin or fmax"
    ))
}
