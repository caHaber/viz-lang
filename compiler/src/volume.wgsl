@fragment fn volume_fragment(input:Varying)->@location(0) vec4f {
    let yaw=v.camera.x;
    let tilt=v.camera.y;
    let forward=vec3f(cos(tilt)*sin(yaw),-cos(tilt)*cos(yaw),sin(tilt));
    let right=vec3f(cos(yaw),sin(yaw),0);
    let up=cross(forward,right);
    let eye=forward*2.5/v.camera.z;
    let ray=normalize(-forward+0.58*(right*input.uv.x*v.camera.w+up*input.uv.y));
    let bg=mix(vec3f(0.027,0.055,0.102),vec3f(0.09,0.145,0.21),clamp(1-length(input.uv)*0.7,0,1));
    // Test parallel slabs directly. Tilting a parallel ray by 1e-5 can
    // skip the whole thickness of a valid 100,000:1 grid. At the checked
    // camera distance every intersection is within five world units.
    let parallel=abs(ray)<vec3f(1e-30);
    if (any(parallel & (abs(eye)>v.half_size.xyz))) { return vec4f(bg,1); }
    let safe=select(ray,vec3f(1),parallel);
    let low=(-v.half_size.xyz-eye)/safe;
    let high=(v.half_size.xyz-eye)/safe;
    let starts=select(min(low,high),vec3f(0),parallel);
    let ends=select(max(low,high),vec3f(5),parallel);
    let start=max(0,max(starts.x,max(starts.y,starts.z)));
    let end=min(ends.x,min(ends.y,ends.z));
    if (end <= start) { return vec4f(bg,1); }

    let steps=clamp(u32(v.clip.w),64u,128u);
    let step=(end-start)/f32(steps);
    let dims=textureDimensions(samples);
    let limits=vec3i(dims)-vec3i(1);
    let magnitudes=bitcast<vec3u>(v.transfer.xyw)&vec3u(0x7fffffffu);
    let tiny=all(magnitudes<vec3u(0x21800000u));
    let threshold=range_value(v.transfer.x,tiny);
    let high_value=range_value(v.transfer.y,tiny);
    let low_value=range_value(v.transfer.w,tiny);
    let density_range=high_value-low_value;
    var light=vec3f(0);
    var opacity=0.0;
    for (var i=0u;i<steps;i++) {
        let position=eye+ray*(start+(f32(i)+0.5)*step);
        let coord=(position+v.half_size.xyz)/(2*v.half_size.xyz);
        if (v.clip.x>0.5 && coord[u32(v.clip.y)]>v.clip.z) { continue; }
        let cell=clamp(vec3i(coord*vec3f(dims)),vec3i(0),limits);
        let sample_value=range_value(textureLoad(samples,cell,0).r,tiny);
        if (sample_value<threshold) { continue; }
        let strength=volume_fraction(sample_value,threshold,high_value);
        let alpha=1-exp(-step*v.transfer.z*(0.15+12*strength));
        let t=volume_fraction(sample_value,low_value,high_value);
        let neighbour=range_value(textureLoad(samples,min(cell+vec3i(1,1,1),limits),0).r,tiny);
        var shade=1.06;
        if (density_range>0.0) {
            shade=clamp(shade+1.6*(sample_value-neighbour)/density_range,0.74,1.26);
        }
        light+=(1-opacity)*alpha*pigment(t)*shade;
        opacity+=(1-opacity)*alpha;
        if (opacity>0.992) { break; }
    }
    return vec4f(light+bg*(1-opacity),1);
}
