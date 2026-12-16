//! Checked metadata and a portable retained plan for scalar Float32 volumes.
use crate::{Diagnostic, Precision, VizResult, hash};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod column;
mod surface;
pub use column::*;
pub use surface::{VolumeStyle, VolumeSurface, volume_surface_shader};

const VOLUME_COMMON_WGSL: &str = include_str!("volume/common.wgsl");
pub const VOLUME_WGSL: &str = concat!(
    include_str!("volume/common.wgsl"),
    include_str!("volume.wgsl")
);

const MAX_DIMENSION: u32 = 128;
const MAX_RASTER_SIDE: u32 = 4096;
const MAX_RASTER_PIXELS: u64 = 4_194_304;
const SAMPLE_LIMIT: f32 = 1e18;

/// File metadata for the `viz-volume@1` profile. Embedded bytes are decoded
/// by the caller, then checked with this metadata when creating a grid.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VolumeMetadata {
    pub format: String,
    pub title: String,
    pub provenance: String,
    pub data_kind: String,
    pub frame: String,
    pub order: String,
    pub sample_type: String,
    pub spatial_units: String,
    pub value_units: String,
    pub dimensions: [u32; 3],
    pub spacing: [f64; 3],
    pub origin: [f64; 3],
    pub extent: [[f64; 2]; 3],
}

#[derive(Debug)]
pub struct VolumeGrid {
    metadata: VolumeMetadata,
    values: Vec<f32>,
    widths: [f64; 3],
    range: [f32; 2],
    id: String,
    sample_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VolumeView {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub threshold: f32,
    pub opacity: f32,
    /// Axis and zero-based index of the clip plane's sample centre.
    pub clip: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VolumeOwnership {
    pub source_samples: &'static str,
    pub resident_texture: &'static str,
    pub uniforms: &'static str,
    pub color_attachment: &'static str,
}

/// Logical payload sizes, excluding resource alignment, driver storage and
/// explicit inspection or image export.
#[derive(Debug, Clone, Serialize)]
pub struct VolumePlan {
    pub grid: String,
    pub shader_hash: String,
    pub precision: Precision,
    pub size: [u32; 2],
    pub dimensions: [u32; 3],
    pub range: [f32; 2],
    pub texture: &'static str,
    pub color_format: &'static str,
    pub texture_bytes: u64,
    pub uniform_bytes: u64,
    pub color_bytes: u64,
    pub max_steps: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<VolumeSurface>,
    pub passes: [&'static str; 1],
    pub placement: &'static str,
    pub ownership: VolumeOwnership,
    pub automatic_readback_bytes: u64,
    half_size: [f32; 3],
}

fn bad(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_VOLUME", message)
}

// Browser metadata limits count UTF-16 code units and use ECMAScript trim.
fn checked_text(text: &mut String, limit: usize, name: &str) -> VizResult<()> {
    let trimmed = text.trim_matches(|c| {
        matches!(
            c,
            '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}'
                | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}'
                | '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
    });
    if trimmed.is_empty() || text.encode_utf16().count() > limit {
        return Err(bad(format!(
            "provide a nonempty {name} of at most {limit} UTF-16 units"
        )));
    }
    if trimmed.len() != text.len() {
        *text = trimmed.to_owned();
    }
    Ok(())
}

impl VolumeMetadata {
    fn check(&mut self) -> VizResult<[f64; 3]> {
        if self.format != "viz-volume@1"
            || self.frame != "local-cartesian-z-up"
            || self.order != "x-fastest"
            || self.sample_type != "float32-le"
        {
            return Err(bad(
                "declare viz-volume@1, local Cartesian Z up, X-fastest order and little-endian Float32 samples",
            ));
        }
        checked_text(&mut self.title, 100, "title")?;
        checked_text(&mut self.provenance, 600, "provenance")?;
        checked_text(&mut self.value_units, 32, "value units label")?;
        if !matches!(
            self.data_kind.as_str(),
            "synthetic" | "observed" | "unspecified"
        ) {
            return Err(bad("data_kind must be synthetic, observed or unspecified"));
        }
        if !matches!(self.spatial_units.as_str(), "mm" | "cm" | "m" | "km") {
            return Err(bad("spatial_units must be mm, cm, m or km"));
        }
        if !valid_dimensions(self.dimensions)
            || !self
                .spacing
                .iter()
                .all(|spacing| (1e-9..=1e9).contains(spacing))
            || !self.origin.iter().all(|origin| origin.abs() <= 1e12)
        {
            return Err(bad(
                "expected dimensions from 2 through 128, spacing from 1e-9 through 1e9 and finite origins within ±1e12",
            ));
        }
        for axis in 0..3 {
            let lo = self.origin[axis];
            let spacing = self.spacing[axis];
            let mut hi = lo;
            for index in 1..self.dimensions[axis] {
                let centre = lo + f64::from(index) * spacing;
                if centre <= hi {
                    return Err(bad(format!(
                        "adjacent sample centres coincide on axis {axis}; increase spacing or choose a local origin"
                    )));
                }
                hi = centre;
            }
            let expected = [lo, hi];
            if self.extent[axis]
                .iter()
                .zip(expected)
                .any(|(given, centre)| {
                    !given.is_finite() || (given - centre).abs() > 1e-9 * spacing
                })
            {
                return Err(bad(format!(
                    "extent must match the first and last sample centres on axis {axis}"
                )));
            }
            self.extent[axis] = expected;
        }
        let widths =
            std::array::from_fn(|axis| f64::from(self.dimensions[axis]) * self.spacing[axis]);
        if widths.into_iter().fold(f64::INFINITY, f64::min) / widths.into_iter().fold(0.0, f64::max)
            < 1e-5
        {
            return Err(bad(
                "the grid aspect ratio exceeds the supported 100,000:1 display range",
            ));
        }
        Ok(widths)
    }
}

fn valid_dimensions(dimensions: [u32; 3]) -> bool {
    dimensions
        .into_iter()
        .all(|axis| (2..=MAX_DIMENSION).contains(&axis))
}

fn max_steps(dimensions: [u32; 3]) -> u32 {
    dimensions.into_iter().fold(64, u32::max)
}

fn color_bytes([width, height]: [u32; 2]) -> VizResult<u64> {
    let pixels = u64::from(width) * u64::from(height);
    if !(1..=MAX_RASTER_SIDE).contains(&width)
        || !(1..=MAX_RASTER_SIDE).contains(&height)
        || pixels > MAX_RASTER_PIXELS
    {
        return Err(bad(
            "viewport must have 1–4096 pixels per side and at most 4,194,304 pixels",
        ));
    }
    Ok(pixels * 4)
}

fn grid_identity(metadata: &VolumeMetadata, values: &[f32]) -> (String, String) {
    let metadata = serde_json::to_vec(metadata).expect("serializable checked volume metadata");
    let mut digest = Sha256::new();
    let mut samples = Sha256::new();
    digest.update(b"viz-volume-identity-1\0");
    digest.update((metadata.len() as u64).to_le_bytes());
    digest.update(metadata);
    let mut bytes = [0; 4096];
    for chunk in values.chunks(bytes.len() / 4) {
        for (word, sample) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(chunk) {
            word.copy_from_slice(&sample.to_le_bytes());
        }
        let bytes = &bytes[..chunk.len() * 4];
        digest.update(bytes);
        samples.update(bytes);
    }
    (
        format!("{:x}", digest.finalize()),
        format!("{:x}", samples.finalize()),
    )
}

fn checked_shader_hash() -> VizResult<&'static str> {
    static SHADER: std::sync::OnceLock<VizResult<String>> = std::sync::OnceLock::new();
    SHADER
        .get_or_init(|| {
            #[cfg(not(target_arch = "wasm32"))]
            crate::mesh::validate_render_shader(VOLUME_WGSL)?;
            Ok(hash(&VOLUME_WGSL))
        })
        .as_deref()
        .map_err(Clone::clone)
}

impl VolumeGrid {
    pub fn new(mut metadata: VolumeMetadata, values: Vec<f32>) -> VizResult<Self> {
        let widths = metadata.check()?;
        let count: usize = metadata
            .dimensions
            .into_iter()
            .map(|n| n as usize)
            .product();
        if values.len() != count {
            return Err(bad(format!(
                "expected {count} Float32 samples, found {}",
                values.len()
            )));
        }
        let mut range = [f32::INFINITY, f32::NEG_INFINITY];
        for (index, &value) in values.iter().enumerate() {
            if !value.is_finite() || value.abs() > SAMPLE_LIMIT {
                return Err(bad("samples must be finite and within ±10¹⁸")
                    .details(serde_json::json!({"sample":index})));
            }
            if value.total_cmp(&range[0]).is_lt() {
                range[0] = value;
            }
            if value.total_cmp(&range[1]).is_gt() {
                range[1] = value;
            }
        }
        let (id, sample_sha256) = grid_identity(&metadata, &values);
        Ok(Self {
            metadata,
            values,
            widths,
            range,
            id,
            sample_sha256,
        })
    }

    pub fn metadata(&self) -> &VolumeMetadata {
        &self.metadata
    }
    pub fn values(&self) -> &[f32] {
        &self.values
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn sample_sha256(&self) -> &str {
        &self.sample_sha256
    }

    pub fn dimensions(&self) -> [u32; 3] {
        self.metadata.dimensions
    }
    pub fn range(&self) -> [f32; 2] {
        self.range
    }

    fn check_index(&self, index: [u32; 3]) -> VizResult<()> {
        if index
            .into_iter()
            .zip(self.dimensions())
            .any(|(i, n)| i >= n)
        {
            return Err(bad("voxel index is outside the checked dimensions")
                .details(serde_json::json!({"index":index,"dimensions":self.dimensions()})));
        }
        Ok(())
    }

    pub fn voxel(&self, index: [u32; 3]) -> VizResult<f32> {
        self.check_index(index)?;
        let [x, y, z] = index;
        let [nx, ny, _] = self.dimensions();
        Ok(self.values[(x + nx * (y + ny * z)) as usize])
    }

    pub fn coordinates(&self, index: [u32; 3]) -> VizResult<[f64; 3]> {
        self.check_index(index)?;
        Ok(std::array::from_fn(|axis| {
            self.metadata.origin[axis] + f64::from(index[axis]) * self.metadata.spacing[axis]
        }))
    }

    pub fn plan(&self, size: [u32; 2]) -> VizResult<VolumePlan> {
        let color_bytes = color_bytes(size)?;
        let longest = self.widths.into_iter().fold(0.0, f64::max);
        Ok(VolumePlan {
            grid: self.id.clone(),
            shader_hash: checked_shader_hash()?.into(),
            precision: Precision::F32,
            size,
            dimensions: self.dimensions(),
            range: self.range,
            texture: "r32float",
            color_format: "rgba8unorm",
            texture_bytes: self.values.len() as u64 * 4,
            uniform_bytes: 64,
            color_bytes,
            max_steps: max_steps(self.dimensions()),
            surface: None,
            passes: ["ray_march"],
            placement: "webgpu",
            ownership: VolumeOwnership {
                source_samples: "cpu_volume_grid",
                resident_texture: "gpu_volume",
                uniforms: "gpu_volume",
                color_attachment: "gpu_frame",
            },
            automatic_readback_bytes: 0,
            half_size: self.widths.map(|width| (0.5 * width / longest) as f32),
        })
    }
}

impl VolumePlan {
    /// Fit the same resident grid and shader to a new render raster.
    pub fn for_size(&self, size: [u32; 2]) -> VizResult<Self> {
        let color_bytes = color_bytes(size)?;
        let mut next = self.clone();
        next.size = size;
        next.color_bytes = color_bytes;
        if let Some(surface) = &mut next.surface {
            surface.depth_bytes = color_bytes;
        }
        Ok(next)
    }

    pub fn uniforms(&self, view: &VolumeView) -> VizResult<[f32; 16]> {
        color_bytes(self.size)?;
        if !valid_dimensions(self.dimensions)
            || self.max_steps
                != if self.surface.is_some() {
                    0
                } else {
                    max_steps(self.dimensions)
                }
            || !self
                .range
                .iter()
                .all(|value| value.is_finite() && value.abs() <= SAMPLE_LIMIT)
        {
            return Err(bad(
                "invalid dimensions, step budget or sample range in the plan",
            ));
        }
        if !view.yaw.is_finite()
            || !(-1.45..=1.45).contains(&view.pitch)
            || !(0.72..=2.2).contains(&view.zoom)
            || !(0.0..=1.0).contains(&view.opacity)
            || !(self.range[0]..=self.range[1]).contains(&view.threshold)
        {
            return Err(bad(
                "expected finite camera settings and opacity and threshold within the checked view range",
            ));
        }
        let [clip_enabled, clip_axis, clip_coordinate] = match view.clip {
            Some([axis, index]) => {
                let Some(&dimension) = self.dimensions.get(axis as usize) else {
                    return Err(bad("clip axis must be 0, 1 or 2"));
                };
                if index >= dimension {
                    return Err(bad("clip index is outside the checked dimensions"));
                }
                [
                    1.0,
                    axis as f32,
                    ((f64::from(index) + 0.5) / f64::from(dimension)) as f32,
                ]
            }
            None => [0.0; 3],
        };
        let [width, height] = self.size;
        let [half_x, half_y, half_z] = self.half_size;
        let [min, max] = self.range;
        let [nx, ny, nz] = self.dimensions;
        // Three 8-bit dimensions fit exactly in an f32 integer. The surface
        // vertex stage does not need another texture binding.
        let encoded = if self.surface.is_some() {
            (nx | (ny << 8) | (nz << 16)) as f32
        } else {
            0.0
        };
        Ok([
            view.yaw,
            view.pitch,
            view.zoom,
            (f64::from(width) / f64::from(height)) as f32,
            half_x,
            half_y,
            half_z,
            encoded,
            view.threshold,
            max,
            view.opacity,
            min,
            clip_enabled,
            clip_axis,
            clip_coordinate,
            self.max_steps as f32,
        ])
    }
}
