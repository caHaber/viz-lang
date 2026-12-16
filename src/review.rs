//! Opt-in, native before/after measurements for a proposal and one data set.
use crate::plot::Input;
use serde_json::{Value, json};
use std::time::Instant;
use viz_lang::{CheckedReview, Patch, Store, prove::ProofReport};
use viz_lang_compiler::*;

fn proof_work(report: &ProofReport) -> Value {
    let reused = report.proved.values().filter(|proof| proof.reused).count();
    json!({"obligations":report.proved.len(),"reused":reused,"solved":report.proved.len()-reused})
}

fn unavailable_compile() -> Value {
    json!({"ms":null,"artifact_bytes":null,"artifact_key":null,"source":"unavailable"})
}

/// Compare compiler artifact construction and actual queue-complete GPU work.
pub fn compare(
    store: &Store,
    patch: &Patch,
    chart: &str,
    data: &str,
    cold: bool,
) -> VizResult<Value> {
    let started = Instant::now();
    let CheckedReview {
        mut before,
        after,
        candidate_proofs,
        candidate_targets,
        mut candidate_artifact,
    } = store.checked_review(patch, chart)?;
    let candidate_gate_ms = started.elapsed().as_secs_f64() * 1000.0;
    let candidate_target_work = json!({"built":candidate_targets.built.len(),
        "reused":candidate_targets.reused.len(),"reference":candidate_targets.reference.len()});
    if before.revision != after.revision {
        return Err(Diagnostic::new(
            "E_STALE",
            "head moved between review snapshots",
        ));
    }
    let input = Input::load(data)?;
    let data_id = input.identity(&input.categories());
    if let Some(guard) = &patch.studio
        && (guard.name != chart || guard.data_id != data_id)
    {
        return Err(Diagnostic::new(
            "E_PREVIEW_DATA",
            "review needs the same chart and dataset as the Studio preview",
        )
        .at(chart)
        .details(json!({"expected":guard.data_id,"observed":data_id})));
    }
    let mut baseline_gate = Value::Null;
    let before_proofs = if matches!(
        before.program.get(chart).map(|def| &def.body),
        Some(Body::Chart(_))
    ) {
        let started = Instant::now();
        let checker_revalidated = before.checker != *CHECKER;
        let proofs = store.review_baseline(&mut before)?;
        baseline_gate = json!({"ms":started.elapsed().as_secs_f64()*1000.0,
            "checker_revalidated":checker_revalidated,"proofs":proof_work(&proofs)});
        Some(proofs)
    } else {
        None
    };
    let mut lanes = serde_json::Map::new();
    for (label, snapshot, proofs) in [
        ("before", &before, before_proofs.as_ref()),
        ("after", &after, Some(&candidate_proofs)),
    ] {
        let Some(def) = snapshot.program.get(chart) else {
            lanes.insert(
                label.into(),
                json!({"status":"unsupported","reason":"chart absent","compile":unavailable_compile()}),
            );
            continue;
        };
        if !matches!(def.body, Body::Chart(_)) {
            lanes.insert(
                label.into(),
                json!({"status":"unsupported","reason":"target is not a chart","compile":unavailable_compile()}),
            );
            continue;
        }
        let target = if label == "after" {
            candidate_artifact
                .take()
                .map(Ok)
                .unwrap_or_else(|| store.review_artifact(snapshot, chart, cold))
        } else {
            store.review_artifact(snapshot, chart, cold)
        };
        let target = match target {
            Ok(a) => a,
            Err(e) if e.code == "E_ARTIFACT" => return Err(e),
            Err(e) => {
                lanes.insert(
                    label.into(),
                    json!({"status":"unsupported","compile_error":e,"compile":unavailable_compile()}),
                );
                continue;
            }
        };
        let compile = json!({"ms":target.cold_ms,"artifact_bytes":target.artifact.wasm.len(),
            "artifact_key":target.artifact.key,"source":target.source});
        let kernel = match target.artifact.kernel.and_then(|kernel| {
            kernel.receipt(
                &snapshot.program,
                &snapshot.facts,
                proofs.expect("checked chart lane"),
            )?;
            Ok(kernel)
        }) {
            Ok(k) => k,
            Err(e) => {
                lanes.insert(
                    label.into(),
                    json!({"status":"unsupported","compile":compile,"reason":e}),
                );
                continue;
            }
        };
        let packing = Instant::now();
        let frame = input.frame(def)?;
        let input_rows = frame.count;
        let batch = match frame.pack(def, &kernel) {
            Ok(b) => b,
            Err(e) => {
                lanes.insert(
                    label.into(),
                    json!({"status":"unsupported","compile":compile,"reason":e}),
                );
                continue;
            }
        };
        let pack_ms = packing.elapsed().as_secs_f64() * 1000.0;
        let plan = match kernel.plan(
            def,
            &batch.words,
            batch.labels.len(),
            input.categories().is_empty(),
        ) {
            Ok(p) => p,
            Err(e) => {
                lanes.insert(
                    label.into(),
                    json!({"status":"unsupported","compile":compile,"reason":e}),
                );
                continue;
            }
        };
        if !plan.resident || kernel.stage == Stage::Reduce {
            lanes.insert(label.into(),json!({"status":"unsupported","compile":compile,"plan":plan,"reason":"native draw comparison requires a resident non-reduction chart"}));
            continue;
        }
        let measured = (|| -> VizResult<Value> {
            let mut rt = pollster::block_on(viz_gpu::Runtime::new())?;
            let limits = rt.device.limits();
            let adapter = json!({
                "name":rt.adapter.name,"backend":format!("{:?}",rt.adapter.backend),
                "device_type":format!("{:?}", rt.adapter.device_type),
                "driver":rt.adapter.driver,"driver_info":rt.adapter.driver_info,
                "device_limits":{
                    "storage_binding_bytes":limits.max_storage_buffer_binding_size,
                    "buffer_bytes":limits.max_buffer_size,
                    "texture_dimension_2d":limits.max_texture_dimension_2d,
                    "workgroups":limits.max_compute_workgroups_per_dimension,
                    "workgroup_storage_bytes":limits.max_compute_workgroup_storage_size
                }
            });
            let t = Instant::now();
            let uploaded = rt.upload(&batch.words, kernel.columns)?;
            rt.wait()?;
            let upload_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            let resident = rt.dispatch_uploaded(&kernel, &uploaded, None)?;
            rt.wait()?;
            let cold_dispatch_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            let linked = if plan.links.is_some() {
                Some(rt.render_linked_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?)
            } else {
                let _ = rt.render_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
                None
            };
            rt.wait()?;
            let cold_draw_ms = t.elapsed().as_secs_f64() * 1000.0;
            // Time actual interaction on one retained surface separately from
            // a fresh render. No inspection or export participates in either.
            let interaction = if let Some(surface) = linked {
                let mut samples = Vec::new();
                for offset in [0.0, 0.25, 0.5, 0.25, 0.0] {
                    let t = Instant::now();
                    rt.set_linked_selection(
                        &surface,
                        [offset, 0.0, offset + 0.5, 1.0],
                        [0.25, 0.75],
                    )?;
                    rt.wait()?;
                    samples.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                let mut camera = Vec::new();
                for yaw in [0.85, 1.1, 1.35, 1.6, 1.85] {
                    let t = Instant::now();
                    rt.set_linked_camera(&surface, [yaw, 0.53])?;
                    rt.wait()?;
                    camera.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                Some(
                    json!({"brush_queue_complete_ms":samples,"uniform_bytes_per_update":24,
                    "camera_queue_complete_ms":camera,"uniform_bytes_per_camera":16,
                    "brush_passes":["linked_histogram","draw_linked"],"camera_passes":["draw_linked"],
                    "storage_upload_bytes":0,"automatic_readback_bytes":0,
                    "inspection_bytes":0,"reused":["input","result","domain","linked_bins"]}),
                )
            } else {
                None
            };
            drop(resident);
            let mut dispatch = Vec::new();
            let mut draw = Vec::new();
            let mut pipeline_reuse = Vec::new();
            for _ in 0..3 {
                let t = Instant::now();
                let resident = rt.dispatch_uploaded(&kernel, &uploaded, None)?;
                rt.wait()?;
                dispatch.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = Instant::now();
                if plan.links.is_some() {
                    let surface =
                        rt.render_linked_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
                    pipeline_reuse.push(surface.pipeline_reused);
                } else {
                    let _ = rt.render_plan(&resident, &plan, [1152, 768], [0.72, 0.53])?;
                }
                rt.wait()?;
                draw.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            Ok(json!({
                "status":"measured","adapter":adapter,"input_upload_ms":upload_ms,
                "cold":{"dispatch_queue_complete_ms":cold_dispatch_ms,"draw_queue_complete_ms":cold_draw_ms},
                "warm":{"dispatch_queue_complete_ms":dispatch,"draw_queue_complete_ms":draw,
                    "linked_pipeline_reused":pipeline_reuse},
                "interaction":interaction, "pixel_readback_bytes":0,
                "texture":{"format":"rgba8unorm","width":1152,"height":768,"color_bytes":1152*768*4},
                "transfers":{"input_upload_bytes":batch.words.len()*4,"automatic_readback_bytes":0,
                    "metadata_bytes":0,"inspection_bytes":0,"export_bytes":0},
                "peak_logical_storage":{"buffers":plan.allocations,"bytes":plan.storage_bytes,
                    "scope":"logical data buffers for one frame, excludes uniforms, target textures, staging and driver allocations"}
            }))
        })();
        let (status, native) = match measured {
            Ok(v) => ("measured", v),
            Err(e) => ("unsupported", json!({"reason":e})),
        };
        let graph = visual_graph(&snapshot.program, &snapshot.facts, chart)?;
        lanes.insert(label.into(),json!({
            "status":status,"id":graph.root,"calls":snapshot.facts[chart].calls,
            "compile":compile,
            "ingestion":{"rows":input_rows,"frame_and_pack_ms":pack_ms,"packed_rows":plan.rows},
            "placement":{"frame_and_pack":"host","device_passes":plan.passes},
            "precision":plan.precision,"optional_inspection":{"full_histogram_bytes":plan.transfers.inspection,
                "selection_counts_bytes":if plan.links.is_some(){8}else{0}} ,
            "plan":plan,"native":native
        }));
    }
    let changes = match (
        visual_graph(&before.program, &before.facts, chart),
        visual_graph(&after.program, &after.facts, chart),
    ) {
        (Ok(a), Ok(b)) => Some(
            classify_changes(&a, &b)
                .into_iter()
                .filter(|c| c.change != ChangeKind::Unchanged)
                .collect::<Vec<_>>(),
        ),
        _ => None,
    };
    Ok(
        json!({"chart":chart,"data":data,"data_id":data_id,"revision":before.revision,"node_changes":changes,"lanes":lanes,
            "artifact_mode":if cold {"cold"} else {"reuse"},
            "gates":{"candidate":{"scope":"full publication preview","ms":candidate_gate_ms,
                "target_work":candidate_target_work,"proofs":proof_work(&candidate_proofs)},"baseline":baseline_gate},
            "comparison":{"compile_ms_delta":delta(&lanes,"compile","ms"),"cold_draw_ms_delta":delta_native(&lanes,"cold","draw_queue_complete_ms")}}),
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
