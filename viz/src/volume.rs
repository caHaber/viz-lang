//! Sample the checked standard field or decode a local scalar grid.
//! The grid and plan types are shared by the CPU, Wasm and wgpu hosts.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use viz_lang_compiler::{Diagnostic, VizResult, VolumeGrid, VolumeMetadata};

include!(concat!(env!("OUT_DIR"), "/volume_field.rs"));

pub const MAX_VOLUME_BYTES: usize = 128 * 128 * 128 * 4;
pub const MAX_VOLUME_FILE_BYTES: usize = MAX_VOLUME_BYTES.div_ceil(3) * 4 + 16_384;

/// The bundled plume is synthetic. Normalize the sample centres to [-1,1]
/// along each axis and narrow only the final checked f64 result to Float32.
pub fn thermal_grid() -> VizResult<VolumeGrid> {
    let metadata: VolumeMetadata =
        serde_json::from_str(include_str!("../examples/volume/plume.json"))
            .map_err(|e| Diagnostic::new("E_VOLUME", e.to_string()))?;
    let [nx, ny, nz] = metadata.dimensions;
    if !metadata
        .dimensions
        .iter()
        .all(|dim| (2..=128).contains(dim))
    {
        return Err(Diagnostic::new(
            "E_VOLUME",
            "invalid thermal grid dimensions",
        ));
    }
    let normalize = |i, n| 2.0 * f64::from(i) / f64::from(n - 1) - 1.0;
    let mut values = Vec::with_capacity((nx * ny * nz) as usize);
    for k in 0..nz {
        let z = normalize(k, nz);
        for j in 0..ny {
            let y = normalize(j, ny);
            for i in 0..nx {
                values.push(thermal_plume(normalize(i, nx), y, z) as f32);
            }
        }
    }
    VolumeGrid::new(metadata, values)
}

/// Each word is stored in X-fastest order. Byte lengths are bounded before
/// allocating the decoded input, including for malformed metadata.
pub fn decode_grid(metadata: VolumeMetadata, bytes: &[u8]) -> VizResult<VolumeGrid> {
    if bytes.len() > MAX_VOLUME_BYTES || !bytes.len().is_multiple_of(4) {
        return Err(Diagnostic::new(
            "E_VOLUME",
            "expected at most 8 MiB of complete Float32 samples",
        ));
    }
    VolumeGrid::new(
        metadata,
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect(),
    )
}

/// A browser frame and a native execution can pin the exact same request.
/// Paths, adapter details and timings stay outside the semantic identity.
pub fn study_identity(
    plan: &viz_lang_compiler::VolumePlan,
    view: &viz_lang_compiler::VolumeView,
    inspect: Option<[u32; 3]>,
    field_id: Option<&str>,
) -> VizResult<String> {
    if let Some(index) = inspect
        && index
            .into_iter()
            .zip(plan.dimensions)
            .any(|(at, n)| at >= n)
    {
        return Err(
            Diagnostic::new("E_VOLUME", "inspection must be within the checked grid")
                .details(serde_json::json!({"index":index,"dimensions":plan.dimensions})),
        );
    }
    Ok(viz_lang_compiler::hash(&(
        "viz-lang:volume-study@1",
        &*viz_lang_compiler::CHECKER,
        field_id,
        plan,
        view,
        inspect,
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Embedded {
    #[serde(flatten)]
    metadata: VolumeMetadata,
    data_base64: String,
}

/// Decode the same bounded local file format as the native volume renderer.
pub fn embedded_grid(bytes: &[u8]) -> VizResult<VolumeGrid> {
    if bytes.len() > MAX_VOLUME_FILE_BYTES {
        return Err(Diagnostic::new(
            "E_VOLUME",
            "volume file exceeds the sample budget",
        ));
    }
    let data: Embedded =
        serde_json::from_slice(bytes).map_err(|e| Diagnostic::new("E_JSON", e.to_string()))?;
    if data.data_base64.len() > MAX_VOLUME_BYTES.div_ceil(3) * 4 {
        return Err(Diagnostic::new(
            "E_VOLUME",
            "encoded volume exceeds the sample budget",
        ));
    }
    let words = STANDARD
        .decode(data.data_base64)
        .map_err(|_| Diagnostic::new("E_VOLUME", "expected canonical Base64 samples"))?;
    decode_grid(data.metadata, &words)
}
