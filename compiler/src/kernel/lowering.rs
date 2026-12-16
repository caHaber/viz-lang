//! Bootstrap a sealed compiler decision into one immutable process-local table.
use crate::{
    Body, Diagnostic, Program, Type, VizResult,
    eval::{PolicyInterpreter, PolicyValue},
    stdlib, verify,
};
use std::sync::OnceLock;

pub(crate) const SYMBOL: &str = "gpu_lowering";
const BODY_CLASSES: usize = 3;
const FLAG_SETS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Route {
    Unsupported,
    Interaction,
    ReferencePrecision,
    IntegerMap,
    FloatMap,
    IntegerProject,
    FloatProject,
    FloatReduce,
}

impl Route {
    fn decode(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Unsupported,
            1 => Self::Interaction,
            2 => Self::ReferencePrecision,
            3 => Self::IntegerMap,
            4 => Self::FloatMap,
            5 => Self::IntegerProject,
            6 => Self::FloatProject,
            7 => Self::FloatReduce,
            _ => return None,
        })
    }
}

pub(super) struct Policy {
    pub(super) id: String,
    routes: [[Route; FLAG_SETS]; BODY_CLASSES],
}

impl Policy {
    fn checked(program: &Program) -> VizResult<Self> {
        let bad =
            || Diagnostic::new("E_GPU_POLICY", "invalid sealed GPU lowering policy").at(SYMBOL);
        let def = program.get(SYMBOL).ok_or_else(bad)?;
        // Verification of this stratum cannot re-enter GPU lowering. Admit
        // only the pure function itself, before invoking the general checker.
        if program.len() != 1
            || !matches!(def.body, Body::Fn(_))
            || !def.calls().is_empty()
            || !def.needs.is_empty()
            || def.ret != Type::I64
            || def.params.len() != 5
            || def
                .params
                .iter()
                .zip([Type::I64, Type::Bool, Type::Bool, Type::Bool, Type::Bool])
                .any(|(param, expected)| param.ty != expected || param.range.is_some())
        {
            return Err(bad());
        }
        let mut report = verify(program)?;
        let id = report.facts.remove(SYMBOL).ok_or_else(bad)?.id;
        let mut evaluator = PolicyInterpreter::new(program, def)?;
        let mut routes = [[Route::Unsupported; FLAG_SETS]; BODY_CLASSES];
        for (body, row) in routes.iter_mut().enumerate() {
            for (flags, route) in row.iter_mut().enumerate() {
                let args = [
                    PolicyValue::Int(body as i64),
                    PolicyValue::Bool(flags & 1 != 0),
                    PolicyValue::Bool(flags & 2 != 0),
                    PolicyValue::Bool(flags & 4 != 0),
                    PolicyValue::Bool(flags & 8 != 0),
                ];
                let PolicyValue::Int(code) = evaluator.run(&args)? else {
                    return Err(bad());
                };
                *route = Route::decode(code).ok_or_else(bad)?;
            }
        }
        Ok(Self { id, routes })
    }

    pub(super) fn classify(&self, body: &Body, all_i64: bool) -> Route {
        let (body, flags) = match body {
            Body::Kernel(_) => (1, 0),
            Body::Chart(plot) => (
                2,
                usize::from(plot.interaction.is_some())
                    | usize::from(plot.summary.is_some()) << 1
                    | usize::from(plot.gpu) << 2,
            ),
            _ => (0, 0),
        };
        self.routes[body][flags | usize::from(all_i64) << 3]
    }
}

pub(super) fn policy() -> VizResult<&'static Policy> {
    static CHECKED: OnceLock<VizResult<Policy>> = OnceLock::new();
    CHECKED
        .get_or_init(|| Policy::checked(&stdlib::linked("compiler", SYMBOL)?))
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Independent bootstrap specification for the complete descriptor domain.
    fn reference(body: usize, interactive: bool, summary: bool, gpu: bool, integer: bool) -> Route {
        use Route::*;
        match body {
            1 if integer => IntegerMap,
            1 => FloatMap,
            2 if interactive => Interaction,
            2 if summary && gpu => FloatReduce,
            2 if integer => IntegerProject,
            2 if gpu => FloatProject,
            2 => ReferencePrecision,
            _ => Unsupported,
        }
    }

    #[test]
    fn checked_table_agrees_with_bootstrap_for_every_descriptor() {
        let checked = policy().unwrap();
        for (body, row) in checked.routes.iter().enumerate() {
            for (flags, &route) in row.iter().enumerate() {
                assert_eq!(
                    route,
                    reference(
                        body,
                        flags % 2 == 1,
                        flags / 2 % 2 == 1,
                        flags / 4 % 2 == 1,
                        flags / 8 % 2 == 1,
                    ),
                    "descriptor body={body}, flags={flags:04b}"
                );
            }
        }
    }

    #[test]
    fn verifier_stratum_rejects_nonfunctions_and_external_definitions() {
        let source = include_str!("../../std/compiler.viz");
        let closure =
            |source: &str| stdlib::closure(&crate::parse(source).unwrap(), SYMBOL).unwrap();
        let function = closure(source);
        let kernel = closure(&source.replace("pub fn", "kernel"));
        assert_eq!(Policy::checked(&kernel).err().unwrap().code, "E_GPU_POLICY");
        let extra = crate::parse(&format!("{source}\nfn unrelated() -> i64 {{ 2 }}")).unwrap();
        assert_eq!(Policy::checked(&extra).err().unwrap().code, "E_GPU_POLICY");
        let malformed = closure(&source.replace("} else { 0 }", "} else { 8 }"));
        assert!(Policy::checked(&malformed).is_err());

        // Stable route outputs do not hide an implementation identity change.
        let edited = closure(&source.replace("else { 4 }", "else { 2 + 2 }"));
        let (before, after) = (
            Policy::checked(&function).unwrap(),
            Policy::checked(&edited).unwrap(),
        );
        assert_eq!(before.routes, after.routes);
        assert_ne!(before.id, after.id);
    }
}
