//! Explain the fixed part of a visual fixture. Keys use JSON Pointer paths
//! relative to the native rule. No source rows or draft values enter this map.
use super::Expectations;
use serde_json::Value;
use std::collections::BTreeMap;

pub type Leaves = BTreeMap<String, Value>;

fn collect(values: &mut Leaves, path: String, value: Value) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (name, child) in map {
                let key = name.replace('~', "~0").replace('/', "~1");
                collect(values, format!("{path}/{key}"), child);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for (index, child) in items.into_iter().enumerate() {
                collect(values, format!("{path}/{index}"), child);
            }
        }
        leaf => {
            values.insert(path, leaf);
        }
    }
}

/// Split assertion groups into individual checks. An empty list can itself
/// be required, so it survives as a leaf. The four exclusions correspond
/// to the numeric slots visited by fields::describe.
pub fn leaves(groups: BTreeMap<String, Value>) -> Leaves {
    let mut out = Leaves::new();
    for (group, mut value) in groups {
        match group.as_str() {
            "points" | "selections" | "axis_ranges" => {
                for item in value.as_array_mut().into_iter().flatten() {
                    if let Some(item) = item.as_object_mut() {
                        match group.as_str() {
                            "points" => {
                                item.remove("tolerance");
                            }
                            "selections" => {
                                if let Some(rect) =
                                    item.get_mut("rectangle").and_then(Value::as_object_mut)
                                {
                                    rect.remove("bounds");
                                }
                            }
                            _ => {
                                item.remove("range");
                                item.remove("tolerance");
                            }
                        }
                    }
                }
            }
            "hit_extent" => {
                if let Some(hit) = value.as_object_mut() {
                    hit.remove("bounds");
                }
            }
            _ => {}
        }
        collect(&mut out, format!("/{group}"), value);
    }
    out
}

/// Convert both the legacy hit extent and the current layout envelope to
/// paths in the original fixture. Omitted native checks remain private.
pub fn portable(expected: &Expectations) -> Leaves {
    let Value::Object(mut groups) = serde_json::to_value(expected).expect("typed fixture") else {
        unreachable!()
    };
    if let Some(Value::Object(layout)) = groups.remove("layout") {
        groups.extend(layout);
    } else if let Some(Value::Object(mut legacy)) = groups.remove("hit_extent") {
        if let Some(viewport) = legacy.remove("viewport") {
            groups.insert("viewport".into(), viewport);
        }
        if let Some(extent) = legacy.remove("extent") {
            groups.insert("hit_extent".into(), extent);
        }
    }
    leaves(groups.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preserve_empty_checks_and_escape_names_and_exact_values() {
        let expected: Expectations = serde_json::from_value(json!({
            "retained_rows": [],
            "gaps": {"a/b~c":[0,1]},
            "points":[{"series":"a/b~c","index":0,"value":[-0.0,2.,3.],"tolerance":1.5}],
            "selections":[{"series":"a/b~c","rectangle":{"frame":"chart_xy","bounds":[[0,1],[0,1]]},"slots":[]}]
        })).unwrap();
        let values = portable(&expected);
        assert_eq!(values["/retained_rows"], json!([]));
        assert_eq!(values["/gaps/a~1b~0c/1"], 1);
        assert_eq!(values["/selections/0/slots"], json!([]));
        assert_eq!(values["/selections/0/rectangle/frame"], "chart_xy");
        assert_eq!(values["/points/0/value/0"].to_string(), "-0.0");
        assert!(
            !values
                .keys()
                .any(|p| p.ends_with("/tolerance") || p.contains("/bounds"))
        );
    }
}
