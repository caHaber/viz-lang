use super::*;

/// Optional projection for a checked equal-width 32 x 32 grid. A separate
/// shader module keeps the ordinary two-panel points path unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedDensityRecipe {
    pub abi: &'static str,
    pub counted: bool,
    pub shader_hash: String,
    /// The point-only host needs the descriptor, not the optional shader.
    /// An activating host fetches this by exact checked shader identity.
    #[serde(skip_serializing)]
    pub suffix: &'static str,
    pub bin_definition_id: &'static str,
    pub selection_definition_id: &'static str,
    pub gain_definition_id: &'static str,
    pub side: u32,
    pub bytes: u64,
    pub all_offset: u64,
    pub selected_offset: u64,
    pub status_offset: u64,
    pub peak_offset: u64,
    pub draw_offset: u64,
    pub vertices: u32,
    pub full_entry: &'static str,
    pub brush_entry: &'static str,
    pub vertex_entry: &'static str,
    pub fragment_entry: &'static str,
    pub workgroup_rows: u32,
    pub max_groups: u32,
    pub brush_clear: LinkedBinClear,
    pub compute_bindings: &'static [(u32, &'static str)],
    pub render_bindings: &'static [(u32, &'static str)],
    pub cell_inspection_bytes: u64,
    pub automatic_readback_bytes: u64,
}

impl LinkedDensityRecipe {
    /// Agent-facing metadata without the WGSL source. This describes a
    /// possible reduction, without compiling a pipeline or executing a pass.
    pub fn description(&self) -> serde_json::Value {
        serde_json::json!(self)
    }

    /// Closed normalized brush for one half-open density cell. On the
    /// checked power-of-two grid, multiplying a normalized f32 by the side
    /// is exact. Each interior tie belongs to the next cell, while 1.0
    /// belongs to the last. No count or position has to leave the device.
    pub fn cell_brush(&self, column: u32, row: u32) -> Option<[f32; 4]> {
        if self.side != 32 || column >= self.side || row >= self.side {
            return None;
        }
        let lower = |i: u32| i as f32 / self.side as f32;
        let upper = |i: u32| {
            if i + 1 == self.side {
                1.0
            } else {
                lower(i + 1).next_down()
            }
        };
        Some([lower(column), lower(row), upper(column), upper(row)])
    }
}

pub(super) const SELECTION_PARAMETERS: [&str; 9] = [
    "c.x",
    "c.y",
    "c.z",
    "v.brush.x",
    "v.brush.y",
    "v.brush.z",
    "v.brush.w",
    "v.slice.x",
    "v.slice.y",
];

pub(super) struct StandardSelection {
    pub(super) def: Def,
    pub(super) id: String,
    pub(super) expression: String,
}

pub(super) fn standard_selection() -> VizResult<&'static StandardSelection> {
    static SELECTION: std::sync::OnceLock<VizResult<StandardSelection>> =
        std::sync::OnceLock::new();
    SELECTION
        .get_or_init(|| {
            let name = "linked_selected";
            let p = stdlib::linked("links", name)?;
            let mut def = p[name].clone();
            def.name.clear();
            Ok(StandardSelection {
                id: verify(&p)?.facts[name].id.clone(),
                def,
                expression: lower_helper(&p, name, &SELECTION_PARAMETERS, Type::Bool)?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

struct Shader {
    suffix: String,
    hash: String,
    gain_id: String,
}

impl LinkedProgram {
    // The domain and physical cell mapping require the exact canonical
    // bin and predicate. A custom declaration keeps its ordinary points.
    fn density_shader(&self, counted: bool) -> Option<&'static Shader> {
        let canonical = standard_distribution().ok()?;
        let filter = standard_selection().ok()?;
        if self.standard_bin.as_deref()? != canonical.bin_id
            || self.bin != canonical.bin_expression
            || self.standard_selection.as_deref()? != filter.id
            || self.selection != filter.expression
        {
            return None;
        }
        static SHADERS: [std::sync::OnceLock<VizResult<Shader>>; 2] =
            [const { std::sync::OnceLock::new() }; 2];
        SHADERS[usize::from(counted)]
            .get_or_init(|| {
                let name = "linked_density_gain";
                let p = stdlib::linked("links", name)?;
                let gain_id = verify(&p)?.facts[name].id.clone();
                let gain = lower_helper(&p, name, &["frequency", "selected_share"], Type::F64)?;
                let suffix = include_str!("../linked_density.wgsl")
                    .replace("/*GAIN*/", &gain)
                    .replace("/*MAX_SPARSE*/", &Self::MAX_SPARSE_ROWS.to_string());
                let mut full = if counted {
                    self.counted_wgsl()
                } else {
                    self.wgsl()
                };
                full.push_str(&suffix);
                #[cfg(not(target_arch = "wasm32"))]
                crate::mesh::validate_render_shader(&full)?;
                Ok(Shader {
                    suffix,
                    hash: hash(&full),
                    gain_id,
                })
            })
            .as_ref()
            .ok()
    }

    pub fn density_wgsl(&self, counted: bool) -> Option<String> {
        let shader = self.density_shader(counted)?;
        let mut full = if counted {
            self.counted_wgsl()
        } else {
            self.wgsl()
        };
        full.push_str(&shader.suffix);
        Some(full)
    }

    pub fn density_recipe(&self, counted: bool) -> Option<LinkedDensityRecipe> {
        const ALL: u64 = 24;
        const PLANE: u64 = 32 * 32 * 4;
        let shader = self.density_shader(counted)?;
        Some(LinkedDensityRecipe {
            abi: "viz-lang:linked-density@1",
            counted,
            shader_hash: shader.hash.clone(),
            suffix: &shader.suffix,
            bin_definition_id: &standard_distribution().ok()?.bin_id,
            selection_definition_id: &standard_selection().ok()?.id,
            gain_definition_id: &shader.gain_id,
            side: 32,
            bytes: ALL + 2 * PLANE,
            all_offset: ALL,
            selected_offset: ALL + PLANE,
            status_offset: 16,
            peak_offset: 20,
            draw_offset: 0,
            vertices: 6 * 32 * 32,
            full_entry: "density_full",
            brush_entry: "density_brush",
            vertex_entry: "density_cells",
            fragment_entry: "pigment",
            workgroup_rows: 128,
            max_groups: 256,
            brush_clear: LinkedBinClear {
                offset: ALL + PLANE,
                bytes: PLANE,
            },
            compute_bindings: if counted {
                &[
                    (0, "positions"),
                    (1, "domain"),
                    (2, "settings"),
                    (5, "count"),
                    (11, "density"),
                ]
            } else {
                &[
                    (0, "positions"),
                    (1, "domain"),
                    (2, "settings"),
                    (11, "density"),
                ]
            },
            render_bindings: &[(2, "settings"), (12, "density")],
            cell_inspection_bytes: 12,
            automatic_readback_bytes: 0,
        })
    }
}
