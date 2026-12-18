//! Best-effort cache of compiler-produced scalar Wasm. The selected directory
//! is a trusted local store, not an interchange format. The digest detects
//! corruption and binds bytes to a key; it is not authentication of authorship.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use viz_lang_compiler::{Body, Diagnostic, Program, Type, VizResult};
use wasmparser::{Encoding, ExternalKind, Parser, Payload, ValType, Validator};

const STORE: &str = "viz-scalar-wasm-v1";
const MAGIC: &[u8] = b"viz-scalar-wasm-v1\0";
const ENTRIES: usize = 64;
const PAYLOAD_LIMIT: usize = 256 * 1024;
const KEY_BYTES: usize = 64;
const HASH_BYTES: usize = 32;
const PREFIX_BYTES: usize = MAGIC.len() + KEY_BYTES + HASH_BYTES;

pub(super) struct DiskCache {
    directory: PathBuf,
    writer: File,
}

impl DiskCache {
    pub(super) fn open(root: &Path) -> VizResult<Self> {
        let open = || -> io::Result<Self> {
            fs::create_dir_all(root)?;
            let directory = root.join(STORE);
            match fs::create_dir(&directory) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            if !fs::symlink_metadata(&directory)?.is_dir() {
                return Err(io::Error::other("cache namespace is not a directory"));
            }
            let lock = directory.join("writer.lock");
            if let Ok(meta) = fs::symlink_metadata(&lock)
                && (!meta.is_file() || meta.len() != 0)
            {
                return Err(io::Error::other("unexpected cache lock file"));
            }
            let writer = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(lock)?;
            Ok(Self { directory, writer })
        };
        open().map_err(|_| {
            Diagnostic::new(
                "E_SESSION_CACHE",
                "Could not open the trusted local scalar Wasm cache directory.",
            )
        })
    }

    fn slot(&self, key: &str) -> PathBuf {
        // Only the session's freshly generated SHA-256 keys reach this store.
        let prefix = u8::from_str_radix(&key[..2], 16).expect("session key hash");
        self.directory
            .join(format!("slot-{:02x}.cache", usize::from(prefix) % ENTRIES))
    }

    pub(super) fn load(&self, key: &str, name: &str, closure: &Program) -> Option<Vec<u8>> {
        let path = self.slot(key);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > (PREFIX_BYTES + PAYLOAD_LIMIT) as u64 {
            return None;
        }
        let mut record = Vec::new();
        File::open(path)
            .ok()?
            .take((PREFIX_BYTES + PAYLOAD_LIMIT + 1) as u64)
            .read_to_end(&mut record)
            .ok()?;
        if record.len() > PREFIX_BYTES + PAYLOAD_LIMIT {
            return None;
        }
        let content = record.strip_prefix(MAGIC)?;
        let (stored_key, remaining) = content.split_at_checked(KEY_BYTES)?;
        let (checksum, bytes) = remaining.split_at_checked(HASH_BYTES)?;
        if stored_key != key.as_bytes()
            || checksum != record_digest(stored_key, bytes).as_slice()
            || !checked_module(bytes, name, closure)
        {
            return None;
        }
        Some(bytes.to_vec())
    }

    pub(super) fn store(&self, key: &str, bytes: &[u8]) {
        if bytes.len() > PAYLOAD_LIMIT || self.writer.try_lock().is_err() {
            return;
        }
        let _ = self.write_slot(key, bytes);
        let _ = self.writer.unlock();
    }

    fn write_slot(&self, key: &str, bytes: &[u8]) -> io::Result<()> {
        let slot = self.slot(key);
        // Do not unlink user files, directories or symlinks occupying a
        // managed path. Recognizable corrupt cache records can be replaced.
        if !vacant_or_cache_record(&slot)? {
            return Ok(());
        }
        // A writer can stop between create_new and writing the full magic.
        // Leave unknown files alone and try a bounded set of alternate paths.
        let Some(staging) = [
            "pending.cache",
            "pending-1.cache",
            "pending-2.cache",
            "pending-3.cache",
        ]
        .into_iter()
        .map(|name| self.directory.join(name))
        .find(|path| vacant_or_cache_record(path).unwrap_or(false)) else {
            return Ok(());
        };
        if staging.exists() {
            fs::remove_file(&staging)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)?;
        let result = (|| {
            file.write_all(MAGIC)?;
            file.write_all(key.as_bytes())?;
            file.write_all(&record_digest(key.as_bytes(), bytes))?;
            file.write_all(bytes)?;
            file.sync_all()
        })();
        drop(file);
        let result = result.and_then(|()| fs::rename(&staging, slot));
        if result.is_err() {
            let _ = fs::remove_file(staging);
        }
        result
    }
}

fn vacant_or_cache_record(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
        Ok(meta) if !meta.is_file() => Ok(false),
        Ok(_) => {
            let mut prefix = [0; MAGIC.len()];
            match File::open(path)?.read_exact(&mut prefix) {
                Ok(()) => Ok(prefix.as_slice() == MAGIC),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
                Err(e) => Err(e),
            }
        }
    }
}

fn record_digest(key: &[u8], bytes: &[u8]) -> [u8; HASH_BYTES] {
    let mut hash = Sha256::new();
    hash.update(MAGIC);
    hash.update(key);
    hash.update(bytes);
    hash.finalize().into()
}

fn valtype(ty: &Type) -> Option<ValType> {
    match ty {
        Type::I64 => Some(ValType::I64),
        Type::F64 => Some(ValType::F64),
        Type::Bool => Some(ValType::I32),
        _ => None,
    }
}

fn checked_module(bytes: &[u8], name: &str, closure: &Program) -> bool {
    let Some(root_index) = closure.keys().position(|key| key == name) else {
        return false;
    };
    let mut exported = false;
    for payload in Parser::new(0).parse_all(bytes) {
        match payload {
            Ok(Payload::Version {
                encoding: Encoding::Module,
                ..
            })
            | Ok(Payload::CodeSectionStart { .. })
            | Ok(Payload::CodeSectionEntry(_))
            | Ok(Payload::End(_)) => {}
            Ok(Payload::TypeSection(reader)) if reader.count() as usize == closure.len() => {
                for (signature, def) in reader.into_iter_err_on_gc_types().zip(closure.values()) {
                    let Ok(signature) = signature else {
                        return false;
                    };
                    if !matches!(def.body, Body::Fn(_) | Body::Kernel(_) | Body::Spec(_))
                        || !def.needs.is_empty()
                        || signature.params().len() != def.params.len()
                        || !signature
                            .params()
                            .iter()
                            .zip(&def.params)
                            .all(|(ty, param)| Some(*ty) == valtype(&param.ty))
                        || signature.results().len() != 1
                        || Some(signature.results()[0]) != valtype(&def.ret)
                    {
                        return false;
                    }
                }
            }
            Ok(Payload::FunctionSection(reader)) if reader.count() as usize == closure.len() => {
                if !reader
                    .into_iter()
                    .enumerate()
                    .all(|(i, ty)| ty.is_ok_and(|ty| ty as usize == i))
                {
                    return false;
                }
            }
            Ok(Payload::ExportSection(reader)) if reader.count() == 1 => {
                exported = reader.into_iter().next().is_some_and(|item| {
                    item.is_ok_and(|item| {
                        item.name == name
                            && item.kind == ExternalKind::Func
                            && item.index as usize == root_index
                    })
                });
            }
            // This emitter has no imports, memory, tables, custom sections or
            // entry point other than the checked function export.
            _ => return false,
        }
    }
    exported && Validator::new().validate_all(bytes).is_ok()
}
