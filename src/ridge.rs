//! Replay a checked transect of the built-in synthetic Arrow ridge.
use super::{io_error, json_error};
use serde_json::Value;
use std::{
    fs::File,
    io::{self, Read},
};
use viz_lang_compiler::{Diagnostic, VizResult};
use viz_runtime::ridge_profile::public_profile;

pub(super) fn run(path: &str) -> VizResult<Value> {
    const LIMIT: u64 = 16 * 1024;
    let input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path).map_err(io_error)?)
    };
    let mut request = Vec::new();
    input
        .take(LIMIT + 1)
        .read_to_end(&mut request)
        .map_err(io_error)?;
    if request.len() as u64 > LIMIT {
        return Err(Diagnostic::new("E_RIDGE_PROFILE", "request exceeds 16 KiB"));
    }
    public_profile(serde_json::from_slice(&request).map_err(json_error)?)
}
