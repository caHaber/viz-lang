//! Metadata joins and bounded spherical nearest-neighbour matching.
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use viz_lang_compiler::{Diagnostic, VizResult};

const MAX_ROWS: usize = 50_000;
const MAX_WORK: usize = 20_000_000;
const EARTH_R: f64 = 6_371_008.8;
const MOON_R: f64 = 1_737_400.0;
fn err(s: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_MATCH", s)
}

/// Match two arrays of metadata records. See docs/data-matching.md for the request schema.
pub fn match_data(request: &Value) -> VizResult<Value> {
    let left = records(
        request
            .get("left")
            .ok_or_else(|| err("missing left records"))?,
    )?;
    let right = records(
        request
            .get("right")
            .ok_or_else(|| err("missing right records"))?,
    )?;
    if left.len().saturating_add(right.len()) > MAX_ROWS {
        return Err(err("matching input exceeds 50,000 total records"));
    }
    if let Some(on) = request.get("on") {
        key_match(left, right, on)
    } else if let Some(n) = request.get("nearest") {
        nearest(left, right, n, request)
    } else {
        Err(err("request requires on or nearest"))
    }
}
fn records(v: &Value) -> VizResult<&[Value]> {
    if let Some(a) = v.as_array() {
        return Ok(a);
    }
    if v.get("type").and_then(Value::as_str) == Some("FeatureCollection") {
        return v
            .get("features")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| err("FeatureCollection.features must be an array"));
    }
    Err(err(
        "left and right must be arrays or GeoJSON FeatureCollections",
    ))
}
fn paths(v: &Value, side: &str) -> VizResult<Vec<String>> {
    let v = v
        .get(side)
        .ok_or_else(|| err(format!("on.{side} is required")))?;
    let p = if let Some(s) = v.as_str() {
        vec![s.to_owned()]
    } else if let Some(a) = v.as_array() {
        a.iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| err("key paths must be strings"))
            })
            .collect::<VizResult<Vec<_>>>()?
    } else {
        return Err(err("key path must be a string or array"));
    };
    if p.is_empty() || p.iter().any(|s| s.trim().is_empty()) {
        return Err(err("key paths cannot be empty"));
    }
    Ok(p)
}
fn get_path<'a>(row: &'a Value, path: &str) -> Option<&'a Value> {
    let mut v = row;
    for part in path.split('.') {
        v = v.get(part).or_else(|| {
            if part == "properties" {
                None
            } else {
                v.get("properties").and_then(|p| p.get(part))
            }
        })?;
    }
    Some(v)
}
fn tuple(row: &Value, ps: &[String]) -> Option<String> {
    let vals: Vec<&Value> = ps.iter().map(|p| get_path(row, p)).collect::<Option<_>>()?;
    if vals
        .iter()
        .any(|v| v.is_null() || v.is_array() || v.is_object())
    {
        return None;
    }
    serde_json::to_string(&vals).ok()
}
fn key_match(l: &[Value], r: &[Value], on: &Value) -> VizResult<Value> {
    let lp = paths(on, "left")?;
    let rp = paths(on, "right")?;
    if lp.len() != rp.len() {
        return Err(err(
            "left and right composite keys must have the same number of paths",
        ));
    }
    let mut idx: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, row) in r.iter().enumerate() {
        if let Some(k) = tuple(row, &rp) {
            idx.entry(k).or_default().push(i)
        }
    }
    let mut rows = Vec::new();
    let mut unmatched = Vec::new();
    let mut ambiguous = Vec::new();
    let mut used = HashSet::new();
    for (i, row) in l.iter().enumerate() {
        let hits = tuple(row, &lp).and_then(|k| idx.get(&k));
        match hits {
            None => {
                unmatched.push(i);
                rows.push(json!({"left":row,"right":null}));
            }
            Some(h) if h.len() != 1 => {
                ambiguous.push(i);
                rows.push(json!({"left":row,"right":null,"right_candidates":h}));
            }
            Some(h) => {
                used.insert(h[0]);
                rows.push(json!({"left":row,"right":r[h[0]]}));
            }
        }
    }
    let unused = (0..r.len())
        .filter(|i| !used.contains(i))
        .collect::<Vec<_>>();
    Ok(
        json!({"rows":rows,"matched":l.len()-unmatched.len()-ambiguous.len(),"unmatched":unmatched,"ambiguous":ambiguous,"unused_right":unused}),
    )
}
#[derive(Clone, Copy)]
struct Frame {
    radius: f64,
    west: bool,
    deg: bool,
}
fn frame(v: Option<&Value>) -> VizResult<Frame> {
    let v = v.ok_or_else(|| err("nearest requires left_frame and right_frame"))?;
    let body = v
        .get("body")
        .and_then(Value::as_str)
        .ok_or_else(|| err("frame body required"))?;
    let f = v
        .get("frame")
        .and_then(Value::as_str)
        .ok_or_else(|| err("frame name required"))?;
    let radius = match body {
        "earth" => {
            if f != "WGS84" {
                return Err(err("Earth matching requires WGS84 frame"));
            }
            EARTH_R
        }
        "moon" => {
            if f != "ME" {
                return Err(err("Moon matching requires ME frame"));
            }
            MOON_R
        }
        _ => return Err(err("body must be earth or moon")),
    };
    let longitude = match v
        .get("longitude")
        .map_or(Some("east"), Value::as_str)
        .unwrap_or("")
    {
        "east" => false,
        "west" => true,
        _ => return Err(err("longitude must be east or west")),
    };
    let deg = match v
        .get("units")
        .map_or(Some("degrees"), Value::as_str)
        .unwrap_or("")
    {
        "degrees" => true,
        "radians" => false,
        _ => return Err(err("units must be degrees or radians")),
    };
    Ok(Frame {
        radius,
        west: longitude,
        deg,
    })
}
fn coord(row: &Value, p: &[String], f: Frame) -> VizResult<(f64, f64)> {
    let (a, b) = if p.len() == 2 {
        (get_path(row, &p[0]), get_path(row, &p[1]))
    } else {
        return Err(err(
            "nearest coordinate paths must contain longitude and latitude",
        ));
    };
    let nums = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|x| x.is_finite());
    let (mut lon, mut lat) = if let (Some(x), Some(y)) = (nums(a), nums(b)) {
        (x, y)
    } else if let Some(c) = row
        .pointer("/geometry/coordinates")
        .and_then(Value::as_array)
        .filter(|a| a.len() >= 2)
    {
        match (nums(c.first()), nums(c.get(1))) {
            (Some(x), Some(y)) => (x, y),
            _ => return Err(err("GeoJSON coordinates must be finite numbers")),
        }
    } else {
        return Err(err("coordinate paths must resolve to finite numbers"));
    };
    if f.deg {
        if lat.abs() > 90.0 {
            return Err(err("latitude outside [-90,90] degrees"));
        }
        // Reduce each coordinate before subtracting. Opposite large finite
        // radians can otherwise overflow and equivalent wraps can disagree.
        if lon.abs() > 180.0 {
            lon %= 360.0;
        }
        lon = lon.to_radians();
        lat = lat.to_radians()
    } else if lat.abs() > std::f64::consts::FRAC_PI_2 {
        return Err(err("latitude outside [-pi/2,pi/2] radians"));
    }
    if lon.abs() > std::f64::consts::PI {
        lon = lon.rem_euclid(std::f64::consts::TAU);
        if lon > std::f64::consts::PI {
            lon -= std::f64::consts::TAU;
        }
    }
    if f.west {
        lon = -lon
    }
    // Every meridian represents the same pole, even at zero search radius.
    if lat.abs() == std::f64::consts::FRAC_PI_2 {
        lon = 0.;
    }
    Ok((lon, lat))
}
fn distance(a: (f64, f64), b: (f64, f64), r: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    let delta = (b.0 - a.0).abs();
    let dlon = delta.min(TAU - delta);
    let scale = a.1.cos() * b.1.cos();
    let haversine =
        |lat: f64, lon: f64| (lat * 0.5).sin().powi(2) + scale * (lon * 0.5).sin().powi(2);
    let h = haversine(b.1 - a.1, dlon);
    if h <= 0.5 {
        2. * r * h.sqrt().asin()
    } else {
        // Compute the distance from the antipode to avoid rounding the
        // haversine up to (or past) one for nearly opposite sites.
        let opposite = haversine(b.1 + a.1, PI - dlon);
        r * (PI - 2. * opposite.sqrt().asin())
    }
}
fn nearest(l: &[Value], r: &[Value], n: &Value, req: &Value) -> VizResult<Value> {
    let lp = n
        .get("left")
        .and_then(Value::as_array)
        .ok_or_else(|| err("nearest.left must contain [longitude, latitude] paths"))?;
    let rp = n
        .get("right")
        .and_then(Value::as_array)
        .ok_or_else(|| err("nearest.right must contain [longitude, latitude] paths"))?;
    let lp = lp
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| err("coordinate paths must be strings"))
        })
        .collect::<VizResult<Vec<_>>>()?;
    let rp = rp
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| err("coordinate paths must be strings"))
        })
        .collect::<VizResult<Vec<_>>>()?;
    if lp.len() != 2 || rp.len() != 2 {
        return Err(err("nearest coordinate paths must have length two"));
    }
    let lf = frame(req.get("left_frame"))?;
    let rf = frame(req.get("right_frame"))?;
    if lf.radius != rf.radius || lf.west != rf.west || lf.deg != rf.deg {
        return Err(err(
            "nearest frames must use the same body, frame, longitude direction, and units",
        ));
    }
    let max = n
        .get("max_m")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.)
        .ok_or_else(|| err("nearest.max_m must be a finite nonnegative number"))?;
    let lc = l
        .iter()
        .map(|v| coord(v, &lp, lf))
        .collect::<VizResult<Vec<_>>>()?;
    let rc = r
        .iter()
        .map(|v| coord(v, &rp, rf))
        .collect::<VizResult<Vec<_>>>()?;
    // A 5-degree spherical grid bounds candidate lookup to nearby cells. Cell
    // ranges are deliberately widened; the exact haversine test decides matches.
    const STEP: f64 = 5_f64.to_radians();
    let nlon = 72_i32;
    let nlat = 36_i32;
    let cell = |p: (f64, f64)| -> (i32, i32) {
        (
            ((p.0.rem_euclid(2. * std::f64::consts::PI) / STEP).floor() as i32).rem_euclid(nlon),
            (((p.1 + std::f64::consts::FRAC_PI_2) / STEP).floor() as i32).clamp(0, nlat - 1),
        )
    };
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (j, p) in rc.iter().enumerate() {
        grid.entry(cell(*p)).or_default().push(j)
    }
    let angular = (max / lf.radius).min(std::f64::consts::PI);
    let lat_cells = (angular / STEP).ceil() as i32 + 1;
    let mut work = 0usize;
    let mut rows = Vec::new();
    let mut unmatched = Vec::new();
    let mut used: HashSet<usize> = HashSet::new();
    const TIE_M: f64 = 1e-7;
    let mut candidates = Vec::<usize>::new();
    let mut hits = Vec::new();
    for (i, a) in lc.iter().enumerate() {
        // Every right record belongs to a single grid cell. The narrow
        // search visits fewer than nlon distinct wrapped columns, and the
        // wide search visits each bucket once. No per-row hash set needed.
        candidates.clear();
        let (_, cy) = cell(*a);
        let y0 = (cy - lat_cells).max(0);
        let y1 = (cy + lat_cells).min(nlat - 1);
        let pole = a.1.abs() + angular >= std::f64::consts::FRAC_PI_2 - STEP;
        let cos = (a.1.abs() + angular)
            .min(std::f64::consts::FRAC_PI_2)
            .cos()
            .max(0.0001);
        let lon_cells = if pole || angular >= std::f64::consts::PI {
            nlon
        } else {
            ((angular / cos) / STEP).ceil() as i32 + 1
        };
        if lon_cells * 2 + 1 >= nlon {
            for ((_, y), ids) in &grid {
                if *y >= y0 && *y <= y1 {
                    candidates.extend(ids)
                }
            }
        } else {
            let (cx, _) = cell(*a);
            for dx in -lon_cells..=lon_cells {
                let x = (cx + dx).rem_euclid(nlon);
                for y in y0..=y1 {
                    if let Some(ids) = grid.get(&(x, y)) {
                        candidates.extend(ids)
                    }
                }
            }
        }
        work = work.saturating_add(candidates.len());
        if work > MAX_WORK {
            return Err(err("nearest matching exceeds bounded candidate-work limit"));
        }
        let mut best = f64::INFINITY;
        hits.clear();
        for &j in &candidates {
            let d = distance(*a, rc[j], lf.radius);
            if d <= max && d - best <= TIE_M {
                if best - d > TIE_M {
                    hits.clear();
                }
                best = best.min(d);
                hits.push((j, d));
            }
        }
        // Ties must refer to the actual minimum. Pairwise closeness isn't
        // transitive, and the polar scan can visit buckets in any order.
        if hits.len() > 1 {
            hits.retain(|(_, d)| *d - best <= TIE_M);
        }
        if hits.len() == 1 {
            let j = hits[0].0;
            used.insert(j);
            rows.push(json!({"left":l[i],"right":r[j],"distance_m":best}));
        } else {
            if hits.is_empty() {
                unmatched.push(i)
            }
            let mut row = Map::new();
            row.insert("left".into(), l[i].clone());
            row.insert("right".into(), Value::Null);
            if !hits.is_empty() {
                let mut indices = hits.iter().map(|&(j, _)| j).collect::<Vec<_>>();
                indices.sort_unstable();
                row.insert("right_candidates".into(), json!(indices));
            }
            rows.push(Value::Object(row));
        }
    }
    let ambiguous = rows
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.get("right_candidates").map(|_| i))
        .collect::<Vec<_>>();
    let unused = (0..r.len())
        .filter(|i| !used.contains(i))
        .collect::<Vec<_>>();
    Ok(
        json!({"rows":rows,"matched":l.len()-unmatched.len()-ambiguous.len(),"unmatched":unmatched,"ambiguous":ambiguous,"unused_right":unused}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_join_reports_ambiguous_and_unmatched() {
        let q = json!({"left":[{"id":1},{"id":"1"},{"id":2}],"right":[{"code":1,"v":{"a":true}},{"code":1}],"on":{"left":"id","right":"code"}});
        let out = match_data(&q).unwrap();
        assert_eq!(out["matched"], 0);
        assert_eq!(out["ambiguous"], json!([0]));
        assert_eq!(out["unmatched"], json!([1, 2]));
    }
    #[test]
    fn distance_wrap_and_poles() {
        let a = (179_f64.to_radians(), 90_f64.to_radians());
        let b = (-179_f64.to_radians(), 90_f64.to_radians());
        assert!(distance(a, b, EARTH_R) < 1e-6);
        assert!(
            (distance(
                (179_f64.to_radians(), 0.),
                (-179_f64.to_radians(), 0.),
                EARTH_R
            ) - 222_390.)
                .abs()
                < 100.
        );
    }
    #[test]
    fn nearest_bounded_and_frame_checked() {
        let mut q = json!({"left":[{"lon":179.999,"lat":0.}],"right":[{"lng":-179.999,"lat":0.}],"nearest":{"left":["lon","lat"],"right":["lng","lat"],"max_m":250.0},"left_frame":{"body":"earth","frame":"WGS84","longitude":"east","units":"degrees"},"right_frame":{"body":"earth","frame":"WGS84","longitude":"east","units":"degrees"}});
        let out = match_data(&q).unwrap();
        assert_eq!(out["matched"], 1);
        assert!(out["rows"][0]["distance_m"].as_f64().unwrap() < 250.);
        q["right_frame"]["body"] = json!("moon");
        assert!(match_data(&q).is_err());
    }
    fn earth(left: Value, right: Value, max_m: f64) -> Value {
        let frame = json!({"body":"earth","frame":"WGS84","longitude":"east","units":"degrees"});
        json!({"left":left,"right":right,"nearest":{"left":["x","y"],"right":["x","y"],"max_m":max_m},
            "left_frame":frame,"right_frame":frame})
    }

    #[test]
    fn nearest_is_ordered_across_wraps_poles_and_chains_of_near_ties() {
        let q = earth(
            json!([{"x":179.5,"y":90.},{"x":180.,"y":0.}]),
            json!([{"x":5.,"y":90.},{"x":-180.,"y":0.},{"x":-75.,"y":90.},{"x":540.,"y":0.}]),
            0.,
        );
        for _ in 0..8 {
            let out = match_data(&q).unwrap();
            assert_eq!(out["rows"][0]["right_candidates"], json!([0, 2]));
            assert_eq!(out["rows"][1]["right_candidates"], json!([1, 3]));
            assert_eq!(out["matched"], 0);
        }
        // Consecutive distances differ by 75 nm. Only the two closest
        // records fall within 100 nm of the true nearest distance.
        let step = (7.5e-8 / EARTH_R).to_degrees();
        for order in [
            [2, 1, 0],
            [1, 0, 2],
            [0, 2, 1],
            [1, 2, 0],
            [0, 1, 2],
            [2, 0, 1],
        ] {
            let right = order.map(|n| json!({"x":n as f64*step,"y":0.}));
            let q = earth(json!([{"x":0.,"y":0.}]), json!(right), 1.);
            let out = match_data(&q).unwrap();
            let expected = order
                .iter()
                .enumerate()
                .filter_map(|(i, &n)| (n < 2).then_some(i))
                .collect::<Vec<_>>();
            assert_eq!(out["rows"][0]["right_candidates"], json!(expected));
        }
    }

    #[test]
    fn nearest_preserves_distance_near_an_antipode_and_rejects_invalid_frame_options() {
        let mut q = earth(
            json!([{"x":0.,"y":0.}]),
            json!([{"x":180.,"y":0.},{"x":179.99999999,"y":0.}]),
            21_000_000.,
        );
        let out = match_data(&q).unwrap();
        assert_eq!(out["matched"], 1);
        assert_eq!(out["rows"][0]["right"], q["right"][1]);
        let expected = EARTH_R * 179.99999999_f64.to_radians();
        assert!((out["rows"][0]["distance_m"].as_f64().unwrap() - expected).abs() < 1e-7);
        q["right_frame"]["units"] = json!(true);
        assert!(match_data(&q).is_err());
        q["right_frame"]["units"] = json!("degrees");
        q["left_frame"]["longitude"] = Value::Null;
        assert!(match_data(&q).is_err());
    }

    #[test]
    fn indexed_nearest_agrees_with_brute_force() {
        let mut seed = 0x12345678_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((seed >> 11) as f64) / ((1_u64 << 53) as f64)
        };
        let mut left = Vec::new();
        let mut right = Vec::new();
        for _ in 0..150 {
            left.push(json!({"x":next()*360.-180.,"y":next()*180.-90.}));
            right.push(json!({"x":next()*360.-180.,"y":next()*180.-90.}));
        }
        // Include wrap and polar cases where planar longitude bins often fail.
        left.extend([json!({"x":179.99,"y":89.99}), json!({"x":-179.99,"y":0.})]);
        right.extend([json!({"x":-179.99,"y":89.99}), json!({"x":179.99,"y":0.})]);
        let q = json!({"left":left,"right":right,"nearest":{"left":["x","y"],"right":["x","y"],"max_m":200000.0},"left_frame":{"body":"earth","frame":"WGS84","longitude":"east","units":"degrees"},"right_frame":{"body":"earth","frame":"WGS84","longitude":"east","units":"degrees"}});
        let out = match_data(&q).unwrap();
        for (i, row) in q["left"].as_array().unwrap().iter().enumerate() {
            let a = (
                row["x"].as_f64().unwrap().to_radians(),
                row["y"].as_f64().unwrap().to_radians(),
            );
            let best = q["right"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(j, r)| {
                    (
                        j,
                        distance(
                            a,
                            (
                                r["x"].as_f64().unwrap().to_radians(),
                                r["y"].as_f64().unwrap().to_radians(),
                            ),
                            EARTH_R,
                        ),
                    )
                })
                .filter(|(_, d)| *d <= 200000.)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            assert_eq!(out["rows"][i]["right"].is_null(), best.is_none());
            if let Some((j, _)) = best {
                assert_eq!(out["rows"][i]["right"], q["right"][j]);
            }
        }
    }
}
