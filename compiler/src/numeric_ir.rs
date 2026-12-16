//! The first common scalar IR. Verification precedes lowering. No serialized
//! instruction stream, caller-supplied fact or hand-built graph is executable.
use crate::*;

mod class;
mod guard;
mod inspect;
use guard::FiniteGuards;

/// Semantic identity of the sealed finite-result policy, independent
/// of the caller's source, target machine and binder names.
pub fn numeric_guard_policy_id() -> VizResult<&'static str> {
    Ok(&guard::policy()?.id)
}

/// Semantic identity of the sealed forward transfer policy.
pub fn numeric_class_policy_id() -> VizResult<&'static str> {
    Ok(&class::policy()?.id)
}

/// Compatibility query for the guard policy alone. Artifact keys should
/// use numeric_policy_dependencies to also bind the operand transfer policy.
pub fn numeric_guard_dependency(closure: &Program) -> VizResult<Option<&'static str>> {
    numeric_guard_dependency_of(closure.values())
}

pub(crate) fn numeric_guard_dependency_of<'a>(
    definitions: impl IntoIterator<Item = &'a Def>,
) -> VizResult<Option<&'static str>> {
    uses_numeric_policies(definitions)
        .then(numeric_guard_policy_id)
        .transpose()
}

/// Both sealed policies used when any member of the named transitive closure
/// has a bounded numeric lowering with arithmetic. Identity-only and other
/// scalar profiles keep their existing artifact dependency set.
pub fn numeric_policy_dependencies(
    closure: &Program,
) -> VizResult<BTreeMap<&'static str, &'static str>> {
    numeric_policy_dependencies_of(closure.values())
}

pub(crate) fn numeric_policy_dependencies_of<'a>(
    definitions: impl IntoIterator<Item = &'a Def>,
) -> VizResult<BTreeMap<&'static str, &'static str>> {
    if !uses_numeric_policies(definitions) {
        return Ok(BTreeMap::new());
    }
    Ok(BTreeMap::from([
        (class::QUALIFIED, numeric_class_policy_id()?),
        (guard::QUALIFIED, numeric_guard_policy_id()?),
    ]))
}

fn uses_numeric_policies<'a>(definitions: impl IntoIterator<Item = &'a Def>) -> bool {
    definitions
        .into_iter()
        .any(|def| NumericCode::lower(def).is_some_and(|code| code.uses_numeric_policies()))
}

pub use inspect::{NumericPlan, NumericTrace, NumericValue, numeric_plan};

const MAX_STEPS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Arithmetic {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "+" => Self::Add,
            "-" => Self::Subtract,
            "*" => Self::Multiply,
            "/" => Self::Divide,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

impl Comparison {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Equal => "==",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessEqual => "<=",
            Self::Greater => ">",
            Self::GreaterEqual => ">=",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            "<=" => Self::LessEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterEqual,
            _ => return None,
        })
    }

    fn test(self, a: f64, b: f64) -> bool {
        match self {
            Self::Equal => a == b,
            Self::NotEqual => a != b,
            Self::Less => a < b,
            Self::LessEqual => a <= b,
            Self::Greater => a > b,
            Self::GreaterEqual => a >= b,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NumericPhase {
    Requires(usize),
    Body,
    Ensures(usize),
}

impl NumericPhase {
    fn clause(self) -> Option<(&'static str, &'static str, usize)> {
        Some(match self {
            Self::Requires(i) => ("requires", "E_REQUIRES", i),
            Self::Body => return None,
            Self::Ensures(i) => ("ensures", "E_ENSURES", i),
        })
    }
}

/// Scalar instructions have a finite f64 result except Guard, which has
/// a bool predicate and either continues or exits with a contract failure.
/// Operands refer to earlier slots, in left-to-right postorder.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NumericOp {
    Argument {
        index: usize,
    },
    Literal {
        value: f64,
    },
    Result {
        slot: usize,
    },
    Negate {
        input: usize,
    },
    Binary {
        kind: Arithmetic,
        left: usize,
        right: usize,
    },
    Select {
        kind: OrderedPair,
        left: usize,
        right: usize,
    },
    Guard {
        test: Comparison,
        left: usize,
        right: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct NumericStep {
    pub phase: NumericPhase,
    pub depth: usize,
    #[serde(flatten)]
    pub op: NumericOp,
}

/// Only the lowering below constructs a sequence. Backends share the
/// left-to-right order, operand indices, guards and result slot.
#[derive(Debug, Serialize)]
pub(crate) struct NumericCode {
    pub(crate) steps: Vec<NumericStep>,
    pub(crate) result: usize,
}

impl NumericCode {
    pub(crate) fn lower(d: &Def) -> Option<Self> {
        let (Body::Kernel(body) | Body::Fn(body)) = &d.body else {
            return None;
        };
        if !d.needs.is_empty()
            || d.ret != Type::F64
            || !(1..=16).contains(&d.params.len())
            || d.params
                .iter()
                .any(|p| p.ty != Type::F64 || p.range.is_some())
        {
            return None;
        }
        let mut code = Self {
            steps: Vec::new(),
            result: 0,
        };
        for (index, expr) in d.requires.iter().enumerate() {
            code.walk(d, expr, NumericPhase::Requires(index), 0)?;
        }
        code.result = code.walk(d, body, NumericPhase::Body, 0)?;
        for (index, expr) in d.ensures.iter().enumerate() {
            code.walk(d, expr, NumericPhase::Ensures(index), 0)?;
        }
        Some(code)
    }

    fn walk(&mut self, d: &Def, expr: &Expr, phase: NumericPhase, depth: usize) -> Option<usize> {
        if self.steps.len() >= MAX_STEPS || depth >= 96 {
            return None;
        }
        let mut sub = |e: &Expr| self.walk(d, e, phase, depth + 1);
        let op = if depth == 0 && phase != NumericPhase::Body {
            let Expr::Binary(test, a, b) = expr else {
                return None;
            };
            NumericOp::Guard {
                test: Comparison::parse(test)?,
                left: sub(a)?,
                right: sub(b)?,
            }
        } else {
            match expr {
                Expr::Var(n) if n == "result" && matches!(phase, NumericPhase::Ensures(_)) => {
                    NumericOp::Result { slot: self.result }
                }
                Expr::Var(n) => NumericOp::Argument {
                    index: d.params.iter().position(|p| p.name == *n)?,
                },
                Expr::Float(bits) if f64::from_bits(*bits).is_finite() => NumericOp::Literal {
                    value: f64::from_bits(*bits),
                },
                Expr::Unary(n, x) if n == "-" => NumericOp::Negate { input: sub(x)? },
                Expr::Binary(n, a, b) => NumericOp::Binary {
                    kind: Arithmetic::parse(n)?,
                    left: sub(a)?,
                    right: sub(b)?,
                },
                Expr::Call(n, args) => {
                    let [a, b] = args.as_slice() else { return None };
                    NumericOp::Select {
                        kind: OrderedPair::builtin(n)?,
                        left: sub(a)?,
                        right: sub(b)?,
                    }
                }
                _ => return None,
            }
        };
        let slot = self.steps.len();
        if slot == MAX_STEPS {
            return None;
        }
        self.steps.push(NumericStep { op, phase, depth });
        Some(slot)
    }
}
