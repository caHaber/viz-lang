//! Keplerian two-body orbit helpers for educational visualizations.
//!
//! Coordinates are right-handed Cartesian kilometers, with +Z north. Angles
//! use degrees at the public boundary; elapsed and period values use days.
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Classical elements for a bound elliptical orbit about the origin.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OrbitElements {
    pub semi_major_axis_km: f64,
    pub eccentricity: f64,
    pub inclination_deg: f64,
    pub ascending_node_deg: f64,
    pub argument_of_periapsis_deg: f64,
    pub period_days: f64,
    pub mean_anomaly_at_epoch_deg: f64,
    pub epoch_day: f64,
}

/// Cartesian vector serialized as the JSON array `[x, y, z]`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Vec3(pub f64, pub f64, pub f64);
impl Vec3 {
    pub fn x(self) -> f64 {
        self.0
    }
    pub fn y(self) -> f64 {
        self.1
    }
    pub fn z(self) -> f64 {
        self.2
    }
    pub fn norm(self) -> f64 {
        (self.0 * self.0 + self.1 * self.1 + self.2 * self.2).sqrt()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OrbitState {
    pub position_km: Vec3,
    pub velocity_km_per_day: Vec3,
    pub distance_km: f64,
    pub speed_km_per_day: f64,
    pub elapsed_days: f64,
    /// Mean-anomaly phase, normalized to [0, 360).
    pub phase_deg: f64,
    pub true_anomaly_deg: f64,
    pub period_days: f64,
    /// Earth and Moon locations about their shared barycenter, using the
    /// conventional mean Earth/Moon mass ratio.
    pub barycentric_earth_km: Vec3,
    pub barycentric_moon_km: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrbitError {
    InvalidElements,
    NonFiniteTime,
    InvalidSampleCount,
    NoConvergence,
}
impl std::fmt::Display for OrbitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidElements => {
                "orbit elements must be finite, with a > 0, period > 0, and 0 <= eccentricity < 1"
            }
            Self::NonFiniteTime => "orbit time must be finite",
            Self::InvalidSampleCount => "choose 2 through 16385 orbit samples",
            Self::NoConvergence => "Kepler equation solver did not converge",
        })
    }
}
impl std::error::Error for OrbitError {}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Orbit {
    elements: OrbitElements,
}

impl Orbit {
    pub fn new(elements: OrbitElements) -> Result<Self, OrbitError> {
        let vals = [
            elements.semi_major_axis_km,
            elements.eccentricity,
            elements.inclination_deg,
            elements.ascending_node_deg,
            elements.argument_of_periapsis_deg,
            elements.period_days,
            elements.mean_anomaly_at_epoch_deg,
            elements.epoch_day,
        ];
        if vals.iter().any(|v| !v.is_finite())
            || elements.semi_major_axis_km <= 0.
            || elements.period_days <= 0.
            || !(0. ..1.).contains(&elements.eccentricity)
        {
            return Err(OrbitError::InvalidElements);
        }
        Ok(Self { elements })
    }
    pub fn moon() -> Self {
        Self::new(OrbitElements {
            semi_major_axis_km: 384_400.,
            eccentricity: 0.0549,
            inclination_deg: 5.145,
            ascending_node_deg: 0.,
            argument_of_periapsis_deg: 0.,
            period_days: 27.32166,
            mean_anomaly_at_epoch_deg: 0.,
            epoch_day: 0.,
        })
        .unwrap()
    }
    pub fn elements(&self) -> &OrbitElements {
        &self.elements
    }

    /// Sample at an absolute day value relative to the supplied epoch_day.
    pub fn sample(&self, day: f64) -> Result<OrbitState, OrbitError> {
        if !day.is_finite() {
            return Err(OrbitError::NonFiniteTime);
        }
        let e = self.elements;
        let n = TAU / e.period_days;
        let m =
            (e.mean_anomaly_at_epoch_deg.to_radians() + n * (day - e.epoch_day)).rem_euclid(TAU);
        let eccentric = solve_kepler(m, e.eccentricity)?;
        let den = 1. - e.eccentricity * eccentric.cos();
        let a = e.semi_major_axis_km;
        let q = (1. - e.eccentricity * e.eccentricity).sqrt();
        let px = a * (eccentric.cos() - e.eccentricity);
        let py = a * q * eccentric.sin();
        let vx = -a * eccentric.sin() * n / den;
        let vy = a * q * eccentric.cos() * n / den;
        let pos = rotate_orbit(Vec3(px, py, 0.), e);
        let vel = rotate_orbit(Vec3(vx, vy, 0.), e);
        let distance = pos.norm();
        let mass_ratio = 81.3005690769_f64;
        let earth = Vec3(
            -pos.0 / (1. + mass_ratio),
            -pos.1 / (1. + mass_ratio),
            -pos.2 / (1. + mass_ratio),
        );
        let moon = Vec3(
            pos.0 * mass_ratio / (1. + mass_ratio),
            pos.1 * mass_ratio / (1. + mass_ratio),
            pos.2 * mass_ratio / (1. + mass_ratio),
        );
        let true_anomaly = (q * eccentric.sin()).atan2(eccentric.cos() - e.eccentricity);
        if ![distance, vel.norm(), n, day - e.epoch_day]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(OrbitError::InvalidElements);
        }
        Ok(OrbitState {
            position_km: pos,
            velocity_km_per_day: vel,
            distance_km: distance,
            speed_km_per_day: vel.norm(),
            elapsed_days: day - e.epoch_day,
            phase_deg: m.to_degrees(),
            true_anomaly_deg: true_anomaly.to_degrees().rem_euclid(360.),
            period_days: e.period_days,
            barycentric_earth_km: earth,
            barycentric_moon_km: moon,
        })
    }
    /// Return `count` equally spaced points, including both ends of one orbit.
    pub fn sample_path(&self, count: usize) -> Result<Vec<Vec3>, OrbitError> {
        if !(2..=16385).contains(&count) {
            return Err(OrbitError::InvalidSampleCount);
        }
        (0..count)
            .map(|i| {
                self.sample(
                    self.elements.epoch_day
                        + self.elements.period_days * i as f64 / (count - 1) as f64,
                )
                .map(|s| s.position_km)
            })
            .collect()
    }
}

/// Solve E - e sin(E) = M. M may be any finite radians value.
pub fn solve_kepler(mean_anomaly_rad: f64, eccentricity: f64) -> Result<f64, OrbitError> {
    if !mean_anomaly_rad.is_finite()
        || !eccentricity.is_finite()
        || !(0. ..1.).contains(&eccentricity)
    {
        return Err(OrbitError::InvalidElements);
    }
    let m = mean_anomaly_rad.rem_euclid(TAU);
    let mut x = if eccentricity < 0.8 {
        m
    } else {
        std::f64::consts::PI
    };
    for _ in 0..64 {
        let f = x - eccentricity * x.sin() - m;
        let delta = f / (1. - eccentricity * x.cos());
        x -= delta;
        if delta.abs() < 1e-13 {
            return Ok(x);
        }
    }
    Err(OrbitError::NoConvergence)
}

/// Spherical camera position: azimuth is from +X toward +Y; elevation is from XY.
pub fn camera_orbit_position(radius: f64, azimuth_deg: f64, elevation_deg: f64) -> Vec3 {
    let (az, el) = (azimuth_deg.to_radians(), elevation_deg.to_radians());
    Vec3(
        radius * el.cos() * az.cos(),
        radius * el.cos() * az.sin(),
        radius * el.sin(),
    )
}

fn rotate_orbit(p: Vec3, e: OrbitElements) -> Vec3 {
    let (o, i, w) = (
        e.ascending_node_deg.to_radians(),
        e.inclination_deg.to_radians(),
        e.argument_of_periapsis_deg.to_radians(),
    );
    let (cw, sw) = (w.cos(), w.sin());
    let x = cw * p.0 - sw * p.1;
    let y = sw * p.0 + cw * p.1;
    let (ci, si) = (i.cos(), i.sin());
    let y = ci * y;
    let z = si * (sw * p.0 + cw * p.1);
    Vec3(o.cos() * x - o.sin() * y, o.sin() * x + o.cos() * y, z)
}
