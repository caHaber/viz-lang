// Planar midpoint integration in metres and seconds. No storage bindings
// here. Each host supplies its own state buffer and presentation passes.
const flow_upper = vec2f(2.0, 1.0);

fn flow_advance_axis(position:f32, velocity:f32, step:f32, upper:f32)->f32 {
    return /*ADVANCE_AXIS*/;
}

fn flow_advance(p:vec2f, velocity:vec2f, step:f32)->vec2f {
    return vec2f(flow_advance_axis(p.x,velocity.x,step,flow_upper.x),
                 flow_advance_axis(p.y,velocity.y,step,flow_upper.y));
}

fn flow_valid_position(p:vec2f)->bool {
    return all(p>=vec2f(0.0)) && all(p<=flow_upper);
}

fn flow_velocity(p:vec2f,t:f32)->vec3f {
    failed = false;
    let x = bounded(p.x);
    let y = bounded(p.y);
    let time = bounded(t);
    if (failed || x < 0.0 || x > flow_upper.x || y < 0.0 || y > flow_upper.y) {
        return vec3f(0.0);
    }
    let value = field_components(x,y,time);
    return select(vec3f(value,1.0),vec3f(0.0),failed);
}

// Invalid inputs or arithmetic yield a zero status instead of new positions.
// Both the midpoint and the final point use a hard wall.
fn flow_step(p:vec2f,t:f32,dt:f32)->vec4f {
    let initial = flow_velocity(p,t);
    let h = bounded(dt);
    if (initial.z==0.0 || failed || h<0.0 || h>0.25) { return vec4f(0.0); }
    let half_step = 0.5*h;
    let mid = flow_advance(p,initial.xy,half_step);
    let velocity = flow_velocity(mid,t+half_step);
    if (velocity.z == 0.0) { return vec4f(0.0); }
    let next_point = flow_advance(p,velocity.xy,h);
    if (!flow_valid_position(next_point)) { return vec4f(0.0); }
    return vec4f(next_point,length(velocity.xy),1.0);
}
