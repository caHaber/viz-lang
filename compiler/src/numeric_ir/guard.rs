//! Bootstrap the checked finite-result guard policy. The table controls only
//! guard retention. Operand evaluation order, division-by-zero checks, and
//! IEEE-754 arithmetic (including signed zero) are unchanged.
use super::{Arithmetic, MAX_STEPS, NumericCode, NumericOp, NumericStep};
use crate::{Body, Diagnostic, Program, Type, VizResult, run, stdlib, verify};
use serde::Serialize;
use std::sync::OnceLock;

pub(crate) const SYMBOL: &str = "numeric_guard";
const OPERATIONS: [Arithmetic; 4] = [
    Arithmetic::Add,
    Arithmetic::Subtract,
    Arithmetic::Multiply,
    Arithmetic::Divide,
];
const CLASSES: [Operand; 3] = [Operand::General, Operand::Zero, Operand::Unit];

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Operand {
    General = 0,
    Zero = 1,
    Unit = 2,
}

impl Operand {
    fn classify(literal: Option<f64>) -> Option<Self> {
        Some(match literal {
            Some(value) if !value.is_finite() => return None,
            Some(value) if value == 0.0 => Self::Zero,
            Some(value) if value.abs() == 1.0 => Self::Unit,
            _ => Self::General,
        })
    }
}

/// Independent bootstrap oracle for the finite descriptor domain. Use it
/// only to admit the standard decision into the immutable table.
fn retain(kind: Arithmetic, left: Operand, right: Operand) -> bool {
    let omittable = match kind {
        Arithmetic::Add | Arithmetic::Subtract => left == Operand::Zero || right == Operand::Zero,
        Arithmetic::Multiply => left != Operand::General || right != Operand::General,
        Arithmetic::Divide => right == Operand::Unit,
    };
    !omittable
}

fn index(kind: Arithmetic) -> usize {
    match kind {
        Arithmetic::Add => 0,
        Arithmetic::Subtract => 1,
        Arithmetic::Multiply => 2,
        Arithmetic::Divide => 3,
    }
}

pub(crate) struct Policy {
    pub(crate) id: String,
    guards: [[[bool; CLASSES.len()]; CLASSES.len()]; OPERATIONS.len()],
}

impl Policy {
    fn checked(program: &Program) -> VizResult<Self> {
        let bad = || {
            Diagnostic::new("E_NUMERIC_POLICY", "invalid sealed numeric guard policy").at(SYMBOL)
        };
        let def = program.get(SYMBOL).ok_or_else(bad)?;
        // This stratum uses the checked interpreter, never numeric lowering.
        if program.len() != 1
            || def.name != SYMBOL
            || !def.public
            || !matches!(def.body, Body::Fn(_))
            || !def.calls().is_empty()
            || !def.needs.is_empty()
            || def.ret != Type::Bool
            || def.params.len() != 3
            || def.requires.len() != 3
            || def.ensures.len() != 1
            || def
                .params
                .iter()
                .zip(["op", "left", "right"])
                .any(|(param, name)| {
                    param.name != name || param.ty != Type::I64 || param.range.is_some()
                })
        {
            return Err(bad());
        }
        let id = verify(program)?.facts.remove(SYMBOL).ok_or_else(bad)?.id;
        let mut guards = [[[true; CLASSES.len()]; CLASSES.len()]; OPERATIONS.len()];
        for kind in OPERATIONS {
            let op = index(kind);
            for (left, row) in CLASSES.into_iter().zip(&mut guards[op]) {
                for (right, guard) in CLASSES.into_iter().zip(row) {
                    let args = vec![
                        (op as i64).into(),
                        (left as i64).into(),
                        (right as i64).into(),
                    ];
                    let decision = run(program, SYMBOL, args)?.as_bool().ok_or_else(bad)?;
                    if decision != retain(kind, left, right) {
                        return Err(bad().details(serde_json::json!({
                            "op":op, "left":left as usize, "right":right as usize,
                        })));
                    }
                    *guard = decision;
                }
            }
        }
        Ok(Self { id, guards })
    }

    /// Pass Some only for a direct or directly negated literal. Unknown
    /// finite operands use the general class. Invalid literals fail closed.
    pub(crate) fn check(&self, kind: Arithmetic, left: Option<f64>, right: Option<f64>) -> bool {
        let (Some(left), Some(right)) = (Operand::classify(left), Operand::classify(right)) else {
            return true;
        };
        self.guards[index(kind)][left as usize][right as usize]
    }
}

pub(crate) fn policy() -> VizResult<&'static Policy> {
    static CHECKED: OnceLock<VizResult<Policy>> = OnceLock::new();
    CHECKED
        .get_or_init(|| Policy::checked(&stdlib::linked("compiler", SYMBOL)?))
        .as_ref()
        .map_err(Clone::clone)
}

#[derive(Debug, Serialize)]
struct Decision {
    slot: usize,
    op: usize,
    left: u8,
    right: u8,
    required: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct FiniteGuards {
    symbol: &'static str,
    definition_id: &'static str,
    operations: Vec<Decision>,
    #[serde(skip)]
    required: [u64; MAX_STEPS.div_ceil(64)],
}

impl FiniteGuards {
    pub(crate) fn needs_guard(&self, slot: usize) -> bool {
        self.required
            .get(slot / 64)
            .is_some_and(|word| word & (1 << (slot % 64)) != 0)
    }
}

impl NumericCode {
    // A literal or its immediate negation is the only statically known
    // value. Never infer the result of a nested expression, or elide it.
    fn literal(predecessors: &[NumericStep], slot: usize) -> VizResult<Option<f64>> {
        let invalid = || {
            Diagnostic::new(
                "E_NUMERIC_POLICY",
                "numeric operand must name an earlier step",
            )
        };
        Ok(match predecessors.get(slot).ok_or_else(invalid)?.op {
            NumericOp::Literal { value } => Some(value),
            NumericOp::Negate { input } => {
                match predecessors[..slot].get(input).ok_or_else(invalid)?.op {
                    NumericOp::Literal { value } => Some(-value),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    pub(crate) fn finite_guards(&self) -> VizResult<Option<FiniteGuards>> {
        if self.steps.len() > MAX_STEPS {
            return Err(Diagnostic::new(
                "E_NUMERIC_POLICY",
                "numeric guard budget exceeded",
            ));
        }
        let mut guards = None;
        for (slot, step) in self.steps.iter().enumerate() {
            let NumericOp::Binary { kind, left, right } = step.op else {
                continue;
            };
            let policy = policy()?;
            let plan = guards.get_or_insert_with(|| FiniteGuards {
                symbol: "std::compiler::numeric_guard",
                definition_id: &policy.id,
                operations: Vec::new(),
                required: [0; MAX_STEPS.div_ceil(64)],
            });
            let predecessors = &self.steps[..slot];
            let (a, b) = (
                Self::literal(predecessors, left)?,
                Self::literal(predecessors, right)?,
            );
            let required = policy.check(kind, a, b);
            if required {
                plan.required[slot / 64] |= 1 << (slot % 64);
            }
            plan.operations.push(Decision {
                slot,
                op: index(kind),
                left: Operand::classify(a).unwrap_or(Operand::General) as u8,
                right: Operand::classify(b).unwrap_or(Operand::General) as u8,
                required,
            });
        }
        Ok(guards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = include_str!("../../std/compiler.viz");

    fn policy_program(source: &str) -> Program {
        stdlib::closure(&crate::parse(source).unwrap(), SYMBOL).unwrap()
    }

    #[test]
    fn complete_descriptor_runtime_domain_matches_admitted_table() {
        let program = stdlib::linked("compiler", SYMBOL).unwrap();
        assert_eq!(program.len(), 1);
        let checked = policy().unwrap();
        assert_eq!(checked.id, verify(&program).unwrap().facts[SYMBOL].id);
        for kind in OPERATIONS {
            for left in CLASSES {
                for right in CLASSES {
                    assert_eq!(
                        checked.guards[index(kind)][left as usize][right as usize],
                        retain(kind, left, right)
                    );
                }
            }
        }
        for (axis, max) in [(0, 3), (1, 2), (2, 2)] {
            for invalid in [i64::MIN, -1, max + 1, i64::MAX] {
                let mut descriptor = [0i64; 3];
                descriptor[axis] = invalid;
                let args = descriptor.into_iter().map(Into::into).collect();
                assert_eq!(run(&program, SYMBOL, args).unwrap_err().code, "E_REQUIRES");
            }
        }
    }

    #[test]
    fn exact_literal_classes_keep_unproved_guards() {
        let checked = policy().unwrap();
        for zero in [0.0, -0.0] {
            for kind in [Arithmetic::Add, Arithmetic::Subtract, Arithmetic::Multiply] {
                assert!(!checked.check(kind, None, Some(zero)));
                assert!(!checked.check(kind, Some(zero), None));
            }
            assert!(checked.check(Arithmetic::Divide, None, Some(zero)));
            assert!(checked.check(Arithmetic::Divide, Some(zero), None));
        }
        for unit in [1.0, -1.0] {
            assert!(checked.check(Arithmetic::Add, None, Some(unit)));
            assert!(checked.check(Arithmetic::Subtract, Some(unit), None));
            assert!(!checked.check(Arithmetic::Multiply, None, Some(unit)));
            assert!(!checked.check(Arithmetic::Divide, None, Some(unit)));
            assert!(checked.check(Arithmetic::Divide, Some(unit), None));
        }
        for general in [f64::from_bits(1), 1.0 - f64::EPSILON, f64::MAX] {
            for kind in OPERATIONS {
                assert!(checked.check(kind, Some(general), None));
                assert!(checked.check(kind, None, Some(general)));
            }
        }
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for kind in OPERATIONS {
                assert!(checked.check(kind, Some(invalid), Some(1.0)));
                assert!(checked.check(kind, Some(0.0), Some(invalid)));
            }
        }
    }

    #[test]
    fn invalid_operand_cannot_be_treated_as_general_finite() {
        let program = crate::parse("fn f(x:f64)->f64 { x * -0.0 }").unwrap();
        let mut code = NumericCode::lower(&program["f"]).unwrap();
        let result = code.result;
        let NumericOp::Binary { kind, right, .. } = code.steps[result].op else {
            unreachable!()
        };
        code.steps[result].op = NumericOp::Binary {
            kind,
            left: result,
            right,
        };
        assert_eq!(code.finite_guards().unwrap_err().code, "E_NUMERIC_POLICY");
        code.steps[result].op = NumericOp::Binary {
            kind,
            left: 0,
            right,
        };
        code.steps[right].op = NumericOp::Negate { input: usize::MAX };
        assert_eq!(code.finite_guards().unwrap_err().code, "E_NUMERIC_POLICY");
    }

    #[test]
    fn bootstrap_refuses_unsealed_or_unsound_mutations() {
        let function = policy_program(SOURCE);
        let kernel =
            policy_program(&SOURCE.replace("pub fn numeric_guard", "pub kernel numeric_guard"));
        assert_eq!(
            Policy::checked(&kernel).err().unwrap().code,
            "E_NUMERIC_POLICY"
        );
        let extra = crate::parse(SOURCE).unwrap();
        assert_eq!(
            Policy::checked(&extra).err().unwrap().code,
            "E_NUMERIC_POLICY"
        );
        let cyclic = policy_program(&SOURCE.replace(
            "else { right != 2 }",
            "else { numeric_guard(op, left, right) }",
        ));
        assert_eq!(
            Policy::checked(&cyclic).err().unwrap().code,
            "E_NUMERIC_POLICY"
        );

        let unsafe_division = SOURCE.replace("else { right != 2 }", "else { false }");
        let contract = unsafe_division
            .find("    ensures result == (")
            .expect("standard descriptor contract");
        let body = unsafe_division[contract..].find("\n{").unwrap() + contract;
        let weakened = format!(
            "{}    ensures result == result{}",
            &unsafe_division[..contract],
            &unsafe_division[body..]
        );
        assert_eq!(
            Policy::checked(&policy_program(&weakened))
                .err()
                .unwrap()
                .code,
            "E_NUMERIC_POLICY"
        );
        let equivalent = policy_program(&SOURCE.replace(
            "else { right != 2 }",
            "else { if right == 2 { false } else { true } }",
        ));
        let (before, after) = (
            Policy::checked(&function).unwrap(),
            Policy::checked(&equivalent).unwrap(),
        );
        assert_eq!(before.guards, after.guards);
        assert_ne!(before.id, after.id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a local z3 executable"]
    fn solver_checks_the_finite_descriptor_contract() {
        let proof = crate::prove::prove(&policy_program(SOURCE), SYMBOL).unwrap();
        assert_eq!(proof["status"], "proved");
        assert_eq!(proof["id"], policy().unwrap().id);
        let unsafe_division = SOURCE.replace("else { right != 2 }", "else { false }");
        assert_eq!(
            crate::prove::prove(&policy_program(&unsafe_division), SYMBOL)
                .unwrap_err()
                .code,
            "E_COUNTEREXAMPLE"
        );
    }
}
