//! Checked, coordinated views of a resident 3D result. Links address output
//! channels, so transformations, filtering and selection always agree.
use crate::*;

mod consumer;
mod density;
mod normalization;
pub use consumer::{DensityLine, DensityLinePort, HistogramChart};
pub use density::LinkedDensityRecipe;
pub use normalization::{LINKED_NORMALIZATION, LinkedNormalization};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }
    pub fn index(self) -> u32 {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
    pub fn from_name(n: &str) -> VizResult<Self> {
        match n {
            "x" => Ok(Self::X),
            "y" => Ok(Self::Y),
            "z" => Ok(Self::Z),
            _ => Err(Diagnostic::new(
                "E_LINK",
                "expected an output channel x, y or z",
            )),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedViews {
    pub projection: [Axis; 2],
    pub histogram: Axis,
    pub bins: u32,
    // Preserve the serialized identity of pre-helper revisions so they
    // remain readable and exportable. New parses always resolve both.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bin: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub selection: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalization: Option<String>,
}
impl LinkedViews {
    pub fn check(&self, d: &Def, p: &Plot) -> VizResult<()> {
        let fail = |s| Diagnostic::new("E_LINK", s).at(&d.name);
        if !p.gpu
            || p.kind != Kind::Scatter3d
            || p.marks.len() != 1
            || p.summary.is_some()
            || d.params.iter().any(|arg| arg.ty != Type::F64)
        {
            return Err(fail(
                "linked views require one GPU scatter3d series with numeric f64 input columns",
            ));
        }
        if self.projection[0] == self.projection[1] {
            return Err(fail("projection channels must be distinct"));
        }
        if !(4..=128).contains(&self.bins) {
            return Err(fail("linked histogram needs 4 through 128 bins"));
        }
        Ok(())
    }
    pub fn uniforms(&self) -> [u32; 4] {
        [
            self.projection[0].index(),
            self.projection[1].index(),
            self.histogram.index(),
            self.bins,
        ]
    }
    /// Total, selected, highest bin and reserved word, then two bin arrays.
    pub fn words(&self) -> usize {
        4 + 2 * self.bins as usize
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LinkLayout {
    pub main: [f32; 4],
    pub projection: [f32; 4],
    pub histogram: [f32; 4],
}
/// Rectangles use physical positions in the view's own coordinate system.
/// The web host passes CSS pixels. Native uses framebuffer pixels.
pub fn link_layout(width: f32, height: f32) -> VizResult<LinkLayout> {
    let (w, h) = (width, height);
    if !w.is_finite() || !h.is_finite() || w < 128.0 || h < 128.0 {
        return Err(Diagnostic::new(
            "E_LAYOUT",
            "linked views require a viewport of at least 128 × 128",
        ));
    }
    let gap = if w.min(h) >= 320.0 { 16.0 } else { 8.0 };
    let head = if w.min(h) >= 240.0 { 26.0 } else { 14.0 };
    let panel = |x: f32, y: f32, pw: f32, ph: f32| {
        [
            x + gap * 0.75,
            y + head,
            pw - gap * 1.5,
            ph - head - gap * 0.625,
        ]
    };
    Ok(if w >= 620.0 && w >= h * 1.35 {
        let r = (w * 0.285).max(195.0).min(h * 0.60);
        let split = h * 0.57;
        LinkLayout {
            main: [0.0, 0.0, w - r, h],
            projection: panel(w - r, 0.0, r, split),
            histogram: panel(w - r, split, r, h - split),
        }
    } else {
        let r = (h * 0.285).max(60.0).min(w * 0.45).min(h * 0.425);
        LinkLayout {
            main: [0.0, 0.0, w, h - r],
            projection: panel(0.0, h - r, w * 0.5, r),
            histogram: panel(w * 0.5, h - r, w * 0.5, r),
        }
    })
}

/// Two closed expressions over the resident ABI. Parameter names in source
/// never become shader identifiers. The template owns storage and dispatch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedProgram {
    bin: String,
    selection: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standard_bin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standard_selection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    normalization: Option<LinkedNormalization>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedBinClear {
    pub offset: u64,
    pub bytes: u64,
}

/// Exact linked transport for the full and brush-only histogram dispatches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedHistogramRecipe {
    pub abi: String,
    pub shader_hash: String,
    pub full_entry: String,
    pub brush_entry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brush_clear: Option<[LinkedBinClear; 2]>,
}

/// One shader pass in the portable linked-compaction recipe.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionPass {
    pub entry: &'static str,
    pub shader: &'static str,
    pub bindings: &'static [(u32, &'static str)],
    pub dispatch: &'static str,
}

/// Vertical aggregation for the linked distribution panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkedDistribution {
    #[default]
    Histogram,
    Cumulative,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedViewOptions {
    pub distribution: LinkedDistribution,
    pub equal_tail: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedRankBins {
    pub count: u32,
    pub p10: Option<u32>,
    pub p50: Option<u32>,
    pub p90: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LinkedEqualTail {
    pub all: LinkedRankBins,
    pub selected: LinkedRankBins,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedEqualTailRecipe {
    pub abi: &'static str,
    pub bin_definition_id: &'static str,
    pub rank_definition_id: &'static str,
    pub summary_bytes: u64,
    pub empty_bin: u32,
    pub numerators: [u32; 3],
    pub denominator: u32,
    pub pass: CompactionPass,
    pub marker_entry: &'static str,
    pub marker_bindings: &'static [(u32, &'static str)],
    pub marker_fragment: &'static str,
    pub marker_topology: &'static str,
    pub marker_vertices: u32,
    pub marker_instances: u32,
}

impl LinkedDistribution {
    /// Additional logical GPU storage, also the payload of a full explicit inspection.
    pub fn cumulative_bytes(self, bins: u32) -> VizResult<u64> {
        if !(4..=128).contains(&bins) {
            return Err(Diagnostic::new(
                "E_LINK",
                "linked histogram needs 4 through 128 bins",
            ));
        }
        Ok(match self {
            Self::Histogram => 0,
            Self::Cumulative => u64::from(4 + 2 * bins) * 4,
        })
    }
}

/// Checked particle commands for linked orbit and projection panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedMarkRecipe {
    pub style: &'static str,
    pub vertex_entry: &'static str,
    pub fragment_entry: &'static str,
    pub topology: &'static str,
    /// With no fixed vertex count, draw one vertex per row per panel.
    pub vertices_per_instance: Option<u32>,
    pub panel_count: u32,
    pub setup_entry: &'static str,
}

impl LinkedMarkRecipe {
    /// Native and WebGPU indirect arguments use the same vertex/instance order.
    pub fn draw_counts(self, rows: u32) -> [u32; 2] {
        match self.vertices_per_instance {
            Some(vertices) => [vertices, rows * self.panel_count],
            None => [rows, self.panel_count],
        }
    }
}

/// Shape of the stable selection over a projected row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CompactionShape {
    #[default]
    Box,
    Ellipse,
}

/// Exact fixed-point ellipse policy shared by the native and browser hosts.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionEllipseRecipe {
    pub definition: &'static str,
    pub definition_id: &'static str,
    pub max_axis_magnitude: i32,
    pub coordinate_scale: i32,
    pub normalized_radius: i32,
}

/// Optional ordinal maps emitted by stable scatter in a single storage buffer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionSourceIndexRecipe {
    pub abi: &'static str,
    pub shader_hash: String,
    pub row_bytes: u64,
    pub forward: &'static str,
    pub inverse: &'static str,
    pub pass: CompactionPass,
}

/// One target pixel per accepted projection source, in row-major input order.
/// The shader identity includes this chart's resolved selection expression.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedSourceGridRecipe {
    pub abi: &'static str,
    pub shader_hash: String,
    pub vertex_entry: &'static str,
    pub fragment_entry: &'static str,
    pub bindings: &'static [(u32, &'static str)],
    pub vertices: u32,
    pub settings_bytes: u64,
    pub cell_bytes: u64,
    pub focus_vertex: &'static str,
    pub focus_fragment: &'static str,
    pub focus_vertices: u32,
    pub focus_instances: u32,
    /// Byte offset of the one-based source ordinal. Zero clears the focus.
    pub focus_offset: u64,
    pub order: &'static str,
}

/// Checked linked expressions and the GPU buffer contract for their retained view.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedCompactionRecipe {
    pub abi: &'static str,
    pub max_rows: usize,
    pub workgroup_rows: u32,
    pub max_sparse_rows: usize,
    pub sparse_marks: LinkedMarkRecipe,
    pub dense_marks: LinkedMarkRecipe,
    pub count_binding: u32,
    pub draw_argument_offset: u64,
    pub row_bytes: u64,
    pub block_offset_bytes: u64,
    pub selection_bytes: u64,
    pub count_bytes: u64,
    pub guard_bytes: u64,
    pub bounds_bytes: u64,
    pub bounds_argument_bytes: u64,
    pub linked_domain_bytes: u64,
    pub linked_argument_bytes: u64,
    pub compact_wgsl: &'static str,
    pub source_index: CompactionSourceIndexRecipe,
    pub source_grid: LinkedSourceGridRecipe,
    pub ellipse: CompactionEllipseRecipe,
    pub setup_wgsl: &'static str,
    pub counted_wgsl: String,
    pub linked_histogram: LinkedHistogramRecipe,
    pub equal_tail: Option<LinkedEqualTailRecipe>,
    pub projection_density: Option<LinkedDensityRecipe>,
    pub passes: &'static [CompactionPass],
}

impl LinkedProgram {
    pub const HISTOGRAM_ABI: &'static str = "viz-lang:linked-histogram@2";
    pub const HISTOGRAM_FULL: &'static str = "histogram";
    pub const HISTOGRAM_BRUSH: &'static str = "histogram_selected";

    /// Byte ranges within the existing 4+2N word counter allocation.
    pub fn brush_clear(bins: u32) -> VizResult<[LinkedBinClear; 2]> {
        LinkedDistribution::Histogram.cumulative_bytes(bins)?;
        Ok([
            LinkedBinClear {
                offset: 4,
                bytes: 4,
            },
            LinkedBinClear {
                offset: u64::from(4 + bins) * 4,
                bytes: u64::from(bins) * 4,
            },
        ])
    }

    pub fn histogram_recipe(&self, bins: u32, counted: bool) -> VizResult<LinkedHistogramRecipe> {
        let shader = if counted {
            self.counted_wgsl()
        } else {
            self.wgsl()
        };
        let mut recipe = Self::histogram_shader(&shader);
        recipe.brush_clear = Some(Self::brush_clear(bins)?);
        Ok(recipe)
    }

    fn histogram_shader(shader: &str) -> LinkedHistogramRecipe {
        LinkedHistogramRecipe {
            abi: Self::HISTOGRAM_ABI.into(),
            shader_hash: hash(&shader),
            full_entry: Self::HISTOGRAM_FULL.into(),
            brush_entry: Self::HISTOGRAM_BRUSH.into(),
            brush_clear: None,
        }
    }
    pub const CUMULATIVE: CompactionPass = CompactionPass {
        entry: "cumulative",
        shader: "linked",
        bindings: &[(4, "histogram"), (6, "cumulative")],
        dispatch: "single",
    };
    pub const EQUAL_TAIL_BYTES: u64 = 32;
    pub const EMPTY_RANK_BIN: u32 = u32::MAX;
    pub const EQUAL_TAIL_PASS: CompactionPass = CompactionPass {
        entry: "equal_tail_bins",
        shader: "linked",
        bindings: &[(4, "histogram"), (7, "equalTail")],
        dispatch: "single",
    };
    pub const EQUAL_TAIL_MARKERS: &'static str = "equal_tail_markers";
    pub const EQUAL_TAIL_MARKER_BINDINGS: &'static [(u32, &'static str)] =
        &[(2, "settings"), (8, "equalTail")];
    pub const EQUAL_TAIL_MARKER_VERTICES: u32 = 24;
    pub const EQUAL_TAIL_MARKER_INSTANCES: u32 = 2;

    pub fn equal_tail_recipe(&self) -> Option<LinkedEqualTailRecipe> {
        let canonical = standard_distribution().ok()?;
        if self.standard_bin.as_deref()? != canonical.bin_id || self.bin != canonical.bin_expression
        {
            return None;
        }
        Some(LinkedEqualTailRecipe {
            abi: "viz-lang:linked-equal-tail@1",
            bin_definition_id: &canonical.bin_id,
            rank_definition_id: &canonical.rank_id,
            summary_bytes: Self::EQUAL_TAIL_BYTES,
            empty_bin: Self::EMPTY_RANK_BIN,
            numerators: [1, 5, 9],
            denominator: 10,
            pass: Self::EQUAL_TAIL_PASS,
            marker_entry: Self::EQUAL_TAIL_MARKERS,
            marker_bindings: Self::EQUAL_TAIL_MARKER_BINDINGS,
            marker_fragment: "pigment",
            marker_topology: "triangle-list",
            marker_vertices: Self::EQUAL_TAIL_MARKER_VERTICES,
            marker_instances: Self::EQUAL_TAIL_MARKER_INSTANCES,
        })
    }

    pub const MAX_SPARSE_ROWS: usize = 8192;
    pub const SPARSE_MARKS: LinkedMarkRecipe = LinkedMarkRecipe {
        style: "cross",
        vertex_entry: "sparse_particles",
        fragment_entry: "sparse_pigment",
        topology: "triangle-list",
        vertices_per_instance: Some(6),
        panel_count: 2,
        setup_entry: "prepare_linked_sparse",
    };
    pub const DENSE_MARKS: LinkedMarkRecipe = LinkedMarkRecipe {
        style: "point",
        vertex_entry: "particles",
        fragment_entry: "pigment",
        topology: "point-list",
        vertices_per_instance: None,
        panel_count: 2,
        setup_entry: "prepare_linked",
    };

    pub fn mark_recipe(rows: usize) -> LinkedMarkRecipe {
        if rows <= Self::MAX_SPARSE_ROWS {
            Self::SPARSE_MARKS
        } else {
            Self::DENSE_MARKS
        }
    }

    pub const COUNT_BINDING: u32 = 5;
    pub const ELLIPSE_AXIS_LIMIT: i32 = 256;
    pub const ELLIPSE_COORDINATE_SCALE: i32 = 1024;
    pub const ELLIPSE_RADIUS: i32 = 1024;
    pub const ELLIPSE_DEFINITION: &'static str = "std::links::linked_unit_disk_q10";
    pub const COMPACT_LINKED_SHADER: &'static str = include_str!("compact_linked.wgsl");

    pub const COMPACTION_WORKGROUP_ROWS: u32 = 128;
    pub const COMPACTION_ROW_BYTES: u64 = 16;
    pub const COMPACTION_WORD_BYTES: u64 = 4;
    pub const COMPACTION_SELECTION_BYTES: u64 = 32;
    pub const COMPACTION_BOUNDS_BYTES: u64 = 24;
    pub const COMPACTION_BOUNDS_ARGUMENT_BYTES: u64 = 12;
    pub const LINKED_COMPACTION_DOMAIN_BYTES: u64 = 32;
    pub const LINKED_COMPACTION_ARGUMENT_BYTES: u64 = 28;
    pub const LINKED_COMPACTION_DRAW_ARGUMENT_OFFSET: u64 = 12;

    const LINKED_SETUP_BINDINGS: &'static [(u32, &'static str)] = &[
        (0, "count"),
        (1, "bounds"),
        (2, "guard"),
        (3, "domain"),
        (4, "linkedArguments"),
    ];

    pub const COMPACTION_SOURCE_INDEX_ROW_BYTES: u64 = 2 * Self::COMPACTION_WORD_BYTES;
    pub const COMPACTION_INDEXED_SCATTER: CompactionPass = CompactionPass {
        entry: "scatter_indexed",
        shader: "compact",
        bindings: &[
            (0, "projection"),
            (1, "offsets"),
            (2, "selection"),
            (3, "rows"),
            (8, "sourceIndex"),
        ],
        dispatch: "blocks",
    };

    pub const COMPACTION_PASSES: &'static [CompactionPass] = &[
        CompactionPass {
            entry: "count_blocks",
            shader: "compact",
            bindings: &[
                (0, "projection"),
                (1, "offsets"),
                (2, "selection"),
                (7, "guard"),
            ],
            dispatch: "blocks",
        },
        CompactionPass {
            entry: "prefix_blocks",
            shader: "compact",
            bindings: &[(1, "offsets"), (4, "count"), (5, "boundsArguments")],
            dispatch: "single",
        },
        CompactionPass {
            entry: "scatter_rows",
            shader: "compact",
            bindings: &[
                (0, "projection"),
                (1, "offsets"),
                (2, "selection"),
                (3, "rows"),
            ],
            dispatch: "blocks",
        },
        CompactionPass {
            entry: "reduce_bounds",
            shader: "compact",
            bindings: &[(3, "rows"), (4, "count"), (6, "bounds")],
            dispatch: "indirect",
        },
        CompactionPass {
            entry: "decode_bounds",
            shader: "compact",
            bindings: &[(4, "count"), (6, "bounds")],
            dispatch: "single",
        },
        CompactionPass {
            entry: Self::DENSE_MARKS.setup_entry,
            shader: "setup",
            bindings: Self::LINKED_SETUP_BINDINGS,
            dispatch: "single",
        },
        CompactionPass {
            entry: Self::SPARSE_MARKS.setup_entry,
            shader: "setup",
            bindings: Self::LINKED_SETUP_BINDINGS,
            dispatch: "single",
        },
    ];

    /// Check the entire closed box and the extra constraints for an ellipse
    /// in the two given coordinate channels.
    pub fn validate_compaction_shape(
        min: [f32; 3],
        max: [f32; 3],
        shape: CompactionShape,
        axes: [Axis; 2],
    ) -> VizResult<()> {
        let fail = |reason| Diagnostic::new("E_COMPACTION", reason);
        if min
            .into_iter()
            .zip(max)
            .any(|(lo, hi)| !lo.is_finite() || !hi.is_finite() || lo > hi)
        {
            return Err(fail("compaction needs finite ordered selection bounds"));
        }
        if shape == CompactionShape::Ellipse {
            if axes[0] == axes[1] {
                return Err(fail("ellipse requires two distinct projection axes"));
            }
            let limit = Self::ELLIPSE_AXIS_LIMIT as f32;
            let scale = Self::ELLIPSE_COORDINATE_SCALE as f32;
            for axis in axes {
                let index = axis.index() as usize;
                let (lo, hi) = (min[index], max[index]);
                if lo < -limit || hi > limit {
                    return Err(fail("ellipse projection bounds must be within [-256, 256]"));
                }
                if (lo * scale) as i32 == (hi * scale) as i32 {
                    return Err(fail(
                        "ellipse projection width must span at least one 1/1024-unit interval after snapping",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn compaction_shader() -> VizResult<(&'static str, &'static str)> {
        type Shader = (String, String);
        static SHADER: std::sync::OnceLock<VizResult<Shader>> = std::sync::OnceLock::new();
        SHADER
            .get_or_init(|| {
                let name = "linked_unit_disk_q10";
                let program = stdlib::linked("links", name)?;
                let checked = verify(&program)?;
                let membership = lower_disk_q10(&program, name, Self::ELLIPSE_RADIUS)?;
                let shader = include_str!("compaction.wgsl")
                    .replace(
                        "/*ELLIPSE_COORDINATE_SCALE*/",
                        &Self::ELLIPSE_COORDINATE_SCALE.to_string(),
                    )
                    .replace("/*ELLIPSE_RADIUS*/", &Self::ELLIPSE_RADIUS.to_string())
                    .replace("/*ELLIPSE_MEMBERSHIP*/", &membership);
                #[cfg(not(target_arch = "wasm32"))]
                crate::mesh::validate_render_shader(&shader)?;
                Ok((shader, checked.facts[name].id.clone()))
            })
            .as_ref()
            .map(|(shader, definition)| (shader.as_str(), definition.as_str()))
            .map_err(Clone::clone)
    }

    pub const SOURCE_GRID_VERTEX: &'static str = "grid_vertex";
    pub const SOURCE_GRID_FRAGMENT: &'static str = "grid_color";
    pub const SOURCE_FOCUS_VERTEX: &'static str = "source_focus";
    pub const SOURCE_FOCUS_FRAGMENT: &'static str = "focus_pigment";
    pub const SOURCE_FOCUS_OFFSET: u64 = 8;
    pub const SOURCE_FOCUS_VERTICES: u32 = 6;
    pub const SOURCE_FOCUS_INSTANCES: u32 = 3;
    pub const SOURCE_GRID_SETTINGS_BYTES: u64 = 16;
    pub const SOURCE_GRID_CELL_BYTES: u64 = 4;
    pub const SOURCE_GRID_BINDINGS: &'static [(u32, &'static str)] = &[
        (0, "rows"),
        (1, "domain"),
        (2, "view"),
        (Self::COUNT_BINDING, "count"),
        (9, "sourceIndex"),
        (10, "sourceGridSettings"),
    ];

    fn source_grid_shader(counted: &str) -> LinkedSourceGridRecipe {
        LinkedSourceGridRecipe {
            abi: "viz-lang:linked-source-grid@1",
            shader_hash: hash(&counted),
            vertex_entry: Self::SOURCE_GRID_VERTEX,
            fragment_entry: Self::SOURCE_GRID_FRAGMENT,
            bindings: Self::SOURCE_GRID_BINDINGS,
            vertices: 3,
            settings_bytes: Self::SOURCE_GRID_SETTINGS_BYTES,
            cell_bytes: Self::SOURCE_GRID_CELL_BYTES,
            focus_vertex: Self::SOURCE_FOCUS_VERTEX,
            focus_fragment: Self::SOURCE_FOCUS_FRAGMENT,
            focus_offset: Self::SOURCE_FOCUS_OFFSET,
            focus_vertices: Self::SOURCE_FOCUS_VERTICES,
            focus_instances: Self::SOURCE_FOCUS_INSTANCES,
            order: "rowMajorTopLeft",
        }
    }

    pub fn source_grid_recipe(&self) -> LinkedSourceGridRecipe {
        Self::source_grid_shader(&self.counted_wgsl())
    }

    pub fn source_index_recipe() -> VizResult<CompactionSourceIndexRecipe> {
        let (shader, _) = Self::compaction_shader()?;
        Ok(CompactionSourceIndexRecipe {
            abi: "viz-lang:compaction-source-index@1",
            shader_hash: hash(&shader),
            row_bytes: Self::COMPACTION_SOURCE_INDEX_ROW_BYTES,
            forward: "zeroBasedSourceOrdinal",
            inverse: "oneBasedCompactedOrdinalOrZero",
            pass: Self::COMPACTION_INDEXED_SCATTER,
        })
    }

    pub fn compaction_recipe(&self) -> VizResult<LinkedCompactionRecipe> {
        let (compact_wgsl, definition_id) = Self::compaction_shader()?;
        let counted_wgsl = self.counted_wgsl();
        Ok(LinkedCompactionRecipe {
            abi: "viz-lang:linked-compaction@3",
            max_rows: crate::webgpu::MAX_GPU_PAIRS,
            workgroup_rows: Self::COMPACTION_WORKGROUP_ROWS,
            max_sparse_rows: Self::MAX_SPARSE_ROWS,
            sparse_marks: Self::SPARSE_MARKS,
            dense_marks: Self::DENSE_MARKS,
            count_binding: Self::COUNT_BINDING,
            draw_argument_offset: Self::LINKED_COMPACTION_DRAW_ARGUMENT_OFFSET,
            row_bytes: Self::COMPACTION_ROW_BYTES,
            block_offset_bytes: Self::COMPACTION_WORD_BYTES,
            selection_bytes: Self::COMPACTION_SELECTION_BYTES,
            count_bytes: Self::COMPACTION_WORD_BYTES,
            guard_bytes: Self::COMPACTION_WORD_BYTES,
            bounds_bytes: Self::COMPACTION_BOUNDS_BYTES,
            bounds_argument_bytes: Self::COMPACTION_BOUNDS_ARGUMENT_BYTES,
            linked_domain_bytes: Self::LINKED_COMPACTION_DOMAIN_BYTES,
            linked_argument_bytes: Self::LINKED_COMPACTION_ARGUMENT_BYTES,
            compact_wgsl,
            source_index: Self::source_index_recipe()?,
            source_grid: Self::source_grid_shader(&counted_wgsl),
            ellipse: CompactionEllipseRecipe {
                definition: Self::ELLIPSE_DEFINITION,
                definition_id,
                max_axis_magnitude: Self::ELLIPSE_AXIS_LIMIT,
                coordinate_scale: Self::ELLIPSE_COORDINATE_SCALE,
                normalized_radius: Self::ELLIPSE_RADIUS,
            },
            setup_wgsl: Self::COMPACT_LINKED_SHADER,
            linked_histogram: Self::histogram_shader(&counted_wgsl),
            counted_wgsl,
            equal_tail: self.equal_tail_recipe(),
            projection_density: self.density_recipe(true),
            passes: Self::COMPACTION_PASSES,
        })
    }

    pub fn compaction_recipe_with_bins(&self, bins: u32) -> VizResult<LinkedCompactionRecipe> {
        let mut recipe = self.compaction_recipe()?;
        recipe.linked_histogram.brush_clear = Some(Self::brush_clear(bins)?);
        Ok(recipe)
    }

    pub fn wgsl(&self) -> String {
        self.render_wgsl("", "arrayLength(&positions)")
    }

    /// Native linked views with an explicit u32 valid count at binding 5.
    pub fn counted_wgsl(&self) -> String {
        let mut shader = self.render_wgsl(
            &format!(
                "@group(0) @binding({}) var<storage,read> compact_count:u32;",
                Self::COUNT_BINDING
            ),
            "min(compact_count,arrayLength(&positions))",
        );
        shader.push_str(include_str!("source_grid.wgsl"));
        shader
    }

    fn render_wgsl(&self, count_binding: &str, point_count: &str) -> String {
        let rank =
            standard_distribution().map_or("0i", |standard| standard.rank_expression.as_str());
        include_str!("linked.wgsl")
            .replace("/*BIN*/", &self.bin)
            .replace("/*SELECTION*/", &self.selection)
            .replace(
                "/*NORMALIZATION*/",
                self.normalization
                    .as_ref()
                    .map_or("offset / span", LinkedNormalization::wgsl),
            )
            .replace("/*COUNT_BINDING*/", count_binding)
            .replace("/*POINT_COUNT*/", point_count)
            .replace("/*DECILE_RANK*/", rank)
    }
}

impl LinkedViews {
    pub fn normalization(&self, program: &Program) -> VizResult<LinkedNormalization> {
        if let Some(name) = &self.normalization {
            LinkedNormalization::compile(program, name)
        } else {
            LinkedNormalization::bundled()
        }
    }

    pub fn compile(&self, p: &Program) -> VizResult<LinkedProgram> {
        let bin = lower_helper(p, &self.bin, &["value", "bins"], Type::F64)?;
        let standard_bin = standard_distribution().ok().and_then(|standard| {
            let mut definition = p.get(&self.bin)?.clone();
            definition.name.clear();
            (definition == standard.bin && bin == standard.bin_expression)
                .then(|| standard.bin_id.clone())
        });
        let selection = lower_helper(
            p,
            &self.selection,
            &density::SELECTION_PARAMETERS,
            Type::Bool,
        )?;
        let standard_selection = density::standard_selection().ok().and_then(|standard| {
            let mut definition = p.get(&self.selection)?.clone();
            definition.name.clear();
            (definition == standard.def && selection == standard.expression)
                .then(|| standard.id.clone())
        });
        Ok(LinkedProgram {
            bin,
            selection,
            standard_bin,
            standard_selection,
            normalization: Some(self.normalization(p)?),
        })
    }
}

struct StandardDistribution {
    bin: Def,
    bin_id: String,
    bin_expression: String,
    rank_id: String,
    rank_expression: String,
}

fn standard_distribution() -> VizResult<&'static StandardDistribution> {
    static STANDARD: std::sync::OnceLock<VizResult<StandardDistribution>> =
        std::sync::OnceLock::new();
    STANDARD
        .get_or_init(|| {
            let bin_name = "linked_bin";
            let bin_program = stdlib::linked("links", bin_name)?;
            let bin_id = verify(&bin_program)?.facts[bin_name].id.clone();
            let bin_expression =
                lower_helper(&bin_program, bin_name, &["value", "bins"], Type::F64)?;
            let mut bin = bin_program[bin_name].clone();
            bin.name.clear();

            let rank_name = "linked_decile_rank";
            let rank_program = stdlib::linked("links", rank_name)?;
            let rank_id = verify(&rank_program)?.facts[rank_name].id.clone();
            let rank = &rank_program[rank_name];
            let fail = || {
                Diagnostic::new(
                    "E_LINK",
                    "the checked decile rank does not match the resident rank ABI",
                )
                .at(rank_name)
            };
            let Body::Fn(body) = &rank.body else {
                return Err(fail());
            };
            let [count, numerator] = rank.params.as_slice() else {
                return Err(fail());
            };
            let cap = crate::webgpu::MAX_GPU_PAIRS;
            let domain = [
                parse_expression(&format!("1 <= {} && {} <= {cap}", count.name, count.name))?,
                parse_expression(&format!(
                    "{} == 1 || {} == 5 || {} == 9",
                    numerator.name, numerator.name, numerator.name
                ))?,
            ];
            let expected =
                parse_expression(&format!("({} * {} + 9) / 10", numerator.name, count.name))?;
            if count.ty != Type::I64
                || numerator.ty != Type::I64
                || rank.ret != Type::I64
                || !rank.needs.is_empty()
                || rank.requires != domain
                || body != &expected
            {
                return Err(fail());
            }
            let (rank_expression, _) = emit_bounded_i32(
                body,
                [&count.name, &numerator.name],
                ["count", "numerator"],
                [cap as i64, 9],
            )
            .ok_or_else(fail)?;
            Ok(StandardDistribution {
                bin,
                bin_id,
                bin_expression,
                rank_id,
                rank_expression,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

// Lower the checked integer expression into the retained predicate. Its
// precondition is emitted first, so the i32 bounds used for the body hold.
fn lower_disk_q10(program: &Program, name: &str, radius: i32) -> VizResult<String> {
    let fail = |message: &str| Diagnostic::new("E_LINK", message).at(name);
    let def = program
        .get(name)
        .ok_or_else(|| fail("unknown Q10 disk helper"))?;
    let Body::Fn(body) = &def.body else {
        return Err(fail("the Q10 disk helper must be a pure function"));
    };
    let [a, b] = def.params.as_slice() else {
        return Err(fail("the Q10 disk helper requires two i64 arguments"));
    };
    if a.ty != Type::I64 || b.ty != Type::I64 || def.ret != Type::Bool || !def.needs.is_empty() {
        return Err(fail("expected a pure two-argument i64 predicate"));
    }
    let domain = parse_expression(&format!(
        "-{radius} <= {a} && {a} <= {radius} && -{radius} <= {b} && {b} <= {radius}",
        a = a.name,
        b = b.name,
    ))?;
    if def.requires.as_slice() != std::slice::from_ref(&domain) {
        return Err(fail(
            "the Q10 disk helper must declare the closed signed lattice domain",
        ));
    }
    let names = [a.name.as_str(), b.name.as_str()];
    let radius = i64::from(radius);
    let (guard, _) = emit_bounded_i32(&domain, names, ["u", "v"], [radius; 2])
        .ok_or_else(|| fail("Q10 disk domain cannot be lowered to i32"))?;
    let (membership, _) = emit_bounded_i32(body, names, ["u", "v"], [radius; 2])
        .ok_or_else(|| fail("Q10 disk body uses unsupported or unbounded i32 arithmetic"))?;
    Ok(format!("({guard} && {membership})"))
}

fn emit_bounded_i32(
    expr: &Expr,
    names: [&str; 2],
    args: [&str; 2],
    bounds: [i64; 2],
) -> Option<(String, i64)> {
    let sub = |expr| emit_bounded_i32(expr, names, args, bounds);
    let (source, bound) = match expr {
        Expr::Var(name) => {
            let index = names.iter().position(|arg| *arg == name)?;
            (args[index].into(), bounds[index])
        }
        Expr::Int(value) => (format!("({value}i)"), value.checked_abs()?),
        Expr::Bool(value) => (value.to_string(), 1),
        Expr::Unary(op, value) if matches!(op.as_str(), "!" | "-") => {
            let (source, bound) = sub(value)?;
            (format!("({op}{source})"), bound)
        }
        Expr::Binary(op, left, right) => {
            let divisor = match right.as_ref() {
                Expr::Int(value) if *value > 0 => Some(*value),
                _ => None,
            };
            let (left, a) = sub(left)?;
            let (right, b) = sub(right)?;
            let bound = match op.as_str() {
                "+" | "-" => a.checked_add(b)?,
                "*" => a.checked_mul(b)?,
                "/" => a / divisor?,
                "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||" => 1,
                _ => return None,
            };
            (format!("({left} {op} {right})"), bound)
        }
        _ => return None,
    };
    (bound <= i64::from(i32::MAX) && source.len() <= 8192).then_some((source, bound))
}

fn lower_helper(p: &Program, name: &str, args: &[&str], ret: Type) -> VizResult<String> {
    // Normalized channel and brush inputs are at most one.
    crate::resident_expression::lower(
        p,
        name,
        args,
        ret,
        |arg| if arg == "bins" { 128.0 } else { 1.0 },
        "E_LINK",
    )
}

#[cfg(test)]
mod disk_tests {
    use super::*;

    #[test]
    fn q10_lowering_requires_the_domain_and_rejects_i32_overflow() {
        let name = "linked_unit_disk_q10";
        let program = stdlib::linked("links", name).unwrap();
        let lowered = lower_disk_q10(&program, name, 1024).unwrap();
        assert!(lowered.contains("(-1024i) <= u"), "{lowered}");
        assert!(lowered.contains("v <= (1024i)"), "{lowered}");
        assert!(lowered.contains("1048576i"), "{lowered}");
        assert_eq!(
            lower_disk_q10(&program, name, 1023).unwrap_err().code,
            "E_LINK"
        );

        let mut missing = program.clone();
        missing.get_mut(name).unwrap().requires.clear();
        assert_eq!(
            lower_disk_q10(&missing, name, 1024).unwrap_err().code,
            "E_LINK"
        );

        let mut overflow = program;
        overflow.get_mut(name).unwrap().body =
            Body::Fn(parse_expression("u * u * 1048576 > 0").unwrap());
        verify(&overflow).unwrap();
        let error = lower_disk_q10(&overflow, name, 1024).unwrap_err();
        assert!(error.message.contains("unbounded i32 arithmetic"));
    }
}
