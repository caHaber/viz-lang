use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use viz_lang::{ChannelEdit, Patch, Store};
use viz_lang_compiler::render;

static NEXT_DB: AtomicU64 = AtomicU64::new(0);

struct Db(PathBuf);

impl Db {
    fn new(label: &str) -> Self {
        let id = NEXT_DB.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "viz-lang-swarm-{}-{label}-{id}.sqlite",
            std::process::id()
        )))
    }
    fn open(&self) -> Store {
        Store::open(&self.0).unwrap()
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_extension("sqlite-wal"));
        let _ = fs::remove_file(self.0.with_extension("sqlite-shm"));
    }
}

const AGENTS: usize = 24;

fn chart(count: usize) -> String {
    let mut source = String::new();
    for i in 0..count {
        source.push_str(&format!("pub chart fleet{i:02}(sample: i64, ms: i64) {{ title \"Fleet\"; axes \"Sample\", \"Latency\"; missing reject; line(to_float(sample), to_float(ms)) as \"S{i:02}\"; }}\n"));
    }
    source
}

fn edit(index: usize, expression: String) -> ChannelEdit {
    ChannelEdit {
        chart: format!("fleet{index:02}"),
        series: format!("S{index:02}"),
        channel: "x".into(),
        expression,
    }
}

fn run_swarm(count: usize, label: &str) -> (Vec<Duration>, usize) {
    let db = Db::new(label);
    let mut seed = db.open();
    seed.init(&chart(count)).unwrap();
    drop(seed);
    let barrier = Arc::new(Barrier::new(count));
    let mut threads = Vec::with_capacity(count);
    for i in 0..count {
        let path = db.0.clone();
        let barrier = barrier.clone();
        threads.push(thread::spawn(move || {
            let mut store = Store::open(path).unwrap();
            let patch = Patch {
                channels: vec![edit(i, format!("to_float(sample) + {}.0", i + 1))],
                ..Patch::put(1, "")
            };
            barrier.wait();
            let started = Instant::now();
            let receipt = store.apply(&patch).unwrap();
            (started.elapsed(), receipt.committed.unwrap())
        }));
    }
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let mut latencies: Vec<_> = results.iter().map(|r| r.0).collect();
    let mut revisions: Vec<_> = results.iter().map(|r| r.1).collect();
    latencies.sort();
    revisions.sort();
    let final_store = db.open();
    let final_snapshot = final_store.snapshot(None).unwrap();
    assert_eq!(final_snapshot.revision, (count + 1) as i64);
    assert_eq!(final_snapshot.program.len(), count);
    assert_eq!(revisions, (2..=count as i64 + 1).collect::<Vec<_>>());
    let source = render(&final_snapshot.program);
    for i in 0..count {
        assert!(source.contains(&format!("fleet{i:02}")));
        assert!(source.contains(&format!("+ {}.0", i + 1)));
    }
    (latencies, results.len())
}

#[test]
fn concurrent_independent_chart_edits_all_rebase_from_one_base() {
    let (_, commits) = run_swarm(AGENTS, "correctness");
    assert_eq!(commits, AGENTS);
}

#[test]
fn same_channel_race_has_one_commit_and_one_stale_failure() {
    let db = Db::new("conflict");
    let mut seed = db.open();
    seed.init(&chart(1)).unwrap();
    drop(seed);
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = (0..2)
        .map(|i| {
            let path = db.0.clone();
            let barrier = barrier.clone();
            thread::spawn(move || {
                let mut store = Store::open(path).unwrap();
                let patch = Patch {
                    channels: vec![edit(0, format!("to_float(sample) + {}.0", i + 1))],
                    ..Patch::put(1, "")
                };
                barrier.wait();
                store.apply(&patch).map(|r| r.committed)
            })
        })
        .collect();
    let results: Vec<_> = workers.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_ok_and(Option::is_some))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_err_and(|e| e.code == "E_STALE"))
            .count(),
        1
    );
    assert_eq!(db.open().snapshot(None).unwrap().revision, 2);
}

#[test]
fn stale_dependency_read_is_rejected_across_independent_handles() {
    let db = Db::new("dependency");
    let mut seed = db.open();
    seed.init("fn source() -> i64 { 1 } fn spare() -> i64 { 0 }")
        .unwrap();
    drop(seed);
    let published = Arc::new(Barrier::new(2));
    let writer = {
        let path = db.0.clone();
        let published = published.clone();
        thread::spawn(move || {
            let mut store = Store::open(path).unwrap();
            let result = store
                .apply(&Patch::put(1, "fn source() -> i64 { 2 }"))
                .unwrap();
            published.wait();
            result.committed
        })
    };
    let reader = {
        let path = db.0.clone();
        let published = published.clone();
        thread::spawn(move || {
            let mut store = Store::open(path).unwrap();
            let mut patch = Patch::put(1, "fn observed() -> i64 { source() }");
            patch.read.insert("source".into());
            published.wait();
            store.apply(&patch).unwrap_err().code
        })
    };
    assert_eq!(writer.join().unwrap(), Some(2));
    assert_eq!(reader.join().unwrap(), "E_STALE");
    assert_eq!(db.open().snapshot(None).unwrap().revision, 2);
}

#[test]
fn disjoint_source_edits_cannot_jointly_break_a_law() {
    let db = Db::new("law");
    let mut seed = db.open();
    seed.init("fn left() -> i64 { 40 } fn right() -> i64 { 40 } pub fn total() -> i64 { left() + right() } law ceiling() { total() <= 100 }").unwrap();
    drop(seed);
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = ["fn left() -> i64 { 60 }", "fn right() -> i64 { 60 }"]
        .into_iter()
        .map(|source| {
            let path = db.0.clone();
            let barrier = barrier.clone();
            let source = source.to_owned();
            thread::spawn(move || {
                let mut store = Store::open(path).unwrap();
                let patch = Patch::put(1, source);
                barrier.wait();
                store.apply(&patch).map(|r| r.committed)
            })
        })
        .collect();
    let results: Vec<_> = workers.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_ok_and(Option::is_some))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_err_and(|e| e.code == "E_LAW"))
            .count(),
        1
    );
    let snapshot = db.open().snapshot(None).unwrap();
    assert_eq!(snapshot.revision, 2);
    assert!(render(&snapshot.program).contains("60"));
}

#[test]
#[ignore = "release-mode contention/throughput measurement"]
fn stress_benchmark_32_agents() {
    let started = Instant::now();
    let (latencies, commits) = run_swarm(32, "benchmark");
    let percentile = |p: usize| latencies[(latencies.len() - 1) * p / 100];
    let elapsed = started.elapsed();
    eprintln!(
        "agents={commits} elapsed={elapsed:?} throughput={:.1}/s p50={:?} p95={:?}",
        commits as f64 / elapsed.as_secs_f64(),
        percentile(50),
        percentile(95)
    );
}
