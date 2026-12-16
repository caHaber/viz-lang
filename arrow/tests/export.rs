use std::collections::BTreeMap;
use viz_lang_arrow::{DenseStream, Kind, StreamDecoder, decode};

fn stream<'a>(columns: &'a [String], words: &'a [u32]) -> DenseStream<'a> {
    DenseStream {
        columns,
        words,
        kind: Kind::F32,
        batch_rows: Some(3),
        metadata: BTreeMap::from([("source".into(), "synthetic β".into())]),
        field_metadata: BTreeMap::from([(
            "height".into(),
            BTreeMap::from([("unit".into(), "m".into())]),
        )]),
    }
}

#[test]
fn stream_round_trip_keeps_word_bits_and_metadata_through_unaligned_chunks() {
    let columns = ["time".into(), "height".into()];
    let words = [
        0.,
        -0.,
        1.,
        1.25,
        2.,
        -2.5,
        3.,
        f32::MIN_POSITIVE,
        4.,
        f32::from_bits(1),
        5.,
        f32::MAX,
        6.,
        0.,
    ]
    .map(f32::to_bits);
    let fixture = stream(&columns, &words);
    let encoded = fixture.encode().unwrap();
    assert_eq!(encoded.len() % 8, 0);
    let mut written = vec![];
    assert_eq!(fixture.write(&mut written).unwrap(), encoded.len());
    assert_eq!(encoded, written);
    let batches = decode(&encoded).unwrap();
    assert_eq!(
        batches.iter().map(|b| b.rows).collect::<Vec<_>>(),
        [3, 3, 1]
    );
    let mut decoded = vec![];
    let mut offset = 0;
    let mut decoder = StreamDecoder::new(65536, 1 << 20);
    while offset < encoded.len() {
        let end = (offset + 7).min(encoded.len());
        let (consumed, batch) = decoder.push(&encoded[offset..end]).unwrap();
        assert!(consumed > 0);
        offset += consumed;
        let Some(batch) = batch else { continue };
        assert_eq!(batch.metadata["source"], "synthetic β");
        assert_eq!(batch.columns[1].metadata["unit"], "m");
        assert_eq!(batch.columns[0].name, "time");
        for i in 0..batch.rows {
            for col in &batch.columns {
                assert!(col.is_valid(i));
                assert_eq!(col.kind, Kind::F32);
                decoded.push(u32::from_le_bytes(
                    col.values[i * 4..i * 4 + 4].try_into().unwrap(),
                ));
            }
        }
    }
    decoder.finish().unwrap();
    assert_eq!(decoded, words);
}

#[test]
fn integer_streams_and_auto_sized_batches() {
    let names = ["height".to_string()];
    let data = [i32::MIN as u32, i32::MAX as u32, u32::MAX];
    let mut fixture = stream(&names, &data);
    fixture.kind = Kind::I32;
    let encoded = fixture.encode().unwrap();
    let batch = &decode(&encoded).unwrap()[0];
    assert_eq!(batch.columns[0].kind, Kind::I32);
    assert_eq!(batch.columns[0].values, data.map(u32::to_le_bytes).concat());
    let names = [
        "height".into(),
        "x".into(),
        "y".into(),
        "z".into(),
        "w".into(),
    ];
    let words = vec![0u32; 5 * 110_001];
    let mut fixture = stream(&names, &words);
    fixture.batch_rows = Some(usize::MAX);
    let encoded = fixture.encode().unwrap();
    let batches = decode(&encoded).unwrap();
    assert_eq!(batches.len(), 3);
    assert_eq!(batches.iter().map(|b| b.rows).sum::<usize>(), 110_001);
    assert!(batches.iter().all(|b| b.rows * 20 <= 1 << 20));
}

#[test]
fn malformed_export_fails_before_writing_and_io_failures_propagate() {
    fn reject(fixture: DenseStream<'_>) {
        let mut sink = Vec::new();
        assert!(fixture.write(&mut sink).is_err());
        assert!(sink.is_empty());
    }
    let cols = ["height".into()];
    reject(stream(&[], &[1]));
    reject(stream(&cols, &[]));
    reject(stream(&["other".into()], &[1]));
    reject(stream(&["height".into(), "height".into()], &[1, 2]));
    reject(stream(&["height".into(), "time".into()], &[1]));
    reject(stream(&cols, &[f32::NAN.to_bits()]));
    reject(stream(&cols, &[f32::NEG_INFINITY.to_bits()]));
    reject(DenseStream {
        kind: Kind::F64,
        ..stream(&cols, &[1])
    });
    reject(DenseStream {
        batch_rows: Some(0),
        ..stream(&cols, &[1])
    });
    reject(DenseStream {
        batch_rows: Some(1),
        ..stream(&cols, &[1; 4097])
    });
    reject(DenseStream {
        metadata: BTreeMap::from([("source".into(), "x".repeat(65536))]),
        ..stream(&cols, &[1])
    });
    let mut short = [0u8; 5];
    assert!(stream(&cols, &[0]).write(short.as_mut_slice()).is_err());
}
