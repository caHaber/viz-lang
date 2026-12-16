//! Standard library ABI for a portable WebGPU compute module. The compiler
//! generates the memory layout and dispatch arithmetic. The browser supplies
//! exactly one asynchronous queue submission binding and owns the device.
use crate::*;
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, CustomSection, DataSection, EntityType, ExportKind,
    ExportSection, Function, FunctionSection, GlobalSection, GlobalType, ImportSection,
    Instruction as I, MemorySection, MemoryType, Module, TypeSection, ValType::I32,
};

pub const HOST_MODULE: &str = "viz-lang:webgpu@1";
/// dispatch_buffer uses -1 for host-owned GPU buffers. The portable
/// reserve + dispatch path remains available to plain Core Wasm embedders.
pub const EXTERNAL_BUFFER: i32 = -1;
pub const DESCRIPTOR: &str = "viz-lang.webgpu";
pub const WORKGROUP: usize = 64;
/// Maximum pairs that can materialize as JSON rows in an interactive view.
pub const MAX_PAIRS: usize = 50_000;
/// Raw numeric GPU buffers avoid JSON row expansion. Keep the portable
/// workgroup count and each buffer within baseline WebGPU device limits.
pub const MAX_GPU_PAIRS: usize = 1 << 20;

#[derive(Debug, Serialize)]
pub struct Abi<'a> {
    pub abi: &'static str,
    pub entry: &'static str,
    pub kernel: &'a str,
    pub shader_hash: &'a str,
    pub precision: Precision,
    pub stage: Stage,
    pub columns: usize,
    pub marks: usize,
    pub max_rows: usize,
    pub workgroup: usize,
    pub input_stride: usize,
    pub output_stride: usize,
    pub input_binding: u32,
    pub output_binding: u32,
    pub status_lane: u8,
    pub external_buffer: i32,
}

impl GpuKernel {
    pub fn abi(&self) -> Abi<'_> {
        Abi {
            abi: HOST_MODULE,
            entry: "main",
            kernel: &self.id,
            shader_hash: &self.shader_hash,
            precision: self.precision,
            stage: self.stage,
            columns: self.columns,
            marks: self.marks,
            max_rows: if self.stage == Stage::Reduce {
                MAX_GPU_PAIRS
            } else {
                MAX_GPU_PAIRS / self.marks.max(1)
            },
            workgroup: self.workgroup,
            input_stride: self.columns * 4,
            output_stride: self.marks * 16,
            input_binding: 0,
            output_binding: 1,
            status_lane: 3,
            external_buffer: EXTERNAL_BUFFER,
        }
    }

    /// Emit a standalone Core Wasm module containing the shader in an active
    /// data segment. The same emitter runs in native viz and the Wasm compiler.
    pub fn wasm(&self) -> VizResult<Vec<u8>> {
        let reduce = self.stage == Stage::Reduce;
        if !(1..=if reduce { 16 } else { 4 }).contains(&self.marks)
            || !(1..=32).contains(&self.columns)
            || self.workgroup != WORKGROUP
            || self.wgsl.len() > 256 * 1024
            || self.shader_hash != hash(&self.wgsl)
        {
            return Err(Diagnostic::new(
                "E_GPU_ABI",
                "invalid kernel dimensions or shader digest",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        validate_wgsl(self)?;
        let abi = self.abi();
        let mut module = Module::new();
        let mut types = TypeSection::new();
        types.ty().function([I32; 7], [I32]);
        types.ty().function([I32], [I32]);
        if reduce {
            types.ty().function([I32; 2], [I32]);
        }
        module.section(&types);
        let mut imports = ImportSection::new();
        imports.import(HOST_MODULE, "submit", EntityType::Function(0));
        module.section(&imports);
        let mut functions = FunctionSection::new();
        functions
            .function(if reduce { 2 } else { 1 })
            .function(1)
            .function(if reduce { 2 } else { 1 });
        module.section(&functions);
        let input = self.wgsl.len().next_multiple_of(16) as i32;
        let stride = (abi.input_stride + abi.output_stride) as i32;
        let mut memories = MemorySection::new();
        let pages = |size: usize| size.div_ceil(65536) as u64;
        memories.memory(MemoryType {
            minimum: pages(input as usize),
            maximum: Some(pages(input as usize + abi.max_rows * stride as usize)),
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        module.section(&memories);
        let mut globals = GlobalSection::new();
        globals.global(
            GlobalType {
                val_type: I32,
                mutable: true,
                shared: false,
            },
            &ConstExpr::i32_const(0),
        );
        if reduce {
            globals.global(
                GlobalType {
                    val_type: I32,
                    mutable: true,
                    shared: false,
                },
                &ConstExpr::i32_const(0),
            );
        }
        module.section(&globals);
        let mut exports = ExportSection::new();
        exports.export("memory", ExportKind::Memory, 0);
        exports.export("reserve", ExportKind::Func, 1);
        exports.export("dispatch", ExportKind::Func, 2);
        exports.export("dispatch_buffer", ExportKind::Func, 3);
        module.section(&exports);
        let mut code = CodeSection::new();
        let mut reserve = Function::new([(1, I32)]);
        // reserve(rows) invalidates any earlier reservation. The signed
        // pointer is -1 on failure. An unsigned comparison rejects negatives.
        let mut reserve_ops = vec![
            I::I32Const(0),
            I::GlobalSet(0),
            I::LocalGet(0),
            I::I32Const(1),
            I::I32Sub,
            I::I32Const(abi.max_rows as i32),
            I::I32GeU,
            I::If(BlockType::Empty),
            I::I32Const(-1),
            I::Return,
            I::End,
        ];
        // Reduction output is one record per group, not per source row.
        // The second reserve argument is bounded by the source row count.
        if reduce {
            reserve_ops.extend([
                I::LocalGet(1),
                I::I32Eqz,
                I::LocalGet(1),
                I::LocalGet(0),
                I::I32GtU,
                I::I32Or,
                I::If(BlockType::Empty),
                I::I32Const(-1),
                I::Return,
                I::End,
                I::LocalGet(1),
                I::GlobalSet(1),
                I::LocalGet(0),
                I::I32Const(abi.input_stride as i32),
                I::I32Mul,
                I::LocalGet(1),
                I::I32Const(abi.output_stride as i32),
                I::I32Mul,
                I::I32Add,
            ]);
        } else {
            reserve_ops.extend([I::LocalGet(0), I::I32Const(stride), I::I32Mul]);
        }
        let scratch = if reduce { 2 } else { 1 };
        reserve_ops.extend([
            I::I32Const(input + 65535),
            I::I32Add,
            I::I32Const(16),
            I::I32ShrU,
            I::MemorySize(0),
            I::I32Sub,
            I::LocalTee(scratch),
            I::I32Const(0),
            I::I32GtS,
            I::If(BlockType::Empty),
            I::LocalGet(scratch),
            I::MemoryGrow(0),
            I::I32Const(-1),
            I::I32Eq,
            I::If(BlockType::Empty),
            I::I32Const(-1),
            I::Return,
            I::End,
            I::End,
            I::LocalGet(0),
            I::GlobalSet(0),
            I::I32Const(input),
            I::End,
        ]);
        for op in reserve_ops {
            reserve.instruction(&op);
        }
        code.function(&reserve);
        let mut dispatch = Function::new([]);
        let mut dispatch_ops = vec![
            I::LocalGet(0),
            I::I32Eqz,
            I::LocalGet(0),
            I::GlobalGet(0),
            I::I32Ne,
            I::I32Or,
            I::If(BlockType::Empty),
            I::I32Const(-1),
            I::Return,
            I::End,
            I::I32Const(0),
            I::GlobalSet(0),
            // submit(wgsl, length, input, input_bytes, output, output_bytes, groups_x)
            I::I32Const(0),
            I::I32Const(self.wgsl.len() as i32),
            I::I32Const(input),
            I::LocalGet(0),
            I::I32Const(abi.input_stride as i32),
            I::I32Mul,
            I::I32Const(input),
            I::LocalGet(0),
            I::I32Const(abi.input_stride as i32),
            I::I32Mul,
            I::I32Add,
            if reduce {
                I::GlobalGet(1)
            } else {
                I::LocalGet(0)
            },
            I::I32Const(abi.output_stride as i32),
            I::I32Mul,
        ];
        if reduce {
            dispatch_ops.push(I::GlobalGet(1));
        } else {
            dispatch_ops.extend([
                I::LocalGet(0),
                I::I32Const(WORKGROUP as i32 - 1),
                I::I32Add,
                I::I32Const(WORKGROUP as i32),
                I::I32DivU,
            ]);
        }
        dispatch_ops.extend([I::Call(0), I::End]);
        for op in dispatch_ops {
            dispatch.instruction(&op);
        }
        code.function(&dispatch);
        // The input already lives in a browser Wasm allocation or an uploaded
        // GPU buffer. Check dimensions and emit the same queue descriptor
        // without growing a second Wasm heap by input_bytes + output_bytes.
        let mut external = Function::new([]);
        let mut ops = vec![
            I::LocalGet(0),
            I::I32Const(1),
            I::I32Sub,
            I::I32Const(abi.max_rows as i32),
            I::I32GeU,
        ];
        if reduce {
            ops.extend([
                I::LocalGet(1),
                I::I32Eqz,
                I::I32Or,
                I::LocalGet(1),
                I::LocalGet(0),
                I::I32GtU,
                I::I32Or,
            ]);
        }
        ops.extend([
            I::If(BlockType::Empty),
            I::I32Const(-1),
            I::Return,
            I::End,
            I::I32Const(0),
            I::I32Const(self.wgsl.len() as i32),
            I::I32Const(EXTERNAL_BUFFER),
            I::LocalGet(0),
            I::I32Const(abi.input_stride as i32),
            I::I32Mul,
            I::I32Const(EXTERNAL_BUFFER),
            I::LocalGet(u32::from(reduce)),
            I::I32Const(abi.output_stride as i32),
            I::I32Mul,
        ]);
        if reduce {
            ops.push(I::LocalGet(1));
        } else {
            ops.extend([
                I::LocalGet(0),
                I::I32Const(WORKGROUP as i32 - 1),
                I::I32Add,
                I::I32Const(WORKGROUP as i32),
                I::I32DivU,
            ]);
        }
        ops.extend([I::Call(0), I::End]);
        for op in ops {
            external.instruction(&op);
        }
        code.function(&external);
        module.section(&code);
        let mut data = DataSection::new();
        data.active(0, &ConstExpr::i32_const(0), self.wgsl.bytes());
        module.section(&data);
        module.section(&CustomSection {
            name: DESCRIPTOR.into(),
            data: serde_json::to_vec(&abi).unwrap().into(),
        });
        let bytes = module.finish();
        #[cfg(not(target_arch = "wasm32"))]
        wasmparser::Validator::new()
            .validate_all(&bytes)
            .map_err(|e| Diagnostic::new("E_WASM", e.to_string()))?;
        Ok(bytes)
    }
}

/// Validate WGSL against WebGPU's baseline feature set and reflect its storage
/// declarations. This catches valid WGSL that would still disagree with Wasm.
#[cfg(not(target_arch = "wasm32"))]
pub fn validate_wgsl(k: &GpuKernel) -> VizResult<()> {
    use naga::{
        AddressSpace, ArraySize, Scalar, ShaderStage, StorageAccess, TypeInner, VectorSize,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let error = |m: &str| Diagnostic::new("E_WGSL", m);
    let shader =
        naga::front::wgsl::parse_str(&k.wgsl).map_err(|e| error(&e.emit_to_string(&k.wgsl)))?;
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&shader)
        .map_err(|e| error(&e.emit_to_string(&k.wgsl)))?;
    if let Some(program) = &k.linked_program {
        crate::mesh::validate_render_shader(&program.wgsl())?;
    }
    let abi = k.abi();
    let [entry] = shader.entry_points.as_slice() else {
        return Err(error("expected one entry point"));
    };
    if entry.stage != ShaderStage::Compute
        || entry.name != abi.entry
        || entry.workgroup_size != [abi.workgroup as u32, 1, 1]
    {
        return Err(error("unexpected compute entry point or workgroup size"));
    }
    let mut seen = [false; 2];
    let scalar = if k.precision == Precision::I32 {
        Scalar::I32
    } else {
        Scalar::F32
    };
    for (_, var) in shader.global_variables.iter() {
        let Some(binding) = &var.binding else {
            continue;
        };
        if binding.group != 0 || binding.binding > 1 {
            return Err(error("unexpected GPU binding"));
        }
        let slot = binding.binding as usize;
        let TypeInner::Array {
            base,
            size: ArraySize::Dynamic,
            stride,
        } = shader.types[var.ty].inner
        else {
            return Err(error("expected a runtime-sized storage array"));
        };
        let (access, element, bytes) = if slot == 0 {
            (StorageAccess::LOAD, TypeInner::Scalar(scalar), 4)
        } else {
            (
                StorageAccess::LOAD | StorageAccess::STORE,
                TypeInner::Vector {
                    size: VectorSize::Quad,
                    scalar,
                },
                16,
            )
        };
        if seen[slot]
            || var.space != (AddressSpace::Storage { access })
            || bytes != stride
            || shader.types[base].inner != element
        {
            return Err(error(
                "storage type, access or stride disagrees with the WebGPU ABI",
            ));
        }
        seen[slot] = true;
    }
    if seen != [true, true] {
        return Err(error("missing input or output binding"));
    }
    Ok(())
}
