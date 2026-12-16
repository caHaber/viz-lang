#![forbid(unsafe_code)]

mod generated {
    include!(concat!(env!("OUT_DIR"), "/iris.rs"));
}

pub use generated::{iris_row, iris_summary};

/// A small Iris sample represented as the same named rows accepted by the
/// summary binding. The typed row chart can also be called directly per row.
pub fn sample_rows() -> Vec<viz_runtime::Row> {
    vec![
        serde_json::json!({"species":"setosa","sepal_length":5.1,"petal_length":1.4}),
        serde_json::json!({"species":"setosa","sepal_length":4.9,"petal_length":1.4}),
        serde_json::json!({"species":"versicolor","sepal_length":6.4,"petal_length":4.3}),
        serde_json::json!({"species":"versicolor","sepal_length":5.9,"petal_length":4.2}),
        serde_json::json!({"species":"virginica","sepal_length":6.3,"petal_length":6.0}),
        serde_json::json!({"species":"virginica","sepal_length":5.8,"petal_length":5.1}),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_typed_and_summary_bindings() {
        let point = iris_row(5.1, 1.4);
        assert!(point[0].is_some());

        let chart = iris_summary(&sample_rows()).unwrap();
        assert_eq!(chart.series[0].points.len(), 3);
        assert_eq!(chart.categories, ["setosa", "versicolor", "virginica"]);
    }
}
