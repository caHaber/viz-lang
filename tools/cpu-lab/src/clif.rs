//! Experimental Cranelift lowering for the compiler's checked scalar plan.
use cranelift_codegen::{
    ir::{
        AbiParam, Block, InstBuilder, MemFlagsData, Value,
        condcodes::FloatCC,
        immediates::Ieee64,
        types::{F64, I32},
    },
    isa::{self, OwnedTargetIsa},
    settings::{self, Configurable},
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use target_lexicon::Triple;
use viz_lang_compiler::{Arithmetic, Comparison, NumericOp, NumericPlan, NumericStep, OrderedPair};

const SYMBOL: &str = "viz_entry";

pub struct Jit {
    // The returned entry is valid only while this executable allocation lives.
    _memory: CodeMemory,
    entry: crate::Entry,
}

impl Jit {
    /// The caller must keep this JIT alive for every use of the entry.
    /// Pass at least `plan.arity()` readable `f64`s and one writable `f64`.
    pub fn entry(&self) -> crate::Entry {
        self.entry
    }
}

// Cranelift requires an explicit free_memory call. This also releases code
// when defining or finalizing the entry fails.
struct CodeMemory(Option<JITModule>);

impl Drop for CodeMemory {
    fn drop(&mut self) {
        if let Some(module) = self.0.take() {
            // SAFETY: this allocation has a single owner. The unsafe entry
            // must never be called during or after its owner's destruction.
            unsafe { module.free_memory() };
        }
    }
}

fn target(triple: Triple, jit: bool) -> Result<OwnedTargetIsa, String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(message)?;
    let pic = !jit || triple.architecture == target_lexicon::Architecture::X86_64;
    flags
        .set("is_pic", if pic { "true" } else { "false" })
        .map_err(message)?;
    flags
        .set("use_colocated_libcalls", "false")
        .map_err(message)?;
    // No CPU feature detection. Both object and JIT use the ISA defaults.
    isa::lookup(triple)
        .map_err(message)?
        .finish(settings::Flags::new(flags))
        .map_err(message)
}

pub fn jit(plan: &NumericPlan, clock: &mut crate::Clock) -> Result<Jit, String> {
    let isa = target(Triple::host(), true)?;
    let mut memory = CodeMemory(Some(JITModule::new(JITBuilder::with_isa(
        isa,
        default_libcall_names(),
    ))));
    let module = memory.0.as_mut().expect("new JIT allocation");
    clock.lap("target");
    let id = define(module, plan, clock)?;
    module.finalize_definitions().map_err(message)?;
    clock.lap("finalize");
    let code = module.get_finalized_function(id);
    clock.lap("lookup");
    // SAFETY: define compiled an exported function with the target's C ABI
    // and the exact pointer/pointer/u32 signature used by Entry.
    let entry = unsafe { std::mem::transmute::<*const u8, crate::Entry>(code) };
    Ok(Jit {
        _memory: memory,
        entry,
    })
}

pub fn object(
    plan: &NumericPlan,
    triple: &str,
    clock: &mut crate::Clock,
) -> Result<Vec<u8>, String> {
    if !matches!(
        triple,
        "aarch64-unknown-linux-gnu" | "x86_64-unknown-linux-gnu"
    ) {
        return Err(format!("unsupported Cranelift object target {triple}"));
    }
    let isa = target(triple.parse().map_err(message)?, false)?;
    let backend =
        ObjectBuilder::new(isa, "viz_numeric", default_libcall_names()).map_err(message)?;
    let mut module = ObjectModule::new(backend);
    clock.lap("target");
    define(&mut module, plan, clock)?;
    let bytes = module.finish().emit().map_err(message)?;
    clock.lap("emit_object");
    Ok(bytes)
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn define(
    module: &mut impl Module,
    plan: &NumericPlan,
    clock: &mut crate::Clock,
) -> Result<FuncId, String> {
    let frontend = module.target_config();
    let pointer = frontend.pointer_type();
    let mut context = module.make_context();
    let signature = &mut context.func.signature;
    signature
        .params
        .extend([AbiParam::new(pointer), AbiParam::new(pointer)]);
    signature.returns.push(AbiParam::new(I32));
    let id = module
        .declare_function(SYMBOL, Linkage::Export, signature)
        .map_err(message)?;
    let mut builder_context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut context.func, &mut builder_context);
    lower(&mut builder, plan);
    builder.finalize(frontend);
    clock.lap("lower");
    module.define_function(id, &mut context).map_err(message)?;
    clock.lap("optimize_codegen");
    Ok(id)
}

fn lower(builder: &mut FunctionBuilder<'_>, plan: &NumericPlan) {
    let start = builder.create_block();
    let failure = builder.create_block();
    let failed_status = builder.append_block_param(failure, I32);
    builder.set_cold_block(failure);
    builder.append_block_params_for_function_params(start);
    builder.switch_to_block(start);
    builder.seal_block(start);
    let args = builder.block_params(start)[0];
    let output = builder.block_params(start)[1];
    let max = builder
        .ins()
        .f64const(Ieee64::with_bits(f64::MAX.to_bits()));
    let zero = builder.ins().f64const(Ieee64::with_bits(0));
    let mut inputs = Vec::with_capacity(plan.arity());
    for i in 0..plan.arity() {
        let value = builder
            .ins()
            .load(F64, MemFlagsData::new(), args, (i * 8) as i32);
        finite(builder, failure, value, max, i as u32 + 1);
        inputs.push(value);
    }
    let mut values = Vec::with_capacity(plan.steps().len());
    for (slot, step) in plan.steps().iter().enumerate() {
        let status = NumericStep::status(slot, false);
        let value = match step.op {
            NumericOp::Argument { index } => inputs[index],
            NumericOp::Literal { value } => {
                builder.ins().f64const(Ieee64::with_bits(value.to_bits()))
            }
            NumericOp::Result { slot } => values[slot],
            NumericOp::Negate { input } => builder.ins().fneg(values[input]),
            NumericOp::Binary { kind, left, right } => {
                let (left, right) = (values[left], values[right]);
                let result = match kind {
                    Arithmetic::Add => builder.ins().fadd(left, right),
                    Arithmetic::Subtract => builder.ins().fsub(left, right),
                    Arithmetic::Multiply => builder.ins().fmul(left, right),
                    Arithmetic::Divide => {
                        // Every operand is finite. Both signed zeros compare equal.
                        let nonzero = builder.ins().fcmp(FloatCC::NotEqual, right, zero);
                        require(builder, failure, nonzero, NumericStep::status(slot, true));
                        builder.ins().fdiv(left, right)
                    }
                };
                if plan.needs_finite_guard(slot) {
                    finite(builder, failure, result, max, status);
                }
                result
            }
            NumericOp::Select { kind, left, right } => {
                let (left, right) = (values[left], values[right]);
                let ties_left = match kind {
                    OrderedPair::Minimum => FloatCC::LessThanOrEqual,
                    OrderedPair::Maximum => FloatCC::GreaterThanOrEqual,
                };
                let condition = builder.ins().fcmp(ties_left, left, right);
                builder.ins().select(condition, left, right)
            }
            NumericOp::Guard { test, left, right } => {
                let passed = builder
                    .ins()
                    .fcmp(comparison(test), values[left], values[right]);
                require(builder, failure, passed, status);
                passed
            }
        };
        values.push(value);
    }
    builder
        .ins()
        .store(MemFlagsData::new(), values[plan.result_slot()], output, 0);
    let success = builder.ins().iconst(I32, 0);
    builder.ins().return_(&[success]);
    builder.switch_to_block(failure);
    builder.seal_block(failure);
    builder.ins().return_(&[failed_status]);
}

fn finite(
    builder: &mut FunctionBuilder<'_>,
    failure: Block,
    value: Value,
    max: Value,
    status: u32,
) {
    let magnitude = builder.ins().fabs(value);
    let passed = builder.ins().fcmp(FloatCC::LessThanOrEqual, magnitude, max);
    require(builder, failure, passed, status);
}

fn require(builder: &mut FunctionBuilder<'_>, failure: Block, passed: Value, status: u32) {
    let next = builder.create_block();
    let status = builder.ins().iconst(I32, i64::from(status));
    builder
        .ins()
        .brif(passed, next, &[], failure, &[status.into()]);
    builder.switch_to_block(next);
    builder.seal_block(next);
}

fn comparison(test: Comparison) -> FloatCC {
    match test {
        Comparison::Equal => FloatCC::Equal,
        Comparison::NotEqual => FloatCC::NotEqual,
        Comparison::Less => FloatCC::LessThan,
        Comparison::LessEqual => FloatCC::LessThanOrEqual,
        Comparison::Greater => FloatCC::GreaterThan,
        Comparison::GreaterEqual => FloatCC::GreaterThanOrEqual,
    }
}
