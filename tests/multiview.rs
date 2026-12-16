use serde_json::json;
use std::{
    path::PathBuf,
    sync::{Arc, Barrier},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use viz_lang::{Patch, Store, multiview, replay};
use viz_lang_compiler::editor::{FieldEdit, fields};

const SOURCE: &str = include_str!("../examples/statistics/multiview.viz");
const REQUIREMENTS: &str = include_str!("../examples/statistics/multiview-requirements.json");
const PAIR: &str = "station_shift";

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = PathBuf::from("target").join(format!("multiview-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn open(&self) -> Store {
        Store::open(self.0.join("state.sqlite")).unwrap()
    }
    fn table_counts(&self) -> Vec<i64> {
        let conn = rusqlite::Connection::open(self.0.join("state.sqlite")).unwrap();
        [
            "revision",
            "binding",
            "evidence",
            "revision_evidence",
            "target_cache",
            "projection_cost",
            "comparison_fixture",
        ]
        .iter()
        .map(|table| {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        })
        .collect()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn init(store: &mut Store) {
    assert_eq!(store.init(SOURCE).unwrap().committed, Some(1));
    let requirements = serde_json::from_str(REQUIREMENTS).unwrap();
    assert_eq!(store.apply(&requirements).unwrap().committed, Some(2));
}

fn edit(store: &Store, chart: &str, id: &str, value: &str) -> Patch {
    let snapshot = store.snapshot(None).unwrap();
    let field = fields(&snapshot.program, &snapshot.facts, chart)
        .unwrap()
        .into_iter()
        .find(|field| field.id == id)
        .unwrap();
    let mut patch = Patch::put(snapshot.revision, "");
    patch.fields.insert(
        chart.into(),
        vec![FieldEdit {
            id: field.id,
            hash: field.hash,
            value: json!(value),
        }],
    );
    patch
}

#[test]
fn exported_requirements_bind_both_views_even_on_the_same_revision() {
    let project = Project::new();
    let mut store = project.open();
    init(&mut store);
    let snapshot = store.snapshot(None).unwrap();
    let packet = multiview::packet(&snapshot, PAIR).unwrap();
    assert_eq!(
        packet.chart_requirements,
        packet
            .evidence
            .charts
            .clone()
            .map(|chart| snapshot.chart_rules_id(&chart))
    );
    let patch = edit(&store, "morning", "marks/0/y", "temperature + 1.0");
    let guarded = store.guard_comparison(PAIR, &patch, true).unwrap();
    let original = project.table_counts();
    let mut legacy = guarded.clone();
    legacy.comparison.as_mut().unwrap().chart_requirements = None;
    store.preview(&legacy).unwrap();
    for i in 0..2 {
        let mut edited = guarded.clone();
        let rules = edited
            .comparison
            .as_mut()
            .unwrap()
            .chart_requirements
            .as_mut()
            .unwrap();
        assert_eq!(rules, &packet.chart_requirements);
        rules[i] = "0".repeat(64);
        let error = store.apply(&edited).unwrap_err();
        assert_eq!(error.code, "E_STALE");
        assert_eq!(
            error.details.as_ref().unwrap()["comparison"]["chart"],
            packet.evidence.charts[i]
        );
        assert_eq!(project.table_counts(), original);
    }
    assert_eq!(store.apply(&guarded).unwrap().committed, Some(3));
}

#[test]
fn independently_guarded_edits_publish_atomically_and_report_peer_rebase() {
    let project = Arc::new(Project::new());
    let mut store = project.open();
    init(&mut store);
    let snapshot = store.snapshot(None).unwrap();
    let before = multiview::packet(&snapshot, PAIR).unwrap();
    let transported: multiview::ComparisonFixture =
        serde_json::from_str(&before.fixture_json).unwrap();
    assert_eq!(before.evidence.matched, transported.keys.len());
    assert_eq!(before.evidence.matched, 24);
    assert_eq!(before.evidence.units, ["km", "C"]);
    assert_eq!(before.fields.len(), 2);
    assert!(before.source.contains("morning") && before.source.contains("afternoon"));
    let patches: Vec<_> = ["morning", "afternoon"]
        .into_iter()
        .map(|chart| {
            let patch = edit(&store, chart, "marks/0/y", "temperature + 1.0");
            store.guard_comparison(PAIR, &patch, true).unwrap()
        })
        .collect();
    assert_eq!(store.history().unwrap().len(), 2);
    let barrier = Arc::new(Barrier::new(2));
    let jobs: Vec<_> = patches
        .into_iter()
        .map(|patch| {
            let project = project.clone();
            let barrier = barrier.clone();
            thread::spawn(move || {
                let mut store = project.open();
                barrier.wait();
                store.apply(&patch).unwrap()
            })
        })
        .collect();
    let mut receipts: Vec<_> = jobs.into_iter().map(|job| job.join().unwrap()).collect();
    receipts.sort_by_key(|receipt| receipt.committed);
    assert_eq!(
        receipts
            .iter()
            .map(|receipt| receipt.committed)
            .collect::<Vec<_>>(),
        [Some(3), Some(4)]
    );
    let last = receipts.pop().unwrap();
    let transition = last.comparison_transition.unwrap();
    assert_eq!(transition.inspected, before.evidence.definitions);
    assert_ne!(transition.head_before, transition.inspected);
    assert_eq!(
        transition.checked_after,
        last.comparison_evidence[PAIR].definitions
    );
    assert_eq!(
        last.comparison_evidence[PAIR].fixture,
        before.evidence.fixture
    );
    assert_eq!(
        last.comparison_evidence[PAIR].datasets,
        before.evidence.datasets
    );
    assert_eq!(
        last.comparison_evidence[PAIR].membership,
        before.evidence.membership
    );
}

#[test]
fn overlapping_edits_unsafe_peer_reads_and_bad_after_ids_leave_no_changes() {
    let project = Project::new();
    let mut store = project.open();
    init(&mut store);
    let a = edit(&store, "morning", "marks/0/y", "temperature + 2.0");
    let overlap = edit(&store, "morning", "marks/0/x", "distance + 1.0");
    let peer = edit(&store, "afternoon", "marks/0/y", "temperature + 2.0");
    let mut reader = peer.clone();
    reader.read.insert("morning".into());
    let mut both = a.clone();
    both.fields.extend(peer.fields.clone());
    let mut forged = store.guard_comparison(PAIR, &both, true).unwrap();
    let transition = store.apply(&forged).unwrap().comparison_transition.unwrap();
    assert_ne!(transition.inspected[0], transition.checked_after[0]);
    assert_ne!(transition.inspected[1], transition.checked_after[1]);
    assert_eq!(store.snapshot(None).unwrap().revision, 3);
    // Exercise actual stale and forged publication against a fresh base.
    let reject_project = Project::new();
    let mut store = reject_project.open();
    init(&mut store);
    forged.comparison.as_mut().unwrap().after[1].clear();
    let state = reject_project.table_counts();
    assert_eq!(store.apply(&forged).unwrap_err().code, "E_PREVIEW");
    assert_eq!(reject_project.table_counts(), state);

    let guarded_a = store.guard_comparison(PAIR, &a, true).unwrap();
    let rejected = [
        store.guard_comparison(PAIR, &overlap, true).unwrap(),
        store.guard_comparison(PAIR, &peer, false).unwrap(),
        store.guard_comparison(PAIR, &reader, true).unwrap(),
    ];
    assert_eq!(store.apply(&guarded_a).unwrap().committed, Some(3));
    let state = reject_project.table_counts();
    for patch in rejected {
        assert_eq!(store.apply(&patch).unwrap_err().code, "E_STALE");
        assert_eq!(reject_project.table_counts(), state);
    }
}

#[test]
fn requirements_guard_units_keys_and_dataset_identity_across_replay() {
    let mut store = Store::open(":memory:").unwrap();
    init(&mut store);
    let snapshot = store.snapshot(None).unwrap();
    let old = replay::manifest(&snapshot).unwrap();
    assert!(
        !serde_json::to_string(&old)
            .unwrap()
            .contains("station.morning.synthetic")
    );
    let peer = edit(&store, "afternoon", "marks/0/y", "temperature + 2.0");
    let guarded = store.guard_comparison(PAIR, &peer, true).unwrap();

    let mut units = edit(&store, "morning", "presentation/units", r#""m", "C""#);
    assert_eq!(store.apply(&units).unwrap_err().code, "E_COMPARE_UNIT");
    units
        .fields
        .extend(edit(&store, "afternoon", "presentation/units", r#""m", "C""#).fields);
    let units = store.apply(&units).unwrap_err();
    assert_eq!(units.code, "E_COMPARE_UNIT");
    assert_eq!(units.details.unwrap()["expected"], json!(["km", "C"]));
    let mut hide = edit(&store, "morning", "marks/0/when", "distance > 0.0");
    hide.fields
        .extend(edit(&store, "afternoon", "marks/0/when", "distance > 0.0").fields);
    let missing = store.apply(&hide).unwrap_err();
    assert_eq!(missing.code, "E_COMPARE_FIXTURE");
    let details = missing.details.unwrap();
    assert_eq!(
        details["expected_count"],
        snapshot.comparison_fixtures[PAIR].keys.len()
    );
    assert!(details["first_missing"].is_string());
    assert_eq!(details["only_left"], 0);
    assert_eq!(details["only_right"], 0);

    let mut update = Patch::put(2, "");
    let mut fixture = snapshot.comparison_fixtures[PAIR].clone();
    fixture.spec.right.rows[0]["temperature"] = json!(18.0);
    fixture.spec.right.rows[1]["distance"] = json!(-0.0);
    update
        .comparison_fixtures
        .insert(PAIR.into(), Some(fixture));
    assert_eq!(store.apply(&update).unwrap_err().code, "E_POLICY");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
    update.mode = viz_lang::Mode::Requirements;
    update.reason = "Replace the evening measurements explicitly".into();
    assert_eq!(store.apply(&update).unwrap().committed, Some(3));

    assert_eq!(store.apply(&guarded).unwrap_err().code, "E_STALE");
    let current = store.snapshot(None).unwrap();
    let packet = multiview::packet(&current, PAIR).unwrap();
    let transported: multiview::ComparisonFixture =
        serde_json::from_str(&packet.fixture_json).unwrap();
    assert_eq!(
        transported.spec.right.rows[1]["distance"]
            .as_f64()
            .unwrap()
            .to_bits(),
        (-0.0f64).to_bits()
    );
    assert_eq!(transported.identity(), packet.evidence.fixture);
    assert_eq!(
        replay::replay(&current, &old).unwrap_err().details.unwrap()["section"],
        "comparisons"
    );
    assert!(replay::replay(&snapshot, &old).is_ok());
}

#[test]
fn guarded_field_patch_cannot_carry_another_edit_operation() {
    let project = Project::new();
    let mut store = project.open();
    init(&mut store);
    let edit = edit(&store, "morning", "marks/0/y", "temperature + 1.0");
    let guarded = store.guard_comparison(PAIR, &edit, true).unwrap();
    let encoded = serde_json::to_value(&guarded).unwrap();
    let state = project.table_counts();
    for (operation, value) in [
        ("put", json!("fn outside()->bool {true}")),
        ("remove", json!(["afternoon"])),
        ("rename", json!({"afternoon":"relocated"})),
        ("bodies", json!({"afternoon":"true"})),
        (
            "channels",
            json!([{"chart":"afternoon","series":"Station","channel":"x","expression":"distance + 4.0"}]),
        ),
        ("compute", json!({"afternoon":"reference"})),
        ("fields", json!({"morning":[]})),
        ("comparison_fixtures", json!({PAIR: null})),
    ] {
        let mut draft = encoded.clone();
        draft[operation] = value;
        let request: Patch = serde_json::from_value(draft).unwrap();
        assert_eq!(
            store.apply(&request).unwrap_err().code,
            "E_PATCH",
            "{operation}"
        );
        assert_eq!(project.table_counts(), state, "{operation}");
    }
}

#[test]
fn unrelated_requirements_rebase_without_rechecking_existing_pair() {
    let mut store = Store::open(":memory:").unwrap();
    let extra = SOURCE
        .replace("morning", "control_morning")
        .replace("afternoon", "control_afternoon");
    store.init(&format!("{SOURCE}\n{extra}")).unwrap();
    let requirements: Patch = serde_json::from_str(REQUIREMENTS).unwrap();
    let pinned = store.apply(&requirements).unwrap();
    assert!(!pinned.comparison_evidence[PAIR].reused);
    let field = edit(&store, "morning", "marks/0/y", "temperature + 1.0");
    let pending = store.guard_comparison(PAIR, &field, false).unwrap();

    let base = store.snapshot(None).unwrap();
    let mut control = base.comparison_fixtures[PAIR].clone();
    control.datasets = ["control-morning".into(), "control-afternoon".into()];
    control.spec.left.chart = "control_morning".into();
    control.spec.right.chart = "control_afternoon".into();
    let mut patch = Patch::put(2, "");
    patch.mode = viz_lang::Mode::Requirements;
    patch.reason = "Pin the independent control comparison".into();
    patch
        .comparison_fixtures
        .insert("control".into(), Some(control));
    let control = store.apply(&patch).unwrap();
    assert_eq!(control.committed, Some(3));
    assert_eq!(
        control.comparison_evidence[PAIR].key,
        pinned.comparison_evidence[PAIR].key
    );
    assert!(control.comparison_evidence[PAIR].reused);
    assert!(!control.comparison_evidence["control"].reused);

    let committed = store.apply(&pending).unwrap();
    assert_eq!(committed.committed, Some(4));
    assert!(committed.comparison_evidence["control"].reused);
    assert!(!committed.comparison_evidence[PAIR].reused);
}

#[test]
fn pair_cache_round_trips_exact_json_numbers_and_stale_previews_are_read_only() {
    let project = Project::new();
    let mut store = project.open();
    init(&mut store);
    let baseline = store.snapshot(None).unwrap();
    let baseline_fixture = baseline.comparison_fixtures[PAIR].clone();
    let original_value = baseline_fixture.spec.right.rows[1]["distance"].clone();
    assert!(original_value.is_i64());
    let original = multiview::packet(&baseline, PAIR).unwrap().evidence;
    let change = edit(&store, "afternoon", "marks/0/y", "temperature + 0.5");
    let original_guard = store.guard_comparison(PAIR, &change, true).unwrap();

    let mut prior_key = original.key.clone();
    for (index, sample) in [json!(0.0), json!(-0.0), original_value]
        .into_iter()
        .enumerate()
    {
        drop(store);
        store = project.open();
        let revision = 2 + index as i64;
        let verify_cache = store.preview(&Patch::put(revision, "")).unwrap();
        assert_eq!(verify_cache.comparison_evidence[PAIR].key, prior_key);
        assert!(verify_cache.comparison_evidence[PAIR].reused);

        let mut fixture = baseline_fixture.clone();
        fixture.spec.right.rows[1]["distance"] = sample;
        let mut requirements = Patch::put(revision, "");
        requirements.mode = viz_lang::Mode::Requirements;
        requirements.reason = "Check exact input encoding through a restart".into();
        requirements
            .comparison_fixtures
            .insert(PAIR.into(), Some(fixture));
        let original_state = project.table_counts();
        let first = store.preview(&requirements).unwrap();
        let second = store.preview(&requirements).unwrap();
        let planned = &first.comparison_evidence[PAIR];
        assert_eq!(planned, &second.comparison_evidence[PAIR]);
        assert_eq!(project.table_counts(), original_state);
        assert_ne!(planned.key, prior_key);
        assert_eq!(planned.reused, index == 2);
        assert_eq!(planned.datasets[1] == original.datasets[1], index == 2);
        let applied = store.apply(&requirements).unwrap();
        assert_eq!(applied.committed, Some(revision + 1));
        assert_eq!(applied.comparison_evidence[PAIR], *planned);
        prior_key = planned.key.clone();

        drop(store);
        store = project.open();
        let reopened = store.snapshot(None).unwrap();
        let packet = multiview::packet(&reopened, PAIR).unwrap();
        assert_eq!(packet.evidence.key, prior_key);
        let state = project.table_counts();
        for _ in 0..2 {
            if index < 2 {
                let stale = store.preview(&original_guard).unwrap_err();
                assert_eq!(stale.code, "E_STALE");
                assert_eq!(
                    stale.details.unwrap()["comparison"]["head_datasets"],
                    json!(planned.datasets)
                );
            } else {
                // Restoring the exact inputs makes the old guard applicable again.
                assert_eq!(store.preview(&original_guard).unwrap().committed, None);
            }
            assert_eq!(project.table_counts(), state);
        }
    }
}
