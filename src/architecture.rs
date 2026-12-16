//! Versioned architecture checks over the resolved definitions in a snapshot.
use crate::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::{CHECKER, Diagnostic, Fact, Program, VizResult, hash};

const VERSION: u32 = 1;
const MAX_POLICY_ITEMS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchitecturePolicy {
    #[serde(default = "policy_version")]
    pub version: u32,
    #[serde(default)]
    pub groups: BTreeMap<String, Group>,
    #[serde(default)]
    pub allow: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    pub signatures: BTreeMap<String, String>,
    #[serde(default)]
    pub placement: BTreeMap<String, String>,
    #[serde(default)]
    pub duplicates: DuplicatePolicy,
}

fn policy_version() -> u32 {
    VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default)]
    pub definitions: BTreeSet<String>,
    #[serde(default)]
    pub prefixes: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicatePolicy {
    #[default]
    Allow,
    Forbid,
}

#[derive(Debug, Serialize)]
pub struct ArchitectureAudit {
    pub revision: i64,
    pub checker: String,
    pub policy_id: String,
    pub passed: bool,
    pub checked_definitions: usize,
    pub checked_edges: usize,
    pub classification: BTreeMap<String, String>,
    pub violations: Vec<Violation>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Violation {
    Unassigned {
        definition: String,
    },
    AmbiguousGroup {
        definition: String,
        groups: Vec<String>,
    },
    Signature {
        definition: String,
        expected: String,
        actual: Option<String>,
        public: bool,
    },
    Placement {
        definition: String,
        expected: String,
        actual: Option<String>,
    },
    ForbiddenDependency {
        caller: String,
        callee: String,
        from_group: String,
        to_group: String,
    },
    DuplicateDefinition {
        id: String,
        definitions: Vec<String>,
    },
}

fn invalid(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_ARCH_POLICY", message)
}

impl ArchitecturePolicy {
    fn validate(&self) -> VizResult<()> {
        if self.version != VERSION {
            return Err(invalid(format!(
                "unsupported policy version {}",
                self.version
            )));
        }
        let items = self.groups.len()
            + self.allow.len()
            + self.signatures.len()
            + self.placement.len()
            + self
                .groups
                .values()
                .map(|g| g.definitions.len() + g.prefixes.len())
                .sum::<usize>()
            + self.allow.values().map(BTreeSet::len).sum::<usize>();
        if items > MAX_POLICY_ITEMS {
            return Err(invalid(format!("policy exceeds {MAX_POLICY_ITEMS} items")));
        }
        if items == 0 && self.duplicates == DuplicatePolicy::Allow {
            return Err(invalid(
                "policy needs at least one architecture requirement",
            ));
        }
        for (name, group) in &self.groups {
            let selectors = group.definitions.iter().chain(&group.prefixes);
            if !valid_name(name)
                || (group.definitions.is_empty() && group.prefixes.is_empty())
                || selectors.into_iter().any(|selector| !valid_name(selector))
            {
                return Err(invalid("group needs a name and nonempty selectors").at(name));
            }
        }
        for (from, targets) in &self.allow {
            if !self.groups.contains_key(from)
                || targets
                    .iter()
                    .any(|target| !self.groups.contains_key(target))
            {
                return Err(invalid("dependency permission names an unknown group").at(from));
            }
        }
        for (definition, group) in &self.placement {
            if !valid_name(definition) || !self.groups.contains_key(group) {
                return Err(
                    invalid("placement needs a definition name and an existing group")
                        .at(definition),
                );
            }
        }
        for (definition, signature) in &self.signatures {
            if !valid_name(definition) || signature.trim().is_empty() {
                return Err(invalid(
                    "signature pin needs a definition name and a checked signature",
                )
                .at(definition));
            }
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.trim() == name && !name.chars().any(char::is_control)
}

impl Group {
    fn matches(&self, name: &str) -> bool {
        self.definitions.contains(name)
            || self.prefixes.iter().any(|prefix| name.starts_with(prefix))
    }
}

/// Inspect a checked snapshot and return every policy violation in stable order.
pub fn audit(snapshot: &Snapshot, policy: &ArchitecturePolicy) -> VizResult<ArchitectureAudit> {
    evaluate(
        snapshot.revision,
        &snapshot.checker,
        &snapshot.program,
        &snapshot.facts,
        policy,
    )
}

impl ArchitecturePolicy {
    pub fn id(&self) -> String {
        hash(&("viz-architecture-policy", self))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ArchitectureChange {
    Set(ArchitecturePolicy),
    Remove,
}

/// Validate the graph inside the same transaction as publication. The
/// revision in violation reports identifies the head used for the check.
pub fn enforce(
    revision: i64,
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    policy: Option<&ArchitecturePolicy>,
) -> VizResult<Option<String>> {
    let Some(policy) = policy else {
        return Ok(None);
    };
    let result = evaluate(revision, &CHECKER, program, facts, policy)?;
    if !result.passed {
        return Err(Diagnostic::new(
            "E_ARCHITECTURE",
            "candidate violates the project architecture",
        )
        .details(serde_json::json!(result))
        .hint("Inspect the affected definitions and the current project rules"));
    }
    Ok(Some(result.policy_id))
}

fn evaluate(
    revision: i64,
    checker: &str,
    program: &Program,
    facts: &BTreeMap<String, Fact>,
    policy: &ArchitecturePolicy,
) -> VizResult<ArchitectureAudit> {
    policy.validate()?;
    if checker != *CHECKER
        || program.is_empty()
        || !program.keys().eq(facts.keys())
        || facts
            .values()
            .any(|fact| fact.calls.iter().any(|name| !facts.contains_key(name)))
    {
        return Err(Diagnostic::new(
            "E_ARCH_SNAPSHOT",
            "architecture audit requires a snapshot checked by this compiler",
        ));
    }
    let mut violations = Vec::new();
    let mut classification = BTreeMap::new();
    let mut checked_edges = 0;
    if !policy.groups.is_empty() {
        for name in facts.keys() {
            let groups: Vec<_> = policy
                .groups
                .iter()
                .filter_map(|(group, selectors)| selectors.matches(name).then_some(group.clone()))
                .collect();
            match groups.as_slice() {
                [] => violations.push(Violation::Unassigned {
                    definition: name.clone(),
                }),
                [group] => {
                    classification.insert(name.clone(), group.clone());
                }
                _ => violations.push(Violation::AmbiguousGroup {
                    definition: name.clone(),
                    groups,
                }),
            }
        }
        for (caller, fact) in facts {
            let Some(from) = classification.get(caller) else {
                continue;
            };
            for callee in &fact.calls {
                let Some(to) = classification.get(callee) else {
                    continue;
                };
                checked_edges += 1;
                if from != to
                    && !policy
                        .allow
                        .get(from)
                        .is_some_and(|targets| targets.contains(to))
                {
                    violations.push(Violation::ForbiddenDependency {
                        caller: caller.clone(),
                        callee: callee.clone(),
                        from_group: from.clone(),
                        to_group: to.clone(),
                    });
                }
            }
        }
    }
    for (name, signature) in &policy.signatures {
        let actual = facts.get(name).map(|fact| &fact.signature);
        let public = program
            .get(name)
            .is_some_and(|definition| definition.public);
        if !public || actual != Some(signature) {
            violations.push(Violation::Signature {
                definition: name.clone(),
                expected: signature.clone(),
                actual: actual.cloned(),
                public,
            });
        }
    }
    for (name, group) in &policy.placement {
        let actual = classification.get(name);
        if actual != Some(group) {
            violations.push(Violation::Placement {
                definition: name.clone(),
                expected: group.clone(),
                actual: actual.cloned(),
            });
        }
    }
    if policy.duplicates == DuplicatePolicy::Forbid {
        let mut definitions = BTreeMap::<_, Vec<_>>::new();
        for (name, fact) in facts {
            definitions.entry(&fact.id).or_default().push(name.clone());
        }
        for (id, duplicates) in definitions {
            if duplicates.len() > 1 {
                violations.push(Violation::DuplicateDefinition {
                    id: id.clone(),
                    definitions: duplicates,
                });
            }
        }
    }
    Ok(ArchitectureAudit {
        revision,
        checker: checker.into(),
        policy_id: policy.id(),
        passed: violations.is_empty(),
        checked_definitions: facts.len(),
        checked_edges,
        classification,
        violations,
    })
}
