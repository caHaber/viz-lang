//! A checked quotient for a finite device normalization port. Only the
//! supported quotient forms are lowered, under the same guarded operands.
use crate::*;
use std::sync::OnceLock;

pub const LINKED_NORMALIZATION: &str = "std::links::linked_unit_fraction";
const NAME: &str = "linked_unit_fraction";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Quotient {
    #[default]
    Direct,
    Clamped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedNormalization {
    definition: String,
    quotient: Quotient,
}

struct Standard {
    definition: Def,
    id: String,
    compatible: Expr,
}

fn standard() -> VizResult<&'static Standard> {
    static STANDARD: OnceLock<VizResult<Standard>> = OnceLock::new();
    STANDARD
        .get_or_init(|| {
            let program = stdlib::linked("links", NAME)?;
            let report = verify(&program)?;
            let compatible = parse_expression("fmin(1.0, fmax(0.0, offset / span))")?;
            Ok(Standard {
                definition: program[NAME].clone(),
                id: report.facts[NAME].id.clone(),
                compatible,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

impl LinkedNormalization {
    pub fn bundled() -> VizResult<Self> {
        Ok(Self {
            definition: standard()?.id.clone(),
            quotient: Quotient::Direct,
        })
    }

    pub fn compile(program: &Program, name: &str) -> VizResult<Self> {
        let fail = || {
            Diagnostic::new(
            "E_LINK_NORMALIZATION",
            "expected the checked linked_unit_fraction signature, guards, and a direct or clamped quotient",
        ).at(name)
        };
        let candidate = program.get(name).ok_or_else(fail)?;
        let model = standard()?;
        let Body::Fn(body) = &candidate.body else {
            return Err(fail());
        };
        let mut direct = candidate.clone();
        direct.name.clone_from(&model.definition.name);
        direct.public = model.definition.public;
        direct.body = model.definition.body.clone();
        if direct != model.definition {
            return Err(fail());
        }
        let quotient = if candidate.body == model.definition.body {
            Quotient::Direct
        } else if body == &model.compatible {
            Quotient::Clamped
        } else {
            return Err(fail());
        };
        let closure = stdlib::closure(program, name)?;
        let facts = verify(&closure)?.facts;
        Ok(Self {
            definition: facts[name].id.clone(),
            quotient,
        })
    }

    pub fn definition_id(&self) -> &str {
        &self.definition
    }

    pub(super) fn wgsl(&self) -> &'static str {
        match self.quotient {
            Quotient::Direct => "offset / span",
            Quotient::Clamped => "clamp(offset / span, vec3f(0.0), vec3f(1.0))",
        }
    }

    /// Emit the matching scalar f32 expression for a checked host adapter.
    /// The caller admits the same finite, ordered offset and positive span.
    pub fn rust_f32(&self) -> &'static str {
        match self.quotient {
            Quotient::Direct => "offset / span",
            Quotient::Clamped => "(offset / span).clamp(0.0, 1.0)",
        }
    }
}
