//! Bounded flight-scene decoding, local ENU sampling and typed chart data.
use serde::{Deserialize, Serialize, de};
use sha2::{Digest, Sha256};
use std::{fmt, ops::Deref};
use viz_lang_compiler::{Diagnostic, VizResult, hash};

pub const MAX_FLIGHT_BYTES: usize = 1_048_576;
pub const MAX_FLIGHT_ROWS: usize = 4096;
pub const FLIGHT_FORMAT: &str = "viz-flight-scene@1";
const MAX_TEXT_UNITS: usize = 220;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlightAxes {
    LocalEnu,
    LocalNed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlightVerticalReference {
    HeightAboveLocalOrigin,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FlightFrame {
    pub id: FlightAxes,
    pub origin: String,
    pub vertical_reference: FlightVerticalReference,
}

// Source descriptors may contain extensions retained in FlightScene::raw.
// A standalone FlightFrame request instead rejects unknown constraint keys.
#[derive(Deserialize)]
#[serde(remote = "FlightFrame")]
struct SourceFrame {
    id: FlightAxes,
    origin: String,
    vertical_reference: FlightVerticalReference,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FlightSourceKind {
    Synthetic,
    Observed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FlightProvenance {
    pub kind: FlightSourceKind,
    pub source: String,
    pub license: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightUnits {
    pub position: String,
    pub time: String,
    pub attitude: String,
    pub airspeed: String,
    pub wind: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightAngles {
    pub heading: String,
    pub pitch: String,
    pub bank: String,
    pub wind: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightGeometry {
    pub asset: String,
    pub forward: String,
    pub up: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightCamera {
    pub projection: String,
    pub azimuth_deg: f64,
    pub elevation_deg: f64,
    pub zoom: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightLighting {
    pub key_enu: [f64; 3],
    pub ambient: f64,
    pub diffuse: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlightMetadata {
    pub format: String,
    pub title: String,
    pub provenance: FlightProvenance,
    #[serde(deserialize_with = "SourceFrame::deserialize")]
    pub frame: FlightFrame,
    pub units: FlightUnits,
    pub angles: FlightAngles,
    pub geometry: FlightGeometry,
    pub interpolation: String,
    pub camera: FlightCamera,
    pub lighting: FlightLighting,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct FlightRow {
    pub t: f64,
    pub position: [f64; 3],
    pub heading: f64,
    pub pitch: f64,
    pub bank: f64,
    pub airspeed: f64,
    pub wind_from: f64,
    pub wind_speed: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct FlightSample {
    #[serde(flatten)]
    pub row: FlightRow,
    /// Local Up change in metres per elapsed second.
    pub vertical: f64,
}

impl Deref for FlightSample {
    type Target = FlightRow;

    fn deref(&self) -> &FlightRow {
        &self.row
    }
}

#[derive(Deserialize)]
struct Profile {
    #[serde(flatten)]
    metadata: FlightMetadata,
    #[serde(deserialize_with = "bounded_rows")]
    rows: Vec<FlightRow>,
}

fn bounded_rows<'de, D>(deserializer: D) -> Result<Vec<FlightRow>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Rows;

    impl<'de> de::Visitor<'de> for Rows {
        type Value = Vec<FlightRow>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "between 2 and {MAX_FLIGHT_ROWS} trajectory rows")
        }

        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut rows = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX_FLIGHT_ROWS));
            while let Some(row) = seq.next_element()? {
                if rows.len() == MAX_FLIGHT_ROWS {
                    return Err(de::Error::invalid_length(MAX_FLIGHT_ROWS + 1, &self));
                }
                rows.push(row);
            }
            if rows.len() < 2 {
                return Err(de::Error::invalid_length(rows.len(), &self));
            }
            Ok(rows)
        }
    }

    deserializer.deserialize_seq(Rows)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FlightIdentity {
    /// SHA-256 of the original UTF-8 bytes, including any formatting.
    pub raw_sha256: String,
    /// Identity of the source declaration and original frame.
    pub source_id: String,
    /// Identity of the checked input and optional required frame.
    pub request_id: String,
}

#[derive(Debug)]
pub struct FlightScene {
    raw: String,
    metadata: FlightMetadata,
    identity: FlightIdentity,
    timeline: Vec<FlightRow>,
    duration: f64,
}

#[derive(Debug, Serialize)]
pub struct FlightMetadataReply<'a> {
    #[serde(flatten)]
    pub profile: &'a FlightMetadata,
    pub position_frame: FlightAxes,
    pub duration: f64,
    pub row_count: usize,
    pub identity: &'a FlightIdentity,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlightProjection {
    CoastalSpeed,
    BasinPath,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct FlightColumn {
    pub name: &'static str,
    pub unit: &'static str,
}

#[derive(Debug, Serialize)]
pub struct FlightTable<'a> {
    pub chart: &'static str,
    pub columns: [FlightColumn; 3],
    pub rows: Vec<[f64; 3]>,
    pub elapsed: Vec<f64>,
    pub source_frame: &'a FlightFrame,
    pub position_frame: Option<FlightAxes>,
    pub identity: &'a FlightIdentity,
    pub request_id: String,
}

fn fail(field: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_FLIGHT", message).details(serde_json::json!({"field":field}))
}

fn bounded(value: f64, low: f64, high: f64) -> bool {
    (low..=high).contains(&value)
}

fn bearing(value: f64) -> bool {
    (0.0..360.0).contains(&value)
}

fn with_row(error: Diagnostic, index: usize) -> Diagnostic {
    let field = error
        .details
        .as_deref()
        .and_then(|details| details.get("field"));
    let details = serde_json::json!({"field":field, "row":index});
    error.details(details)
}

impl FlightMetadata {
    fn validate(&mut self, expected: Option<&FlightFrame>) -> VizResult<()> {
        let text = |s: &str| !s.trim().is_empty() && s.encode_utf16().count() <= MAX_TEXT_UNITS;
        let FlightMetadata {
            format,
            title,
            provenance,
            frame,
            units,
            angles,
            geometry,
            interpolation,
            camera,
            lighting,
        } = self;
        if format != FLIGHT_FORMAT {
            return Err(fail(
                "format",
                "expected a viz-flight-scene@1 JSON document",
            ));
        }
        if !text(title) || !text(&provenance.source) || !text(&provenance.license) {
            return Err(fail(
                "provenance",
                "declare a title, source and licence of at most 220 UTF-16 units each",
            ));
        }
        if !text(&frame.origin) {
            return Err(fail(
                "frame.origin",
                "declare a local origin of at most 220 UTF-16 units",
            ));
        }
        if let Some(expected) = expected
            && frame != expected
        {
            return Err(fail(
                "frame",
                "flight frame and origin differ from the required declaration",
            )
            .details(serde_json::json!({"field":"frame","actual":frame,"expected":expected})));
        }
        if [
            units.position.as_str(),
            units.time.as_str(),
            units.attitude.as_str(),
            units.airspeed.as_str(),
            units.wind.as_str(),
        ] != ["m", "s", "deg", "m/s", "m/s"]
        {
            return Err(fail(
                "units",
                "expected metres, seconds, degrees and metres per second",
            ));
        }
        if [
            angles.heading.as_str(),
            angles.pitch.as_str(),
            angles.bank.as_str(),
            angles.wind.as_str(),
        ] != [
            "clockwise_grid_north",
            "positive_nose_up",
            "positive_right_wing_down",
            "from_clockwise_grid_north",
        ] {
            return Err(fail(
                "angles",
                "declare grid-north heading and wind-from bearing, positive nose-up pitch and right-wing-down bank",
            ));
        }
        if [
            geometry.asset.as_str(),
            geometry.forward.as_str(),
            geometry.up.as_str(),
        ] != ["research_aircraft.glb", "+X", "+Z"]
        {
            return Err(fail(
                "geometry",
                "select research_aircraft.glb with +X forward and +Z up",
            ));
        }
        if interpolation != "linear_short_arc" {
            return Err(fail(
                "interpolation",
                "expected linear interpolation with short-arc bearings",
            ));
        }
        if camera.projection != "orthographic"
            || !bounded(camera.azimuth_deg, -180.0, 180.0)
            || !bounded(camera.elevation_deg, -70.0, 70.0)
            || !bounded(camera.zoom, 0.6, 2.2)
        {
            return Err(fail("camera", "expected a bounded orthographic camera"));
        }
        let length = lighting.key_enu.iter().map(|x| x * x).sum::<f64>().sqrt();
        if !lighting.key_enu.iter().all(|&x| bounded(x, -1.0, 1.0))
            || length < 0.1
            || !bounded(lighting.ambient, 0.2, 1.0)
            || !bounded(lighting.diffuse, 0.0, 1.0)
            || lighting.ambient + lighting.diffuse > 1.5
        {
            return Err(fail(
                "lighting",
                "expected a bounded finite ENU key light, ambient and diffuse intensity",
            ));
        }
        lighting.key_enu = lighting.key_enu.map(|x| x / length);
        Ok(())
    }
}

impl FlightRow {
    fn validate(&self, previous: Option<f64>) -> VizResult<()> {
        if !bounded(self.t, 0.0, 86_400.0)
            || previous.map_or(self.t != 0.0, |t| self.t - t < 0.1 - 1e-9)
        {
            return Err(fail(
                "t",
                "time must start at zero and increase by at least 0.1 s per row",
            ));
        }
        if !self
            .position
            .iter()
            .all(|&x| bounded(x, -100_000.0, 100_000.0))
        {
            return Err(fail(
                "position",
                "expected finite local positions within 100 km per axis",
            ));
        }
        if !bearing(self.heading)
            || !bearing(self.wind_from)
            || !bounded(self.pitch, -80.0, 80.0)
            || !bounded(self.bank, -80.0, 80.0)
            || !bounded(self.airspeed, 0.0, 250.0)
            || !bounded(self.wind_speed, 0.0, 100.0)
        {
            return Err(fail(
                "attitude_and_speed",
                "expected bounded attitude, airspeed and wind values",
            ));
        }
        Ok(())
    }
}

/// Decode a local flight profile. Supplying an expected frame requires the
/// entire original declaration, including its exact origin, to match.
pub fn check_flight_scene(
    raw: &str,
    expected_frame: Option<&FlightFrame>,
) -> VizResult<FlightScene> {
    if raw.len() > MAX_FLIGHT_BYTES {
        return Err(fail("document", "flight JSON exceeds the 1 MiB byte limit"));
    }
    let profile: Profile =
        serde_json::from_str(raw).map_err(|e| fail("document", e.to_string()))?;
    let Profile {
        mut metadata,
        rows: mut timeline,
    } = profile;
    metadata.validate(expected_frame)?;
    let mut previous = None;
    for (index, row) in timeline.iter_mut().enumerate() {
        row.validate(previous).map_err(|e| with_row(e, index))?;
        previous = Some(row.t);
        if metadata.frame.id == FlightAxes::LocalNed {
            let [north, east, down] = row.position;
            row.position = [east, north, -down];
        }
    }
    let duration = timeline[timeline.len() - 1].t;
    let raw_sha256 = format!("{:x}", Sha256::digest(raw.as_bytes()));
    let source_id = hash(&(
        "viz-lang:flight-source@1",
        &metadata.provenance,
        &metadata.frame,
    ));
    let request_id = hash(&("viz-lang:flight-request@1", &raw_sha256, expected_frame));
    Ok(FlightScene {
        raw: raw.into(),
        metadata,
        identity: FlightIdentity {
            raw_sha256,
            source_id,
            request_id,
        },
        timeline,
        duration,
    })
}

impl FlightScene {
    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn metadata(&self) -> FlightMetadataReply<'_> {
        FlightMetadataReply {
            profile: &self.metadata,
            position_frame: FlightAxes::LocalEnu,
            duration: self.duration,
            row_count: self.timeline.len(),
            identity: &self.identity,
        }
    }

    pub fn timeline(&self) -> &[FlightRow] {
        &self.timeline
    }

    pub fn identity(&self) -> &FlightIdentity {
        &self.identity
    }

    pub fn sample_request_id(&self, elapsed: f64) -> VizResult<String> {
        finite_time(elapsed)?;
        Ok(hash(&(
            "viz-lang:flight-sample@1",
            &self.identity.request_id,
            elapsed.to_bits(),
        )))
    }

    pub fn projection_request_id(&self, projection: FlightProjection) -> String {
        hash(&(
            "viz-lang:flight-projection@1",
            &self.identity.request_id,
            projection,
        ))
    }

    /// Interpolate within the declared local ENU frame. Finite requests
    /// outside the timeline clamp to the nearest endpoint.
    pub fn sample(&self, elapsed: f64) -> VizResult<FlightSample> {
        finite_time(elapsed)?;
        let t = elapsed.clamp(0.0, self.duration);
        let i = self.timeline.partition_point(|row| row.t <= t);
        let left = i.saturating_sub(1).min(self.timeline.len() - 2);
        let [a, b] = [self.timeline[left], self.timeline[left + 1]];
        let span = b.t - a.t;
        let vertical = (b.position[2] - a.position[2]) / span;
        let row = if t == a.t {
            a
        } else if t == b.t {
            b
        } else {
            let w = (t - a.t) / span;
            let mix = |x, y| x + (y - x) * w;
            FlightRow {
                t,
                position: std::array::from_fn(|axis| mix(a.position[axis], b.position[axis])),
                heading: short_arc(a.heading, b.heading, w),
                pitch: mix(a.pitch, b.pitch),
                bank: mix(a.bank, b.bank),
                airspeed: mix(a.airspeed, b.airspeed),
                wind_from: short_arc(a.wind_from, b.wind_from, w),
                wind_speed: mix(a.wind_speed, b.wind_speed),
            }
        };
        Ok(FlightSample {
            row: FlightRow {
                heading: wrap(row.heading),
                wind_from: wrap(row.wind_from),
                ..row
            },
            vertical,
        })
    }

    /// Project authored rows in original order. Elapsed time always uses seconds.
    pub fn project(&self, projection: FlightProjection) -> FlightTable<'_> {
        let column = |name, unit| FlightColumn { name, unit };
        let (chart, columns, position_frame, project): (_, _, _, fn(&FlightRow) -> [f64; 3]) =
            match projection {
                FlightProjection::CoastalSpeed => (
                    "coastal_speed",
                    [
                        column("elapsed", "s"),
                        column("airspeed", "m/s"),
                        column("wind", "m/s"),
                    ],
                    None,
                    |r| [r.t, r.airspeed, r.wind_speed],
                ),
                FlightProjection::BasinPath => (
                    "basin_path",
                    [column("east", "m"), column("north", "m"), column("up", "m")],
                    Some(FlightAxes::LocalEnu),
                    |r| r.position,
                ),
            };
        FlightTable {
            chart,
            columns,
            rows: self.timeline.iter().map(project).collect(),
            elapsed: self.timeline.iter().map(|r| r.t).collect(),
            source_frame: &self.metadata.frame,
            position_frame,
            identity: &self.identity,
            request_id: self.projection_request_id(projection),
        }
    }
}

fn finite_time(elapsed: f64) -> VizResult<()> {
    if elapsed.is_finite() {
        Ok(())
    } else {
        Err(fail(
            "elapsed",
            "sample time must be a finite number of elapsed seconds",
        ))
    }
}

fn wrap(bearing: f64) -> f64 {
    let wrapped = bearing.rem_euclid(360.0);
    if wrapped == 0.0 || wrapped == 360.0 {
        0.0
    } else {
        wrapped
    }
}

fn short_arc(a: f64, b: f64, weight: f64) -> f64 {
    let delta = b - a;
    let signed = if delta >= 180.0 {
        delta - 360.0
    } else if delta < -180.0 {
        delta + 360.0
    } else {
        delta
    };
    a + signed * weight
}
