#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::{view, lights}

struct WfParams {
    tint: vec4<f32>,
    xf1a: vec4<f32>,
    xf1b: vec4<f32>,
    xf2a: vec4<f32>,
    xf2b: vec4<f32>,
    // x: alpha-test cutoff (0 = off), y: 1 = textured, z: 1 = two-texture blend
    flags: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: WfParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var t1: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var s1: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var t2: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var s2: sampler;

const SUN: vec3<f32> = vec3<f32>(0.42, 0.78, 0.46);

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let uv = vec3<f32>(in.uv, 1.0);
    let uv1 = vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv));
    let uv2 = vec2<f32>(dot(p.xf2a.xyz, uv), dot(p.xf2b.xyz, uv));
    var c = textureSample(t1, s1, uv1);
    let c2 = textureSample(t2, s2, uv2);
    if (p.flags.y < 0.5) {
        c = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
#ifdef VERTEX_COLORS
    if (p.flags.z > 0.5) {
        c = vec4<f32>(mix(c.rgb, c2.rgb, clamp(in.color.a, 0.0, 1.0)), c.a);
    }
#endif
    c = c * p.tint;
    if (p.flags.x > 0.0 && c.a < p.flags.x) {
        discard;
    }
    var n = normalize(in.world_normal);
    if (!front) {
        n = -n;
    }
    let sky = 0.5 + 0.5 * n.y;
    // even daylight unless the view sees a directional light (the night preview)
    var light = vec3<f32>(0.38 + 0.14 * sky + 0.62 * max(dot(n, normalize(SUN)), 0.0));
    if (lights.n_directional_lights > 0u) {
        let moon = lights.directional_lights[0];
        light = lights.ambient_color.rgb * (0.55 + 0.45 * sky) + moon.color.rgb * max(dot(n, moon.direction_to_light), 0.0);
    }
    var out = vec4<f32>(c.rgb * light, c.a);
    // the fog binding exists only for views with DistanceFog
#ifdef DISTANCE_FOG
    let fog = bevy_pbr::mesh_view_bindings::fog;
    if (fog.mode == 1u) {
        out = bevy_pbr::fog::linear_fog(fog, out, distance(in.world_position.xyz, view.world_position), vec3<f32>(0.0));
    }
#endif
    return out;
}
