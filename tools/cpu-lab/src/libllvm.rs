//! LLVM 19's C API, opened from the shared library at the first LLVM request.
//! The executable records no load-time dependency on libLLVM, so every other
//! command skips the library's relocations and static constructors, and the
//! same build still starts on a system without LLVM.
use std::{
    ffi::{CStr, c_char, c_int, c_uint, c_void},
    sync::OnceLock,
};

/// The soname an eager link recorded. Searched like any other dependency:
/// the executable's run path, LD_LIBRARY_PATH, the loader cache and the
/// system directories.
pub const LIBRARY: &CStr = c"libLLVM.so.19.1";
const MAJOR: c_uint = 19;

macro_rules! opaque {
    ($($handle:ident = $opaque:ident;)*) => {$(
        #[repr(C)]
        pub struct $opaque {
            _private: [u8; 0],
        }
        pub type $handle = *mut $opaque;
    )*};
}

opaque! {
    LLVMContextRef = LLVMOpaqueContext;
    LLVMModuleRef = LLVMOpaqueModule;
    LLVMMemoryBufferRef = LLVMOpaqueMemoryBuffer;
    LLVMTargetRef = LLVMTarget;
    LLVMTargetMachineRef = LLVMOpaqueTargetMachine;
    LLVMTargetDataRef = LLVMOpaqueTargetData;
    LLVMPassBuilderOptionsRef = LLVMOpaquePassBuilderOptions;
    LLVMErrorRef = LLVMOpaqueError;
    LLVMOrcLLJITRef = LLVMOrcOpaqueLLJIT;
    LLVMOrcLLJITBuilderRef = LLVMOrcOpaqueLLJITBuilder;
    LLVMOrcJITDylibRef = LLVMOrcOpaqueJITDylib;
}

pub type LLVMBool = c_int;
pub type LLVMOrcExecutorAddress = u64;

// Only the enumerators this crate passes. Discriminants follow the C
// declaration order in llvm-c/TargetMachine.h and llvm-c/Analysis.h.
#[repr(C)]
pub enum LLVMCodeGenOptLevel {
    LLVMCodeGenLevelDefault = 2,
}
#[repr(C)]
pub enum LLVMRelocMode {
    LLVMRelocPIC = 2,
}
#[repr(C)]
pub enum LLVMCodeModel {
    LLVMCodeModelDefault = 0,
}
#[repr(C)]
pub enum LLVMCodeGenFileType {
    LLVMObjectFile = 1,
}
#[repr(C)]
pub enum LLVMVerifierFailureAction {
    LLVMReturnStatusAction = 2,
}

macro_rules! llvm_api {
    ($(fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?;)*) => {
        /// Entry points resolved from one loaded libLLVM. Each call goes
        /// through the unsafe method named after its C function.
        #[allow(non_snake_case)]
        pub struct Api {
            $($name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
        }

        #[allow(non_snake_case, clippy::too_many_arguments)]
        impl Api {
            /// SAFETY: `library` is a live handle from dlopen.
            unsafe fn resolve(library: *mut c_void, label: &str) -> Result<Self, String> {
                Ok(Self {$(
                    $name: {
                        let symbol = concat!(stringify!($name), "\0");
                        // SAFETY: the handle is live and the name is NUL-terminated.
                        let address = unsafe { libc::dlsym(library, symbol.as_ptr().cast()) };
                        if address.is_null() {
                            return Err(format!("{label} has no {}", stringify!($name)));
                        }
                        // SAFETY: the declaration restates the LLVM 19 C
                        // prototype, and the version check below rejects
                        // any other major release before a caller sees it.
                        unsafe {
                            std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($ty),*) $(-> $ret)?>(address)
                        }
                    },
                )*})
            }

            $(
                pub unsafe fn $name(&self, $($arg: $ty),*) $(-> $ret)? {
                    unsafe { (self.$name)($($arg),*) }
                }
            )*
        }
    };
}

llvm_api! {
    fn LLVMGetVersion(major: *mut c_uint, minor: *mut c_uint, patch: *mut c_uint);
    fn LLVMInitializeAArch64TargetInfo();
    fn LLVMInitializeAArch64Target();
    fn LLVMInitializeAArch64TargetMC();
    fn LLVMInitializeAArch64AsmPrinter();
    fn LLVMInitializeX86TargetInfo();
    fn LLVMInitializeX86Target();
    fn LLVMInitializeX86TargetMC();
    fn LLVMInitializeX86AsmPrinter();
    fn LLVMDisposeMessage(message: *mut c_char);
    fn LLVMGetErrorMessage(error: LLVMErrorRef) -> *mut c_char;
    fn LLVMDisposeErrorMessage(message: *mut c_char);
    fn LLVMConsumeError(error: LLVMErrorRef);
    fn LLVMContextCreate() -> LLVMContextRef;
    fn LLVMContextDispose(context: LLVMContextRef);
    fn LLVMCreateMemoryBufferWithMemoryRangeCopy(
        data: *const c_char,
        length: usize,
        name: *const c_char,
    ) -> LLVMMemoryBufferRef;
    fn LLVMGetBufferStart(buffer: LLVMMemoryBufferRef) -> *const c_char;
    fn LLVMGetBufferSize(buffer: LLVMMemoryBufferRef) -> usize;
    fn LLVMDisposeMemoryBuffer(buffer: LLVMMemoryBufferRef);
    fn LLVMParseIRInContext(
        context: LLVMContextRef,
        buffer: LLVMMemoryBufferRef,
        module: *mut LLVMModuleRef,
        message: *mut *mut c_char,
    ) -> LLVMBool;
    fn LLVMSetTarget(module: LLVMModuleRef, triple: *const c_char);
    fn LLVMSetModuleDataLayout(module: LLVMModuleRef, layout: LLVMTargetDataRef);
    fn LLVMVerifyModule(
        module: LLVMModuleRef,
        action: LLVMVerifierFailureAction,
        message: *mut *mut c_char,
    ) -> LLVMBool;
    fn LLVMDisposeModule(module: LLVMModuleRef);
    fn LLVMGetTargetFromTriple(
        triple: *const c_char,
        target: *mut LLVMTargetRef,
        message: *mut *mut c_char,
    ) -> LLVMBool;
    fn LLVMCreateTargetMachine(
        target: LLVMTargetRef,
        triple: *const c_char,
        cpu: *const c_char,
        features: *const c_char,
        level: LLVMCodeGenOptLevel,
        reloc: LLVMRelocMode,
        model: LLVMCodeModel,
    ) -> LLVMTargetMachineRef;
    fn LLVMCreateTargetDataLayout(machine: LLVMTargetMachineRef) -> LLVMTargetDataRef;
    fn LLVMDisposeTargetData(layout: LLVMTargetDataRef);
    fn LLVMTargetMachineEmitToMemoryBuffer(
        machine: LLVMTargetMachineRef,
        module: LLVMModuleRef,
        kind: LLVMCodeGenFileType,
        message: *mut *mut c_char,
        buffer: *mut LLVMMemoryBufferRef,
    ) -> LLVMBool;
    fn LLVMDisposeTargetMachine(machine: LLVMTargetMachineRef);
    fn LLVMCreatePassBuilderOptions() -> LLVMPassBuilderOptionsRef;
    fn LLVMRunPasses(
        module: LLVMModuleRef,
        passes: *const c_char,
        machine: LLVMTargetMachineRef,
        options: LLVMPassBuilderOptionsRef,
    ) -> LLVMErrorRef;
    fn LLVMDisposePassBuilderOptions(options: LLVMPassBuilderOptionsRef);
    fn LLVMOrcCreateLLJIT(jit: *mut LLVMOrcLLJITRef, builder: LLVMOrcLLJITBuilderRef) -> LLVMErrorRef;
    fn LLVMOrcLLJITGetMainJITDylib(jit: LLVMOrcLLJITRef) -> LLVMOrcJITDylibRef;
    fn LLVMOrcLLJITAddObjectFile(
        jit: LLVMOrcLLJITRef,
        dylib: LLVMOrcJITDylibRef,
        object: LLVMMemoryBufferRef,
    ) -> LLVMErrorRef;
    fn LLVMOrcLLJITLookup(
        jit: LLVMOrcLLJITRef,
        address: *mut LLVMOrcExecutorAddress,
        name: *const c_char,
    ) -> LLVMErrorRef;
    fn LLVMOrcDisposeLLJIT(jit: LLVMOrcLLJITRef) -> LLVMErrorRef;
}

impl Api {
    pub fn version(&self) -> [c_uint; 3] {
        let mut version = [0; 3];
        let [major, minor, patch] = &mut version;
        // SAFETY: LLVM writes only to these three live output words.
        unsafe { self.LLVMGetVersion(major, minor, patch) };
        version
    }
}

/// The process-wide table, opened and checked by the first caller. A failure
/// is kept too, so later requests report it without searching again.
pub fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let api = open(LIBRARY)?;
        // SAFETY: each initializer registers one target in LLVM's
        // process-wide registry. The OnceLock runs this block once.
        unsafe {
            api.LLVMInitializeAArch64TargetInfo();
            api.LLVMInitializeAArch64Target();
            api.LLVMInitializeAArch64TargetMC();
            api.LLVMInitializeAArch64AsmPrinter();
            api.LLVMInitializeX86TargetInfo();
            api.LLVMInitializeX86Target();
            api.LLVMInitializeX86TargetMC();
            api.LLVMInitializeX86AsmPrinter();
        }
        Ok(api)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// Open `name` and return its table once every symbol resolves and the
/// library reports LLVM 19. A table that is returned is never closed: the
/// target registry, option parser and other LLVM statics are process-wide,
/// and target machines, contexts and LLJIT owners point into the library.
pub(crate) fn open(name: &CStr) -> Result<Api, String> {
    let label = name.to_string_lossy();
    // SAFETY: loading runs the library's static constructors. RTLD_LOCAL
    // keeps its symbols out of the global scope, and RTLD_LAZY binds its
    // own calls on first use, as the dynamic loader did for an eager link.
    let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    if library.is_null() {
        // SAFETY: after a failed dlopen, dlerror returns this thread's
        // message, valid until the next loader call on this thread.
        let reason = unsafe { libc::dlerror() };
        return Err(if reason.is_null() {
            format!("{label} could not be loaded")
        } else {
            unsafe { CStr::from_ptr(reason) }
                .to_string_lossy()
                .into_owned()
        });
    }
    // SAFETY: the handle is live until the dlclose below.
    let checked = unsafe { Api::resolve(library, &label) }
        .and_then(|api| require_major(&label, api.version()).map(|()| api));
    if checked.is_err() {
        // Nothing resolved from the library has escaped this function.
        unsafe { libc::dlclose(library) };
    }
    checked
}

pub(crate) fn require_major(label: &str, [major, minor, patch]: [c_uint; 3]) -> Result<(), String> {
    if major == MAJOR {
        Ok(())
    } else {
        Err(format!(
            "{label} reports LLVM {major}.{minor}.{patch}; this build needs LLVM {MAJOR}"
        ))
    }
}
