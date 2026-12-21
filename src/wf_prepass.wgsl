// Depth and shadow passes of the map material: alpha-tested cards (leaves, grass, fences) cut their holes here too.
#import bevy_pbr::prepass_io
#import bevy_render::globals::Globals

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
    pbr: vec4<f32>,
    bma: vec4<f32>,
    bmb: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: WfParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var t1: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var s1: sampler;
// the prepass and shadow view layouts carry the globals here
@group(0) @binding(1) var<uniform> globals: Globals;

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
fn cut(in: prepass_io::VertexOutput) {
#ifdef VERTEX_UVS_A
    let uv = vec3<f32>(in.uv, 1.0);
    let moving = moved(vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv)), p.motion, globals.time);
    let uv1 = framed(moving, p.anim, globals.time);
#ifdef DEPTH_PREPASS
    // Sample the same mip as the colour pass. A full-resolution leaf can otherwise
    // hide the sky through a hole that the colour pass leaves open at a distance.
    let scale = vec2<f32>(1.0, 1.0 / max(p.anim.x, 1.0));
    let a = textureSampleGrad(t1, s1, uv1, dpdx(moving) * scale, dpdy(moving) * scale).a * p.tint.a;
#else
    let a = textureSampleLevel(t1, s1, uv1, 0.0).a * p.tint.a;
#endif
    if (p.flags.x != 0.0 && p.flags.y > 0.5 && a < abs(p.flags.x)) {
        discard;
    }
#endif
}

#ifdef PREPASS_FRAGMENT
@fragment
fn fragment(in: prepass_io::VertexOutput) -> prepass_io::FragmentOutput {
    cut(in);
    var out: prepass_io::FragmentOutput;
#ifdef UNCLIPPED_DEPTH_ORTHO_EMULATION
    out.frag_depth = in.unclipped_depth;
#endif
#ifdef NORMAL_PREPASS
    out.normal = vec4<f32>(in.world_normal * 0.5 + vec3<f32>(0.5), 1.0);
#endif
#ifdef MOTION_VECTOR_PREPASS
    out.motion_vector = vec2<f32>(0.0);
#endif
    return out;
}
#else
@fragment
fn fragment(in: prepass_io::VertexOutput) {
    cut(in);
}
#endif
