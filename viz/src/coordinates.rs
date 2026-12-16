//! Explicit coordinate conversions for maps and body geometry.
//!
//! Geographic angles are degrees, longitude is positive east, and latitude is
//! planetocentric. Earth coordinates mean WGS84 longitude/latitude; lunar
//! coordinates mean the Moon mean-Earth/polar-axis frame. Custom bodies carry
//! a named frame and radius. Length values always carry their unit.
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use viz_lang_compiler::{Diagnostic, VizResult};

const EARTH_RADIUS_KM: f64 = 6378.137;
const MOON_RADIUS_KM: f64 = 1737.4;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LonLat {
    pub lon_deg: f64,
    pub lat_deg: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "BodyFrameWire")]
pub enum BodyFrame {
    EarthWgs84,
    MoonMeanEarthPolar,
    Custom { name: String, radius: Length },
}

#[derive(Deserialize)]
enum BodyFrameWire {
    EarthWgs84,
    MoonMeanEarthPolar,
    Custom { name: String, radius: Length },
}
impl TryFrom<BodyFrameWire> for BodyFrame {
    type Error = String;
    fn try_from(w: BodyFrameWire) -> Result<Self, Self::Error> {
        match w {
            BodyFrameWire::EarthWgs84 => Ok(Self::EarthWgs84),
            BodyFrameWire::MoonMeanEarthPolar => Ok(Self::MoonMeanEarthPolar),
            BodyFrameWire::Custom { name, radius } => {
                if name.trim().is_empty() || !radius.value.is_finite() || radius.value <= 0. {
                    Err("custom body frame needs a name and positive finite radius".into())
                } else {
                    Ok(Self::Custom { name, radius })
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SurfacePoint {
    pub lon_lat: LonLat,
    pub frame: BodyFrame,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum LengthUnit {
    Meter,
    Kilometer,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Length {
    pub value: f64,
    pub unit: LengthUnit,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OrthographicPoint {
    pub x: f64,
    pub y: f64,
    pub depth: f64,
}

impl BodyFrame {
    pub fn earth() -> Self {
        Self::EarthWgs84
    }
    pub fn moon_mean_earth_polar() -> Self {
        Self::MoonMeanEarthPolar
    }
    pub fn custom(name: impl Into<String>, radius: Length) -> VizResult<Self> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(err("custom body frame needs a name"));
        }
        valid_length(radius)?;
        Ok(Self::Custom { name, radius })
    }
    pub fn radius_km(&self) -> f64 {
        match self {
            Self::EarthWgs84 => EARTH_RADIUS_KM,
            Self::MoonMeanEarthPolar => MOON_RADIUS_KM,
            Self::Custom { radius, .. } => to_km(*radius),
        }
    }
}

fn err(message: &str) -> Diagnostic {
    Diagnostic::new("coordinate", message)
}
fn valid_length(l: Length) -> VizResult<()> {
    if !l.value.is_finite() || l.value <= 0. {
        Err(err("radius must be finite and positive"))
    } else {
        Ok(())
    }
}
fn to_km(l: Length) -> f64 {
    match l.unit {
        LengthUnit::Meter => l.value / 1000.,
        LengthUnit::Kilometer => l.value,
    }
}
fn validate(p: LonLat) -> VizResult<()> {
    if !p.lon_deg.is_finite() || !p.lat_deg.is_finite() {
        return Err(err("longitude and latitude must be finite"));
    }
    if !(-90. ..=90.).contains(&p.lat_deg) {
        return Err(err("latitude must be between -90 and 90 degrees"));
    }
    Ok(())
}
fn radians(d: f64) -> f64 {
    d * PI / 180.
}
fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.).rem_euclid(360.) - 180.
}

/// Convert east-positive longitude and planetocentric latitude to the local
/// unit sphere convention [east, right(local x), back(local y), north(up z)]:
/// [sin(lon)cos(lat), -cos(lon)cos(lat), sin(lat)].
pub fn lon_lat_to_unit_sphere(p: LonLat) -> VizResult<[f64; 3]> {
    validate(p)?;
    let (lon, lat) = (radians(p.lon_deg), radians(p.lat_deg));
    let c = lat.cos();
    Ok([lon.sin() * c, -lon.cos() * c, lat.sin()])
}

pub fn unit_sphere_to_lon_lat(v: [f64; 3]) -> VizResult<LonLat> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err("sphere vector must be finite"));
    }
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if n == 0. {
        return Err(err("zero vector has no geographic coordinate"));
    }
    let [x, y, z] = v.map(|x| x / n);
    Ok(LonLat {
        lon_deg: wrap_lon(x.atan2(-y).to_degrees()),
        lat_deg: z.clamp(-1., 1.).asin().to_degrees(),
    })
}

/// Orthographic projection centered at `center`; x is right, y is up, and
/// depth is positive toward the viewer. Back-hemisphere points are rejected.
pub fn orthographic(p: LonLat, center: LonLat) -> VizResult<OrthographicPoint> {
    validate(p)?;
    validate(center)?;
    let (lon, lat, lon0, lat0) = (
        radians(p.lon_deg),
        radians(p.lat_deg),
        radians(center.lon_deg),
        radians(center.lat_deg),
    );
    let dl = lon - lon0;
    let depth = lat0.sin() * lat.sin() + lat0.cos() * lat.cos() * dl.cos();
    if depth < 0. {
        return Err(err(
            "point is on the far hemisphere of the orthographic view",
        ));
    }
    Ok(OrthographicPoint {
        x: lat.cos() * dl.sin(),
        y: lat0.cos() * lat.sin() - lat0.sin() * lat.cos() * dl.cos(),
        depth,
    })
}

/// Normalized equirectangular projection, centered on `center_lon_deg`.
/// Output domain is x [-1,1), y [-1,1], with the dateline seam wrapped.
pub fn equirectangular(p: LonLat, center_lon_deg: f64) -> VizResult<[f64; 2]> {
    validate(p)?;
    if !center_lon_deg.is_finite() {
        return Err(err("projection center must be finite"));
    }
    Ok([wrap_lon(p.lon_deg - center_lon_deg) / 180., p.lat_deg / 90.])
}

/// Earth-only normalized Web Mercator (EPSG:3857 shape), clipping at ±85.05112878°.
pub fn web_mercator(p: SurfacePoint) -> VizResult<[f64; 2]> {
    if p.frame != BodyFrame::EarthWgs84 {
        return Err(err("Web Mercator accepts Earth WGS84 coordinates only"));
    }
    validate(p.lon_lat)?;
    let lat = p
        .lon_lat
        .lat_deg
        .clamp(-85.0511287798066, 85.0511287798066)
        .to_radians();
    Ok([
        wrap_lon(p.lon_lat.lon_deg) / 180.,
        (0.5 * (1. + lat.sin()) / (1. - lat.sin())).ln() / (2. * PI),
    ])
}

/// Sample a great-circle path, choosing the short arc across the antimeridian.
/// Antipodal endpoints have no unique short arc and return an error.
pub fn great_circle_arc(a: LonLat, b: LonLat, segments: usize) -> VizResult<Vec<LonLat>> {
    validate(a)?;
    validate(b)?;
    if segments == 0 {
        return Err(err("great-circle arc needs at least one segment"));
    }
    let av = lon_lat_to_unit_sphere(a)?;
    let bv = lon_lat_to_unit_sphere(b)?;
    let dot = (0..3).map(|i| av[i] * bv[i]).sum::<f64>().clamp(-1., 1.);
    let omega = dot.acos();
    if (PI - omega).abs() < 1e-10 {
        return Err(err(
            "antipodal endpoints do not define a unique great-circle arc",
        ));
    }
    let mut out = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let v = if omega < 1e-12 {
            av
        } else {
            let s = omega.sin();
            let u = ((1. - t) * omega).sin() / s;
            let w = (t * omega).sin() / s;
            [
                u * av[0] + w * bv[0],
                u * av[1] + w * bv[1],
                u * av[2] + w * bv[2],
            ]
        };
        out.push(unit_sphere_to_lon_lat(v)?);
    }
    Ok(out)
}

/// North-polar azimuthal-equidistant view; returns normalized x/y.
pub fn polar(p: LonLat) -> VizResult<[f64; 2]> {
    validate(p)?;
    let rho = (90. - p.lat_deg) / 180.;
    let lon = radians(p.lon_deg);
    Ok([rho * lon.sin(), -rho * lon.cos()])
}

/// Body-fixed Cartesian position in the documented sphere basis, in requested units.
pub fn spherical(p: SurfacePoint, radius: Length) -> VizResult<[f64; 3]> {
    validate(p.lon_lat)?;
    valid_length(radius)?;
    if let BodyFrame::Custom {
        radius: body_radius,
        ..
    } = p.frame
    {
        valid_length(body_radius)?;
    }
    let unit = lon_lat_to_unit_sphere(p.lon_lat)?;
    let scale = match radius.unit {
        LengthUnit::Meter => radius.value,
        LengthUnit::Kilometer => radius.value,
    };
    Ok(unit.map(|v| v * scale))
}

/// Cylindrical body coordinates [radial distance, longitude radians, height].
/// Height is explicit so latitude is never silently treated as altitude.
pub fn cylindrical(lon_deg: f64, radius: Length, height: Length) -> VizResult<[f64; 3]> {
    if !lon_deg.is_finite() {
        return Err(err("longitude must be finite"));
    }
    valid_length(radius)?;
    if !height.value.is_finite() {
        return Err(err("height must be finite"));
    }
    Ok([radius.value, radians(lon_deg), height.value])
}
