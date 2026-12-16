//! Bounded importer for static indexed triangular GLB 2.0 meshes.
use crate::Scene;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use viz_lang_compiler::{Diagnostic, VizResult};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_VERTICES: usize = 1_000_000;
const MAX_TRIANGLES: usize = 1_000_000;
const JSON: u32 = 0x4e4f534a;
const BIN: u32 = 0x004e4942;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Palette index per triangle (0 through 7).
    pub colors: Vec<u8>,
    pub metadata: Value,
}

impl Mesh {
    /// Append transformed triangles. Matrix is row-major 3x4 affine.
    pub fn place(&self, scene: &mut Scene, m: [[f32; 4]; 3]) {
        for (tri, &color) in self.triangles.iter().zip(&self.colors) {
            let p = tri.map(|i| self.positions[i as usize]);
            let xform = |v: [f32; 3]| -> [f32; 3] {
                std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2] + m[r][3])
            };
            scene.triangle(xform(p[0]), xform(p[1]), xform(p[2]), color);
        }
    }
}

fn bad(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_GLTF", msg)
}
fn index(v: &Value, key: &str, len: usize) -> VizResult<usize> {
    let n = v
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad(format!("missing or invalid {key}")))? as usize;
    if n >= len {
        return Err(bad(format!("{key} is out of bounds")));
    }
    Ok(n)
}
pub fn decode(bytes: &[u8]) -> VizResult<Mesh> {
    if bytes.len() > MAX_BYTES {
        return Err(bad("GLB exceeds 16 MiB limit"));
    }
    if bytes.len() < 20
        || &bytes[0..4] != b"glTF"
        || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) != 2
        || u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize != bytes.len()
    {
        return Err(bad("invalid GLB 2.0 header or total length"));
    }
    let mut off = 12;
    let mut json = None;
    let mut bin = None;
    while off < bytes.len() {
        if off + 8 > bytes.len() {
            return Err(bad("truncated GLB chunk header"));
        }
        let n = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize;
        let ty = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
        off += 8;
        let end = off
            .checked_add(n)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| bad("GLB chunk length exceeds file"))?;
        if !n.is_multiple_of(4) {
            return Err(bad("GLB chunk length is not four-byte aligned"));
        }
        if ty == JSON && json.is_none() && bin.is_none() {
            json = Some(&bytes[off..end]);
        } else if ty == BIN && json.is_some() && bin.is_none() {
            bin = Some(&bytes[off..end]);
        } else {
            return Err(bad("unsupported, duplicate, or out-of-order GLB chunk"));
        }
        off = end;
    }
    let doc: Value = serde_json::from_slice(json.ok_or_else(|| bad("missing JSON chunk"))?)
        .map_err(|e| bad(format!("invalid GLB JSON: {e}")))?;
    let bins = doc
        .get("buffers")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing buffers"))?;
    if bins.len() != 1 || bins[0].get("uri").is_some() {
        return Err(bad("only one embedded GLB buffer is supported"));
    }
    let data = bin.ok_or_else(|| bad("missing BIN chunk"))?;
    let declared = bins[0]
        .get("byteLength")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid buffer byteLength"))? as usize;
    if declared > data.len() || data.len() - declared > 3 {
        return Err(bad("buffer byteLength does not match BIN chunk"));
    }
    let views = doc
        .get("bufferViews")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing bufferViews"))?;
    let access = doc
        .get("accessors")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing accessors"))?;
    let meshes = doc
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing meshes"))?;
    let mut out = Mesh {
        positions: vec![],
        triangles: vec![],
        colors: vec![],
        metadata: doc.get("asset").cloned().unwrap_or(Value::Null),
    };
    let roots: Vec<usize> = if let Some(nodes) = doc.get("nodes").and_then(Value::as_array) {
        let scene_i = doc.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
        let scene = doc
            .get("scenes")
            .and_then(Value::as_array)
            .and_then(|s| s.get(scene_i))
            .ok_or_else(|| bad("invalid default scene"))?;
        scene
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("scene has no node list"))?
            .iter()
            .map(|x| {
                x.as_u64()
                    .map(|n| n as usize)
                    .filter(|&n| n < nodes.len())
                    .ok_or_else(|| bad("invalid scene node index"))
            })
            .collect::<VizResult<_>>()?
    } else {
        vec![]
    };
    let mut stack: Vec<(usize, [[f32; 4]; 4], usize)> =
        roots.into_iter().map(|i| (i, ident(), 0)).collect();
    while let Some((ni, parent, depth)) = stack.pop() {
        if depth > 64 {
            return Err(bad("node hierarchy exceeds depth limit"));
        }
        let nodes = doc["nodes"].as_array().unwrap();
        let node = &nodes[ni];
        let local = node_matrix(node)?;
        let world = mul(parent, local);
        if let Some(mi) = node.get("mesh").and_then(Value::as_u64) {
            let mesh = meshes
                .get(mi as usize)
                .ok_or_else(|| bad("node mesh index out of bounds"))?;
            for prim in mesh
                .get("primitives")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("mesh lacks primitives"))?
            {
                if prim.get("mode").and_then(Value::as_u64).unwrap_or(4) != 4 {
                    return Err(bad("only triangle primitives supported"));
                }
                let attrs = prim
                    .get("attributes")
                    .ok_or_else(|| bad("primitive lacks attributes"))?;
                let pa = index(attrs, "POSITION", access.len())?;
                let positions = read_positions(access, views, data, pa)?;
                let base =
                    u32::try_from(out.positions.len()).map_err(|_| bad("too many vertices"))?;
                if out.positions.len().saturating_add(positions.len()) > MAX_VERTICES {
                    return Err(bad("vertex limit exceeded"));
                }
                let placed: Vec<_> = positions.iter().map(|p| transform(world, *p)).collect();
                if placed.iter().flatten().any(|x| !x.is_finite()) {
                    return Err(bad("node transform produced non-finite position"));
                }
                out.positions.extend(placed);
                let indices =
                    read_indices(access, views, data, index(prim, "indices", access.len())?)?;
                if indices.len() % 3 != 0 {
                    return Err(bad("index count is not divisible by three"));
                }
                let color = (prim.get("material").and_then(Value::as_u64).unwrap_or(0) % 8) as u8;
                for t in indices.as_chunks::<3>().0 {
                    if t.iter().any(|&x| x as usize >= positions.len()) {
                        return Err(bad("primitive index out of range"));
                    }
                    if out.triangles.len() >= MAX_TRIANGLES {
                        return Err(bad("triangle limit exceeded"));
                    }
                    out.triangles.push([base + t[0], base + t[1], base + t[2]]);
                    out.colors.push(color);
                }
            }
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for child in children {
                let c = child.as_u64().ok_or_else(|| bad("invalid child index"))? as usize;
                if c >= nodes.len() {
                    return Err(bad("child index out of bounds"));
                }
                stack.push((c, world, depth + 1));
            }
        }
    }
    if out.triangles.is_empty() {
        return Err(bad("scene contains no indexed triangles"));
    }
    Ok(out)
}
fn ident() -> [[f32; 4]; 4] {
    [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]
}
fn mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}
fn node_matrix(n: &Value) -> VizResult<[[f32; 4]; 4]> {
    let mut m = ident();
    if let Some(a) = n.get("matrix").and_then(Value::as_array) {
        if a.len() != 16 {
            return Err(bad("node matrix must have 16 entries"));
        }
        for r in 0..4 {
            for c in 0..4 {
                m[r][c] = a[c * 4 + r]
                    .as_f64()
                    .ok_or_else(|| bad("invalid node matrix"))? as f32;
            }
        }
    } else {
        let arr = |k: &str, d: [f64; 4]| -> VizResult<[f64; 4]> {
            let Some(v) = n.get(k) else { return Ok(d) };
            let a = v
                .as_array()
                .ok_or_else(|| bad(format!("invalid node {k}")))?;
            if a.len() != d.len() {
                return Err(bad(format!("invalid node {k} length")));
            }
            let mut o = d;
            for i in 0..d.len() {
                o[i] = a[i].as_f64().ok_or_else(|| bad("invalid node transform"))?;
            }
            Ok(o)
        };
        let t = arr("translation", [0., 0., 0., 0.])?;
        let q = arr("rotation", [0., 0., 0., 1.])?;
        let s = arr("scale", [1., 1., 1., 0.])?;
        let [x, y, z, w] = q;
        m = [
            [
                ((1. - 2. * (y * y + z * z)) * s[0]) as f32,
                ((2. * (x * y - z * w)) * s[1]) as f32,
                ((2. * (x * z + y * w)) * s[2]) as f32,
                t[0] as f32,
            ],
            [
                ((2. * (x * y + z * w)) * s[0]) as f32,
                ((1. - 2. * (x * x + z * z)) * s[1]) as f32,
                ((2. * (y * z - x * w)) * s[2]) as f32,
                t[1] as f32,
            ],
            [
                ((2. * (x * z - y * w)) * s[0]) as f32,
                ((2. * (y * z + x * w)) * s[1]) as f32,
                ((1. - 2. * (x * x + y * y)) * s[2]) as f32,
                t[2] as f32,
            ],
            [0., 0., 0., 1.],
        ];
    }
    if m.iter().flatten().any(|x| !x.is_finite()) {
        return Err(bad("non-finite node transform"));
    }
    Ok(m)
}
fn transform(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}
fn view<'a>(v: &Value, views: &[Value], data: &'a [u8]) -> VizResult<(&'a [u8], usize, usize)> {
    let vi = index(v, "bufferView", views.len())?;
    let b = &views[vi];
    if b.get("buffer").and_then(Value::as_u64).unwrap_or(0) != 0 {
        return Err(bad("bufferView references unsupported buffer"));
    }
    let off = b.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let len = b
        .get("byteLength")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid bufferView length"))? as usize;
    let end = off
        .checked_add(len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| bad("bufferView out of range"))?;
    Ok((
        &data[off..end],
        b.get("byteStride").and_then(Value::as_u64).unwrap_or(0) as usize,
        v.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize,
    ))
}
fn read_positions(a: &[Value], v: &[Value], d: &[u8], i: usize) -> VizResult<Vec<[f32; 3]>> {
    let x = &a[i];
    if x.get("componentType").and_then(Value::as_u64) != Some(5126)
        || x.get("type").and_then(Value::as_str) != Some("VEC3")
    {
        return Err(bad("POSITION must be float32 VEC3"));
    }
    let count = x
        .get("count")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid POSITION count"))? as usize;
    if count > MAX_VERTICES {
        return Err(bad("vertex limit exceeded"));
    }
    let (b, stride, off) = view(x, v, d)?;
    let stride = if stride == 0 { 12 } else { stride };
    if stride < 12 {
        return Err(bad("POSITION stride too small"));
    }
    let mut out = vec![];
    for n in 0..count {
        let s = off
            .checked_add(
                n.checked_mul(stride)
                    .ok_or_else(|| bad("accessor overflow"))?,
            )
            .ok_or_else(|| bad("accessor overflow"))?;
        let chunk = b
            .get(s..s + 12)
            .ok_or_else(|| bad("POSITION accessor out of range"))?;
        let p = std::array::from_fn(|k| {
            f32::from_le_bytes(chunk[k * 4..k * 4 + 4].try_into().unwrap())
        });
        if p.iter().any(|x| !x.is_finite()) {
            return Err(bad("non-finite vertex position"));
        }
        out.push(p);
    }
    Ok(out)
}
fn read_indices(a: &[Value], v: &[Value], d: &[u8], i: usize) -> VizResult<Vec<u32>> {
    let x = &a[i];
    if x.get("type").and_then(Value::as_str) != Some("SCALAR") {
        return Err(bad("indices accessor must be SCALAR"));
    }
    let width = match x.get("componentType").and_then(Value::as_u64) {
        Some(5121) => 1,
        Some(5123) => 2,
        Some(5125) => 4,
        _ => return Err(bad("indices must be unsigned byte, short, or int")),
    };
    let count = x
        .get("count")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid index count"))? as usize;
    if count > MAX_TRIANGLES * 3 {
        return Err(bad("index limit exceeded"));
    }
    let (b, stride, off) = view(x, v, d)?;
    let stride = if stride == 0 { width } else { stride };
    if stride < width {
        return Err(bad("index stride too small"));
    }
    let mut out = vec![];
    for n in 0..count {
        let s = off + n * stride;
        let q = b
            .get(s..s + width)
            .ok_or_else(|| bad("indices accessor out of range"))?;
        out.push(match width {
            1 => q[0] as u32,
            2 => u16::from_le_bytes(q.try_into().unwrap()) as u32,
            _ => u32::from_le_bytes(q.try_into().unwrap()),
        });
    }
    Ok(out)
}
