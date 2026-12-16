use serde_json::{Value, json};
use std::time::Instant;
use viz_lang_compiler::{Body, Missing, parse, verify};
use viz_runtime::lunar::{LunarCatalogues, check_catalogues};

fn input() -> (Value, Value) {
    (
        serde_json::from_str(include_str!("../examples/atlas/data/moon-features.json")).unwrap(),
        serde_json::from_str(include_str!("../examples/atlas/data/apollo-sites.json")).unwrap(),
    )
}

#[test]
fn checked_catalogues_preserve_their_declared_source_frames_and_project_numeric_rows() {
    let (moon, nasa) = input();
    let start = Instant::now();
    let catalogues = check_catalogues(moon.clone(), nasa.clone()).unwrap();
    let ingest = start.elapsed();
    assert_eq!(
        catalogues.gazetteer.coordinate_frame(),
        moon["coordinate_frame"]
    );
    assert_eq!(
        catalogues.apollo.coordinate_frame(),
        nasa["coordinate_frame"]
    );
    catalogues
        .gazetteer
        .require_compatible(&catalogues.gazetteer)
        .unwrap();
    assert_eq!(
        catalogues
            .gazetteer
            .require_compatible(&catalogues.apollo)
            .unwrap_err()
            .code,
        "E_LUNAR_FRAME"
    );

    let left = &catalogues.gazetteer;
    assert_eq!(left.features().len(), 15);
    assert_eq!(left.table().chart, "lunar_features");
    assert_eq!(left.table().columns, ["latitude_deg", "diameter_km"]);
    for ((feature, row), original) in left
        .features()
        .iter()
        .zip(&left.table().rows)
        .zip(moon["features"].as_array().unwrap())
    {
        assert_eq!(
            *row,
            [
                original["latitude_deg"].as_f64().unwrap(),
                original["diameter_km"].as_f64().unwrap()
            ]
        );
        assert_eq!(feature.source_url, original["source_url"]);
        assert_eq!(feature.frame, original["frame"]);
    }
    let start = Instant::now();
    let aristarchus = left.features().iter().find(|f| f.id == "usgs-380").unwrap();
    assert_eq!(aristarchus.name, "Aristarchus");
    assert_eq!(aristarchus.latitude_deg, 23.7299);
    assert!((aristarchus.longitude_deg_east + 47.4901).abs() < 1e-12);
    assert_eq!(aristarchus.diameter_km, Some(39.994484));
    let first_lookup = start.elapsed();

    let right = &catalogues.apollo;
    assert_eq!(right.features().len(), 6);
    assert_eq!(right.table().chart, "apollo_sites");
    assert_eq!(
        right.table().columns,
        ["longitude_deg_east", "latitude_deg"]
    );
    assert_eq!(
        right.table().feature_ids,
        [
            "apollo-11",
            "apollo-12",
            "apollo-14",
            "apollo-15",
            "apollo-16",
            "apollo-17"
        ]
    );
    for ((feature, row), original) in right
        .features()
        .iter()
        .zip(&right.table().rows)
        .zip(nasa["sites"].as_array().unwrap())
    {
        assert_eq!(
            *row,
            [
                original["longitude_deg_east"].as_f64().unwrap(),
                original["latitude_deg"].as_f64().unwrap()
            ]
        );
        assert_eq!(feature.frame, nasa["coordinate_frame"]);
        assert_eq!(feature.source_url, nasa["source"]);
        assert_eq!(feature.diameter_km, None);
    }
    assert_eq!(right.table().rows[0], [23.47314, 0.67416]);

    let mut reordered = moon;
    reordered["features"].as_array_mut().unwrap().reverse();
    let reverse = check_catalogues(reordered, nasa).unwrap();
    assert_eq!(
        reverse
            .gazetteer
            .table()
            .feature_ids
            .iter()
            .rev()
            .collect::<Vec<_>>(),
        left.table().feature_ids.iter().collect::<Vec<_>>(),
    );
    eprintln!(
        "Lunar profile check and both projections: {ingest:?}; in-memory ID lookup: {first_lookup:?}"
    );
}

fn rejected(result: viz_lang_compiler::VizResult<LunarCatalogues>, expected: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code, "E_LUNAR");
    assert!(error.message.contains(expected), "{error}");
}

#[test]
fn rejects_metadata_that_would_collapse_mix_or_invent_lunar_data() {
    let (moon, nasa) = input();
    let mut broken = moon.clone();
    broken["coordinate_frame"] = nasa["coordinate_frame"].clone();
    rejected(check_catalogues(broken, nasa.clone()), "coordinate frame");
    let mut broken = moon.clone();
    broken["features"][0]["frame"] = nasa["coordinate_frame"].clone();
    rejected(check_catalogues(broken, nasa.clone()), "record frame");
    let mut broken = nasa.clone();
    broken["coordinate_frame"] = json!("planetocentric");
    rejected(check_catalogues(moon.clone(), broken), "coordinate frame");
    let mut broken = nasa.clone();
    broken["units"]["coordinates"] = json!("radians");
    rejected(check_catalogues(moon.clone(), broken), "degrees");
    let mut broken = nasa.clone();
    broken["sites"][0]["diameter_km"] = json!(0.0);
    rejected(check_catalogues(moon.clone(), broken), "unknown field");
    let mut broken = nasa.clone();
    broken["sites"][1]["mission"] = broken["sites"][0]["mission"].clone();
    rejected(
        check_catalogues(moon.clone(), broken),
        "duplicate Apollo mission",
    );
    let mut broken = nasa.clone();
    broken["sites"][0]["longitude_deg_east"] = json!(361.0);
    rejected(check_catalogues(moon.clone(), broken), "east longitude");
    let mut broken = moon.clone();
    broken["units"]["diameter"] = json!("m");
    rejected(check_catalogues(broken, nasa.clone()), "kilometres");
    let mut broken = moon.clone();
    broken["features"][0]["diameter_km"] = Value::Null;
    rejected(check_catalogues(broken, nasa.clone()), "invalid type");
    let mut broken = moon.clone();
    broken["features"][0]["source_url"] =
        json!("http://planetarynames.wr.usgs.gov.evil.test/Feature/419");
    rejected(check_catalogues(broken, nasa.clone()), "source URL");
    let mut broken = moon.clone();
    broken["features"][1]["source_url"] = broken["features"][0]["source_url"].clone();
    rejected(check_catalogues(broken, nasa), "duplicate USGS feature");
}

#[test]
fn checked_chart_axes_list_coordinate_and_diameter_units_explicitly() {
    let program = parse(include_str!("../examples/lunar.viz")).unwrap();
    verify(&program).unwrap();
    for (name, first, second) in [
        ("lunar_features", "deg", "km"),
        ("apollo_sites", "deg", "deg"),
    ] {
        let Body::Chart(chart) = &program[name].body else {
            panic!("expected chart")
        };
        assert_eq!(
            chart.units.as_ref().unwrap(),
            &[first.to_owned(), second.to_owned(), String::new()]
        );
        assert_eq!(chart.missing, Missing::Reject);
    }
    let Body::Chart(apollo) = &program["apollo_sites"].body else {
        panic!("expected chart")
    };
    assert!(apollo.axes[0].contains("° east"));

    let (moon, nasa) = input();
    let catalogues = check_catalogues(moon, nasa).unwrap();
    for (table, series) in [
        (catalogues.gazetteer.table(), "USGS / IAU named features"),
        (catalogues.apollo.table(), "NASA NSSDC landing sites"),
    ] {
        let rows: Vec<_> = table.rows.iter().map(|row| json!(row)).collect();
        let chart = viz_runtime::bind_checked(&program, table.chart, &rows, vec![]).unwrap();
        assert_eq!(chart.series[0].name, series);
        assert_eq!(
            chart.series[0].points,
            table
                .rows
                .iter()
                .map(|&[x, y]| Some([x, y, 0.0]))
                .collect::<Vec<_>>()
        );
    }
}
