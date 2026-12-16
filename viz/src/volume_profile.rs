//! A one-dimensional cut through an admitted grid. Coordinates are sample
//! centres, and no interpolation or display transfer function is applied.
use crate::volume::{THERMAL_FIELD_ID, embedded_grid, thermal_grid};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;
use viz_lang_compiler::{
    Body, CHECKER, Diagnostic, Missing, Program, Type, VizResult, VolumeGrid, hash, parse, verify,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRequest {
    pub axis: u32,
    pub voxel: Option<[u32; 3]>,
    pub expected_grid: Option<String>,
    pub expected_identity: Option<String>,
}

struct CheckedChart {
    name: &'static str,
    program: Program,
    definition: String,
}

struct PublicProfile {
    grid: VolumeGrid,
    chart: CheckedChart,
    source: &'static str,
}

impl PublicProfile {
    fn new(grid: VolumeGrid, name: &'static str, source: &'static str) -> VizResult<Self> {
        let chart = check_chart(&grid, name, source)?;
        Ok(Self {
            grid,
            chart,
            source,
        })
    }
}

/// Only immutable built-in grids may be selected by a browser share link.
pub fn public_profile(scene: &str, request: ProfileRequest) -> VizResult<Value> {
    static PLUME: OnceLock<VizResult<PublicProfile>> = OnceLock::new();
    static STRATA: OnceLock<VizResult<PublicProfile>> = OnceLock::new();
    let public = match scene {
        "plume" => PLUME.get_or_init(|| {
            PublicProfile::new(
                thermal_grid()?,
                "plume_profile",
                include_str!("../examples/plume_profile.viz"),
            )
        }),
        "strata" => STRATA.get_or_init(|| {
            PublicProfile::new(
                embedded_grid(include_bytes!("../examples/volume/strata.json"))?,
                "shelf_profile",
                include_str!("../examples/shelf_profile.viz"),
            )
        }),
        _ => return Err(invalid("unknown public grid")),
    }
    .as_ref()
    .map_err(Clone::clone)?;
    profile(scene, &public.grid, request, Some(public))
}

/// A local grid binds its own declared units, even if it resembles a fixture.
pub fn local_profile(grid: &VolumeGrid, request: ProfileRequest) -> VizResult<Value> {
    profile("local", grid, request, None)
}

fn invalid(reason: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_VOLUME_PROFILE", reason)
}

fn pin(label: &str, expected: Option<&str>, actual: &str) -> VizResult<()> {
    if let Some(expected) = expected
        && expected != actual
    {
        return Err(
            Diagnostic::new("E_STALE", format!("the volume {label} changed"))
                .details(json!({"expected":expected,"actual":actual})),
        );
    }
    Ok(())
}

fn profile(
    scene: &str,
    grid: &VolumeGrid,
    request: ProfileRequest,
    public: Option<&PublicProfile>,
) -> VizResult<Value> {
    pin("grid", request.expected_grid.as_deref(), grid.id())?;
    let axis = request.axis as usize;
    let dimensions = grid.dimensions();
    if axis > 2 {
        return Err(invalid("choose axis 0 (X), 1 (Y), or 2 (Z)"));
    }
    let voxel = request.voxel.unwrap_or_else(|| {
        let mut index = dimensions.map(|n| n / 2);
        if scene != "local" {
            let depth = if scene == "plume" { 0.8 } else { 0.62 };
            index[2] = (f64::from(dimensions[2] - 1) * depth).round() as u32;
        }
        index
    });
    let coordinates = grid.coordinates(voxel)?;
    let metadata = grid.metadata();
    let mut rows = Vec::with_capacity(dimensions[axis] as usize);
    let mut at = voxel;
    for index in 0..dimensions[axis] {
        at[axis] = index;
        rows.push([grid.coordinates(at)?[axis], f64::from(grid.voxel(at)?)]);
    }
    let local_source;
    let local_chart;
    let (checked, source) = if let Some(public) = public {
        (&public.chart, public.source)
    } else {
        // Quote user-supplied labels as literals and check them against the admitted metadata.
        local_source = format!(
            "pub chart voxel_profile(position: f64, value: f64) {{\n    missing reject;\n    title \"Local volume profile\";\n    axes \"Position\", \"Value\";\n    units {}, {};\n    line(position, value) as \"Value\";\n}}\n",
            json!(metadata.spatial_units),
            json!(metadata.value_units)
        );
        local_chart = check_chart(grid, "voxel_profile", &local_source)?;
        (&local_chart, local_source.as_str())
    };
    let chart = checked.name;
    let table: Vec<Value> = rows.iter().map(|r| json!(r)).collect();
    let bound = crate::bind_checked(&checked.program, chart, &table, vec![])?;
    let [series] = bound.series.as_slice() else {
        return Err(mismatch());
    };
    if series.points.len() != rows.len()
        || series
            .points
            .iter()
            .zip(&rows)
            .any(|(p, [x, y])| *p != Some([*x, *y, 0.0]))
    {
        return Err(mismatch());
    }
    let definition = &checked.definition;
    let field_id = (scene == "plume").then_some(THERMAL_FIELD_ID);
    let chart_hash = hash(&bound);
    let identity = hash(&(
        "viz-lang:volume-profile@1",
        CHECKER.as_str(),
        scene,
        grid.id(),
        field_id,
        axis,
        voxel,
        definition,
        &chart_hash,
    ));
    pin("profile", request.expected_identity.as_deref(), &identity)?;
    Ok(json!({
        "format":"viz-lang:volume-profile@1","identity":identity,"checker":&*CHECKER,
        "scene":scene,"field_id":field_id,"grid":grid.id(),"dimensions":dimensions,"metadata":metadata,
        "voxel":voxel,"axis":axis,"coordinates":coordinates,"selected_row":voxel[axis],
        "chart":chart,"definition":definition,"source":source,"chart_hash":chart_hash,
        "columns":["position","value"],"units":[metadata.spatial_units,metadata.value_units],
        "rows":rows,"precision":{"position":"f64","value":"f32","chart":"f64"},
        "request":{"axis":axis,"voxel":voxel,"expected_grid":grid.id(),"expected_identity":identity}
    }))
}

fn mismatch() -> Diagnostic {
    invalid("the profile chart does not preserve the checked columns and units")
}

fn check_chart(grid: &VolumeGrid, name: &'static str, source: &str) -> VizResult<CheckedChart> {
    let metadata = grid.metadata();
    let program = parse(source)?;
    let report = verify(&program)?;
    let def = program.get(name).ok_or_else(mismatch)?;
    let Body::Chart(plot) = &def.body else {
        return Err(mismatch());
    };
    let units = plot.units.as_ref().ok_or_else(mismatch)?;
    if program.len() != 1
        || plot.missing != Missing::Reject
        || plot.summary.is_some()
        || def.params.len() != 2
        || def
            .params
            .iter()
            .zip(["position", "value"])
            .any(|(p, name)| p.ty != Type::F64 || p.name != name)
        || units[0] != metadata.spatial_units
        || units[1] != metadata.value_units
    {
        return Err(mismatch());
    }
    let definition = report.facts[name].id.clone();
    Ok(CheckedChart {
        name,
        program,
        definition,
    })
}
