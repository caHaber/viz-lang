//! CPU f32 reference for the checked linked-device normalization port.
use viz_lang_compiler::{Diagnostic, VizResult};

include!(concat!(env!("OUT_DIR"), "/linked_normalization.rs"));

/// The checked Project ABI admits zero and magnitudes from 2^-60 through
/// 2^60. As in the device path, finalize constant ranges before division.
pub fn normalize(points: &[[f32; 3]], expected: &str, output: &mut Vec<[f32; 3]>) -> VizResult<()> {
    if expected != NORMALIZATION_ID {
        return Err(Diagnostic::new(
            "E_STALE",
            "linked normalization helper identity changed",
        ));
    }
    let invalid = |message| Diagnostic::new("E_LINK_NORMALIZATION", message);
    if points.len() > viz_lang_compiler::webgpu::MAX_GPU_PAIRS {
        return Err(invalid("linked normalization row limit exceeded"));
    }
    if points.is_empty() {
        output.clear();
        return Ok(());
    }
    let mut lower = [f32::INFINITY; 3];
    let mut upper = [f32::NEG_INFINITY; 3];
    for point in points {
        for (axis, value) in point.iter().copied().enumerate() {
            let bits = value.to_bits() & 0x7fff_ffff;
            if bits != 0 && !(0x2180_0000..=0x5d80_0000).contains(&bits) {
                return Err(invalid(
                    "expected coordinates within the checked f32 projection range",
                ));
            }
            lower[axis] = lower[axis].min(value);
            upper[axis] = upper[axis].max(value);
        }
    }
    let mut spans = [0.0; 3];
    for axis in 0..3 {
        if lower[axis] == upper[axis] {
            let delta = (lower[axis].abs() * 0.05).max(1.0);
            lower[axis] -= delta;
            upper[axis] += delta;
        }
        spans[axis] = upper[axis] - lower[axis];
        if !(spans[axis] > 0.0 && spans[axis].is_normal()) {
            return Err(invalid(
                "expanded linked domain must have a finite normal positive span",
            ));
        }
    }
    output.clear();
    output.extend(points.iter().map(|point| {
        std::array::from_fn(|axis| {
            let offset = (point[axis] - lower[axis]).clamp(0.0, spans[axis]);
            let value = unit_quotient(offset, spans[axis]);
            // Signed zeros occupy the same normalized boundary. Emit +0.
            if value == 0.0 { 0.0 } else { value }
        })
    }));
    Ok(())
}
