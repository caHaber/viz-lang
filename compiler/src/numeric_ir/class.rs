//! Sealed transfer table for facts about successfully evaluated f64 slots.
//! This lattice tracks exact zero and absolute unit without tracking their sign.
use super::{Arithmetic, OrderedPair};
use crate::{Body, Diagnostic, Program, Type, VizResult, run, stdlib, verify};
use serde::Serialize;
use std::sync::OnceLock;

pub(super) const SYMBOL: &str = "numeric_class";
pub(super) const QUALIFIED: &str = "std::compiler::numeric_class";
pub(super) const CLASSES: [Operand; 3] = [Operand::General, Operand::Zero, Operand::Unit];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Operand {
    General = 0,
    Zero = 1,
    Unit = 2,
}

impl Operand {
    pub(super) fn literal(value: f64) -> Option<Self> {
        if !value.is_finite() {
            None
        } else if value == 0.0 {
            Some(Self::Zero)
        } else if value.abs() == 1.0 {
            Some(Self::Unit)
        } else {
            Some(Self::General)
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Transfer {
    Arithmetic(Arithmetic),
    Select(OrderedPair),
}

const OPERATIONS: [Transfer; 6] = [
    Transfer::Arithmetic(Arithmetic::Add),
    Transfer::Arithmetic(Arithmetic::Subtract),
    Transfer::Arithmetic(Arithmetic::Multiply),
    Transfer::Arithmetic(Arithmetic::Divide),
    Transfer::Select(OrderedPair::Minimum),
    Transfer::Select(OrderedPair::Maximum),
];

impl Transfer {
    fn index(self) -> usize {
        match self {
            Self::Arithmetic(kind) => super::guard::index(kind),
            Self::Select(OrderedPair::Minimum) => 4,
            Self::Select(OrderedPair::Maximum) => 5,
        }
    }
}

/// Independent specification used when admitting the checked table.
fn reference(op: Transfer, left: Operand, right: Operand) -> Operand {
    use Arithmetic::{Add, Divide, Multiply, Subtract};
    use Operand::{General, Unit, Zero};

    match (op, left, right) {
        (Transfer::Arithmetic(Add | Subtract), Zero, value)
        | (Transfer::Arithmetic(Add | Subtract), value, Zero) => value,
        (Transfer::Arithmetic(Multiply), Zero, _) | (Transfer::Arithmetic(Multiply), _, Zero) => {
            Zero
        }
        (Transfer::Arithmetic(Divide), Zero, General | Unit) => Zero,
        (Transfer::Arithmetic(Multiply | Divide), Unit, Unit) => Unit,
        (Transfer::Select(_), a, b) if a == b => a,
        _ => General,
    }
}

pub(super) struct Policy {
    pub(super) id: String,
    table: [[[Operand; CLASSES.len()]; CLASSES.len()]; OPERATIONS.len()],
}

impl Policy {
    fn checked(program: &Program) -> VizResult<Self> {
        let bad = || {
            Diagnostic::new("E_NUMERIC_POLICY", "invalid sealed numeric class policy").at(SYMBOL)
        };
        let def = program.get(SYMBOL).ok_or_else(bad)?;
        if program.len() != 1
            || def.name != SYMBOL
            || !def.public
            || !matches!(def.body, Body::Fn(_))
            || !def.calls().is_empty()
            || !def.needs.is_empty()
            || def.ret != Type::I64
            || def.params.len() != 3
            || def.requires.len() != 3
            || def.ensures.len() != 3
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
        let mut table = [[[Operand::General; CLASSES.len()]; CLASSES.len()]; OPERATIONS.len()];
        for op in OPERATIONS {
            let index = op.index();
            for (left, row) in CLASSES.into_iter().zip(&mut table[index]) {
                for (right, cell) in CLASSES.into_iter().zip(row) {
                    let descriptor = [index as i64, left as i64, right as i64];
                    let args = descriptor.into_iter().map(Into::into).collect();
                    let expected = reference(op, left, right);
                    let decision = run(program, SYMBOL, args)?.as_i64();
                    *cell = match decision {
                        Some(0) => Operand::General,
                        Some(1) => Operand::Zero,
                        Some(2) => Operand::Unit,
                        _ => return Err(bad()),
                    };
                    if *cell != expected {
                        return Err(bad().details(serde_json::json!({"descriptor":descriptor})));
                    }
                }
            }
        }
        Ok(Self { id, table })
    }

    pub(super) fn transfer(&self, kind: Transfer, left: Operand, right: Operand) -> Operand {
        self.table[kind.index()][left as usize][right as usize]
    }
}

pub(super) fn policy() -> VizResult<&'static Policy> {
    static CHECKED: OnceLock<VizResult<Policy>> = OnceLock::new();
    CHECKED
        .get_or_init(|| Policy::checked(&stdlib::linked("compiler", SYMBOL)?))
        .as_ref()
        .map_err(Clone::clone)
}

/// The operand class of each IR slot, serialized beside the guard decisions
/// with the identity of the policy that produced it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct OperandClasses {
    symbol: &'static str,
    definition_id: &'static str,
    slots: Vec<Option<u8>>,
}

impl OperandClasses {
    pub(super) fn from_slots(policy: &'static Policy, slots: Vec<Option<Operand>>) -> Self {
        Self {
            symbol: QUALIFIED,
            definition_id: &policy.id,
            slots: slots
                .into_iter()
                .map(|class| class.map(|value| value as u8))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = include_str!("../../std/compiler.viz");

    fn definition(source: &str) -> Program {
        stdlib::closure(&crate::parse(source).unwrap(), SYMBOL).unwrap()
    }

    #[test]
    fn admits_only_checked_closed_policy_with_compatible_table() {
        let program = definition(SOURCE);
        let sealed = policy().unwrap();
        assert_eq!(sealed.id, verify(&program).unwrap().facts[SYMBOL].id);
        for op in OPERATIONS {
            for left in CLASSES {
                for right in CLASSES {
                    assert_eq!(sealed.transfer(op, left, right), reference(op, left, right));
                }
            }
        }

        for edited in [
            SOURCE.replace("pub fn numeric_class", "fn numeric_class"),
            SOURCE.replace("pub fn numeric_class", "pub kernel numeric_class"),
            SOURCE.replace(
                "if left == 1 { right }",
                "if left == 1 { numeric_class(op, left, right) }",
            ),
        ] {
            assert_eq!(
                Policy::checked(&definition(&edited)).err().unwrap().code,
                "E_NUMERIC_POLICY"
            );
        }
        assert_eq!(
            Policy::checked(&crate::parse(SOURCE).unwrap())
                .err()
                .unwrap()
                .code,
            "E_NUMERIC_POLICY"
        );
        let unsound = SOURCE.replace(
            "if op >= 4 && left == 1 && right == 1 { 1 } else { 0 }",
            "if op >= 4 && left == 1 && right == 1 { 1 } else { 2 }",
        );
        // Even with weaker postconditions, the independent runtime oracle
        // refuses to admit an incorrect class.
        let start = unsound
            .find("    ensures 0 <= result && result <= 2")
            .unwrap();
        let body = unsound[start..].find("\n{").unwrap() + start;
        let weakened = format!(
            "{}    ensures result == result\n    ensures result == result\n    ensures result == result{}",
            &unsound[..start],
            &unsound[body..]
        );
        assert_eq!(
            Policy::checked(&definition(&weakened)).err().unwrap().code,
            "E_NUMERIC_POLICY"
        );

        let equivalent = SOURCE.replace(
            "if left == 1 { right } else { if right == 1 { left } else { 0 } }",
            "if right == 1 { left } else { if left == 1 { right } else { 0 } }",
        );
        let equivalent = Policy::checked(&definition(&equivalent)).unwrap();
        assert_eq!(sealed.table, equivalent.table);
        assert_ne!(sealed.id, equivalent.id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a local z3 executable"]
    fn solver_checks_contract_and_rejects_unsound_zero_class() {
        let proof = crate::prove::prove(&definition(SOURCE), SYMBOL).unwrap();
        assert_eq!(proof["status"], "proved");
        assert_eq!(proof["id"], policy().unwrap().id);
        let wrong = SOURCE.replace(
            "if op >= 4 && left == 1 && right == 1 { 1 } else { 0 }",
            "if op >= 4 && left == 1 && right == 1 { 1 } else { 2 }",
        );
        assert_eq!(
            crate::prove::prove(&definition(&wrong), SYMBOL)
                .unwrap_err()
                .code,
            "E_COUNTEREXAMPLE"
        );
    }
}
