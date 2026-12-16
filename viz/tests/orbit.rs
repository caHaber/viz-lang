use viz_runtime::orbit::*;

fn close(a: f64, b: f64, eps: f64) {
    assert!((a - b).abs() <= eps, "{a} != {b}");
}

#[test]
fn lunar_reference_orbit_and_periodicity() {
    let orbit = Orbit::moon();
    let start = orbit.sample(0.).unwrap();
    close(start.distance_km, 384_400. * (1. - 0.0549), 1e-6);
    close(start.phase_deg, 0., 1e-12);
    let end = orbit.sample(27.32166).unwrap();
    close(start.position_km.0, end.position_km.0, 1e-7);
    close(start.position_km.1, end.position_km.1, 1e-7);
    close(start.position_km.2, end.position_km.2, 1e-7);
    close(
        start.speed_km_per_day,
        (start.velocity_km_per_day.0.powi(2)
            + start.velocity_km_per_day.1.powi(2)
            + start.velocity_km_per_day.2.powi(2))
        .sqrt(),
        1e-12,
    );
}

#[test]
fn barycenter_and_inclination_are_consistent() {
    let mut el = *Orbit::moon().elements();
    el.inclination_deg = 90.;
    el.mean_anomaly_at_epoch_deg = 90.;
    let s = Orbit::new(el).unwrap().sample(0.).unwrap();
    assert!(s.position_km.2 > 0.);
    for (earth, moon) in [
        (s.barycentric_earth_km.0, s.barycentric_moon_km.0),
        (s.barycentric_earth_km.1, s.barycentric_moon_km.1),
        (s.barycentric_earth_km.2, s.barycentric_moon_km.2),
    ] {
        close(earth * 81.3005690769 + moon, 0., 1e-8);
    }
    close(
        s.barycentric_earth_km.2.abs() / s.barycentric_moon_km.2.abs(),
        1. / 81.3005690769,
        1e-12,
    );
}

#[test]
fn path_camera_and_json_shape() {
    let path = Orbit::moon().sample_path(17).unwrap();
    assert_eq!(path.len(), 17);
    close(path[0].0, path[16].0, 1e-7);
    let north = camera_orbit_position(4., 0., 90.);
    close(north.0, 0., 1e-14);
    close(north.2, 4., 1e-14);
    let json = serde_json::to_string(&north).unwrap();
    assert!(json.starts_with('[') && json.ends_with(']'));
    assert_eq!(serde_json::from_str::<Vec<f64>>(&json).unwrap().len(), 3);
}

#[test]
fn rejects_bad_elements_and_times() {
    let mut el = *Orbit::moon().elements();
    el.eccentricity = 1.;
    assert_eq!(Orbit::new(el).unwrap_err(), OrbitError::InvalidElements);
    assert_eq!(
        Orbit::moon().sample(f64::NAN).unwrap_err(),
        OrbitError::NonFiniteTime
    );
    assert_eq!(
        Orbit::moon().sample_path(1).unwrap_err(),
        OrbitError::InvalidSampleCount
    );
    for e in [0., 0.0549, 0.9, 0.999] {
        let m = 2.7;
        let eccentric = solve_kepler(m, e).unwrap();
        close(eccentric - e * eccentric.sin(), m, 1e-12);
    }
}
