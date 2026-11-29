// Selection ring: outside the mask, within `width` pixels of it. Gaps between leaves narrower than
// twice GAP count as inside, so a crown gets one line around it and not a speckle of small rings.
#import bevy_ui::ui_vertex_output::UiVertexOutput

struct EdgeParams {
    color: vec4<f32>,
    width: vec4<f32>,
};

@group(1) @binding(0) var<uniform> p: EdgeParams;
@group(1) @binding(1) var mask: texture_2d<f32>;
@group(1) @binding(2) var ms: sampler;

const GAP: f32 = 4.0;

fn near(uv: vec2<f32>, r: f32, px: vec2<f32>) -> f32 {
    var hit = textureSampleLevel(mask, ms, uv, 0.0).r;
    for (var i = 0; i < 12; i++) {
        let a = f32(i) * 0.5235988;
        hit = max(hit, textureSampleLevel(mask, ms, uv + vec2<f32>(cos(a), sin(a)) * r * px, 0.0).r);
    }
    return hit;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let px = 1.0 / vec2<f32>(textureDimensions(mask));
    if (near(in.uv, GAP, px) > 0.5) {
        return vec4<f32>(0.0);
    }
    let hit = max(near(in.uv, GAP + p.width.x * 0.5, px), near(in.uv, GAP + p.width.x, px));
    return vec4<f32>(p.color.rgb, p.color.a * hit);
}
