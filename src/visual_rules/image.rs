//! Caller-provided image comparison for a local renderer preview.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use viz_lang_compiler::{Diagnostic, VizResult};

pub const MAX_PNG_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMAGE_SIDE: u32 = 4096;
const MAX_IMAGE_PIXELS: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelComparison {
    pub baseline_profile: String,
    pub candidate_profile: String,
    #[serde(default)]
    pub baseline_sha256: Option<String>,
    pub channel_tolerance: u8,
    pub max_different_pixels: usize,
}

#[derive(Debug, Serialize)]
pub struct PixelEvidence {
    pub scope: &'static str,
    pub passed: bool,
    pub profile: String,
    pub dimensions: [u32; 2],
    pub baseline_sha256: String,
    pub candidate_sha256: String,
    pub different_pixels: usize,
    pub max_channel_delta: u8,
    pub channel_tolerance: u8,
    pub max_different_pixels: usize,
}

struct Pixels {
    dimensions: [u32; 2],
    channels: usize,
    values: Vec<u8>,
}

fn bad(message: &str) -> Diagnostic {
    Diagnostic::new("E_IMAGE", message)
}

fn decode(source: &[u8]) -> VizResult<Pixels> {
    let unreadable = |_| bad("expected a decodable static RGB8 or RGBA8 PNG");
    let mut decoder = png::Decoder::new(Cursor::new(source));
    decoder.set_limits(png::Limits {
        bytes: MAX_PNG_BYTES,
    });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let info = decoder.read_header_info().map_err(unreadable)?;
    let dimensions = [info.width, info.height];
    if dimensions
        .into_iter()
        .any(|side| side == 0 || side > MAX_IMAGE_SIDE)
        || info.width as usize * info.height as usize > MAX_IMAGE_PIXELS
    {
        return Err(bad(
            "PNG exceeds 4096 pixels per side or 4,194,304 total pixels",
        ));
    }
    let mut reader = decoder.read_info().map_err(unreadable)?;
    let info = reader.info();
    if info.animation_control.is_some()
        || info.bit_depth != png::BitDepth::Eight
        || info.trns.is_some()
    {
        return Err(bad(
            "expected a static RGB8 or RGBA8 PNG without a transparency chunk",
        ));
    }
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return Err(bad("expected RGB8 or RGBA8 pixel samples")),
    };
    let len = dimensions[0] as usize * dimensions[1] as usize * channels;
    let mut values = vec![0; len];
    let output = reader.next_frame(&mut values).map_err(unreadable)?;
    if output.buffer_size() != len {
        return Err(bad("PNG frame does not match its declared image size"));
    }
    reader.finish().map_err(unreadable)?;
    Ok(Pixels {
        dimensions,
        channels,
        values,
    })
}

pub fn compare_pngs(
    baseline: &[u8],
    candidate: &[u8],
    options: &PixelComparison,
) -> VizResult<PixelEvidence> {
    let profile = options.baseline_profile.as_str();
    if profile != options.candidate_profile || !super::valid_provenance_id(profile) {
        return Err(bad(
            "image profiles must use the same named capture configuration",
        ));
    }
    if baseline.len() > MAX_PNG_BYTES || candidate.len() > MAX_PNG_BYTES {
        return Err(bad("PNG exceeds the 20 MiB input limit"));
    }
    let baseline_sha256 = format!("{:x}", Sha256::digest(baseline));
    if options
        .baseline_sha256
        .as_ref()
        .is_some_and(|pin| pin != &baseline_sha256)
    {
        return Err(bad("baseline PNG does not match its pinned SHA-256"));
    }
    let reference = decode(baseline)?;
    let observed = decode(candidate)?;
    if reference.dimensions != observed.dimensions {
        return Err(bad("images must have equal pixel dimensions"));
    }
    let [width, height] = reference.dimensions;
    if options.max_different_pixels > width as usize * height as usize {
        return Err(bad(
            "different-pixel limit must not exceed the image pixel count",
        ));
    }
    let mut different_pixels = 0;
    let mut max_channel_delta = 0;
    for (a, b) in reference
        .values
        .chunks_exact(reference.channels)
        .zip(observed.values.chunks_exact(observed.channels))
    {
        let delta = (0..4)
            .map(|channel| {
                let a = a.get(channel).copied().unwrap_or(255);
                let b = b.get(channel).copied().unwrap_or(255);
                a.abs_diff(b)
            })
            .max()
            .unwrap_or(0);
        max_channel_delta = max_channel_delta.max(delta);
        different_pixels += usize::from(delta > options.channel_tolerance);
    }
    Ok(PixelEvidence {
        scope: "local_renderer_preview",
        passed: different_pixels <= options.max_different_pixels,
        profile: profile.to_owned(),
        dimensions: reference.dimensions,
        baseline_sha256,
        candidate_sha256: format!("{:x}", Sha256::digest(candidate)),
        different_pixels,
        max_channel_delta,
        channel_tolerance: options.channel_tolerance,
        max_different_pixels: options.max_different_pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, color: png::ColorType, values: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, width, 1);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(values).unwrap();
        writer.finish().unwrap();
        data
    }

    #[test]
    fn compares_channel_samples_and_counts_pixels_once() {
        let baseline = image(2, png::ColorType::Rgb, &[10, 20, 30, 40, 50, 60]);
        let candidate = image(2, png::ColorType::Rgba, &[10, 22, 30, 255, 48, 50, 65, 255]);
        let mut options = PixelComparison {
            baseline_profile: "preview-rgba".into(),
            candidate_profile: "preview-rgba".into(),
            baseline_sha256: None,
            channel_tolerance: 2,
            max_different_pixels: 1,
        };
        let report = compare_pngs(&baseline, &candidate, &options).unwrap();
        assert!(report.passed);
        assert_eq!(report.scope, "local_renderer_preview");
        assert_eq!(report.dimensions, [2, 1]);
        assert_eq!(report.different_pixels, 1);
        assert_eq!(report.max_channel_delta, 8);
        options.baseline_sha256 = Some(report.baseline_sha256);
        options.max_different_pixels = 0;
        assert!(
            !compare_pngs(&baseline, &candidate, &options)
                .unwrap()
                .passed
        );
        assert_eq!(
            compare_pngs(&candidate, &baseline, &options)
                .unwrap_err()
                .code,
            "E_IMAGE"
        );
        options.candidate_profile = "other-preview".into();
        assert_eq!(
            compare_pngs(&baseline, &candidate, &options)
                .unwrap_err()
                .code,
            "E_IMAGE"
        );
    }

    #[test]
    fn refuses_incompatible_and_malformed_inputs() {
        let rgba = image(1, png::ColorType::Rgba, &[1, 2, 3, 255]);
        let grayscale = image(1, png::ColorType::Grayscale, &[1]);
        let wide = image(2, png::ColorType::Rgba, &[1, 2, 3, 255, 1, 2, 3, 255]);
        let options = PixelComparison {
            baseline_profile: "preview".into(),
            candidate_profile: "preview".into(),
            baseline_sha256: None,
            channel_tolerance: 0,
            max_different_pixels: 0,
        };
        for invalid in [&rgba[..rgba.len() - 7], &grayscale, &wide] {
            assert_eq!(
                compare_pngs(&rgba, invalid, &options).unwrap_err().code,
                "E_IMAGE"
            );
        }
        assert!(compare_pngs(&rgba, &rgba, &options).unwrap().passed);
    }
}
