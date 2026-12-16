//! One concrete execution plan for the web host, wgpu, agents and policy.
//! Byte counts describe data payloads. Driver alignment, framebuffer storage
//! and camera uniforms are separate from data movement.
use crate::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BufferPlan {
    pub name: String,
    pub element: String,
    pub elements: usize,
    pub bytes: usize,
    pub produced_by: String,
    pub consumers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Transfers {
    pub upload: usize,
    /// Coordinates or group results needed to finish a chart on the host.
    pub readback: usize,
    /// Optional post-draw inspection of the reduced bounds for axis labels.
    pub metadata: usize,
    /// Explicit linked histogram inspection payload for a full snapshot.
    pub inspection: usize,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Complexity {
    Linear,
    #[default]
    Unsupported,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevicePlan {
    pub kernel: String,
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_program: Option<LinkedProgram>,
    pub precision: Precision,
    pub rows: usize,
    pub workgroups: usize,
    pub resident: bool,
    pub grid: Option<Grid>,
    pub trace: Option<Trace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<LinkedViews>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_histogram: Option<LinkedHistogramRecipe>,
    pub bounds_workgroups: u32,
    pub passes: Vec<String>,
    pub buffers: Vec<BufferPlan>,
    pub transfers: Transfers,
    pub storage_bytes: usize,
    #[serde(default)]
    pub allocations: usize,
    #[serde(default)]
    pub complexity: Complexity,
    pub reason: Option<String>,
}

/// Check static eligibility and, when available, enforce a concrete plan.
/// Passing no plan is useful while checking a chart without runtime rows;
/// budgets based on data size are then checked once execution creates a plan.
pub fn validate_performance(
    d: &Def,
    kernel: Option<&GpuKernel>,
    plan: Option<&DevicePlan>,
) -> VizResult<()> {
    let Body::Chart(plot) = &d.body else {
        return Ok(());
    };
    let Some(contract) = &plot.performance else {
        return Ok(());
    };
    let fail = |reason: String| Diagnostic::new("E_PERFORMANCE", reason).at(&d.name);
    if contract.linear && plot.summary.is_some() {
        return Err(fail(
            "linear complexity is not established for grouped or aggregated charts".into(),
        ));
    }
    if contract.resident
        && (!plot.gpu
            || plot.summary.is_some()
            || plot.marks.len() != 1
            || !matches!(
                plot.kind,
                Kind::Line | Kind::Scatter | Kind::Line3d | Kind::Scatter3d | Kind::Surface
            ))
    {
        return Err(fail(
            "GPU residency is unsupported for this chart mode".into(),
        ));
    }
    let minimum = if plot.links.is_some() { 4 } else { 3 };
    if contract.resident && contract.max_allocations.is_some_and(|max| max < minimum) {
        return Err(fail(format!(
            "resident chart requires at least {minimum} logical storage allocations"
        )));
    }
    let Some(kernel) = kernel else {
        return Err(fail(
            "performance contract requires a validated GPU kernel".into(),
        ));
    };
    if contract.resident && kernel.stage != Stage::Project {
        return Err(fail(
            "GPU residency is unsupported for this chart mode".into(),
        ));
    }
    if let Some(plan) = plan {
        if plan.kernel != kernel.id {
            return Err(fail(
                "device plan does not match the chart's GPU kernel".into(),
            ));
        }
        if contract.resident && !plan.resident {
            return Err(fail(format!(
                "GPU residency is required, but the plan is not resident: {}",
                plan.reason
                    .as_deref()
                    .unwrap_or("no residency reason supplied")
            )));
        }
        for (name, limit, actual) in [
            ("upload", contract.max_upload, plan.transfers.upload),
            (
                "readback",
                contract.max_readback,
                plan.transfers
                    .readback
                    .saturating_add(plan.transfers.metadata),
            ),
            ("storage", contract.max_storage, plan.storage_bytes),
            ("allocations", contract.max_allocations, plan.allocations),
        ] {
            if let Some(limit) = limit
                && actual > limit
            {
                return Err(fail(format!(
                    "{name} budget exceeded: planned {actual}, maximum {limit}"
                )));
            }
        }
        if contract.linear && plan.complexity != Complexity::Linear {
            return Err(fail(
                "linear complexity is not established for this chart operation".into(),
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
pub struct DeviceRequirements {
    pub resident: Option<bool>,
    pub precision: Option<Precision>,
    pub stage: Option<Stage>,
    pub max_upload_bytes: Option<usize>,
    pub max_readback_bytes: Option<usize>,
    pub max_metadata_bytes: Option<usize>,
    pub max_storage_bytes: Option<usize>,
}
impl DeviceRequirements {
    /// Check a reproducible plan under the named input. This deliberately
    /// makes no promise about the presence or speed of a particular device.
    pub fn check(&self, plan: &DevicePlan) -> VizResult<()> {
        use serde_json::json;
        let fail = |property: &str, expected: serde_json::Value, actual: serde_json::Value| {
            Diagnostic::new("E_DEVICE_RULE",format!("device requirement failed: {property}"))
            .details(json!({"property":property,"expected":expected,"actual":actual,"reason":plan.reason,"plan":plan}))
            .hint("Inspect the data, mark and compute policy with viz plan-db")
        };
        macro_rules! check {
            ($name:ident,$actual:expr,$test:tt)=>{
                if let Some(value)=self.$name && $actual $test value {
                    return Err(fail(stringify!($name),json!(value),json!($actual)));
                }
            };
        }
        check!(resident,plan.resident,!=);
        check!(precision,plan.precision,!=);
        check!(stage,plan.stage,!=);
        check!(max_upload_bytes,plan.transfers.upload,>);
        check!(max_readback_bytes,plan.transfers.readback,>);
        check!(max_metadata_bytes,plan.transfers.metadata,>);
        check!(max_storage_bytes,plan.storage_bytes,>);
        Ok(())
    }
}

impl GpuKernel {
    /// Inspect the exact validated storage words that will be submitted.
    /// 'retain' is false for requests explicitly asking for materialized rows.
    pub fn plan(
        &self,
        d: &Def,
        words: &[u32],
        groups: usize,
        retain: bool,
    ) -> VizResult<DevicePlan> {
        self.plan_input(d, words.len(), Some(words), groups, retain)
    }

    /// Build a linked projection plan from the input row count.
    pub fn plan_linked_rows(&self, d: &Def, rows: usize) -> VizResult<DevicePlan> {
        if self.stage != Stage::Project
            || !matches!(&d.body, Body::Chart(plot) if plot.links.is_some())
        {
            return Err(
                Diagnostic::new("E_GPU_PLAN", "expected a linked project chart").at(&d.name),
            );
        }
        let words = rows.checked_mul(self.columns).ok_or_else(|| {
            Diagnostic::new("E_GPU_PLAN", "input word count overflow").at(&d.name)
        })?;
        self.plan_input(d, words, None, 0, true)
    }

    fn plan_input(
        &self,
        d: &Def,
        words_len: usize,
        words: Option<&[u32]>,
        groups: usize,
        retain: bool,
    ) -> VizResult<DevicePlan> {
        let invalid =
            || Diagnostic::new("E_GPU_PLAN", "invalid storage shape or group count").at(&d.name);
        if self.columns == 0
            || !words_len.is_multiple_of(self.columns)
            || self.marks == 0
            || self.workgroup == 0
        {
            return Err(invalid());
        }
        let rows = words_len / self.columns;
        let reduce = self.stage == Stage::Reduce;
        if rows == 0
            || rows > self.abi().max_rows
            || (reduce && !(1..=rows).contains(&groups))
            || (!reduce && groups != 0)
        {
            return Err(invalid());
        }
        let outputs = (if reduce { groups } else { rows })
            .checked_mul(self.marks)
            .ok_or_else(invalid)?;
        let workgroups = if reduce {
            groups
        } else {
            rows.div_ceil(self.workgroup)
        };
        if workgroups > 65_535 || outputs > webgpu::MAX_GPU_PAIRS {
            return Err(Diagnostic::new(
                "E_GPU_LIMIT",
                "plan exceeds the portable dispatch or result buffer limit",
            )
            .at(&d.name));
        }
        let grid = if retain {
            words.and_then(|words| surface_grid(d, self, words))
        } else {
            None
        };
        let trace = match &d.body {
            Body::Chart(plot)
                if retain
                    && self.stage == Stage::Project
                    && self.marks == 1
                    && matches!(
                        plot.kind,
                        Kind::Line | Kind::Scatter | Kind::Line3d | Kind::Scatter3d
                    ) =>
            {
                Some(Trace {
                    line: matches!(plot.kind, Kind::Line | Kind::Line3d),
                    spatial: plot.kind.spatial(),
                    points: rows,
                })
            }
            _ => None,
        };
        let resident = grid.is_some() || trace.is_some();
        let links = if let Body::Chart(plot) = &d.body {
            plot.links.clone()
        } else {
            None
        };
        if links.is_some() && !resident {
            return Err(
                Diagnostic::new("E_LINK", "linked plots require a resident device view")
                    .at(&d.name),
            );
        }
        let bounds_workgroups = if resident {
            rows.div_ceil(256).clamp(1, 256) as u32
        } else {
            0
        };
        let input = words_len.checked_mul(4).ok_or_else(invalid)?;
        let output = outputs * 16;
        let precision = match self.precision {
            Precision::F32 => "f32",
            Precision::I32 => "i32",
        };
        let pass = match self.stage {
            Stage::Reduce => "reduce",
            Stage::Project => "project",
            Stage::Map => "map",
        };
        let mut passes = vec![pass.to_owned()];
        let mut buffers = vec![
            BufferPlan {
                name: "input".into(),
                element: precision.into(),
                elements: words_len,
                bytes: input,
                produced_by: "pack".into(),
                consumers: vec![pass.into()],
            },
            BufferPlan {
                name: "result".into(),
                element: format!("vec4<{precision}>"),
                elements: outputs,
                bytes: output,
                produced_by: pass.into(),
                consumers: if links.is_some() {
                    vec![
                        "bounds".into(),
                        "linked_histogram".into(),
                        "draw_linked".into(),
                    ]
                } else if resident {
                    vec!["bounds".into(), "draw".into()]
                } else {
                    vec!["host".into()]
                },
            },
        ];
        let reason = if resident {
            passes.push("bounds".into());
            if bounds_workgroups > 1 {
                passes.push("merge_bounds".into())
            }
            if let Some(l) = &links {
                passes.extend(["linked_histogram".into(), "draw_linked".into()]);
                buffers.push(BufferPlan {
                    name: "linked_bins".into(),
                    element: "u32".into(),
                    elements: l.words(),
                    bytes: l.words() * 4,
                    produced_by: "linked_histogram".into(),
                    consumers: vec!["draw_linked".into()],
                });
            } else {
                passes.push("draw".into());
            }
            buffers.push(BufferPlan {
                name: "domain".into(),
                element: "2 × vec4<f32>".into(),
                elements: bounds_workgroups as usize,
                bytes: bounds_workgroups as usize * 32,
                produced_by: "bounds".into(),
                consumers: if links.is_some() {
                    vec!["linked_histogram".into(), "draw_linked".into()]
                } else {
                    vec!["draw".into(), "labels (optional)".into()]
                },
            });
            None
        } else {
            passes.push("readback".into());
            Some(if reduce{"Only group statistics return for sorting and mark layout"}
                else if !retain || self.stage==Stage::Map{"The caller requested materialized results"}
                else if matches!(&d.body,Body::Chart(plot) if plot.kind==Kind::Surface){"A resident surface needs a complete ordered rectangle with direct x and y columns"}
                else{"This mark uses host layout"}.into())
        };
        let plan = DevicePlan {
            kernel: self.id.clone(),
            stage: self.stage,
            precision: self.precision,
            rows,
            workgroups,
            resident,
            grid,
            trace,
            links: links.clone(),
            linked_program: self.linked_program.clone(),
            linked_histogram: links
                .as_ref()
                .zip(self.linked_program.as_ref())
                .map(|(links, program)| program.histogram_recipe(links.bins, false))
                .transpose()?,
            bounds_workgroups,
            passes,
            storage_bytes: buffers.iter().map(|b| b.bytes).sum(),
            allocations: buffers.len(),
            complexity: if matches!(&d.body, Body::Chart(plot) if plot.summary.is_some()) {
                Complexity::Unsupported
            } else {
                Complexity::Linear
            },
            buffers,
            transfers: Transfers {
                upload: input,
                readback: if resident { 0 } else { output },
                metadata: if resident
                    && links.is_none()
                    && !matches!(&d.body, Body::Chart(plot) if plot.performance.as_ref().is_some_and(|p| p.max_readback == Some(0)))
                {
                    32
                } else {
                    0
                },
                inspection: links.as_ref().map_or(0, |links| links.words() * 4),
            },
            reason,
        };
        validate_performance(d, Some(self), Some(&plan))?;
        Ok(plan)
    }
}
