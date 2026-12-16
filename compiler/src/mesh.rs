//! A surface's topology is determined by its input coordinates. The GPU
//! computes height, min/max, normalization, mesh vertices, depth and color.
use crate::*;

pub const PLANET_WGSL: &str = include_str!("planet.wgsl");
pub const DENSITY_WGSL: &str = include_str!("density.wgsl");
pub const DOMAIN_WGSL: &str = include_str!("domain.wgsl");
pub const TRACE_WGSL: &str = include_str!("trace.wgsl");
/// Shared shader sources use the checked storage element type. Positions
/// sent to the rasterizer are f32 even for guarded integer transforms.
pub fn bounds_shader(precision: Precision) -> std::borrow::Cow<'static, str> {
    match precision{
        Precision::F32=>DOMAIN_WGSL.into(),
        Precision::I32=>DOMAIN_WGSL.replace("vertices: array<vec4f>","vertices: array<vec4i>")
            .replace("let p=vertices[i];","let raw=vertices[i]; if(raw.w==1i && (any(raw.xyz>vec3i(16777216)) || any(raw.xyz<vec3i(-16777216)))){v.high.w+=1.0;continue;} let p=vec4f(raw);").into()
    }
}
pub fn trace_shader(precision: Precision) -> std::borrow::Cow<'static, str> {
    match precision {
        Precision::F32 => TRACE_WGSL.into(),
        Precision::I32 => TRACE_WGSL
            .replace("vertices:array<vec4f>", "vertices:array<vec4i>")
            .replace("return vertices[i];", "return vec4f(vertices[i]);")
            .into(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Trace {
    pub points: usize,
    pub line: bool,
    pub spatial: bool,
}
impl Trace {
    pub fn uniforms(&self) -> [u32; 4] {
        [
            self.points as u32,
            if self.line { 1 } else { 2 },
            u32::from(self.spatial),
            0,
        ]
    }
}
pub const SURFACE_WGSL: &str = include_str!("surface.wgsl");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub wire_step: usize,
    pub points: usize,
    pub triangles: usize,
}

impl Grid {
    /// Keep enough independent workgroups in flight even on very tall grids.
    pub fn bounds_groups(&self) -> u32 {
        self.points.div_ceil(256).clamp(1, 256) as u32
    }
}

/// A regular row- or column-major rectangle needs no index upload. Unsorted
/// coordinates and incomplete grids stay on the general layout path.
pub fn surface_grid(d: &Def, k: &GpuKernel, words: &[u32]) -> Option<Grid> {
    if k.stage != Stage::Project || k.precision != Precision::F32 || k.marks != 1 {
        return None;
    }
    let Body::Chart(plot) = &d.body else {
        return None;
    };
    if plot.kind != Kind::Surface || !words.len().is_multiple_of(k.columns) {
        return None;
    }
    let source = |mut e: &Expr| {
        while let Expr::Let(_, _, tail) = e {
            e = tail;
        }
        if let Expr::Var(n) = e {
            d.params.iter().position(|p| &p.name == n)
        } else {
            None
        }
    };
    let c = &plot.marks[0].coordinates;
    let x = source(&c[0])?;
    let y = source(&c[1])?;
    let points = words.len() / k.columns;
    if points < 4 {
        return None;
    }
    let get = |row: usize, col: usize| f32::from_bits(words[row * k.columns + col]);
    let (fast, slow) = if get(0, x) == get(1, x) {
        (y, x)
    } else {
        (x, y)
    };
    let width = (1..points).find(|i| get(*i, slow) != get(0, slow))?;
    if width < 2 || !points.is_multiple_of(width) {
        return None;
    }
    let height = points / width;
    let increasing = |n: usize, step: usize, col: usize| {
        let up = get(step, col) > get(0, col);
        (1..n).all(|i| {
            let (a, b) = (get((i - 1) * step, col), get(i * step, col));
            if up { a < b } else { a > b }
        })
    };
    if !increasing(width, 1, fast) || !increasing(height, width, slow) {
        return None;
    }
    for row in 0..points {
        if get(row, fast) != get(row % width, fast)
            || get(row, slow) != get(row / width * width, slow)
        {
            return None;
        }
    }
    Some(Grid {
        width,
        height,
        wire_step: width.max(height).div_ceil(17),
        points,
        triangles: 2 * (width - 1) * (height - 1),
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn validate_mesh() -> VizResult<()> {
    for source in [
        DENSITY_WGSL,
        PLANET_WGSL,
        DOMAIN_WGSL,
        SURFACE_WGSL,
        TRACE_WGSL,
        &bounds_shader(Precision::I32),
        &trace_shader(Precision::I32),
    ] {
        validate_render_shader(source)?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn validate_render_shader(source: &str) -> VizResult<()> {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let shader = naga::front::wgsl::parse_str(source)
        .map_err(|e| Diagnostic::new("E_WGSL", e.emit_to_string(source)))?;
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&shader)
        .map_err(|e| Diagnostic::new("E_WGSL", e.emit_to_string(source)))?;
    Ok(())
}
