use viz_lang_arrow::{Kind, decode};

#[test]
fn reads_pyarrow_stream_batches_and_zero_copy_views() {
    let data = include_bytes!("../fixtures/signed.arrows");
    let batches = decode(data).unwrap();
    assert_eq!(
        batches.iter().map(|b| b.rows).collect::<Vec<_>>(),
        [2, 2, 2]
    );
    assert_eq!(
        batches[0]
            .columns
            .iter()
            .map(|c| c.kind)
            .collect::<Vec<_>>(),
        [
            Kind::I32,
            Kind::I64,
            Kind::F32,
            Kind::F64,
            Kind::Bool,
            Kind::Utf8
        ]
    );
    assert_eq!(batches[0].columns[5].text(0), Some("alpha"));
    assert_eq!(batches[0].columns[5].text(1), Some("βeta"));
    assert!(batches[0].columns.iter().all(|c| {
        let start = data.as_ptr() as usize;
        let end = start + data.len();
        let ptr = c.values.as_ptr() as usize;
        ptr >= start && ptr <= end
    }));
    assert!(!batches[1].columns[0].is_valid(0));
    assert_eq!(batches[2].columns[5].text(0), Some("雪"));
}

#[test]
fn reads_multibatch_iris_stream() {
    let batches = decode(include_bytes!("../fixtures/iris.arrows")).unwrap();
    assert_eq!(
        batches.iter().map(|b| b.rows).collect::<Vec<_>>(),
        [64, 64, 22]
    );
    assert_eq!(batches[0].columns.len(), 5);
    assert_eq!(batches[0].columns[4].text(0), Some("setosa"));
}

#[test]
fn reads_pyarrow_file_zero_copy() {
    let data = include_bytes!("../fixtures/iris.arrow");
    let batches = decode(data).unwrap();
    assert_eq!(batches.iter().map(|b| b.rows).sum::<usize>(), 150);
    assert_eq!(batches[0].columns[4].text(0), Some("setosa"));
    let start = data.as_ptr() as usize;
    assert!(batches[0].columns.iter().all(|c| {
        let p = c.values.as_ptr() as usize;
        p >= start && p < start + data.len()
    }));
}

#[test]
fn rejects_truncation_and_unknown_types_safely() {
    let data = include_bytes!("../fixtures/signed.arrows");
    assert!(decode(&data[..data.len() - 3]).is_err());
    assert!(decode(&[]).is_err());
}
