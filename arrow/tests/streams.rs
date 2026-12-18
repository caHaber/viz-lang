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

/// Re-encode one record batch's metadata in a stream and keep every body
/// byte for byte.
fn rewrite_batch(
    data: &[u8],
    index: usize,
    edit: impl FnOnce(&mut arrow_format::ipc::RecordBatch),
) -> Vec<u8> {
    use arrow_format::ipc::planus::{Builder, ReadAsRoot};
    use arrow_format::ipc::{Message, MessageHeader, MessageRef};

    let mut edit = Some(edit);
    let (mut out, mut pos, mut seen) = (Vec::new(), 0, 0);
    loop {
        assert_eq!(
            data[pos..pos + 4],
            [0xff; 4],
            "expected continuation framing"
        );
        let len = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if len == 0 {
            out.extend_from_slice(&data[pos..]);
            assert!(edit.is_none(), "stream has no record batch {index}");
            return out;
        }
        let mut message: Message = MessageRef::read_as_root(&data[pos + 8..pos + 8 + len])
            .unwrap()
            .try_into()
            .unwrap();
        let body_start = pos + 8 + len;
        let body_end = body_start + usize::try_from(message.body_length).unwrap();
        if let Some(MessageHeader::RecordBatch(batch)) = &mut message.header {
            if seen == index {
                edit.take().unwrap()(batch);
            }
            seen += 1;
        }
        let mut builder = Builder::new();
        let mut metadata = builder.finish(&message, None).to_vec();
        metadata.resize(metadata.len().next_multiple_of(8), 0);
        out.extend_from_slice(&[0xff; 4]);
        out.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        out.extend_from_slice(&metadata);
        out.extend_from_slice(&data[body_start..body_end]);
        pos = body_end;
    }
}

// Arrow C++ and Rust readers accept a 0-byte offsets buffer for a zero-length
// string array, and earlier Arrow Java and Rust writers sent one.
#[test]
fn reads_zero_row_string_batches_with_empty_offsets() {
    let batches = decode(include_bytes!("../fixtures/iris-empty-batch.arrows")).unwrap();
    assert_eq!(batches.iter().map(|b| b.rows).collect::<Vec<_>>(), [0, 150]);
    assert!(batches[0].columns[0].offsets.is_empty());
    let species = &batches[1].columns[0];
    assert_eq!(species.text(0), Some("setosa"));
    assert_eq!(species.text(50), Some("versicolor"));
    assert_eq!(species.text(149), Some("virginica"));
}

#[test]
fn rejects_missing_or_partial_string_offsets() {
    let data = include_bytes!("../fixtures/iris-empty-batch.arrows");
    // Buffers 0, 1 and 2 are the species validity, offsets and values.
    let rows_without_offsets = rewrite_batch(data, 1, |batch| {
        batch.buffers.as_mut().unwrap()[1].length = 0;
    });
    let partial_offset = rewrite_batch(data, 1, |batch| {
        batch.length = 0;
        for node in batch.nodes.as_mut().unwrap() {
            node.length = 0;
        }
        batch.buffers.as_mut().unwrap()[1].length = 2;
    });
    for stream in [rows_without_offsets, partial_offset] {
        let error = decode(&stream).unwrap_err();
        assert!(
            error.contains("offset buffer too short for species"),
            "{error}"
        );
    }
}

// The Arrow format leaves the bytes under a null slot undefined, so they need
// not be UTF-8.
#[test]
fn reads_null_string_slots_without_checking_their_bytes() {
    let batches = decode(include_bytes!("../fixtures/iris-null-species.arrows")).unwrap();
    let species = &batches[0].columns[0];
    let offset = |row: usize| {
        i32::from_le_bytes(species.offsets[row * 4..row * 4 + 4].try_into().unwrap()) as usize
    };
    assert_eq!(
        &species.values[offset(50)..offset(51)],
        b"versicolor seg\xfan",
        "row 50 must keep the Latin-1 bytes the fixture describes"
    );
    assert!(!species.is_valid(50));
    assert_eq!(species.text(50), None);
    assert_eq!(species.text(49), Some("setosa"));
    assert_eq!(species.text(51), Some("versicolor"));
}

#[test]
fn rejects_invalid_utf8_in_present_string_slots() {
    let data = include_bytes!("../fixtures/iris-null-species.arrows");
    // Without a validity bitmap, row 50 is present.
    let present = rewrite_batch(data, 0, |batch| {
        batch.nodes.as_mut().unwrap()[0].null_count = 0;
        batch.buffers.as_mut().unwrap()[0].length = 0;
    });
    let error = decode(&present).unwrap_err();
    assert!(error.contains("invalid utf-8 sequence"), "{error}");
}

// Offsets must increase through null slots and stay inside the values buffer.
#[test]
fn checks_offsets_under_null_string_slots() {
    let data = include_bytes!("../fixtures/iris-null-species.arrows");
    let batches = decode(data).unwrap();
    let end = batches[0].columns[0].offsets.as_ptr() as usize - data.as_ptr() as usize + 51 * 4;
    let start = i32::from_le_bytes(data[end - 4..end].try_into().unwrap());
    for broken_end in [start - 1, i32::MAX] {
        let mut broken = data.to_vec();
        broken[end..end + 4].copy_from_slice(&broken_end.to_le_bytes());
        let error = decode(&broken).unwrap_err();
        assert!(
            error.contains("invalid string offset for species"),
            "{error}"
        );
    }
}

#[test]
fn rejects_truncation_and_unknown_types_safely() {
    let data = include_bytes!("../fixtures/signed.arrows");
    assert!(decode(&data[..data.len() - 3]).is_err());
    assert!(decode(&[]).is_err());
}

#[test]
fn incremental_batches_match_buffered_decoding_across_chunk_boundaries() {
    for data in [
        include_bytes!("../fixtures/signed.arrows").as_slice(),
        include_bytes!("../fixtures/normalized.arrows").as_slice(),
        include_bytes!("../fixtures/iris-empty-batch.arrows").as_slice(),
        include_bytes!("../fixtures/iris-null-species.arrows").as_slice(),
    ] {
        let expected = decode(data).unwrap();
        for chunk_size in [1, 3, 4, 7, 8, 143, data.len()] {
            let mut decoder = viz_lang_arrow::StreamDecoder::new(4096, 16384);
            let mut seen = 0;
            for mut chunk in data.chunks(chunk_size) {
                while !chunk.is_empty() {
                    let (used, batch) = decoder.push(chunk).unwrap();
                    assert!(used > 0);
                    chunk = &chunk[used..];
                    if let Some(batch) = batch {
                        let expected = &expected[seen];
                        assert_eq!(batch.rows, expected.rows);
                        assert_eq!(batch.metadata, expected.metadata);
                        assert_eq!(batch.columns.len(), expected.columns.len());
                        for (column, expected) in batch.columns.iter().zip(&expected.columns) {
                            assert_eq!(column.name, expected.name);
                            assert_eq!(column.kind, expected.kind);
                            assert_eq!(column.values, expected.values);
                            assert_eq!(column.offsets, expected.offsets);
                            assert_eq!(column.validity, expected.validity);
                            assert_eq!(column.metadata, expected.metadata);
                            for row in 0..batch.rows {
                                assert_eq!(column.text(row), expected.text(row));
                                assert_eq!(column.is_valid(row), expected.is_valid(row));
                            }
                        }
                        seen += 1;
                    }
                }
            }
            decoder.finish().unwrap();
            assert_eq!(seen, expected.len());
        }
    }
}

#[test]
fn incremental_limits_and_end_marker_are_enforced() {
    use viz_lang_arrow::StreamDecoder;

    let data = include_bytes!("../fixtures/signed.arrows");
    let mut decoder = StreamDecoder::new(16, 4096);
    assert!(decoder.push(data).unwrap_err().contains("metadata limit"));
    assert!(decoder.push(&[]).is_err());
    assert!(decoder.finish().is_err());

    let mut decoder = StreamDecoder::new(4096, 0);
    assert!(decoder.push(data).unwrap_err().contains("body limit"));

    let mut decoder = StreamDecoder::new(4096, 4096);
    let mut remaining = data.as_slice();
    while let (used, Some(_)) = decoder.push(remaining).unwrap() {
        remaining = &remaining[used..];
        assert!(decoder.finish().is_err());
        if remaining.len() == 8 {
            break;
        }
    }
    assert_eq!(remaining, [255, 255, 255, 255, 0, 0, 0, 0]);
    assert_eq!(decoder.push(&remaining[..7]).unwrap().0, 7);
    assert!(decoder.finish().is_err());
    assert_eq!(decoder.push(&remaining[7..]).unwrap().0, 1);
    decoder.finish().unwrap();
    assert!(decoder.push(&[0]).unwrap_err().contains("trailing bytes"));
    assert!(decoder.finish().is_err());
}

#[test]
fn incremental_million_rows_reuse_the_batch_body() {
    use viz_lang_arrow::StreamDecoder;

    // Repeat the first 64-row PyArrow record message, retaining one schema and
    // end marker. This builds a logical million-row fixture without a large
    // checked-in binary or an in-memory concatenation of messages.
    let data = include_bytes!("../fixtures/iris.arrows");
    let schema_len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize + 8;
    let mut probe = StreamDecoder::new(4096, 4096);
    let (first_batch_end, first_batch) = probe.push(data).unwrap();
    assert_eq!(first_batch.unwrap().rows, 64);
    assert!(first_batch_end < data.len());
    let record = &data[schema_len..first_batch_end];

    let mut decoder = StreamDecoder::new(4096, 4096);
    let (used, batch) = decoder.push(&data[..schema_len]).unwrap();
    assert_eq!(used, schema_len);
    assert!(batch.is_none());
    let mut rows = 0;
    let mut address = None;
    for _ in 0..15_625 {
        for part in record.chunks(701) {
            let (used, batch) = decoder.push(part).unwrap();
            assert_eq!(used, part.len());
            if let Some(batch) = batch {
                rows += batch.rows;
                assert_eq!(batch.columns[4].text(0), Some("setosa"));
                let ptr = batch.columns[0].values.as_ptr();
                assert_eq!(ptr, *address.get_or_insert(ptr));
            }
        }
    }
    let (used, batch) = decoder.push(&data[data.len() - 8..]).unwrap();
    assert_eq!(used, 8);
    assert!(batch.is_none());
    decoder.finish().unwrap();
    assert_eq!(rows, 1_000_000);
}

#[test]
fn incremental_reports_unsupported_compression() {
    use arrow_format::ipc::planus::Builder;
    use arrow_format::ipc::{
        BodyCompression, BodyCompressionMethod, CompressionType, Message, MessageHeader,
        MetadataVersion, RecordBatch,
    };
    use viz_lang_arrow::StreamDecoder;

    let data = include_bytes!("../fixtures/iris.arrows");
    let schema_len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize + 8;
    let mut decoder = StreamDecoder::new(4096, 4096);
    decoder.push(&data[..schema_len]).unwrap();

    let message = Message {
        version: MetadataVersion::V5,
        header: Some(MessageHeader::RecordBatch(Box::new(RecordBatch {
            length: 0,
            nodes: None,
            buffers: None,
            compression: Some(Box::new(BodyCompression {
                codec: CompressionType::Lz4Frame,
                method: BodyCompressionMethod::Buffer,
            })),
        }))),
        body_length: 512,
        custom_metadata: None,
    };
    let mut builder = Builder::new();
    let metadata = builder.finish(&message, None);
    // Legacy IPC framing uses a four-byte message length. No body is supplied:
    // unsupported metadata is enough to reject the record before requesting it.
    decoder
        .push(&(metadata.len() as u32).to_le_bytes())
        .unwrap();
    assert!(
        decoder
            .push(metadata)
            .unwrap_err()
            .contains("compressed record batches")
    );
    assert!(decoder.finish().is_err());
}

#[test]
fn incremental_rejects_out_of_range_offsets_and_wrong_null_counts() {
    use viz_lang_arrow::StreamDecoder;

    let data = include_bytes!("../fixtures/signed.arrows");
    let batches = decode(data).unwrap();
    let offset = batches[0].columns[5].offsets.as_ptr() as usize - data.as_ptr() as usize;
    let validity = batches[1].columns[0].validity.as_ptr() as usize - data.as_ptr() as usize;

    let mut invalid_offsets = data.to_vec();
    invalid_offsets[offset + 4..offset + 8].copy_from_slice(&i32::MAX.to_le_bytes());
    let mut decoder = StreamDecoder::new(4096, 4096);
    assert!(
        decoder
            .push(&invalid_offsets)
            .unwrap_err()
            .contains("invalid string offset")
    );

    let mut invalid_validity = data.to_vec();
    invalid_validity[validity] ^= 1;
    let mut decoder = StreamDecoder::new(4096, 4096);
    let (used, first) = decoder.push(&invalid_validity).unwrap();
    assert_eq!(first.unwrap().rows, 2);
    assert!(
        decoder
            .push(&invalid_validity[used..])
            .unwrap_err()
            .contains("null count mismatch")
    );
}

#[test]
fn incremental_rejects_field_nodes_that_would_wrap_at_32_bits() {
    use arrow_format::ipc::planus::{Builder, ReadAsRoot};
    use arrow_format::ipc::{Message, MessageHeader, MessageRef};
    use viz_lang_arrow::StreamDecoder;

    let data = include_bytes!("../fixtures/signed.arrows");
    let schema_end = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize + 8;
    let metadata_start = schema_end + 8;
    let metadata_end = metadata_start
        + u32::from_le_bytes(data[schema_end + 4..metadata_start].try_into().unwrap()) as usize;
    let original: Message = MessageRef::read_as_root(&data[metadata_start..metadata_end])
        .unwrap()
        .try_into()
        .unwrap();
    let body_end = metadata_end + usize::try_from(original.body_length).unwrap();
    let body = &data[metadata_end..body_end];

    for replace_length in [true, false] {
        let mut message = original.clone();
        let Some(MessageHeader::RecordBatch(ref mut batch)) = message.header else {
            panic!("first fixture message must be a record batch");
        };
        let node = &mut batch.nodes.as_mut().unwrap()[0];
        let altered = if replace_length {
            &mut node.length
        } else {
            &mut node.null_count
        };
        *altered += 1_i64 << 32;
        let mut builder = Builder::new();
        let metadata = builder.finish(&message, None);
        let mut decoder = StreamDecoder::new(4096, 4096);
        decoder.push(&data[..schema_end]).unwrap();
        decoder
            .push(&(metadata.len() as u32).to_le_bytes())
            .unwrap();
        decoder.push(metadata).unwrap();
        assert!(
            decoder
                .push(body)
                .unwrap_err()
                .contains("invalid field node length/null count")
        );
        assert!(decoder.finish().is_err());
    }
}
