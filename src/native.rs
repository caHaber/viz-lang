//! Optional direct native code generation. Inputs are always resolved through
//! this process's checked entries. No cache files, caller objects or pointers
//! ever cross this boundary.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use viz_lang_compiler::{Diagnostic, VizResult};
use viz_runtime::session::ProgramEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Cranelift,
    Llvm,
}

impl Backend {
    pub fn parse(name: &str) -> VizResult<Self> {
        match name {
            "cranelift" => Ok(Self::Cranelift),
            "llvm" => Ok(Self::Llvm),
            _ => Err(Diagnostic::new("E_REQUEST", "choose cranelift or llvm")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Cranelift => "cranelift",
            Self::Llvm => "llvm",
        }
    }

    fn unavailable(self) -> Diagnostic {
        Diagnostic::new(
            "E_NATIVE_UNAVAILABLE",
            format!("{} is unavailable in this viz build", self.name()),
        )
    }
}

#[cfg(not(any(feature = "native-cranelift", feature = "native-llvm")))]
mod implementation {
    use super::*;

    #[derive(Default)]
    pub struct Cache {}

    impl Cache {
        pub fn run(
            &mut self,
            _: &ProgramEntry,
            _: &str,
            backend: Backend,
            _: &[f64],
        ) -> VizResult<Value> {
            Err(backend.unavailable())
        }
    }

    impl Cache {
        pub fn object(
            &mut self,
            _: &ProgramEntry,
            _: &str,
            backend: Backend,
            _: &str,
        ) -> VizResult<(std::rc::Rc<[u8]>, Value)> {
            Err(backend.unavailable())
        }
    }
}

#[cfg(any(feature = "native-cranelift", feature = "native-llvm"))]
mod implementation {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{collections::VecDeque, rc::Rc, sync::OnceLock};
    use viz_cpu_lab::{Engine, Jit};
    use viz_lang_compiler::{CHECKER, hash};

    // NumericPlan already limits a kernel to 16 inputs and 256 steps. Bound
    // the number of executable mappings independently from the Wasm cache.
    const MAX_JITS: usize = 16;
    const MAX_OBJECTS: usize = 16;
    const OBJECT_LIMIT: usize = 256 * 1024;

    struct Object {
        key: String,
        bytes: Rc<[u8]>,
        digest: String,
    }

    #[derive(Default)]
    pub struct Cache {
        entries: VecDeque<(String, Jit)>,
        objects: VecDeque<Object>,
    }

    fn generator(backend: Backend) -> VizResult<Engine> {
        Engine::new(backend.name()).map_err(|_| backend.unavailable())
    }

    fn host_info(backend: Backend, engine: Engine) -> VizResult<&'static Value> {
        // Fingerprinting the lowering implementation and the library
        // version is a one-time cost for each linked generator.
        static CLIF: OnceLock<VizResult<Value>> = OnceLock::new();
        static LLVM: OnceLock<VizResult<Value>> = OnceLock::new();
        let slot = match backend {
            Backend::Cranelift => &CLIF,
            Backend::Llvm => &LLVM,
        };
        slot.get_or_init(|| engine.info(&Engine::host_target()))
            .as_ref()
            .map_err(Clone::clone)
    }

    impl Cache {
        pub fn run(
            &mut self,
            entry: &ProgramEntry,
            name: &str,
            backend: Backend,
            args: &[f64],
        ) -> VizResult<Value> {
            let engine = generator(backend)?;
            let info = host_info(backend, engine)?;
            let fact = entry
                .report
                .facts
                .get(name)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?;
            // The signature and names affect diagnostics and source spans.
            // The fact binds the transitive semantic identity. The checker
            // identifies the IR version and its ordered finite-f64 policy.
            let key = hash(&(
                "viz-lang:jit@1",
                &*CHECKER,
                viz_lang_compiler::numeric_guard_policy_id()?,
                info,
                &fact.id,
                name,
                &entry.program[name],
            ));
            let (kernel, compilation) =
                if let Some(index) = self.entries.iter().position(|(id, _)| id == &key) {
                    (
                        self.entries.remove(index).expect("active JIT entry").1,
                        None,
                    )
                } else {
                    let plan = Rc::new(entry.numeric_plan(name)?);
                    let (kernel, elapsed) = engine.jit(plan)?;
                    (kernel, Some(elapsed))
                };
            let output = kernel.evaluate(args);
            // A call with invalid arguments is independent of code validity.
            self.entries.push_front((key.clone(), kernel));
            self.entries.truncate(MAX_JITS);
            let value = output?;
            Ok(json!({
                "name":name,"id":fact.id,"backend":info,"result":value,
                "bits":format!("{:016x}",value.to_bits()),
                "cache":{"hit":compilation.is_none(),"key":key},
                "compilation":compilation
            }))
        }
    }

    impl Cache {
        pub fn object(
            &mut self,
            entry: &ProgramEntry,
            name: &str,
            backend: Backend,
            target: &str,
        ) -> VizResult<(Rc<[u8]>, Value)> {
            let engine = generator(backend)?;
            let info = engine.info(target).map_err(|_| {
                Diagnostic::new(
                    "E_TARGET",
                    "expected aarch64-unknown-linux-gnu or x86_64-unknown-linux-gnu",
                )
            })?;
            let plan = entry.numeric_plan(name)?;
            let key = hash(&("viz-lang:object@1", &info, &plan));
            let (object, compilation) =
                if let Some(index) = self.objects.iter().position(|o| o.key == key) {
                    (
                        self.objects.remove(index).expect("active object entry"),
                        None,
                    )
                } else {
                    let (bytes, elapsed) = engine.object(&plan, target)?;
                    let digest = format!("{:x}", Sha256::digest(&bytes));
                    (
                        Object {
                            key,
                            bytes: Rc::from(bytes),
                            digest,
                        },
                        Some(elapsed),
                    )
                };
            let report = json!({
                "backend":info,"name":name,"id":entry.report.facts[name].id,
                "bytes":object.bytes.len(),"sha256":object.digest,
                "cache":{"hit":compilation.is_none(),"key":object.key},
                "compilation":compilation
            });
            let bytes = Rc::clone(&object.bytes);
            if bytes.len() <= OBJECT_LIMIT {
                self.objects.push_front(object);
                self.objects.truncate(MAX_OBJECTS);
            }
            Ok((bytes, report))
        }
    }
}

pub use implementation::Cache;
