use super::{Batch, Fields, Metadata, decode_batch, err, parse_schema};
use arrow_format::ipc::planus::ReadAsRoot;
use arrow_format::ipc::{MessageHeaderRef, MessageRef};

/// Incremental decoder for an uncompressed Arrow IPC stream.
///
/// The limits apply to each message's metadata and body separately, excluding
/// the framing bytes. The decoder retains one message's bytes and reuses its
/// storage. The returned batch borrows that storage until the next call.
pub struct StreamDecoder {
    max_metadata_bytes: usize,
    max_body_bytes: usize,
    prefix: Vec<u8>,
    metadata_len: Option<usize>,
    body_len: Option<usize>,
    metadata: Vec<u8>,
    body: Vec<u8>,
    schema: Option<(Fields, Metadata)>,
    result: StreamState,
}

enum StreamState {
    Receiving,
    Batch,
    End,
    Failed,
}

impl StreamDecoder {
    pub fn new(max_metadata_bytes: usize, max_body_bytes: usize) -> Self {
        Self {
            max_metadata_bytes,
            max_body_bytes,
            prefix: Vec::with_capacity(8),
            metadata_len: None,
            body_len: None,
            metadata: Vec::new(),
            body: Vec::new(),
            schema: None,
            result: StreamState::Receiving,
        }
    }

    /// Consume bytes through at most one batch. Resubmit the unconsumed suffix
    /// on the next call, after finishing work on the borrowed batch.
    ///
    /// A successful call without a batch consumes the entire input. An error
    /// is terminal. Call [Self::finish] once all input has been submitted.
    pub fn push(&mut self, input: &[u8]) -> Result<(usize, Option<Batch<'_>>), String> {
        if matches!(self.result, StreamState::Batch) {
            self.reset_message();
            self.result = StreamState::Receiving;
        }
        let (consumed, has_batch) = match self.advance(input) {
            Ok(progress) => progress,
            Err(error) => {
                self.result = StreamState::Failed;
                return Err(error);
            }
        };
        if !has_batch {
            return Ok((consumed, None));
        }

        // Set the terminal state provisionally so all validation failures
        // prevent reuse. Batch values borrow only the message body.
        self.result = StreamState::Failed;
        let (fields, metadata) = self
            .schema
            .as_ref()
            .ok_or("record batch arrived before schema")?;
        let MessageHeaderRef::RecordBatch(record_batch) = message_header(&self.metadata)? else {
            unreachable!("advance only yields record batches");
        };
        let batch = decode_batch(record_batch, &self.body, fields, metadata)?;
        self.result = StreamState::Batch;
        Ok((consumed, Some(batch)))
    }

    /// Verify that the stream ended with an IPC end marker.
    pub fn finish(&self) -> Result<(), String> {
        match self.result {
            StreamState::End => Ok(()),
            StreamState::Failed => Err("Arrow stream decoder has failed".into()),
            StreamState::Receiving | StreamState::Batch => {
                Err("stream is truncated or missing its end marker".into())
            }
        }
    }

    fn advance(&mut self, input: &[u8]) -> Result<(usize, bool), String> {
        let mut remaining = input;
        loop {
            match self.result {
                StreamState::End if remaining.is_empty() => return Ok((input.len(), false)),
                StreamState::End => return Err("trailing bytes after end marker".into()),
                StreamState::Failed => return Err("Arrow stream decoder has failed".into()),
                _ => {}
            }

            let metadata_len = match self.metadata_len {
                Some(len) => len,
                None => {
                    if !fill(&mut self.prefix, 4, 8, &mut remaining)? {
                        return Ok((input.len(), false));
                    }
                    let first = super::u32at(&self.prefix, 0)?;
                    let len = if first == u32::MAX {
                        if !fill(&mut self.prefix, 8, 8, &mut remaining)? {
                            return Ok((input.len(), false));
                        }
                        super::u32at(&self.prefix, 4)?
                    } else {
                        first
                    } as usize;
                    if len == 0 {
                        if self.schema.is_none() {
                            return Err("empty input or missing schema".into());
                        }
                        self.result = StreamState::End;
                        continue;
                    }
                    if len > self.max_metadata_bytes {
                        return Err("Arrow message exceeds metadata limit".into());
                    }
                    self.metadata_len = Some(len);
                    len
                }
            };
            if !fill(
                &mut self.metadata,
                metadata_len,
                self.max_metadata_bytes,
                &mut remaining,
            )? {
                return Ok((input.len(), false));
            }

            let body_len = match self.body_len {
                Some(len) => len,
                None => {
                    let message = MessageRef::read_as_root(&self.metadata).map_err(err)?;
                    let len = usize::try_from(message.body_length().map_err(err)?)
                        .map_err(|_| "negative message body length")?;
                    if len > self.max_body_bytes {
                        return Err("Arrow message exceeds body limit".into());
                    }
                    match message
                        .header()
                        .map_err(err)?
                        .ok_or("message has no header")?
                    {
                        MessageHeaderRef::Schema(_) if self.schema.is_some() => {
                            return Err("multiple schemas in stream".into());
                        }
                        MessageHeaderRef::Schema(_) if len != 0 => {
                            return Err("Arrow stream schema has a message body".into());
                        }
                        MessageHeaderRef::Schema(_) => {}
                        MessageHeaderRef::RecordBatch(_) if self.schema.is_none() => {
                            return Err("record batch arrived before schema".into());
                        }
                        MessageHeaderRef::RecordBatch(batch) => {
                            if batch.compression().map_err(err)?.is_some() {
                                return Err("compressed record batches are unsupported".into());
                            }
                        }
                        MessageHeaderRef::DictionaryBatch(_) => {
                            return Err("dictionary batches are unsupported".into());
                        }
                        _ => return Err("unsupported Arrow IPC message header".into()),
                    }
                    self.body_len = Some(len);
                    len
                }
            };
            if !fill(
                &mut self.body,
                body_len,
                self.max_body_bytes,
                &mut remaining,
            )? {
                return Ok((input.len(), false));
            }

            match message_header(&self.metadata)? {
                MessageHeaderRef::Schema(schema) => {
                    self.schema = Some(parse_schema(schema)?);
                    self.reset_message();
                }
                MessageHeaderRef::RecordBatch(_) => {
                    return Ok((input.len() - remaining.len(), true));
                }
                MessageHeaderRef::DictionaryBatch(_) => {
                    return Err("dictionary batches are unsupported".into());
                }
                _ => return Err("unsupported Arrow IPC message header".into()),
            }
        }
    }

    fn reset_message(&mut self) {
        self.prefix.clear();
        self.metadata.clear();
        self.body.clear();
        self.metadata_len = None;
        self.body_len = None;
    }
}

fn fill(buffer: &mut Vec<u8>, len: usize, limit: usize, input: &mut &[u8]) -> Result<bool, String> {
    // A split continuation prefix may already have more than its first four bytes.
    let count = len.saturating_sub(buffer.len()).min(input.len());
    let required = buffer.len() + count;
    if required > buffer.capacity() {
        let capacity = buffer.capacity().saturating_mul(2).min(limit).max(required);
        buffer
            .try_reserve_exact(capacity - buffer.len())
            .map_err(err)?;
    }
    let (head, tail) = input.split_at(count);
    buffer.extend_from_slice(head);
    *input = tail;
    Ok(buffer.len() >= len)
}

fn message_header(metadata: &[u8]) -> Result<MessageHeaderRef<'_>, String> {
    MessageRef::read_as_root(metadata)
        .map_err(err)?
        .header()
        .map_err(err)?
        .ok_or_else(|| "message has no header".into())
}
