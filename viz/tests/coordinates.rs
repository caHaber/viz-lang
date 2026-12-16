use viz_runtime::coordinates::*;

fn close(a: f64, b: f64, eps: f64) {
    assert!((a - b).abs() <= eps, "{a} != {b}");
}

#[test]
fn sphere_round_trip_and_poles() {
    for p in [
        LonLat {
            lon_deg: 0.,
            lat_deg: 0.,
        },
        LonLat {
            lon_deg: 179.5,
            lat_deg: 42.,
        },
        LonLat {
            lon_deg: -90.,
            lat_deg: -70.,
        },
    ] {
        let q = unit_sphere_to_lon_lat(lon_lat_to_unit_sphere(p).unwrap()).unwrap();
        close((q.lon_deg - p.lon_deg).abs(), 0., 1e-10);
        close(q.lat_deg, p.lat_deg, 1e-10);
    }
    let north = lon_lat_to_unit_sphere(LonLat {
        lon_deg: 135.,
        lat_deg: 90.,
    })
    .unwrap();
    close(north[2], 1., 1e-15);
    close(north[0], 0., 1e-15);
    close(north[1], 0., 1e-15);
    let pole = unit_sphere_to_lon_lat([0., 0., 1.]).unwrap();
    close(pole.lat_deg, 90., 1e-12);
}

#[test]
fn projections_keep_orientation_and_seam() {
    let origin = LonLat {
        lon_deg: 0.,
        lat_deg: 0.,
    };
    let east = orthographic(
        LonLat {
            lon_deg: 10.,
            lat_deg: 0.,
        },
        origin,
    )
    .unwrap();
    assert!(east.x > 0.);
    close(east.y, 0., 1e-15);
    assert!(east.depth > 0.);
    let north = orthographic(
        LonLat {
            lon_deg: 0.,
            lat_deg: 10.,
        },
        origin,
    )
    .unwrap();
    assert!(north.y > 0.);
    assert!(
        orthographic(
            LonLat {
                lon_deg: 180.,
                lat_deg: 0.
            },
            origin
        )
        .is_err()
    );
    let xy = equirectangular(
        LonLat {
            lon_deg: 181.,
            lat_deg: 20.,
        },
        0.,
    )
    .unwrap();
    close(xy[0], -179. / 180., 1e-12);
    close(xy[1], 20. / 90., 1e-12);
    let path = great_circle_arc(
        LonLat {
            lon_deg: 179.,
            lat_deg: 0.,
        },
        LonLat {
            lon_deg: -179.,
            lat_deg: 0.,
        },
        4,
    )
    .unwrap();
    assert!(path.iter().all(|p| p.lon_deg.abs() > 170.));
    assert!(
        great_circle_arc(
            origin,
            LonLat {
                lon_deg: 180.,
                lat_deg: 0.
            },
            3
        )
        .is_err()
    );
}

#[test]
fn earth_moon_and_units_are_explicit() {
    let p = LonLat {
        lon_deg: 0.,
        lat_deg: 0.,
    };
    let earth = SurfacePoint {
        lon_lat: p,
        frame: BodyFrame::earth(),
    };
    let moon = SurfacePoint {
        lon_lat: p,
        frame: BodyFrame::moon_mean_earth_polar(),
    };
    assert!(web_mercator(earth.clone()).is_ok());
    assert!(web_mercator(moon.clone()).is_err());
    let custom = BodyFrame::custom(
        "Mars sphere",
        Length {
            value: 3390.,
            unit: LengthUnit::Kilometer,
        },
    )
    .unwrap();
    assert_eq!(custom.radius_km(), 3390.);
    let xyz = spherical(
        moon,
        Length {
            value: 1.,
            unit: LengthUnit::Meter,
        },
    )
    .unwrap();
    close(xyz[1], -1., 1e-12);
    assert!(
        BodyFrame::custom(
            "x",
            Length {
                value: f64::NAN,
                unit: LengthUnit::Meter
            }
        )
        .is_err()
    );
}

#[test]
fn mercator_clips_poles_and_polar_origin_is_north() {
    let earth = BodyFrame::earth();
    assert!(
        web_mercator(SurfacePoint {
            lon_lat: LonLat {
                lon_deg: 0.,
                lat_deg: 90.
            },
            frame: earth
        })
        .unwrap()[1]
            <= 1.
    );
    let p = polar(LonLat {
        lon_deg: 0.,
        lat_deg: 90.,
    })
    .unwrap();
    close(p[0], 0., 1e-12);
    close(p[1], 0., 1e-12);
}

#[test]
fn deserialization_rejects_invalid_custom_frame_radius() {
    let bad = r#"{"Custom":{"name":"","radius":{"value":-1.0,"unit":"Meter"}}}"#;
    assert!(serde_json::from_str::<BodyFrame>(bad).is_err());
}
