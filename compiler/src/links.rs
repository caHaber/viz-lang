//! Checked, coordinated views of a resident 3D result. Links address output
//! channels, so transformations, filtering and selection always agree.
use crate::*;
pub const LINKED_WGSL: &str = include_str!("linked.wgsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }
    pub fn index(self) -> u32 {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
    pub fn from_name(n: &str) -> VizResult<Self> {
        match n {
            "x" => Ok(Self::X),
            "y" => Ok(Self::Y),
            "z" => Ok(Self::Z),
            _ => Err(Diagnostic::new(
                "E_LINK",
                "expected an output channel x, y or z",
            )),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedViews {
    pub projection: [Axis; 2],
    pub histogram: Axis,
    pub bins: u32,
}
impl LinkedViews {
    pub fn check(&self, d: &Def, p: &Plot) -> VizResult<()> {
        let fail = |s| Diagnostic::new("E_LINK", s).at(&d.name);
        if !p.gpu
            || p.kind != Kind::Scatter3d
            || p.marks.len() != 1
            || p.summary.is_some()
            || d.params.iter().any(|arg| arg.ty != Type::F64)
        {
            return Err(fail(
                "linked views require one GPU scatter3d series with numeric f64 input columns",
            ));
        }
        if self.projection[0] == self.projection[1] {
            return Err(fail("projection channels must be distinct"));
        }
        if !(4..=128).contains(&self.bins) {
            return Err(fail("linked histogram needs 4 through 128 bins"));
        }
        Ok(())
    }
    pub fn uniforms(&self) -> [u32; 4] {
        [
            self.projection[0].index(),
            self.projection[1].index(),
            self.histogram.index(),
            self.bins,
        ]
    }
    /// Total, selected, highest bin and reserved word, then two bin arrays.
    pub fn words(&self) -> usize {
        4 + 2 * self.bins as usize
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LinkLayout {
    pub main: [f32; 4],
    pub projection: [f32; 4],
    pub histogram: [f32; 4],
}
/// Rectangles use physical positions in the view's own coordinate system.
/// The web host passes CSS pixels. Native uses framebuffer pixels.
pub fn link_layout(width: f32, height: f32) -> VizResult<LinkLayout> {
    let (w, h) = (width, height);
    if !w.is_finite() || !h.is_finite() || w < 128.0 || h < 128.0 {
        return Err(Diagnostic::new(
            "E_LAYOUT",
            "linked views require a viewport of at least 128 × 128",
        ));
    }
    let gap = if w.min(h) >= 320.0 { 16.0 } else { 8.0 };
    let head = if w.min(h) >= 240.0 { 26.0 } else { 14.0 };
    let panel = |x: f32, y: f32, pw: f32, ph: f32| {
        [
            x + gap * 0.75,
            y + head,
            pw - gap * 1.5,
            ph - head - gap * 0.625,
        ]
    };
    Ok(if w >= 620.0 && w >= h * 1.35 {
        let r = (w * 0.285).max(195.0).min(h * 0.60);
        let split = h * 0.57;
        LinkLayout {
            main: [0.0, 0.0, w - r, h],
            projection: panel(w - r, 0.0, r, split),
            histogram: panel(w - r, split, r, h - split),
        }
    } else {
        let r = (h * 0.285).max(60.0).min(w * 0.45).min(h * 0.425);
        LinkLayout {
            main: [0.0, 0.0, w, h - r],
            projection: panel(0.0, h - r, w * 0.5, r),
            histogram: panel(w * 0.5, h - r, w * 0.5, r),
        }
    })
}
