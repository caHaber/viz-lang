//! Typed numeric operations shared by the evaluator and lowerings.
use crate::*;

/// A finite ordered selection. The reference result preserves the first
/// argument on ties, including opposite signed zeroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderedPair {
    Minimum,
    Maximum,
}

impl OrderedPair {
    pub(crate) fn builtin(name: &str) -> Option<Self> {
        match name {
            "fmin" => Some(Self::Minimum),
            "fmax" => Some(Self::Maximum),
            _ => None,
        }
    }

    /// Specialize only the exact checked body. Reversed arguments, arithmetic,
    /// nested calls or new contracts must take the general evaluation path.
    pub(crate) fn checked_body(d: &Def) -> Option<Self> {
        let [a, b] = d.params.as_slice() else {
            return None;
        };
        if d.ret != Type::F64
            || a.ty != Type::F64
            || b.ty != Type::F64
            || !d.needs.is_empty()
            || !d.requires.is_empty()
            || !d.ensures.is_empty()
        {
            return None;
        }
        let (Body::Kernel(Expr::Call(n, xs)) | Body::Fn(Expr::Call(n, xs))) = &d.body else {
            return None;
        };
        match xs.as_slice() {
            [Expr::Var(x), Expr::Var(y)] if x == &a.name && y == &b.name => Self::builtin(n),
            _ => None,
        }
    }

    pub(crate) fn select(self, a: f64, b: f64) -> f64 {
        let left = match self {
            Self::Minimum => a <= b,
            Self::Maximum => a >= b,
        };
        if left { a } else { b }
    }

    pub(crate) fn comparison(self) -> &'static str {
        match self {
            Self::Minimum => "<=",
            Self::Maximum => ">=",
        }
    }

    // The bounded resident f32 profile explicitly permits either zero sign.
    pub(crate) fn resident_op(self) -> &'static str {
        match self {
            Self::Minimum => "min",
            Self::Maximum => "max",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_specialize_the_checked_ordered_form() {
        let (symbol, (p, _)) = stdlib::extremum_definition(Statistic::Min).unwrap();
        let d = &p[symbol];
        let mut edited = d.clone();
        let Body::Kernel(Expr::Call(name, _)) = &mut edited.body else {
            panic!()
        };
        *name = "fmax".into();
        assert_eq!(
            OrderedPair::checked_body(&edited),
            Some(OrderedPair::Maximum)
        );
        let Body::Kernel(Expr::Call(_, params)) = &mut edited.body else {
            panic!()
        };
        params.reverse();
        assert_eq!(OrderedPair::checked_body(&edited), None);
        let mut guarded = d.clone();
        guarded.requires.push(Expr::Bool(false));
        assert_eq!(OrderedPair::checked_body(&guarded), None);
        for pair in [OrderedPair::Minimum, OrderedPair::Maximum] {
            for sign in [-0.0_f64, 0.0_f64] {
                assert_eq!(pair.select(sign, -sign).to_bits(), sign.to_bits());
            }
        }
    }
}
