use serde_json::json;
use viz_runtime::gltf::decode;
fn file(doc: serde_json::Value, data: &[u8]) -> Vec<u8> {
    let mut j = serde_json::to_vec(&doc).unwrap();
    while !j.len().is_multiple_of(4) {
        j.push(b' ')
    }
    let mut b = data.to_vec();
    while !b.len().is_multiple_of(4) {
        b.push(0)
    }
    let mut out = Vec::new();
    out.extend(*b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(((12 + 8 + j.len() + 8 + b.len()) as u32).to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(j);
    out.extend((b.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(b);
    out
}
#[test]
fn rejects_short_and_invalid_headers() {
    assert!(decode(b"no").is_err());
    let mut b = vec![0; 20];
    assert!(decode(&b).is_err());
    b[0..4].copy_from_slice(b"glTF");
    assert!(decode(&b).is_err());
}
#[test]
fn rejects_bad_chunk_length() {
    let mut b = vec![0; 20];
    b[..4].copy_from_slice(b"glTF");
    b[4..8].copy_from_slice(&2u32.to_le_bytes());
    b[8..12].copy_from_slice(&20u32.to_le_bytes());
    b[12..16].copy_from_slice(&8u32.to_le_bytes());
    assert!(decode(&b).is_err());
}
#[test]
fn rejects_external_buffer_and_empty_scene() {
    let d = file(
        json!({"asset":{"version":"2.0"},"buffers":[{"uri":"x.bin","byteLength":0}],"bufferViews":[],"accessors":[],"meshes":[],"nodes":[],"scenes":[{"nodes":[]}]}),
        &[],
    );
    assert!(decode(&d).is_err());
}

#[test]
fn decodes_bundled_aircraft() {
    let b = include_bytes!("../examples/aircraft/research_aircraft.glb");
    let m = decode(b).unwrap();
    assert!(!m.positions.is_empty());
    assert!(!m.triangles.is_empty());
    assert_eq!(m.triangles.len(), m.colors.len());
    assert!(m.colors.iter().all(|&c| c < 8));
}
