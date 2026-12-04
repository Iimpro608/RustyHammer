// Selection mask: flat white where a selected mesh is, with the same alpha test as the model.
#import bevy_pbr::forward_io::VertexOutput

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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if (p.flags.x > 0.0 && p.flags.y > 0.5) {
        let uv = vec3<f32>(in.uv, 1.0);
        let a = textureSample(t1, s1, vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv))).a * p.tint.a;
        if (a < p.flags.x) {
            discard;
        }
    }
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
