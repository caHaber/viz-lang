//! Review the exact input slots of two checked JSON snapshots locally.
//! Reports contain counts and positions, with no cell values or category names.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use viz_lang_compiler::{Diagnostic, VizResult};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotInput {
    json: String,
    pub(crate) data_id: String,
}

impl SnapshotInput {
    pub(crate) fn checked_rows(&self) -> VizResult<(Vec<Value>, Vec<String>)> {
        let invalid = |message| Diagnostic::new("E_SNAPSHOT_DATA", message);
        let (format, rows, categories): (String, Vec<Value>, Vec<String>) =
            serde_json::from_str(&self.json)
                .map_err(|_| invalid("expected original Studio JSON input"))?;
        if format != "viz-lang-data-1"
            || crate::expectation::dataset_id(&rows, &categories) != self.data_id
        {
            return Err(invalid("Studio snapshot data differs from its fingerprint"));
        }
        Ok((rows, categories))
    }
}

const MAX_BYTES: usize = 1_048_576;
const MAX_ROWS: usize = 20_000;
const MAX_CATEGORY_SLOTS: usize = 2_000;
const MAX_POSITIONS: usize = 8;
const BUDGET_REASON: &str =
    "Data exceeds the review limit of 1 MiB, 20,000 rows or 2,000 category slots per snapshot.";

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum DataRevisionReview {
    Compared {
        rows: SlotChanges,
        categories: Box<CategoryChanges>,
    },
    Unavailable {
        unavailable: &'static str,
    },
}

#[derive(Debug, Serialize)]
pub struct SlotChanges {
    pub before: usize,
    pub after: usize,
    pub changed: Positions,
    pub removed: Positions,
    pub added: Positions,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryChanges {
    #[serde(flatten)]
    pub slots: SlotChanges,
    pub keys_removed: Positions,
    pub keys_added: Positions,
}

#[derive(Debug, Default, Serialize)]
pub struct Positions {
    pub count: usize,
    pub sample: Vec<usize>,
}

impl Positions {
    fn push(&mut self, position: usize) {
        self.count += 1;
        if self.sample.len() < MAX_POSITIONS {
            self.sample.push(position);
        }
    }

    fn collect(positions: impl Iterator<Item = usize>) -> Self {
        let mut out = Self::default();
        positions.for_each(|position| out.push(position));
        out
    }
}

impl SlotChanges {
    fn new(before: usize, after: usize, changed: Positions) -> Self {
        let shared = before.min(after);
        Self {
            before,
            after,
            changed,
            removed: Positions::collect(shared..before),
            added: Positions::collect(shared..after),
        }
    }
}

/// Compares canonical checked input rows at their zero-based ordinals.
/// Inserting a row can change every following slot. Category key additions
/// and removals count each distinct key once and report its first slot.
/// This review does not infer row identities after filtering or layout.
pub fn review_data(before: &SnapshotInput, after: &SnapshotInput) -> VizResult<DataRevisionReview> {
    let over_budget = || DataRevisionReview::Unavailable {
        unavailable: BUDGET_REASON,
    };
    if before.json.len() > MAX_BYTES || after.json.len() > MAX_BYTES {
        return Ok(over_budget());
    }
    let (old_rows, old_categories) = before.checked_rows()?;
    let (new_rows, new_categories) = after.checked_rows()?;
    if old_rows.len().max(new_rows.len()) > MAX_ROWS
        || old_categories.len().max(new_categories.len()) > MAX_CATEGORY_SLOTS
    {
        return Ok(over_budget());
    }

    let changed = changed_rows(&old_rows, &new_rows)?;
    let category_changes = Positions::collect(
        old_categories
            .iter()
            .zip(&new_categories)
            .enumerate()
            .filter_map(|(index, (old, new))| (old != new).then_some(index)),
    );
    Ok(DataRevisionReview::Compared {
        rows: SlotChanges::new(old_rows.len(), new_rows.len(), changed),
        categories: Box::new(CategoryChanges {
            slots: SlotChanges::new(old_categories.len(), new_categories.len(), category_changes),
            keys_removed: missing_keys(&old_categories, &new_categories),
            keys_added: missing_keys(&new_categories, &old_categories),
        }),
    })
}

fn changed_rows(before: &[Value], after: &[Value]) -> VizResult<Positions> {
    let invalid = |_| Diagnostic::new("E_SNAPSHOT_DATA", "could not compare pinned JSON rows");
    let (mut old_bytes, mut new_bytes) = (Vec::new(), Vec::new());
    let mut changed = Positions::default();
    for (index, (old, new)) in before.iter().zip(after).enumerate() {
        old_bytes.clear();
        new_bytes.clear();
        // Value equality would collapse signed zero. Keep the same serde
        // representation used by the canonical dataset fingerprint.
        serde_json::to_writer(&mut old_bytes, old).map_err(invalid)?;
        serde_json::to_writer(&mut new_bytes, new).map_err(invalid)?;
        if old_bytes != new_bytes {
            changed.push(index);
        }
    }
    Ok(changed)
}

fn missing_keys(here: &[String], there: &[String]) -> Positions {
    let mut seen: HashSet<&str> = there.iter().map(String::as_str).collect();
    Positions::collect(
        here.iter()
            .enumerate()
            .filter_map(|(index, key)| seen.insert(key.as_str()).then_some(index)),
    )
}
