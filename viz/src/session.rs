//! A bounded per-instance cache. A source edit creates a new immutable
//! program. Inputs and solver receipts are never inferred from a cache hit.
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};
use viz_lang_compiler::*;

pub struct ProgramEntry {
    source: String,
    pub program: Program,
    pub report: Report,
    modules: RefCell<BTreeMap<String, VizResult<Rc<Module>>>>,
}
pub struct Module {
    pub kernel: GpuKernel,
    pub bytes: Vec<u8>,
}
thread_local! {static PROGRAMS:RefCell<VecDeque<Rc<ProgramEntry>>>=const {RefCell::new(VecDeque::new())};}

pub fn checked(source: &str) -> VizResult<(Rc<ProgramEntry>, bool)> {
    PROGRAMS.with_borrow_mut(|entries| {
        if let Some(i) = entries.iter().position(|p| p.source == source) {
            let program = entries
                .remove(i)
                .expect("position came from the same deque");
            entries.push_front(program.clone());
            return Ok((program, true));
        }
        if source.len() > 2 * 1024 * 1024 {
            return Err(Diagnostic::new("E_LIMIT", "chart source exceeds 2 MiB"));
        }
        let program = parse(source)?;
        // Evidence is taken only from successful checked entries in this
        // instance. A changed semantic dependency gets a different key.
        struct Cached<'a>(&'a VecDeque<Rc<ProgramEntry>>);
        impl Evidence for Cached<'_> {
            fn contains(&self, key: &str) -> VizResult<bool> {
                Ok(self.0.iter().any(|entry| {
                    entry.report.facts.values().any(|f| f.check_key == key)
                        || entry.report.laws.values().any(|l| l.key == key)
                        || entry.report.portability.values().any(|p| p == key)
                }))
            }
        }
        let report = verify_with(&program, &Cached(entries))?;
        let value = Rc::new(ProgramEntry {
            source: source.into(),
            program,
            report,
            modules: RefCell::default(),
        });
        entries.truncate(7);
        entries.push_front(value.clone());
        Ok((value, false))
    })
}

impl ProgramEntry {
    pub fn module(&self, name: &str) -> VizResult<(Rc<Module>, bool)> {
        let mut map = self.modules.borrow_mut();
        if let Some(cached) = map.get(name) {
            return cached.clone().map(|m| (m, true));
        }
        let built = gpu_kernel(&self.program, &self.report.facts, name).and_then(|kernel| {
            let bytes = kernel.wasm()?;
            Ok(Rc::new(Module { kernel, bytes }))
        });
        if map.len() >= 24 {
            map.pop_first();
        }
        map.insert(name.into(), built.clone());
        built.map(|m| (m, false))
    }
}
