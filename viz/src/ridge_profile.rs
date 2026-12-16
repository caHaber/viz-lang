//! Checked transects of the immutable synthetic Arrow ridge.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use viz_lang_arrow::{Batch, Kind as ArrowKind};
use viz_lang_compiler::{
    Body, CHECKER, Diagnostic, Kind, LinkedProgram, Missing, Program, Type, VizResult, hash, parse,
    run, stdlib, verify,
};

const FORMAT: &str = "viz-lang:ridge-profile@1";
const SOURCE: &str = include_str!("../examples/ridge-profile.viz");
const ARROW: &[u8] = include_bytes!("../../arrow/fixtures/normalized.arrows");
const SIDE: usize = 49;
const ROWS: usize = SIDE * SIDE;
const ORIGIN: f32 = -3.0;
const SPACING: f32 = 0.125;
const CHARTS: [&str; 2] = ["ridge_east", "ridge_north"];
const PROVENANCE: &str = "viz-lang synthetic folded ridge";
const FRAME: &str = "local-enu";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RidgeProfileRequest {
    pub axis: u32,
    pub ordinal: u32,
    pub expected_grid: Option<String>,
    pub expected_identity: Option<String>,
    pub footprint: Option<RidgeFootprint>,
}

/// Exactly the public Stream Lab controls, before conversion to f32 bounds.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RidgeFootprint {
    shape: FootprintShape,
    east: u32,
    north: u32,
    width: u32,
    height: u32,
    min_cm: u32,
    max_cm: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum FootprintShape {
    Box,
    Ellipse,
}

impl RidgeFootprint {
    fn bounds(&self) -> VizResult<[[f32; 3]; 2]> {
        if self.east > 100
            || self.north > 100
            || !(10..=100).contains(&self.width)
            || !(10..=100).contains(&self.height)
            || self.min_cm < 35
            || self.max_cm > 110
            || self.min_cm > self.max_cm
        {
            return Err(invalid(
                "footprint controls are outside the public Stream Lab ranges",
            ));
        }
        let xy = |centre, width, sign| {
            (-3.0 + 6.0 * (f64::from(centre) + sign * f64::from(width) / 2.0) / 100.0) as f32
        };
        Ok([
            [
                xy(self.east, self.width, -1.0),
                xy(self.north, self.height, -1.0),
                (f64::from(self.min_cm) / 100.0) as f32,
            ],
            [
                xy(self.east, self.width, 1.0),
                xy(self.north, self.height, 1.0),
                (f64::from(self.max_cm) / 100.0) as f32,
            ],
        ])
    }

    fn retained(&self, grid: &RidgeGrid, ordinals: &[usize]) -> VizResult<Vec<bool>> {
        const BOX: &str = "linked_selected";
        const DISK: &str = "linked_unit_disk_q10";
        static PREDICATES: OnceLock<VizResult<[Program; 2]>> = OnceLock::new();
        let [lo, hi] = self.bounds()?;
        let [closed_box, disk] = PREDICATES
            .get_or_init(|| {
                let programs = [
                    stdlib::linked("links", BOX)?,
                    stdlib::linked("links", DISK)?,
                ];
                for p in &programs {
                    verify(p)?;
                }
                Ok(programs)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let tick = |x: f32| (x * LinkedProgram::ELLIPSE_COORDINATE_SCALE as f32) as i32;
        let disk_coord = |x, axis: usize| {
            let a = tick(lo[axis]);
            let b = tick(hi[axis]);
            (2 * tick(x) - a - b) * LinkedProgram::ELLIPSE_RADIUS / (b - a)
        };
        ordinals
            .iter()
            .map(|&ordinal| {
                let [x, y, cm] = grid.points[ordinal];
                // Match the resident projection before promoting the finite f32
                // operands to the checked scalar comparison.
                let args = [x, y, cm / 100.0, lo[0], lo[1], hi[0], hi[1], lo[2], hi[2]];
                let inside = run(
                    closed_box,
                    BOX,
                    args.into_iter().map(|x| json!(f64::from(x))).collect(),
                )?
                .as_bool()
                .ok_or_else(|| invalid("the box predicate must return bool"))?;
                if !inside || self.shape == FootprintShape::Box {
                    return Ok(inside);
                }
                run(
                    disk,
                    DISK,
                    vec![json!(disk_coord(x, 0)), json!(disk_coord(y, 1))],
                )?
                .as_bool()
                .ok_or_else(|| invalid("the disk predicate must return bool"))
            })
            .collect()
    }
}

struct RidgeGrid {
    points: Vec<[f32; 3]>,
    arrow_sha256: String,
    grid: String,
    batch_rows: Vec<usize>,
}

fn invalid(reason: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_RIDGE_PROFILE", reason)
}

fn pin(label: &str, expected: Option<&str>, actual: &str) -> VizResult<()> {
    if let Some(expected) = expected
        && expected != actual
    {
        return Err(
            Diagnostic::new("E_STALE", format!("the ridge {label} changed"))
                .details(json!({"expected":expected,"actual":actual})),
        );
    }
    Ok(())
}

fn append_batch(batch: &Batch<'_>, points: &mut Vec<[f32; 3]>) -> VizResult<()> {
    let schema = [
        ("x", "km", "axis", "east"),
        ("y", "km", "axis", "north"),
        ("z", "cm", "measure", "elevation"),
    ];
    if batch.rows == 0
        || batch.rows > ROWS - points.len()
        || batch.metadata.len() != 2
        || batch.metadata.get("frame").map(String::as_str) != Some(FRAME)
        || batch.metadata.get("source").map(String::as_str) != Some(PROVENANCE)
        || batch.columns.len() != schema.len()
        || batch
            .columns
            .iter()
            .zip(schema)
            .any(|(column, (name, unit, key, value))| {
                column.name != name
                    || column.kind != ArrowKind::F32
                    || column.values.len() != batch.rows * size_of::<f32>()
                    || column.metadata.len() != 2
                    || column.metadata.get("unit").map(String::as_str) != Some(unit)
                    || column.metadata.get(key).map(String::as_str) != Some(value)
            })
    {
        return Err(invalid("the Arrow layout or local ENU metadata changed"));
    }
    for row in 0..batch.rows {
        let ordinal = points.len();
        if batch.columns.iter().any(|column| !column.is_valid(row)) {
            return Err(invalid("the ridge does not admit missing samples")
                .details(json!({"ordinal":ordinal})));
        }
        let point: [f32; 3] = std::array::from_fn(|axis| {
            f32::from_le_bytes(batch.columns[axis].values.as_chunks::<4>().0[row])
        });
        let expected_east = ORIGIN + (ordinal % SIDE) as f32 * SPACING;
        let expected_north = ORIGIN + (ordinal / SIDE) as f32 * SPACING;
        if point[0].to_bits() != expected_east.to_bits()
            || point[1].to_bits() != expected_north.to_bits()
            || !point[2].is_finite()
        {
            return Err(
                invalid("expected an X-fastest ridge lattice and finite elevation")
                    .details(json!({"ordinal":ordinal})),
            );
        }
        points.push(point);
    }
    Ok(())
}

fn validate_grid(bytes: &[u8]) -> VizResult<RidgeGrid> {
    // The public study carries one bounded IPC stream with fixed row shape.
    if bytes.len() > 64 * 1024 || !bytes.starts_with(&[0xff; 4]) {
        return Err(invalid("expected the embedded Arrow IPC stream"));
    }
    let batches = viz_lang_arrow::decode(bytes).map_err(invalid)?;
    let mut points = Vec::with_capacity(ROWS);
    let mut batch_rows = Vec::with_capacity(batches.len());
    for batch in &batches {
        append_batch(batch, &mut points)?;
        batch_rows.push(batch.rows);
    }
    if points.len() != ROWS {
        return Err(invalid("expected all 2,401 ridge samples"));
    }
    let arrow_sha256 = format!("{:x}", Sha256::digest(bytes));
    let grid = hash(&("viz-lang:ridge-grid@1", &arrow_sha256));
    Ok(RidgeGrid {
        points,
        arrow_sha256,
        grid,
        batch_rows,
    })
}

struct Charts {
    program: Program,
    definitions: [String; 2],
}

fn checked_charts() -> VizResult<Charts> {
    let program = parse(SOURCE)?;
    let report = verify(&program)?;
    let mismatch = || invalid("the ridge charts must preserve transect columns and units");
    if program.len() != CHARTS.len() {
        return Err(mismatch());
    }
    for name in CHARTS {
        let def = program.get(name).ok_or_else(mismatch)?;
        let Body::Chart(plot) = &def.body else {
            return Err(mismatch());
        };
        if plot.kind != Kind::Line
            || plot.missing != Missing::Reject
            || plot.summary.is_some()
            || def.params.len() != 2
            || def
                .params
                .iter()
                .zip(["position", "elevation_cm"])
                .any(|(parameter, name)| parameter.name != name || parameter.ty != Type::F64)
            || plot
                .units
                .as_ref()
                .is_none_or(|units| units[0] != "km" || units[1] != "m")
        {
            return Err(mismatch());
        }
    }
    Ok(Charts {
        program,
        definitions: CHARTS.map(|name| report.facts[name].id.clone()),
    })
}

/// Return one transect through the immutable Arrow ridge in original input order.
/// Row elevations are the Float32 source values widened to f64 in centimetres.
pub fn public_profile(request: RidgeProfileRequest) -> VizResult<Value> {
    let axis = request.axis as usize;
    let ordinal = request.ordinal as usize;
    if axis >= CHARTS.len() || ordinal >= ROWS {
        return Err(invalid(
            "choose axis 0 (East) or 1 (North) and an ordinal from 0 through 2400",
        ));
    }
    static GRID: OnceLock<VizResult<RidgeGrid>> = OnceLock::new();
    static CHART: OnceLock<VizResult<Charts>> = OnceLock::new();
    let grid = GRID
        .get_or_init(|| validate_grid(ARROW))
        .as_ref()
        .map_err(Clone::clone)?;
    pin("grid", request.expected_grid.as_deref(), &grid.grid)?;
    let charts = CHART
        .get_or_init(checked_charts)
        .as_ref()
        .map_err(Clone::clone)?;

    let east_index = ordinal % SIDE;
    let north_index = ordinal / SIDE;
    let [start, stride, selected_row] = if axis == 0 {
        [north_index * SIDE, 1, east_index]
    } else {
        [east_index, SIDE, north_index]
    };
    let ordinals: Vec<_> = (0..SIDE).map(|slot| start + slot * stride).collect();
    let rows: Vec<_> = ordinals
        .iter()
        .map(|&i| {
            let point = grid.points[i];
            [f64::from(point[axis]), f64::from(point[2])]
        })
        .collect();
    let chart = CHARTS[axis];
    let definition = &charts.definitions[axis];
    let bound = crate::bind_checked(
        &charts.program,
        chart,
        &rows.iter().map(|r| json!(r)).collect::<Vec<_>>(),
        vec![],
    )?;
    let [series] = bound.series.as_slice() else {
        return Err(invalid("the checked ridge profile must have one series"));
    };
    if series.points.len() != SIDE
        || series
            .points
            .iter()
            .zip(&rows)
            .any(|(point, &[position, elevation])| {
                point.map(|p| p.map(f64::to_bits))
                    != Some([position, elevation / 100.0, 0.0].map(f64::to_bits))
            })
    {
        return Err(invalid(
            "the checked ridge chart changed the transect coordinates or unit conversion",
        ));
    }
    let chart_hash = hash(&bound);
    let profile_identity = hash(&(
        FORMAT,
        CHECKER.as_str(),
        &grid.grid,
        axis,
        ordinal,
        definition,
        &chart_hash,
    ));
    let retained = request
        .footprint
        .as_ref()
        .map(|footprint| footprint.retained(grid, &ordinals))
        .transpose()?;
    let identity = if let Some(footprint) = &request.footprint {
        hash(&(
            "viz-lang:ridge-footprint@1",
            &profile_identity,
            footprint,
            &retained,
        ))
    } else {
        profile_identity
    };
    pin("profile", request.expected_identity.as_deref(), &identity)?;
    let [east, north, elevation] = grid.points[ordinal].map(f64::from);
    let mut payload = json!({
        "format":FORMAT,"identity":identity,"checker":&*CHECKER,
        "grid":grid.grid,"arrow_sha256":grid.arrow_sha256,
        "metadata":{"frame":FRAME,"data_kind":"synthetic","provenance":PROVENANCE,
            "order":"x-fastest","dimensions":[SIDE,SIDE],"origin":[ORIGIN,ORIGIN],
            "spacing":[SPACING,SPACING],"batch_rows":grid.batch_rows,"arrow_bytes":ARROW.len()},
        "axis":axis,"ordinal":ordinal,"selected_row":selected_row,"ordinals":ordinals,
        "selected":{"ordinal":ordinal,"east_km":east,"north_km":north,
            "elevation_cm":elevation,"elevation_m":elevation/100.0},
        "chart":chart,"definition":definition,"source":SOURCE,"chart_hash":chart_hash,
        "columns":["position","elevation_cm"],"input_units":["km","cm"],"units":["km","m"],
        "rows":rows,"precision":{"source":"f32","chart":"f64"},
        "request":{"axis":axis,"ordinal":ordinal,"expected_grid":grid.grid,"expected_identity":identity}
    });
    if let Some(footprint) = request.footprint {
        payload["footprint"] = json!({"controls":footprint,"retained":retained});
        payload["request"]["footprint"] = json!(footprint);
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_matches_closed_boundary_and_can_be_replayed() {
        let request = json!({
            "axis": 0, "ordinal": 1200,
            "footprint": {
                "shape": "ellipse", "east": 50, "north": 50, "width": 50, "height": 100,
                "min_cm": 35, "max_cm": 110
            }
        });
        let run = |spec| public_profile(serde_json::from_value(spec).unwrap());
        let basin = run(request.clone()).unwrap();
        let retained = basin["footprint"]["retained"].as_array().unwrap();
        for (index, value) in retained.iter().enumerate() {
            // The transect passes through the centre. The closed ellipse
            // intersects both samples exactly at east ±1.5 km.
            assert_eq!(value.as_bool(), Some((12..=36).contains(&index)));
        }
        assert_eq!(run(basin["request"].clone()).unwrap(), basin);
        let mut stale = basin["request"].clone();
        stale["footprint"]["min_cm"] = json!(36);
        assert_eq!(run(stale).unwrap_err().code, "E_STALE");
        let mut invalid = request;
        invalid["footprint"]["width"] = json!(0);
        assert_eq!(run(invalid).unwrap_err().code, "E_RIDGE_PROFILE");
    }

    #[test]
    fn the_embedded_arrow_layout_checks_the_frame_units_order_and_null_policy() {
        let grid = validate_grid(ARROW).unwrap();
        assert_eq!(grid.batch_rows, [512, 512, 512, 512, 353]);
        assert_eq!(
            grid.arrow_sha256,
            "bfc82cdf3fedb52708f505de4c1dd217a780bf802c44aa830e998a86ab36eb59"
        );
        assert!(validate_grid(&ARROW[..ARROW.len() - 1]).is_err());
        assert!(validate_grid(&[0; 50]).is_err());
        assert!(validate_grid(include_bytes!("../../arrow/fixtures/terrain.arrows")).is_err());

        let mut changed = viz_lang_arrow::decode(ARROW).unwrap().remove(0);
        changed.metadata.insert("frame".into(), "WGS84".into());
        assert!(append_batch(&changed, &mut Vec::new()).is_err());
        changed.metadata.insert("frame".into(), FRAME.into());
        changed.columns[2]
            .metadata
            .insert("unit".into(), "m".into());
        assert!(append_batch(&changed, &mut Vec::new()).is_err());
        changed.columns[2]
            .metadata
            .insert("unit".into(), "cm".into());
        changed.columns.swap(0, 1);
        assert!(append_batch(&changed, &mut Vec::new()).is_err());
        changed.columns.swap(0, 1);

        let column = changed.columns[0].values;
        let mut out_of_order = column.to_vec();
        out_of_order[..4].copy_from_slice(&column[4..8]);
        changed.columns[0].values = &out_of_order;
        assert!(append_batch(&changed, &mut Vec::new()).is_err());
        changed.columns[0].values = column;
        let bad_validity = [0u8; 64];
        changed.columns[2].validity = &bad_validity;
        assert!(append_batch(&changed, &mut Vec::new()).is_err());
    }
}
