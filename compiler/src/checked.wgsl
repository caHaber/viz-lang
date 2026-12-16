// Narrow execution of a checked integer program. Any failed guard invalidates
// the whole dispatch. Wasm retries with i64 and reports the original diagnostic.
@group(0) @binding(0) var<storage, read> inputs: array<i32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4i>;
var<private> failed: bool;

fn reject_value() -> i32 {
  failed = true;
  return 0i;
}

fn plus(x: i32, y: i32) -> i32 {
  let v = bitcast<i32>(bitcast<u32>(x) + bitcast<u32>(y));
  if (((x ^ v) & (y ^ v)) < 0i) { return reject_value(); }
  return v;
}

fn minus(x: i32, y: i32) -> i32 {
  let v = bitcast<i32>(bitcast<u32>(x) - bitcast<u32>(y));
  if (((x ^ y) & (x ^ v)) < 0i) { return reject_value(); }
  return v;
}

fn magnitude(v: i32) -> u32 {
  let bits = bitcast<u32>(v);
  return select(bits, 0u - bits, v < 0i);
}

fn times(x: i32, y: i32) -> i32 {
  if (y == 0i) { return 0i; }
  let limit = select(0x7fffffffu, 0x80000000u, (x < 0i) != (y < 0i));
  if (magnitude(x) > limit / magnitude(y)) { return reject_value(); }
  return x * y;
}

fn divide(x: i32, y: i32) -> i32 {
  if (y == 0i || (x == bitcast<i32>(0x80000000u) && y == -1i)) { return reject_value(); }
  return x / y;
}

fn remainder(x: i32, y: i32) -> i32 {
  if (y == 0i || (x == bitcast<i32>(0x80000000u) && y == -1i)) { return reject_value(); }
  return x % y;
}
