//! Checked adapter from a retained R32Float texture to a physical voxel column.
use super::{VolumeGrid, VolumeMetadata};
use crate::{
    Body, CHECKER, Diagnostic, Expr, Kind, Missing, Program, Type, VizResult, hash, stdlib, verify,
};
use serde::{Deserialize, Serialize};

/// The source is constructed only from an admitted immutable grid.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VolumeColumnSource {
    grid: String,
    metadata: VolumeMetadata,
    range: [f32; 2],
}

#[derive(Clone, Debug, Serialize)]
pub struct VolumeColumnDescription {
    pub abi: &'static str,
    pub id: String,
    pub chart: String,
    pub definition: String,
    pub title: String,
    pub axis_labels: [String; 3],
    pub shader_hash: String,
    pub trace_hash: String,
    pub source: VolumeColumnSource,
    pub axis_bytes: u64,
    pub selector_bytes: u64,
    pub range_bytes: u64,
    pub marks_bytes: u64,
    pub values_bytes: u64,
    pub domain_bytes: u64,
    pub automatic_readback_bytes: u64,
}

/// A read-only checked plan. Serialized descriptors cannot construct one.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct VolumeColumnPlan(VolumeColumnDescription);

impl std::ops::Deref for VolumeColumnPlan {
    type Target = VolumeColumnDescription;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VolumeColumnRequest {
    pub axis: u32,
    pub voxel: [u32; 3],
    pub expected_grid: Option<String>,
    pub expected_identity: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VolumeColumnSelection {
    pub id: String,
    pub axis: u32,
    pub voxel: [u32; 3],
    pub coordinates: [f64; 3],
    pub spatial_extent: [f64; 2],
    pub selected_row: u32,
    pub samples: u32,
    pub normalized_cursor: f32,
}

pub const VOLUME_COLUMN_WGSL: &str = include_str!("column.wgsl");

fn invalid(message: &str) -> Diagnostic {
    Diagnostic::new("E_VOLUME_COLUMN", message)
}

impl VolumeGrid {
    pub fn column_source(&self) -> VolumeColumnSource {
        VolumeColumnSource {
            grid: self.id().into(),
            metadata: self.metadata().clone(),
            range: self.range(),
        }
    }
}

impl VolumeColumnSource {
    pub fn grid(&self) -> &str {
        &self.grid
    }
    pub fn metadata(&self) -> &VolumeMetadata {
        &self.metadata
    }
    pub fn range(&self) -> [f32; 2] {
        self.range
    }
    pub fn coordinates(&self, voxel: [u32; 3]) -> Option<[f64; 3]> {
        if voxel
            .iter()
            .zip(self.metadata.dimensions)
            .any(|(&i, n)| i >= n)
        {
            return None;
        }
        Some(std::array::from_fn(|i| {
            self.metadata.origin[i] + f64::from(voxel[i]) * self.metadata.spacing[i]
        }))
    }

    /// The canonical f64 sample centres are normalized before narrowing. Large
    /// origins need not have uniformly spaced representable centres.
    pub fn axis_positions(&self) -> Vec<f32> {
        (0..3)
            .flat_map(|axis| {
                let [lo, hi] = self.metadata.extent[axis];
                (0..self.metadata.dimensions[axis]).map(move |i| {
                    let physical = lo + f64::from(i) * self.metadata.spacing[axis];
                    ((physical - lo) / (hi - lo)) as f32
                })
            })
            .collect()
    }

    /// The local default names the admitted physical units. The resulting
    /// chart passes through the same structural check as authored source.
    pub fn local_chart_source(&self) -> String {
        format!(
            "pub chart voxel_profile(position: f64, value: f64) {{\n    missing reject;\n    title \"Local volume profile\";\n    axes \"Position\", \"Value\";\n    units {}, {};\n    line(position, value) as \"Value\";\n}}\n",
            serde_json::json!(self.metadata.spatial_units),
            serde_json::json!(self.metadata.value_units),
        )
    }
}

impl VolumeColumnPlan {
    pub const ABI: &'static str = "viz-lang:volume-column@1";
    pub const STAGES: [&'static str; 2] = [
        "sample checked volume column",
        "draw checked physical profile",
    ];

    pub fn compile(source: &VolumeColumnSource, program: &Program, name: &str) -> VizResult<Self> {
        let program = stdlib::closure(program, name)?;
        let report = verify(&program)?;
        let def = &program[name];
        let Body::Chart(plot) = &def.body else {
            return Err(invalid("expected a volume line chart").at(name));
        };
        let axes = plot.axis_labels();
        let units = plot.units.as_ref();
        let identity_mark = plot.marks.as_slice().first().is_some_and(|mark| {
            mark.when.is_none()
                && mark.coordinates == [Expr::Var("position".into()), Expr::Var("value".into())]
        });
        let schema = def
            .params
            .iter()
            .zip(["position", "value"])
            .all(|(a, field)| a.name == field && a.ty == Type::F64);
        if plot.kind != Kind::Line
            || plot.missing != Missing::Reject
            || plot.marks.len() != 1
            || !identity_mark
            || def.params.len() != 2
            || !schema
            || units.is_none_or(|u| {
                u[0] != source.metadata.spatial_units || u[1] != source.metadata.value_units
            })
            || plot.summary.is_some()
            || plot.uncertainty.is_some()
            || plot.facet.is_some()
            || plot.sampling.is_some()
            || plot.links.is_some()
            || plot.performance.is_some()
        {
            return Err(invalid("expected line(position,value) with two f64 columns, missing reject and the grid's exact units").at(name));
        }
        let shader_hash = checked_shader()?;
        let trace_hash = hash(&crate::mesh::TRACE_WGSL);
        let definition = report.facts[name].id.clone();
        let id = hash(&(
            Self::ABI,
            CHECKER.as_str(),
            &source.grid,
            &definition,
            shader_hash,
            &trace_hash,
        ));
        let capacity = u64::from(
            source
                .metadata
                .dimensions
                .into_iter()
                .max()
                .expect("three axes"),
        );
        Ok(Self(VolumeColumnDescription {
            abi: Self::ABI,
            id,
            chart: name.into(),
            definition,
            title: plot.title.clone(),
            axis_labels: axes,
            shader_hash: shader_hash.into(),
            trace_hash,
            source: source.clone(),
            axis_bytes: 4 * u64::from(source.metadata.dimensions.into_iter().sum::<u32>()),
            selector_bytes: 16,
            range_bytes: 16,
            marks_bytes: 16 * capacity,
            values_bytes: 4 * capacity,
            domain_bytes: 32,
            automatic_readback_bytes: 0,
        }))
    }

    pub fn select(&self, request: &VolumeColumnRequest) -> VizResult<VolumeColumnSelection> {
        let axis = request.axis as usize;
        if axis >= 3 {
            return Err(invalid("choose volume column axis 0 (X), 1 (Y), or 2 (Z)"));
        }
        let coords = self
            .source
            .coordinates(request.voxel)
            .ok_or_else(|| invalid("selected voxel is outside the checked volume"))?;
        let mut orthogonal = request.voxel;
        orthogonal[axis] = 0;
        let id = hash(&(Self::ABI, &self.id, request.axis, orthogonal));
        for (expected, actual) in [
            (request.expected_grid.as_deref(), self.source.grid()),
            (request.expected_identity.as_deref(), id.as_str()),
        ] {
            if expected.is_some_and(|pin| pin != actual) {
                return Err(Diagnostic::new("E_STALE", "volume column identity changed")
                    .details(serde_json::json!({"expected":expected,"actual":actual})));
            }
        }
        let [lo, hi] = self.source.metadata.extent[axis];
        Ok(VolumeColumnSelection {
            id,
            axis: request.axis,
            voxel: request.voxel,
            coordinates: coords,
            spatial_extent: [lo, hi],
            selected_row: request.voxel[axis],
            samples: self.source.metadata.dimensions[axis],
            normalized_cursor: ((coords[axis] - lo) / (hi - lo)) as f32,
        })
    }

    pub fn transport_wgsl(&self) -> &'static str {
        VOLUME_COLUMN_WGSL
    }
    pub fn trace_wgsl(&self) -> &'static str {
        crate::mesh::TRACE_WGSL
    }
}

fn checked_shader() -> VizResult<&'static str> {
    static ID: std::sync::OnceLock<VizResult<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        crate::mesh::validate_render_shader(VOLUME_COLUMN_WGSL)?;
        Ok(hash(&VOLUME_COLUMN_WGSL))
    })
    .as_deref()
    .map_err(Clone::clone)
}
