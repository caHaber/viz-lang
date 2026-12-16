//! A checked pair of scalar kernels for a retained, planar velocity field.
use crate::*;
use serde::Serialize;

/// Constructed only from verified definitions. The identity covers both
/// transitive closures, the checker and the exact generated device code.
#[derive(Debug, Serialize)]
pub struct FlowField {
    abi: &'static str,
    id: String,
    checker: &'static str,
    components: [FlowComponent; 2],
    advance: FlowComponent,
    dependency_groups: FlowDependencyGroups,
    precision: Precision,
    domain_m: [[f64; 2]; 2],
    step_limit_s: f64,
    integrator: &'static str,
    wgsl: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FlowDependencyGroups {
    pub velocity: String,
    pub integration: String,
    pub eligible_device: String,
}

#[derive(Debug, Serialize)]
struct FlowComponent {
    name: String,
    id: String,
}

impl FlowField {
    pub const ABI: &'static str = "viz-lang:planar-velocity@1";
    pub const STEP_LIMIT_S: f64 = 0.25;
    pub const ADVANCE: &'static str = "flow_advance_axis";

    /// Prepare the exact per-step f32 transport words before recording work.
    /// Each start is computed from the absolute release tick in f64.
    pub fn clock(start_s: f64, dt_s: f64, steps: u32) -> VizResult<FlowClock> {
        if !(1..=4096).contains(&steps) {
            return Err(Diagnostic::new("E_FLOW", "expected 1 through 4096 steps"));
        }
        if !(0.0 < dt_s && dt_s <= Self::STEP_LIMIT_S) {
            return Err(Diagnostic::new("E_FLOW", "expected 0 < dt_s <= 0.25"));
        }
        let sample = |i| (start_s + f64::from(i) * dt_s) as f32;
        let dt = dt_s as f32;
        let frame = (0..steps)
            .map(|i| {
                let start = sample(i);
                let details = || serde_json::json!({"step":i});
                if dt == 0.0
                    || (i == 0 && start == 0.0 && start_s != 0.0)
                    || start + dt * 0.5 >= sample(i + 1)
                {
                    return Err(Diagnostic::new(
                        "E_FLOW_PRECISION",
                        "clock loses a time sample in f32",
                    )
                    .details(details()));
                }
                Self::validate_step(start, dt).map_err(|err| err.details(details()))?;
                Ok([start, dt])
            })
            .collect::<VizResult<Vec<_>>>()?;
        Ok(FlowClock {
            steps: frame,
            start_rounded: f64::from(sample(0)) != start_s,
            dt_rounded: f64::from(dt) != dt_s,
        })
    }

    /// Verify the clock on the host before moving the history head. A large
    /// absolute epoch can collapse a midpoint onto a neighbouring f32 sample.
    /// The same guarded range is used by bounded() in the generated WGSL.
    pub fn validate_step(time_s: f32, dt_s: f32) -> VizResult<()> {
        let midpoint = time_s + 0.5 * dt_s;
        let end = time_s + dt_s;
        let supported = |value: f32| {
            value == 0.0 || (0x2180_0000..=0x5d80_0000).contains(&value.abs().to_bits())
        };
        if !(0.0 < dt_s && dt_s <= Self::STEP_LIMIT_S as f32) {
            return Err(Diagnostic::new("E_FLOW", "expected 0 < dt_s <= 0.25"));
        }
        if ![time_s, dt_s, midpoint, end].into_iter().all(supported)
            || !(time_s < midpoint && midpoint < end)
        {
            return Err(Diagnostic::new(
                "E_FLOW_PRECISION",
                "the f32 field clock requires a finite, distinct start, midpoint and end within the guarded range",
            )
            .hint("Use seconds relative to a local epoch, or increase dt_s"));
        }
        Ok(())
    }

    pub fn compile(program: &Program, names: [&str; 2]) -> VizResult<Self> {
        let advance = stdlib::linked("flow", Self::ADVANCE)?;
        Self::compile_resolved(program, names, &advance, Self::ADVANCE)
    }

    /// Select an explicitly authored bounded coordinate operation. The
    /// ordinary field path always resolves the bundled checked helper.
    pub fn compile_with_advance(
        program: &Program,
        names: [&str; 2],
        advance: &str,
    ) -> VizResult<Self> {
        let closure = stdlib::closure(program, advance)?;
        Self::compile_resolved(program, names, &closure, advance)
    }

    fn compile_resolved(
        program: &Program,
        names: [&str; 2],
        advance_program: &Program,
        advance_name: &str,
    ) -> VizResult<Self> {
        let report = verify(program)?;
        let advance_facts = verify(advance_program)?.facts;
        let advance_expr = resident_expression::lower_with_arithmetic_limit(
            advance_program,
            advance_name,
            &["position", "velocity", "step", "upper"],
            Type::F64,
            |argument| match argument {
                "step" => Self::STEP_LIMIT_S,
                "velocity" => f64::from(f32::from_bits(0x5d80_0000)),
                _ => 2.0,
            },
            (1_u64 << 61) as f64,
            "E_FLOW",
        )?;
        let wgsl = crate::gpu::lower_field(program, names, &advance_expr)?;
        #[cfg(not(target_arch = "wasm32"))]
        crate::mesh::validate_render_shader(&wgsl)?;
        let components = names.map(|name| FlowComponent {
            name: name.to_owned(),
            id: report.facts[name].id.clone(),
        });
        let advance = FlowComponent {
            name: advance_name.into(),
            id: advance_facts[advance_name].id.clone(),
        };
        let checker = CHECKER.as_str();
        let dependency_groups = FlowDependencyGroups {
            velocity: hash(&("flow-velocity@1", &components)),
            integration: hash(&(
                "flow-multistage-advance@1",
                &advance,
                [[0.0, 2.0], [0.0, 1.0]],
                Self::STEP_LIMIT_S,
            )),
            eligible_device: hash(&("flow-device@1", checker, &wgsl)),
        };
        Ok(Self {
            abi: Self::ABI,
            id: hash(&(Self::ABI, checker, &components, &advance, &wgsl)),
            checker,
            components,
            advance,
            dependency_groups,
            precision: Precision::F32,
            domain_m: [[0., 2.], [0., 1.]],
            step_limit_s: Self::STEP_LIMIT_S,
            integrator: "explicit_midpoint_clamped",
            wgsl,
        })
    }

    pub fn advance_id(&self) -> &str {
        &self.advance.id
    }

    pub fn dependency_groups(&self) -> &FlowDependencyGroups {
        &self.dependency_groups
    }

    pub fn component_ids(&self) -> [&str; 2] {
        self.components
            .each_ref()
            .map(|component| component.id.as_str())
    }

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn wgsl(&self) -> &str {
        &self.wgsl
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FlowClock {
    pub steps: Vec<[f32; 2]>,
    pub start_rounded: bool,
    pub dt_rounded: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FlowTransportRecipe {
    pub abi: &'static str,
    pub wgsl: String,
    pub shader_hash: String,
    pub workgroup_size: u32,
    pub max_batch_steps: u32,
    pub max_particle_steps: u32,
    pub frame_bytes: u64,
    pub clock_bytes: u64,
    pub clock_step_bytes: u64,
    pub point_bytes: u64,
    pub guard_bytes: u64,
    pub advance_entry: &'static str,
    pub native_trail_entry: &'static str,
    pub browser_trail_entry: &'static str,
    pub browser_head_entry: &'static str,
    pub fragment_entry: &'static str,
    pub advance_bindings: &'static [(u32, &'static str)],
    pub draw_bindings: &'static [(u32, &'static str)],
}

/// Logical payloads and placement for the portable retained trajectory pass.
/// Driver allocations, internal pipeline storage and optional exports are separate.
#[derive(Debug, Clone, Serialize)]
pub struct FlowPlan {
    pub field: String,
    pub advance_id: String,
    pub dependency_groups: FlowDependencyGroups,
    pub shader_hash: String,
    pub precision: Precision,
    pub particles: u32,
    pub history: u32,
    pub size: [u32; 2],
    pub texture: &'static str,
    pub workgroups: u32,
    /// Maximum clocks per queued batch for this particle count.
    pub batch_steps: u32,
    pub state_bytes: u64,
    pub settings_bytes: u64,
    pub clock_bytes: u64,
    pub guard_bytes: u64,
    pub color_bytes: u64,
    pub seed_upload_bytes: u64,
    pub step_upload_bytes: u64,
    pub clock_step_bytes: u64,
    pub automatic_readback_bytes: u64,
    pub passes: [&'static str; 2],
}

impl FlowField {
    pub const TRANSPORT_ABI: &'static str = "viz-lang:flow-transport@1";
    pub const WORKGROUP_SIZE: u32 = 64;
    pub const MAX_BATCH_STEPS: u32 = 64;
    pub const MAX_PARTICLE_STEPS: u32 = 1 << 20;
    pub const FRAME_BYTES: u64 = 32;
    pub const CLOCK_STEP_BYTES: u64 = 8;
    pub const CLOCK_BYTES: u64 = Self::MAX_BATCH_STEPS as u64 * Self::CLOCK_STEP_BYTES;
    pub const POINT_BYTES: u64 = 16;
    pub const GUARD_BYTES: u64 = 4;
    pub const ADVANCE_ENTRY: &'static str = "advect_batch";
    pub const NATIVE_TRAIL_ENTRY: &'static str = "native_trail";
    pub const BROWSER_TRAIL_ENTRY: &'static str = "browser_trail";
    pub const BROWSER_HEAD_ENTRY: &'static str = "browser_head";
    pub const FRAGMENT_ENTRY: &'static str = "flow_pigment_portable";
    pub const ADVANCE_BINDINGS: &'static [(u32, &'static str)] =
        &[(0, "frame"), (1, "ring"), (2, "faults"), (4, "clock")];
    pub const DRAW_BINDINGS: &'static [(u32, &'static str)] = &[(0, "frame"), (3, "ring")];

    pub fn transport_wgsl(&self) -> String {
        [self.wgsl(), include_str!("flow_transport.wgsl")].concat()
    }

    pub fn transport_recipe(&self) -> VizResult<FlowTransportRecipe> {
        let wgsl = self.transport_wgsl();
        #[cfg(not(target_arch = "wasm32"))]
        crate::mesh::validate_render_shader(&wgsl)?;
        Ok(FlowTransportRecipe {
            abi: Self::TRANSPORT_ABI,
            shader_hash: hash(&wgsl),
            wgsl,
            workgroup_size: Self::WORKGROUP_SIZE,
            max_batch_steps: Self::MAX_BATCH_STEPS,
            max_particle_steps: Self::MAX_PARTICLE_STEPS,
            frame_bytes: Self::FRAME_BYTES,
            clock_bytes: Self::CLOCK_BYTES,
            clock_step_bytes: Self::CLOCK_STEP_BYTES,
            point_bytes: Self::POINT_BYTES,
            guard_bytes: Self::GUARD_BYTES,
            advance_entry: Self::ADVANCE_ENTRY,
            native_trail_entry: Self::NATIVE_TRAIL_ENTRY,
            browser_trail_entry: Self::BROWSER_TRAIL_ENTRY,
            browser_head_entry: Self::BROWSER_HEAD_ENTRY,
            fragment_entry: Self::FRAGMENT_ENTRY,
            advance_bindings: Self::ADVANCE_BINDINGS,
            draw_bindings: Self::DRAW_BINDINGS,
        })
    }

    pub fn plan(&self, count: usize, history: u32, size: [u32; 2]) -> VizResult<FlowPlan> {
        if !(1..=webgpu::MAX_GPU_PAIRS).contains(&count) || !(2..=256).contains(&history) {
            return Err(Diagnostic::new(
                "E_FLOW",
                "use 1 to 1,048,576 particles and 2 to 256 history slots",
            ));
        }
        let [w, h] = size;
        if !(64..=4096).contains(&h) || w != 2 * h {
            return Err(Diagnostic::new(
                "E_FLOW",
                "the 2 m by 1 m plane requires a 2:1 viewport, height 64 to 4096 pixels",
            ));
        }
        let state_bytes = Self::POINT_BYTES * count as u64 * u64::from(history);
        if state_bytes > 128 * 1024 * 1024 {
            return Err(Diagnostic::new(
                "E_GPU_LIMIT",
                "flow history exceeds the portable 128 MiB storage binding",
            )
            .details(serde_json::json!({"bytes":state_bytes})));
        }
        let recipe = self.transport_recipe()?;
        Ok(FlowPlan {
            field: self.id.clone(),
            advance_id: self.advance.id.clone(),
            dependency_groups: self.dependency_groups.clone(),
            shader_hash: recipe.shader_hash,
            precision: self.precision,
            particles: count as u32,
            history,
            size,
            texture: "rgba8unorm",
            workgroups: (count as u32).div_ceil(Self::WORKGROUP_SIZE),
            batch_steps: (Self::MAX_PARTICLE_STEPS / count as u32).clamp(1, Self::MAX_BATCH_STEPS),
            state_bytes,
            settings_bytes: Self::FRAME_BYTES,
            clock_bytes: Self::CLOCK_BYTES,
            guard_bytes: Self::GUARD_BYTES,
            color_bytes: u64::from(w) * u64::from(h) * 4,
            seed_upload_bytes: Self::POINT_BYTES * count as u64,
            step_upload_bytes: Self::FRAME_BYTES + Self::CLOCK_STEP_BYTES,
            clock_step_bytes: Self::CLOCK_STEP_BYTES,
            automatic_readback_bytes: 0,
            passes: [Self::ADVANCE_ENTRY, "trails"],
        })
    }
}
