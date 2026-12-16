//! Extract one dual vertex per active cell and compact the quads around
//! crossed sample edges. The indirect count never has to leave the GPU.
use super::*;
use crate::{Type, resident_expression, stdlib, verify};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeStyle {
    #[default]
    RayMarch,
    Surface,
}

#[derive(Debug, Clone, Serialize)]
pub struct VolumeSurface {
    pub algorithm: &'static str,
    pub level_crossing_id: String,
    pub surface_lighting_id: String,
    pub passes: [&'static str; 3],
    pub cells: [u32; 3],
    pub workgroup: [u32; 3],
    pub dispatch: [u32; 3],
    pub point_bytes: u64,
    pub edge_bytes: u64,
    pub indirect_bytes: u64,
    pub depth_format: &'static str,
    pub depth_bytes: u64,
    pub extraction_key: &'static str,
    pub precision_note: &'static str,
    pub boundary: &'static str,
}

struct Program {
    wgsl: String,
    shader_hash: String,
    crossing: String,
    lighting: String,
}

fn program() -> VizResult<&'static Program> {
    static PROGRAM: OnceLock<VizResult<Program>> = OnceLock::new();
    PROGRAM
        .get_or_init(|| {
            let checked = |name: &str,
                           params: &[&str],
                           result,
                           bound|
             -> VizResult<(String, String)> {
                let p = stdlib::linked("geometry", name)?;
                let id = verify(&p)?.facts[name].id.clone();
                let code =
                    resident_expression::lower(&p, name, params, result, |_| bound, "E_VOLUME")?;
                Ok((id, code))
            };
            // A common power-of-two scale moves even subnormal samples into
            // the normal range without changing the ordering of an edge pair.
            let (crossing, crosses) = checked(
                "level_crossing",
                &["a", "b", "level"],
                Type::Bool,
                f64::from(SAMPLE_LIMIT) * 4294967296.0,
            )?;
            let (lighting, shade) = checked(
                "surface_lighting",
                &["diffuse", "rim", "specular"],
                Type::F64,
                1.0,
            )?;
            let wgsl = [VOLUME_COMMON_WGSL, include_str!("surface.wgsl")]
                .concat()
                .replace("/*CROSSING*/", &crosses)
                .replace("/*LIGHTING*/", &shade);
            #[cfg(not(target_arch = "wasm32"))]
            crate::mesh::validate_render_shader(&wgsl)?;
            Ok(Program {
                shader_hash: hash(&wgsl),
                wgsl,
                crossing,
                lighting,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// One module contains the compute pass, gradient background and indirect draw.
pub fn volume_surface_shader() -> VizResult<&'static str> {
    Ok(&program()?.wgsl)
}

impl VolumePlan {
    pub fn style(&self) -> VolumeStyle {
        if self.surface.is_some() {
            VolumeStyle::Surface
        } else {
            VolumeStyle::RayMarch
        }
    }

    /// Switch rendering algorithms while retaining the same checked Float32
    /// texture, color attachment and 64-byte uniform ABI.
    pub fn for_style(&self, style: VolumeStyle) -> VizResult<Self> {
        if !valid_dimensions(self.dimensions) {
            return Err(bad("invalid volume dimensions"));
        }
        let depth_bytes = color_bytes(self.size)?;
        let (shader_hash, max_steps, passes, surface) = match style {
            VolumeStyle::RayMarch => (
                checked_shader_hash()?.to_owned(),
                max_steps(self.dimensions),
                ["ray_march"],
                None,
            ),
            VolumeStyle::Surface => {
                let p = program()?;
                let cells = self.dimensions.map(|dim| dim + 1);
                let [x, y, z] = self.dimensions.map(u64::from);
                let edges = (x - 1) * y * z + x * (y - 1) * z + x * y * (z - 1);
                let plan = VolumeSurface {
                    algorithm: "surface_nets",
                    level_crossing_id: p.crossing.clone(),
                    surface_lighting_id: p.lighting.clone(),
                    passes: [
                        "clear_indirect",
                        "extract_surface_on_change",
                        "draw_indirect",
                    ],
                    cells,
                    workgroup: [4; 3],
                    dispatch: cells.map(|side| side.div_ceil(4)),
                    point_bytes: 32 * cells.into_iter().map(u64::from).product::<u64>(),
                    edge_bytes: 4 * edges,
                    indirect_bytes: 16,
                    depth_format: "depth24plus",
                    depth_bytes,
                    extraction_key: "grid + threshold (f32 bits)",
                    precision_note: "Float32 edge interpolation and face gradients. One dual vertex per crossing cell can merge disconnected sheets.",
                    boundary: "Clamped ghost samples extend to sample centres. No domain or clipping caps.",
                };
                (p.shader_hash.clone(), 0, ["surface_nets"], Some(plan))
            }
        };
        Ok(Self {
            shader_hash,
            max_steps,
            passes,
            surface,
            ..self.clone()
        })
    }
}
