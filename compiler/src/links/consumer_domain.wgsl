fn finite3(value: vec3f) -> bool {
    return all((bitcast<vec3u>(value) & vec3u(0x7f800000u)) != vec3u(0x7f800000u));
}
fn producer_valid() -> bool {
    if producer.high.w != 0.0 || !(producer.low.w >= 0.0 && producer.low.w <= f32(CAP)) {
        return false;
    }
    if producer.low.w == 0.0 { return true; }
    let span = producer.high.xyz - producer.low.xyz;
    return finite3(producer.low.xyz) && finite3(producer.high.xyz)
        && finite3(span) && all(span > vec3f(0.0));
}
fn finish(count: u32, failure: u32) {
    // Trace hides the complete output whenever failure is nonzero or no
    // marks passed. X/Y/Z always use fixed [0,1] display bounds.
    output.low = vec4f(0.0, 0.0, 0.0, f32(count));
    output.high = vec4f(1.0, 1.0, 1.0, f32(failure));
}
fn validate_marks() {
    var plotted = 0u;
    for (var bin = 0u; bin < BINS; bin++) {
        let mark = marks[bin];
        if mark.w == 0.0 { continue; }
        if mark.w != 1.0 || !finite3(mark.xyz)
            || any(mark.xy < vec2f(0.0)) || any(mark.xy > vec2f(1.0)) || mark.z != 0.0 {
            finish(0u, 2u);
            return;
        }
        plotted += 1u;
    }
    finish(plotted, 0u);
}
