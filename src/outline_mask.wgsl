// Selection mask: flat white where a selected mesh is, with the same alpha test as the model.
#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::globals

struct WfParams {
    tint: vec4<f32>,
    xf1a: vec4<f32>,
    xf1b: vec4<f32>,
    xf2a: vec4<f32>,
    xf2b: vec4<f32>,
    flags: vec4<f32>,
    extra: vec4<f32>,
    motion: vec4<f32>,
    anim: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: WfParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var t1: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var s1: sampler;

// The picture's flow and turn, as the colour pass moves it: holes of a moving cut-out stay where it draws them.
// an animated picture keeps its frames stacked top to bottom: wrap v inside one frame, then step down to the current one.
// Half a texel off the frame's edges, so the filter never mixes in the next frame.
fn framed(uv1: vec2<f32>, a: vec4<f32>, t: f32) -> vec2<f32> {
    if (a.x <= 1.0) {
        return uv1;
    }
    let f = floor(fract(t * a.y / a.x) * a.x);
    let edge = 0.5 * a.x / f32(textureDimensions(t1).y);
    return vec2<f32>(uv1.x, (clamp(fract(uv1.y), edge, 1.0 - edge) + f) / a.x);
}fn moved(uv1: vec2<f32>, m: vec4<f32>, t: f32) -> vec2<f32> {
    if (all(m.xyz == vec3<f32>(0.0))) {
        return uv1;
    }
    let a = radians(fract(m.z * t / 360.0) * 360.0);
    let cs = cos(a);
    let sn = sin(a);
    let d = uv1 - vec2<f32>(0.5);
    return vec2<f32>(cs * d.x - sn * d.y, sn * d.x + cs * d.y) + vec2<f32>(0.5) + fract(m.xy * t);
}
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (p.flags.x > 0.0 && p.flags.y > 0.5) {
        let uv = vec3<f32>(in.uv, 1.0);
        let a = textureSample(t1, s1, framed(moved(vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv)), p.motion, globals.time), p.anim, globals.time)).a * p.tint.a;
        if (a < p.flags.x) {
            discard;
        }
    }
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
