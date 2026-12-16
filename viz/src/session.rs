//! A bounded per-instance cache. A source edit creates a new immutable
//! program. Inputs and solver receipts are never inferred from a cache hit.
use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};
use viz_lang_compiler::*;

pub struct ProgramEntry {
    source: String,
    checkpoint: Checkpoint,
    canonical: OnceCell<Canonical>,
    modules: RefCell<BTreeMap<String, VizResult<Rc<Module>>>>,
    scalars: RefCell<BTreeMap<String, Rc<[u8]>>>,
}
impl std::ops::Deref for ProgramEntry {
    type Target = Resolution;
    fn deref(&self) -> &Resolution {
        self.checkpoint.resolution()
    }
}
pub struct Module {
    pub kernel: GpuKernel,
    pub bytes: Vec<u8>,
}
#[cfg(target_arch = "wasm32")]
pub(crate) fn checked(source: &str) -> VizResult<(Rc<ProgramEntry>, bool)> {
    thread_local! {static PROGRAMS:RefCell<VecDeque<Rc<ProgramEntry>>>=const {RefCell::new(VecDeque::new())};}
    PROGRAMS.with_borrow_mut(|entries| {
        let (program, hit) = check_against(source, entries)?;
        if hit {
            entries.retain(|p| !Rc::ptr_eq(p, &program));
        }
        entries.truncate(7);
        entries.push_front(Rc::clone(&program));
        Ok((program, hit))
    })
}

/// Check against immutable, recent entries in most-recent-first order. The
/// caller controls admission, so a failed native proof never displaces an
/// accepted program or supplies cache evidence to a subsequent check.
pub fn check_against(
    source: &str,
    entries: &VecDeque<Rc<ProgramEntry>>,
) -> VizResult<(Rc<ProgramEntry>, bool)> {
    if let Some(program) = entries.iter().find(|p| p.source == source) {
        return Ok((Rc::clone(program), true));
    }
    if source.len() > 2 * 1024 * 1024 {
        return Err(Diagnostic::new("E_LIMIT", "chart source exceeds 2 MiB"));
    }
    let program = match entries
        .front()
        .and_then(|previous| previous.reparse(source))
    {
        Some(changed) => changed,
        None => parse(source)?,
    };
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
    let checkpoint = Checkpoint::check(
        program,
        &Cached(entries),
        entries.front().map(|p| &p.checkpoint),
    )?;
    let value = Rc::new(ProgramEntry {
        source: source.into(),
        checkpoint,
        canonical: OnceCell::new(),
        modules: RefCell::default(),
        scalars: RefCell::default(),
    });
    Ok((value, false))
}

struct Canonical {
    text: String,
    ranges: Vec<std::ops::Range<usize>>,
}

impl ProgramEntry {
    pub fn numeric_plan(&self, name: &str) -> VizResult<NumericPlan> {
        self.checkpoint.numeric_plan(name)
    }

    pub fn canonical(&self) -> &str {
        &self
            .canonical
            .get_or_init(|| {
                let mut text = String::new();
                let mut ranges = Vec::with_capacity(self.program.len());
                for definition in self.program.values() {
                    if !text.is_empty() {
                        text.push('\n')
                    }
                    let start = text.len();
                    text.push_str(&render_def(definition));
                    ranges.push(start..text.len());
                }
                Canonical { text, ranges }
            })
            .text
    }

    /// A locally checked canonical file has exact, complete definition
    /// boundaries. Reparse one changed definition only when the new file
    /// itself remains canonical. No imports, comments or token joins can
    /// cross the unchanged newlines. Both whole files are below 64 KiB,
    /// hence below the parser's 100,000-token and 1 MiB aggregate limits.
    /// Anything else goes through the full parser, including diagnostics.
    fn reparse(&self, source: &str) -> Option<Program> {
        const LIMIT: usize = 64 * 1024;
        if self.program.len() < 2 || self.source.len() > LIMIT || source.len() > LIMIT {
            return None;
        }
        let previous = self.canonical.get()?;
        if self.source != previous.text {
            return None;
        }
        // Find the definition containing the first differing byte. Account
        // for inserting/deleting bytes before a multibyte character.
        let common = self
            .source
            .bytes()
            .zip(source.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let index = previous.ranges.partition_point(|range| range.end <= common);
        let range = previous.ranges.get(index)?;
        if common < range.start {
            return None;
        }
        let suffix = &self.source[range.end..];
        let text = source.get(range.start..)?.strip_suffix(suffix)?;
        let (name, _) = self.program.iter().nth(index)?;
        let mut single = parse(text).ok()?;
        if single.len() != 1 {
            return None;
        }
        let changed = single.remove(name)?;
        if render_def(&changed) != text {
            return None;
        }
        let mut program = self.program.clone();
        program.insert(name.clone(), changed);
        Some(program)
    }

    /// Scalar Wasm bytes belong to this checked program. The host only sees
    /// an independent copy. Skip retention for unusually large artifacts.
    pub fn scalar(&self, name: &str) -> VizResult<(Rc<[u8]>, bool)> {
        const BUDGET: usize = 1024 * 1024;
        let mut cache = self.scalars.borrow_mut();
        if let Some(bytes) = cache.get(name) {
            return Ok((Rc::clone(bytes), true));
        }
        let bytes: Rc<[u8]> = self.checkpoint.scalar_wasm(name)?.into();
        if bytes.len() <= BUDGET {
            while cache.len() >= 24
                || cache.values().map(|b| b.len()).sum::<usize>() + bytes.len() > BUDGET
            {
                cache.pop_first();
            }
            cache.insert(name.to_owned(), Rc::clone(&bytes));
        }
        Ok((bytes, false))
    }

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
