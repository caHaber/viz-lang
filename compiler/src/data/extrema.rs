//! Grouping and traversal belong to the host. The ordered pair operation
//! comes from the checked library. Compute both endpoints in one pass
//! when the chart requests the two extrema of the same column.
use crate::*;

type Combine = fn(f64, f64) -> f64;

/// Trusted generated pair implementations, pinned to their checked closures.
pub struct CompiledExtrema<'a> {
    pub minimum: (&'a str, Combine),
    pub maximum: (&'a str, Combine),
}

#[derive(Clone, Copy)]
enum Step {
    Generated(Combine),
    Checked(OrderedPair),
    Interpreted(&'static Program, &'static str),
}

impl Step {
    fn bind(kind: Statistic, compiled: Option<&CompiledExtrema<'_>>) -> VizResult<Self> {
        let (symbol, (program, fact)) = stdlib::extremum_definition(kind)?;
        let Some(compiled) = compiled else {
            return Ok(match OrderedPair::checked_body(&program[symbol]) {
                Some(op) => Self::Checked(op),
                None => Self::Interpreted(program, symbol),
            });
        };
        let (id, combine) = if kind == Statistic::Min {
            compiled.minimum
        } else {
            compiled.maximum
        };
        if id != fact.id {
            return Err(Diagnostic::new(
                "E_SUMMARY",
                format!("compiled {symbol} does not match the checked library definition"),
            ));
        }
        Ok(Self::Generated(combine))
    }

    fn combine(self, a: f64, b: f64) -> VizResult<f64> {
        let result = match self {
            Self::Generated(f) => f(a, b),
            Self::Checked(op) => op.select(a, b),
            Self::Interpreted(p, symbol) => run(p, symbol, vec![a.into(), b.into()])?
                .as_f64()
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", "expected a numeric extremum"))?,
        };
        if !result.is_finite() {
            return Err(Diagnostic::new("E_SUMMARY", "non-finite aggregate"));
        }
        Ok(result)
    }
}

#[derive(Default)]
pub(super) struct Fold {
    low: Option<Step>,
    high: Option<Step>,
    result: Option<(f64, f64)>,
}

pub(super) fn bind<'a>(
    summary: &'a Summary,
    compiled: Option<&CompiledExtrema<'_>>,
) -> VizResult<BTreeMap<&'a str, Fold>> {
    let mut columns = BTreeMap::<&str, Fold>::new();
    for op in &summary.aggregates {
        if matches!(op.kind, Statistic::Min | Statistic::Max) {
            let name = op
                .column
                .as_deref()
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", "expected an extremum column"))?;
            let fold = columns.entry(name).or_default();
            let step = Step::bind(op.kind, compiled)?;
            if op.kind == Statistic::Min {
                fold.low = Some(step)
            } else {
                fold.high = Some(step)
            }
        }
    }
    Ok(columns)
}

impl Fold {
    pub(super) fn reset(&mut self) {
        self.result = None;
    }

    pub(super) fn value(
        &mut self,
        kind: Statistic,
        mut inputs: impl Iterator<Item = VizResult<f64>>,
    ) -> VizResult<f64> {
        let (low, high) = match self.result {
            Some(pair) => pair,
            None => {
                let first = inputs
                    .next()
                    .ok_or_else(|| Diagnostic::new("E_SUMMARY", "empty extrema group"))??;
                let (mut low, mut high) = (first, first);
                for value in inputs {
                    let value = value?;
                    if let Some(step) = self.low {
                        low = step.combine(low, value)?;
                    }
                    if let Some(step) = self.high {
                        high = step.combine(high, value)?;
                    }
                }
                self.result = Some((low, high));
                (low, high)
            }
        };
        Ok(if kind == Statistic::Min { low } else { high })
    }
}
