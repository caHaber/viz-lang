//! Experimental LLVM 19 lowering of the sealed scalar plan. The JIT loads the
//! same baseline object that the ahead-of-time path emits.
use crate::Entry;
use llvm_sys::{
    analysis::{LLVMVerifierFailureAction, LLVMVerifyModule},
    core::*,
    error::{LLVMConsumeError, LLVMDisposeErrorMessage, LLVMErrorRef, LLVMGetErrorMessage},
    ir_reader::LLVMParseIRInContext,
    orc2::lljit::*,
    prelude::*,
    target::*,
    target_machine::*,
    transforms::pass_builder::*,
};
use std::{
    ffi::{CStr, c_char},
    fmt::Write as _,
    ptr::null_mut,
    sync::Once,
};
use viz_lang_compiler::{Arithmetic, Comparison, NumericOp, NumericPlan, NumericStep, OrderedPair};

pub struct Jit {
    _owner: JitOwner,
    entry: Entry,
}

impl Jit {
    /// The returned entry is callable only while this JIT remains alive.
    pub fn entry(&self) -> Entry {
        self.entry
    }
}

struct JitOwner(LLVMOrcLLJITRef);

impl Drop for JitOwner {
    fn drop(&mut self) {
        // LLVM can report a teardown error. Consume it even on an early return.
        unsafe {
            let error = LLVMOrcDisposeLLJIT(self.0);
            if !error.is_null() {
                LLVMConsumeError(error);
            }
        }
    }
}

fn targets() {
    static INIT: Once = Once::new();
    INIT.call_once(|| unsafe {
        LLVMInitializeAArch64TargetInfo();
        LLVMInitializeAArch64Target();
        LLVMInitializeAArch64TargetMC();
        LLVMInitializeAArch64AsmPrinter();
        LLVMInitializeX86TargetInfo();
        LLVMInitializeX86Target();
        LLVMInitializeX86TargetMC();
        LLVMInitializeX86AsmPrinter();
    });
}

fn message(raw: *mut c_char, fallback: &str) -> String {
    if raw.is_null() {
        return fallback.into();
    }
    // LLVM message strings are NUL-terminated and owned by this caller.
    unsafe {
        let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
        LLVMDisposeMessage(raw);
        text
    }
}

fn checked(error: LLVMErrorRef) -> Result<(), String> {
    if error.is_null() {
        return Ok(());
    }
    // Getting the string consumes the error. Its allocator is distinct from
    // the LLVMDisposeMessage allocator used by the non-error C APIs.
    unsafe {
        let raw = LLVMGetErrorMessage(error);
        let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
        LLVMDisposeErrorMessage(raw);
        Err(text)
    }
}

fn guard(ir: &mut String, predicate: &str, status: u32) {
    writeln!(
        ir,
        "  br i1 {predicate}, label %ok{status}, label %fail{status}\nfail{status}:\n  ret i32 {status}\nok{status}:"
    )
    .unwrap();
}

fn finite(ir: &mut String, value: &str, status: u32) {
    // Test the IEEE exponent exactly. Both signs of zero and all finite
    // subnormals pass. The optimizer gets no finite-only assumptions.
    writeln!(
        ir,
        "  %bits{status} = bitcast double {value} to i64\n  %exp{status} = and i64 %bits{status}, 9218868437227405312\n  %finite{status} = icmp ne i64 %exp{status}, 9218868437227405312"
    )
    .unwrap();
    guard(ir, &format!("%finite{status}"), status);
}

fn ir(plan: &NumericPlan) -> String {
    let mut ir = String::from("define i32 @viz_entry(ptr %args, ptr %result) nounwind {\nentry:\n");
    for index in 0..plan.arity() {
        writeln!(
            ir,
            "  %ptr{index} = getelementptr double, ptr %args, i64 {index}\n  %arg{index} = load double, ptr %ptr{index}, align 8"
        )
        .unwrap();
        finite(&mut ir, &format!("%arg{index}"), index as u32 + 1);
    }

    let mut slots = Vec::<String>::with_capacity(plan.steps().len());
    for (slot, step) in plan.steps().iter().enumerate() {
        let value = format!("%v{slot}");
        let output = match step.op {
            NumericOp::Argument { index } => format!("%arg{index}"),
            NumericOp::Literal { value } => format!("0x{:016X}", value.to_bits()),
            NumericOp::Result { slot } => slots[slot].clone(),
            NumericOp::Negate { input } => {
                writeln!(ir, "  {value} = fneg double {}", slots[input]).unwrap();
                value
            }
            NumericOp::Binary { kind, left, right } => {
                let a = &slots[left];
                let b = &slots[right];
                let op = match kind {
                    Arithmetic::Add => "fadd",
                    Arithmetic::Subtract => "fsub",
                    Arithmetic::Multiply => "fmul",
                    Arithmetic::Divide => {
                        let nonzero = format!("%nonzero{slot}");
                        writeln!(ir, "  {nonzero} = fcmp one double {b}, 0.0").unwrap();
                        guard(&mut ir, &nonzero, NumericStep::status(slot, true));
                        "fdiv"
                    }
                };
                writeln!(ir, "  {value} = {op} double {a}, {b}").unwrap();
                if plan.needs_finite_guard(slot) {
                    finite(&mut ir, &value, NumericStep::status(slot, false));
                }
                value
            }
            NumericOp::Select { kind, left, right } => {
                let comparison = match kind {
                    OrderedPair::Minimum => "ole",
                    OrderedPair::Maximum => "oge",
                };
                let a = &slots[left];
                let b = &slots[right];
                writeln!(
                    ir,
                    "  %left{slot} = fcmp {comparison} double {a}, {b}\n  {value} = select i1 %left{slot}, double {a}, double {b}"
                )
                .unwrap();
                value
            }
            NumericOp::Guard { test, left, right } => {
                let comparison = match test {
                    Comparison::Equal => "oeq",
                    Comparison::NotEqual => "one",
                    Comparison::Less => "olt",
                    Comparison::LessEqual => "ole",
                    Comparison::Greater => "ogt",
                    Comparison::GreaterEqual => "oge",
                };
                writeln!(
                    ir,
                    "  {value} = fcmp {comparison} double {}, {}",
                    slots[left], slots[right]
                )
                .unwrap();
                guard(&mut ir, &value, NumericStep::status(slot, false));
                value
            }
        };
        slots.push(output);
    }
    writeln!(
        ir,
        "  store double {}, ptr %result, align 8\n  ret i32 0\n}}",
        slots[plan.result_slot()]
    )
    .unwrap();
    ir
}

pub(super) fn version() -> String {
    let (mut major, mut minor, mut patch) = (0, 0, 0);
    // SAFETY: LLVM writes only to these three live output words.
    unsafe { LLVMGetVersion(&mut major, &mut minor, &mut patch) };
    format!("{major}.{minor}.{patch}")
}

pub fn object(
    plan: &NumericPlan,
    triple: &str,
    clock: &mut crate::Clock,
) -> Result<Vec<u8>, String> {
    let triple = match triple {
        "aarch64-unknown-linux-gnu" => c"aarch64-unknown-linux-gnu",
        "x86_64-unknown-linux-gnu" => c"x86_64-unknown-linux-gnu",
        _ => return Err(format!("unsupported LLVM object target {triple}")),
    };
    targets();

    // All LLVM handles here are local, except the process-wide target table.
    // The emitted object is copied out before reclaiming its buffer.
    unsafe {
        let mut target = null_mut();
        let mut error = null_mut();
        if LLVMGetTargetFromTriple(triple.as_ptr(), &mut target, &mut error) != 0 {
            return Err(message(error, "LLVM target lookup failed"));
        }
        let machine = LLVMCreateTargetMachine(
            target,
            triple.as_ptr(),
            c"generic".as_ptr(),
            c"".as_ptr(),
            LLVMCodeGenOptLevel::LLVMCodeGenLevelDefault,
            LLVMRelocMode::LLVMRelocPIC,
            LLVMCodeModel::LLVMCodeModelDefault,
        );
        if machine.is_null() {
            return Err("LLVM could not create a baseline target machine".into());
        }
        let context = LLVMContextCreate();
        let mut module: LLVMModuleRef = null_mut();
        let result = (|| {
            clock.lap("target");
            let source = ir(plan);
            let text = LLVMCreateMemoryBufferWithMemoryRangeCopy(
                source.as_ptr().cast(),
                source.len(),
                c"viz-numeric".as_ptr(),
            );
            let mut error = null_mut();
            // LLVMParseIRInContext takes ownership of text even on error.
            if LLVMParseIRInContext(context, text, &mut module, &mut error) != 0 {
                return Err(message(error, "LLVM could not parse numeric IR"));
            }
            LLVMSetTarget(module, triple.as_ptr());
            let layout = LLVMCreateTargetDataLayout(machine);
            LLVMSetModuleDataLayout(module, layout);
            LLVMDisposeTargetData(layout);

            if LLVMVerifyModule(
                module,
                LLVMVerifierFailureAction::LLVMReturnStatusAction,
                &mut error,
            ) != 0
            {
                return Err(message(error, "LLVM could not verify numeric IR"));
            }
            // The verifier may allocate an empty diagnostic on success.
            if !error.is_null() {
                LLVMDisposeMessage(error);
                error = null_mut();
            }

            clock.lap("lower_parse_verify");
            let options = LLVMCreatePassBuilderOptions();
            let optimized = LLVMRunPasses(module, c"default<O2>".as_ptr(), machine, options);
            LLVMDisposePassBuilderOptions(options);
            checked(optimized)?;
            clock.lap("optimize");

            let mut bytes = null_mut();
            if LLVMTargetMachineEmitToMemoryBuffer(
                machine,
                module,
                LLVMCodeGenFileType::LLVMObjectFile,
                &mut error,
                &mut bytes,
            ) != 0
            {
                return Err(message(error, "LLVM could not emit a numeric object"));
            }
            if !error.is_null() {
                LLVMDisposeMessage(error);
            }
            let result = std::slice::from_raw_parts(
                LLVMGetBufferStart(bytes).cast::<u8>(),
                LLVMGetBufferSize(bytes),
            )
            .to_vec();
            LLVMDisposeMemoryBuffer(bytes);
            clock.lap("emit_object");
            Ok(result)
        })();
        if !module.is_null() {
            LLVMDisposeModule(module);
        }
        LLVMContextDispose(context);
        LLVMDisposeTargetMachine(machine);
        result
    }
}

pub fn jit(plan: &NumericPlan, clock: &mut crate::Clock) -> Result<Jit, String> {
    let triple = if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        "aarch64-unknown-linux-gnu"
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        "x86_64-unknown-linux-gnu"
    } else {
        return Err("LLVM JIT requires aarch64 or x86_64 Linux".into());
    };
    let bytes = object(plan, triple, clock)?;
    clock.lap("object_cleanup");
    // The object was generated above from the sealed plan alone. ORC owns its
    // memory buffer and relocations, while JitOwner pins their lifetime.
    unsafe {
        let mut raw = null_mut();
        checked(LLVMOrcCreateLLJIT(&mut raw, null_mut()))?;
        let owner = JitOwner(raw);
        let dylib = LLVMOrcLLJITGetMainJITDylib(raw);
        let buffer = LLVMCreateMemoryBufferWithMemoryRangeCopy(
            bytes.as_ptr().cast(),
            bytes.len(),
            c"viz-numeric.o".as_ptr(),
        );
        checked(LLVMOrcLLJITAddObjectFile(raw, dylib, buffer))?;
        clock.lap("jit_add");
        let mut address = 0;
        checked(LLVMOrcLLJITLookup(raw, &mut address, c"viz_entry".as_ptr()))?;
        clock.lap("materialize_lookup");
        if address == 0 {
            return Err("LLVM lookup returned a null entry".into());
        }
        let entry = std::mem::transmute::<usize, Entry>(address as usize);
        Ok(Jit {
            _owner: owner,
            entry,
        })
    }
}
