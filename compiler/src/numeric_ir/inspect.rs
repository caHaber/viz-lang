use super::*;

/// One-based line and UTF-8 byte column in the canonical definition included
/// with the plan. Offsets never point into the caller's unformatted source.
#[derive(Debug, Serialize)]
struct Location {
    line: usize,
    column: usize,
    bytes: usize,
}

/// Values are in slot order. After the first failure the unexecuted
/// instructions have no entries. Only an explicit trace captures values.
#[derive(Debug, Serialize)]
pub struct NumericTrace {
    pub values: Vec<NumericValue>,
    pub result: Option<f64>,
    pub failure: Option<Diagnostic>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(untagged)]
pub enum NumericValue {
    Scalar(f64),
    Condition(bool),
}

#[derive(Debug, Serialize)]
pub struct NumericPlan {
    format: &'static str,
    checker: &'static str,
    name: String,
    definition_id: String,
    parameters: Vec<Param>,
    result_type: Type,
    effects: BTreeSet<String>,
    policy: &'static str,
    source: String,
    locations: Vec<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    finite_guards: Option<FiniteGuards>,
    #[serde(skip_serializing_if = "Option::is_none")]
    operand_classes: Option<class::OperandClasses>,
    #[serde(flatten)]
    code: NumericCode,
}

/// Lower a fully checked input. A request for an unsupported plan never
/// weakens the normal validation of unrelated definitions.
pub fn numeric_plan(p: &Program, name: &str) -> VizResult<NumericPlan> {
    let report = verify(p)?;
    NumericPlan::checked(p, &report, name)
}

impl Checkpoint {
    pub fn numeric_plan(&self, name: &str) -> VizResult<NumericPlan> {
        let resolved = self.resolution();
        NumericPlan::checked(&resolved.program, &resolved.report, name)
    }
}

// Recover exact canonical spans by descending the printed tree. Children
// occur first and last in infix operators and calls. Skip the callee name
// before matching the first argument, even for a parameter named "f".
fn locate(e: &Expr, line: usize, column: usize, out: &mut Vec<Location>) -> Option<()> {
    let text = render_expr(e);
    let mut child = |x: &Expr, last: bool| {
        let token = render_expr(x);
        let start = if last {
            text.rfind(&token)?
        } else {
            let skip = if let Expr::Call(n, _) = e {
                n.len() + 1
            } else {
                0
            };
            skip + text[skip..].find(&token)?
        };
        locate(x, line, column + start, out)
    };
    match e {
        Expr::Unary(_, x) => child(x, true)?,
        Expr::Binary(_, x, y) => {
            child(x, false)?;
            child(y, true)?;
        }
        Expr::Call(_, args) => {
            child(&args[0], false)?;
            child(&args[1], true)?;
        }
        _ => {}
    }
    out.push(Location {
        line,
        column,
        bytes: text.len(),
    });
    Some(())
}

fn spans(d: &Def, source: &str, code: &NumericCode) -> Option<Vec<Location>> {
    let (Body::Fn(body) | Body::Kernel(body)) = &d.body else {
        return None;
    };
    let mut points = Vec::with_capacity(code.steps.len());
    let lines = source.lines().collect::<Vec<_>>();
    let mut record = |e: &Expr, row: usize| {
        let text = lines.get(row)?;
        let start = text.rfind(&render_expr(e))?;
        locate(e, row + 1, start + 1, &mut points)
    };
    for (i, e) in d.requires.iter().enumerate() {
        record(e, 1 + i)?;
    }
    record(body, lines.len().checked_sub(2)?)?;
    for (i, e) in d.ensures.iter().enumerate() {
        record(e, 1 + d.requires.len() + i)?;
    }
    (code.steps.len() == points.len()).then_some(points)
}

impl NumericPlan {
    fn checked(p: &Program, report: &Report, name: &str) -> VizResult<Self> {
        let d = p
            .get(name)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?;
        let code = NumericCode::lower(d).ok_or_else(|| Diagnostic::new(
            "E_IR_SUBSET",
            "expected a pure f64 function or kernel with 1–16 inputs, at most 256 operations, arithmetic, fmin, fmax and simple comparison guards",
        ).at(name))?;
        let source = render_def(d);
        let locations = spans(d, &source, &code).ok_or_else(|| {
            Diagnostic::new("E_IR", "cannot recover canonical operation locations").at(name)
        })?;
        let finite_guards = code.finite_guards()?;
        let operand_classes = finite_guards
            .as_ref()
            .map(|guards| guards.operand_classes.clone());
        Ok(Self {
            format: "viz-lang:numeric-ir@1",
            checker: &CHECKER,
            name: name.to_owned(),
            definition_id: report.facts[name].id.clone(),
            parameters: d.params.clone(),
            result_type: d.ret.clone(),
            effects: d.needs.clone(),
            policy: "finite-f64-left-tie-ordered@1",
            source,
            locations,
            finite_guards,
            operand_classes,
            code,
        })
    }

    /// Whether a binary step must check its result for non-finite values.
    /// Argument checks, divisor checks and contract statements are separate.
    pub fn needs_finite_guard(&self, slot: usize) -> bool {
        self.finite_guards
            .as_ref()
            .is_some_and(|g| g.needs_guard(slot))
    }

    pub fn steps(&self) -> &[NumericStep] {
        &self.code.steps
    }
    pub fn result_slot(&self) -> usize {
        self.code.result
    }
    pub fn parameters(&self) -> &[Param] {
        &self.parameters
    }
    pub fn arity(&self) -> usize {
        self.parameters.len()
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn definition_id(&self) -> &str {
        &self.definition_id
    }

    /// Status 0 is success. The next 16 codes identify non-finite input
    /// positions. Each IR slot has two further codes so division by zero
    /// remains distinct from a non-finite quotient.
    pub fn diagnostic(&self, status: u32) -> Option<Diagnostic> {
        if (1..=16).contains(&status) {
            let param = self.parameters.get(status as usize - 1)?;
            return Some(
                Diagnostic::new("E_ARG", format!("argument {} must be f64", param.name))
                    .at(&self.name),
            );
        }
        let rem = status.checked_sub(17)?;
        let slot = (rem / 2) as usize;
        let step = self.steps().get(slot)?;
        let mut err = match (step.op, rem % 2) {
            (NumericOp::Guard { .. }, 0) => {
                let (kind, code, index) = step.phase.clause()?;
                Diagnostic::new(code, format!("{kind} clause {} failed", index + 1))
            }
            (NumericOp::Binary { kind, .. }, 0) => Diagnostic::new(
                "E_TRAP",
                format!("non-finite f64 result in {}", kind.symbol()),
            ),
            (
                NumericOp::Binary {
                    kind: Arithmetic::Divide,
                    ..
                },
                1,
            ) => Diagnostic::new("E_TRAP", "division by zero"),
            _ => return None,
        }
        .at(&self.name);
        if err.code == "E_TRAP"
            && let Some((kind, _, index)) = step.phase.clause()
        {
            err.message = format!(
                "evaluating {kind} clause {} failed: {}",
                index + 1,
                err.message
            );
        }
        let loc = &self.locations[slot];
        err.location = Some((loc.line, loc.column));
        Some(err.details(
            serde_json::json!({"slot":slot,"source":"canonical_definition","status":status}),
        ))
    }

    /// Execute the same postorder steps consumed by the code generators.
    pub fn evaluate(&self, args: &[f64]) -> VizResult<f64> {
        self.execute(args, |_| {})
    }

    pub fn trace(&self, args: &[f64]) -> VizResult<NumericTrace> {
        let mut values = Vec::with_capacity(self.steps().len());
        let (result, failure) = match self.execute(args, |value| values.push(value)) {
            Ok(v) => (Some(v), None),
            Err(e) if e.code == "E_ARG" => return Err(e),
            Err(e) => (None, Some(e)),
        };
        Ok(NumericTrace {
            values,
            result,
            failure,
        })
    }

    fn execute(&self, args: &[f64], mut record: impl FnMut(NumericValue)) -> VizResult<f64> {
        if args.len() != self.arity() {
            return Err(Diagnostic::new(
                "E_ARG",
                format!(
                    "expected {} arguments, received {}",
                    self.arity(),
                    args.len()
                ),
            )
            .at(&self.name));
        }
        if let Some(i) = args.iter().position(|v| !v.is_finite()) {
            return Err(self.diagnostic(i as u32 + 1).unwrap());
        }
        let mut values = [0.0; MAX_STEPS];
        for (i, step) in self.steps().iter().enumerate() {
            let fail = |division| self.diagnostic(NumericStep::status(i, division)).unwrap();
            values[i] = match step.op {
                NumericOp::Argument { index } => args[index],
                NumericOp::Literal { value } => value,
                NumericOp::Result { slot } => values[slot],
                NumericOp::Negate { input } => -values[input],
                NumericOp::Select { kind, left, right } => kind.select(values[left], values[right]),
                NumericOp::Guard { test, left, right } => {
                    let passed = test.test(values[left], values[right]);
                    record(NumericValue::Condition(passed));
                    if !passed {
                        return Err(fail(false));
                    }
                    continue;
                }
                NumericOp::Binary { kind, left, right } => {
                    let (a, b) = (values[left], values[right]);
                    let v = match kind {
                        Arithmetic::Add => a + b,
                        Arithmetic::Subtract => a - b,
                        Arithmetic::Multiply => a * b,
                        Arithmetic::Divide if b == 0.0 => return Err(fail(true)),
                        Arithmetic::Divide => a / b,
                    };
                    if !v.is_finite() {
                        return Err(fail(false));
                    }
                    v
                }
            };
            record(NumericValue::Scalar(values[i]));
        }
        Ok(values[self.code.result])
    }
}

impl NumericStep {
    pub fn status(slot: usize, division_by_zero: bool) -> u32 {
        17 + 2 * slot as u32 + u32::from(division_by_zero)
    }
}
