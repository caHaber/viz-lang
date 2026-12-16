// Segmented parallel aggregate. Each workgroup owns a single group. Column
// zero holds exclusive group ends. The remaining columns contain measures.
@group(0) @binding(0) var<storage, read> inputs: array<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4f>;

struct Moments {
  n: u32,
  mean: f32,
  m2: f32,
  total: f32,
  low: f32,
  high: f32
}
var<workgroup> lanes: array<Moments, 64>;

// Parallel Welford merge. Never form a difference of two large squared sums.
fn combine(a: Moments, b: Moments) -> Moments {
  if (a.n == 0u) { return b; }
  if (b.n == 0u) { return a; }
  let n = a.n + b.n;
  let delta = b.mean - a.mean;
  let weight = f32(b.n) / f32(n);
  let avg = a.mean + delta * weight;
  let m2 = a.m2 + b.m2 + delta * delta * (f32(a.n) * weight);
  return Moments(n, avg, m2, a.total + b.total, min(a.low,b.low), max(a.high,b.high));
}

fn moments(start: u32, end: u32, col: u32, lane: u32) -> Moments {
  var state = Moments();
  for (var i = start + lane; i < end; i += 64u) {
    let v = inputs[i * width + col];
    state = combine(state, Moments(1u, v, 0.0, v, v, v));
  }
  lanes[lane] = state;
  workgroupBarrier();
  for (var stride = 32u; stride != 0u; stride >>= 1u) {
    if (lane < stride) {
      lanes[lane] = combine(lanes[lane], lanes[lane + stride]);
    }
    workgroupBarrier();
  }
  let answer = lanes[0];
  workgroupBarrier();
  return answer;
}

fn spread(s: Moments) -> f32 {
  if (s.n < 2u) { return 0.0; }
  return sqrt(s.m2 / f32(s.n - 1u));
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) lane: u32) {
  let g = group.x;
  let rows = arrayLength(&inputs) / width;
  var start = 0u;
  if (g > 0u) { start = min(rows, u32(inputs[(g-1u) * width])); }
  let end = min(rows, u32(inputs[g * width]));
