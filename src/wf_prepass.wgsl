// Depth and shadow passes of the map material: alpha-tested cards (leaves, grass, fences) cut their holes here too.
#import bevy_pbr::prepass_io

struct WfParams {
    tint: vec4<f32>,
    xf1a: vec4<f32>,
    xf1b: vec4<f32>,
    xf2a: vec4<f32>,
    xf2b: vec4<f32>,
    flags: vec4<f32>,
    extra: vec4<f32>,
    motion: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: WfParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var t1: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var s1: sampler;

fn cut(in: prepass_io::VertexOutput) {
#ifdef VERTEX_UVS_A
    let uv = vec3<f32>(in.uv, 1.0);
    let uv1 = vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv));
    let a = textureSampleLevel(t1, s1, uv1, 0.0).a * p.tint.a;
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
