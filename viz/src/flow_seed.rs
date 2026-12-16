//! Portable deterministic seeds for the checked 2 m by 1 m flow domain.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use viz_lang_compiler::{Diagnostic, VizResult, webgpu::MAX_GPU_PAIRS};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FlowSeedRecipe {
    Grid { grid: [u32; 2] },
    Halton { count: u32 },
    Cluster { count: u32, center: [f64; 2] },
}

#[derive(Debug, Serialize)]
pub struct FlowSeeds {
    pub points: Vec<[f32; 2]>,
    /// SHA-256 over row-major Cartesian XY f32 words in little-endian order.
    pub sha256: String,
}

impl FlowSeedRecipe {
    pub fn count(self) -> VizResult<usize> {
        let count = match self {
            Self::Grid { grid: [nx, ny] } => nx
                .checked_mul(ny)
                .ok_or_else(|| Diagnostic::new("E_FLOW", "seed grid size overflows u32"))?,
            Self::Halton { count } => count,
            Self::Cluster {
                count,
                center: [x, y],
            } => {
                if !(0.0..=2.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                    return Err(Diagnostic::new(
                        "E_FLOW",
                        "cluster center must be finite and inside the 2 m by 1 m flow plane",
                    ));
                }
                count
            }
        } as usize;
        if !(1..=MAX_GPU_PAIRS).contains(&count) {
            return Err(Diagnostic::new(
                "E_FLOW",
                "use 1 to 1,048,576 seed positions",
            ));
        }
        Ok(count)
    }

    pub fn seeds(self) -> VizResult<FlowSeeds> {
        let count = self.count()?;
        let points = (0..count)
            .map(|index| match self {
                Self::Grid { grid: [nx, ny] } => {
                    let (x, y) = (index as u32 % nx, index as u32 / nx);
                    // Maintain the exact f32 operations of the original CLI grid.
                    [
                        2.0 * (x as f32 + 0.5) / nx as f32,
                        (y as f32 + 0.5) / ny as f32,
                    ]
                }
                Self::Halton { .. } => [
                    (0.01 + 1.98 * radical_inverse(index + 1, 2)) as f32,
                    (0.01 + 0.98 * radical_inverse(index + 1, 3)) as f32,
                ],
                Self::Cluster { center, .. } if index == 0 => center.map(|x| x as f32),
                Self::Cluster { center: [x, y], .. } => {
                    let turn = radical_inverse(index + 1, 2) * std::f64::consts::TAU;
                    let radius = libm::sqrt(radical_inverse(index + 1, 3)) * 0.32;
                    // Pure Rust math gives the native and Wasm builds the same
                    // operations before the final f32 narrowing.
                    [
                        (x + radius * libm::cos(turn)).clamp(0.0, 2.0) as f32,
                        (y + radius * libm::sin(turn)).clamp(0.0, 1.0) as f32,
                    ]
                }
            })
            .collect::<Vec<_>>();
        let mut digest = Sha256::new();
        for [x, y] in &points {
            digest.update(x.to_le_bytes());
            digest.update(y.to_le_bytes());
        }
        Ok(FlowSeeds {
            points,
            sha256: format!("{:x}", digest.finalize()),
        })
    }
}

fn radical_inverse(mut index: usize, base: usize) -> f64 {
    let mut fraction = 0.0;
    let mut weight = 1.0 / base as f64;
    while index != 0 {
        fraction += (index % base) as f64 * weight;
        index /= base;
        weight /= base as f64;
    }
    fraction
}
