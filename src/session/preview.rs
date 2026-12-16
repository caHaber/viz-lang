//! A private typed edit against an already accepted immutable program.
use super::{Accepted, Session};
use serde_json::{Value, json};
use std::{collections::VecDeque, rc::Rc};
use viz_lang_compiler::{self as compiler, CHECKER, Diagnostic, VizResult, editor, prove};
use viz_runtime::session::{self, ProgramEntry};

impl Session {
    pub(super) fn preview(
        &mut self,
        program: &str,
        name: &str,
        edits: &[editor::FieldEdit],
    ) -> VizResult<Value> {
        let index = self.program_index(program)?;
        let base = &self.programs[index].entry;
        let edited = editor::edit(&base.program, &base.report.facts, name, edits)?;
        let original = &base.program[name];
        let candidate = &edited[name];
        // Requirements and contracts stay bound to the original definition.
        // The editor is the authority on which implementation fields exist.
        if original.name != candidate.name
            || original.params != candidate.params
            || original.ret != candidate.ret
            || original.needs != candidate.needs
            || original.requires != candidate.requires
            || original.ensures != candidate.ensures
            || original.kind() != candidate.kind()
            || original.public != candidate.public
        {
            return Err(Diagnostic::new(
                "E_EDIT",
                "typed preview must preserve the checked signature and contract",
            )
            .at(name));
        }
        let (entry, reused) = if edited == base.program {
            (Rc::clone(base), true)
        } else {
            let source = compiler::render(&edited);
            let previous: VecDeque<Rc<ProgramEntry>> = std::iter::once(Rc::clone(base))
                .chain(
                    self.programs
                        .iter()
                        .enumerate()
                        .filter(|(other, _)| *other != index)
                        .map(|(_, item)| Rc::clone(&item.entry)),
                )
                .collect();
            let (next, hit) = session::check_against(&source, &previous)?;
            if next.program != edited {
                return Err(Diagnostic::new(
                    "E_PROJECTION",
                    "edit cannot round-trip through source",
                )
                .at(name));
            }
            (next, hit)
        };
        let id = self.program_id(&entry);
        let facts = &entry.report.facts;

        let before = compiler::visual_graph(&base.program, &base.report.facts, name)?;
        let after = compiler::visual_graph(&entry.program, facts, name)?;
        let changes: Vec<_> = compiler::classify_changes(&before, &after)
            .into_iter()
            .filter(|change| change.change != compiler::ChangeKind::Unchanged)
            .collect();
        let affected: Vec<_> = facts
            .iter()
            .filter_map(|(symbol, fact)| {
                (base.report.facts.get(symbol).map(|before| &before.id) != Some(&fact.id))
                    .then_some(symbol)
            })
            .collect();
        let fields = editor::fields(&entry.program, facts, name)?;
        // Incremental type evidence never substitutes for a solver proof.
        let proofs = prove::chart_gate(&entry.program, facts, self)?;
        let mut laws = entry.report.laws.clone();
        if reused {
            for law in laws.values_mut() {
                law.reused = true;
            }
        }
        let reply = json!({
            "program":id,"base_program":program,"checker":&*CHECKER,"name":name,
            "source":entry.canonical(),"before":before.root,"after":after.root,
            "changes":changes,"affected":affected,"fields":fields,"calls":facts[name].calls,
            "laws":laws,"proofs":proofs,"cache":{"program":reused},
            "checked":if reused {&[][..]} else {entry.report.checked.as_slice()},
            "reused_types":if reused {entry.program.len()} else {entry.report.reused.len()},
        });
        if id != program {
            // Keep both the base and the candidate usable even when the base
            // was oldest in the bounded handle cache. Refusals never move it.
            let accepted_base = self.programs.remove(index).expect("active preview base");
            self.programs.push_front(accepted_base);
            self.remember(Accepted { id, entry, proofs });
        }
        Ok(reply)
    }
}
