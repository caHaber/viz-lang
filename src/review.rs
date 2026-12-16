//! Opt-in, native before/after measurements for a proposal and one data set.
use crate::{plot::Input, targets::Unit};
use serde_json::{Value, json};
use std::time::Instant;
use viz_lang::{Artifact, Snapshot, prove};
use viz_lang_compiler::*;

fn unit(s: &Snapshot) -> VizResult<Unit> {
    let proofs = prove::chart_gate(&s.program, &s.facts, &())?;
    Ok(Unit {
        program: s.program.clone(),
        report: Report {
            facts: s.facts.clone(),
            ..Default::default()
        },
        proofs,
        revision: Some(s.revision),
        target: None,
    })
}

/// Compare compiler artifact construction and actual queue-complete GPU work.
pub fn compare(before: &Snapshot, after: &Snapshot, chart: &str, data: &str) -> VizResult<Value> {
    let input = Input::load(data)?;
    let mut lanes = serde_json::Map::new();
    for (label, snapshot) in [("before", before), ("after", after)] {
        let Some(def) = snapshot.program.get(chart) else {
            lanes.insert(
                label.into(),
                json!({"status":"unsupported","reason":"chart absent"}),
            );
            continue;
        };
        if !matches!(def.body, Body::Chart(_)) {
            lanes.insert(
                label.into(),
                json!({"status":"unsupported","reason":"target is not a chart"}),
            );
            continue;
        }
        let start = Instant::now();
        let artifact = Artifact::build(&snapshot.program, &snapshot.facts, chart);
        let compile_ms = start.elapsed().as_secs_f64() * 1000.0;
        let artifact = match artifact {
            Ok(a) => a,
            Err(e) => {
                lanes.insert(
                    label.into(),
                    json!({"status":"unsupported","compile_error":e}),
                );
                continue;
            }
        };
        let u = unit(snapshot)?;
        let (kernel, _) = match u.kernel(chart) {
            Ok(k) => k,
            Err(e) => {
                lanes.insert(label.into(),json!({"status":"unsupported","compile":{"ms":compile_ms,"artifact_bytes":artifact.wasm.len()},"reason":e}));
                continue;
            }
        };
        let batch = match input.frame(def)?.pack(def, &kernel) {
            Ok(b) => b,
            Err(e) => {
                lanes.insert(label.into(),json!({"status":"unsupported","compile":{"ms":compile_ms,"artifact_bytes":artifact.wasm.len()},"reason":e}));
                continue;
            }
        };
        let plan = match kernel.plan(
            def,
            &batch.words,
            batch.labels.len(),
            input.categories().is_empty(),
        ) {
            Ok(p) => p,
            Err(e) => {
                lanes.insert(label.into(),json!({"status":"unsupported","compile":{"ms":compile_ms,"artifact_bytes":artifact.wasm.len()},"reason":e}));
                continue;
            }
        };
        if !plan.resident || kernel.stage == Stage::Reduce {
            lanes.insert(label.into(),json!({"status":"unsupported","compile":{"ms":compile_ms,"artifact_bytes":artifact.wasm.len()},"plan":plan,"reason":"native draw comparison requires a resident non-reduction chart"}));
            continue;
        }
        let measured = (|| -> VizResult<Value> {
            let mut rt = pollster::block_on(viz_gpu::Runtime::new())?;
            let adapter =
                json!({"name":rt.adapter.name,"backend":format!("{:?}",rt.adapter.backend)});
            let t = Instant::now();
            let uploaded = rt.upload(&batch.words, kernel.columns)?;
            let upload_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            let resident = rt.dispatch_uploaded(&kernel, &uploaded, None)?;
            rt.wait()?;
            let cold_dispatch_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            if plan.links.is_some() {
                let _ = rt.render_linked_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
            } else {
                let _ = rt.render_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
            }
            rt.wait()?;
            let cold_draw_ms = t.elapsed().as_secs_f64() * 1000.0;
            let mut dispatch = Vec::new();
            let mut draw = Vec::new();
            for _ in 0..3 {
                let t = Instant::now();
                let resident = rt.dispatch_uploaded(&kernel, &uploaded, None)?;
                rt.wait()?;
                dispatch.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = Instant::now();
                if plan.links.is_some() {
                    let _ = rt.render_linked_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
                } else {
                    let _ = rt.render_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
                }
                rt.wait()?;
                draw.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            Ok(
                json!({"status":"measured","adapter":adapter,"input_upload_ms":upload_ms,"cold":{"dispatch_queue_complete_ms":cold_dispatch_ms,"draw_queue_complete_ms":cold_draw_ms},"warm":{"dispatch_queue_complete_ms":dispatch,"draw_queue_complete_ms":draw},"pixel_readback_bytes":0}),
            )
        })();
        let (status, native) = match measured {
            Ok(v) => ("measured", v),
            Err(e) => ("unsupported", json!({"reason":e})),
        };
        lanes.insert(label.into(),json!({"status":status,"compile":{"ms":compile_ms,"artifact_bytes":artifact.wasm.len()},"plan":plan,"native":native}));
    }
    Ok(
        json!({"chart":chart,"data":data,"lanes":lanes,"comparison":{"compile_ms_delta":delta(&lanes,"compile","ms"),"cold_draw_ms_delta":delta_native(&lanes,"cold","draw_queue_complete_ms")}}),
    )
}

fn delta(lanes: &serde_json::Map<String, Value>, section: &str, field: &str) -> Option<f64> {
    Some(
        lanes.get("after")?.get(section)?.get(field)?.as_f64()?
            - lanes.get("before")?.get(section)?.get(field)?.as_f64()?,
    )
}
fn delta_native(lanes: &serde_json::Map<String, Value>, section: &str, field: &str) -> Option<f64> {
    Some(
        lanes
            .get("after")?
            .get("native")?
            .get(section)?
            .get(field)?
            .as_f64()?
            - lanes
                .get("before")?
                .get("native")?
                .get(section)?
                .get(field)?
                .as_f64()?,
    )
}
