#import bevy_pbr::forward_io::VertexOutput
#import bevy_pbr::mesh_view_bindings::{view, lights, clustered_lights, globals}
#import bevy_pbr::mesh_functions::get_tag
#import bevy_pbr::clustered_forward as clustering
#import bevy_pbr::shadows

struct WfParams {
    tint: vec4<f32>,
    xf1a: vec4<f32>,
    xf1b: vec4<f32>,
    xf2a: vec4<f32>,
    xf2b: vec4<f32>,
    // x: alpha-test cutoff (0 = off, -0.5 blended, -2 additive), y: 1 = textured, z: 1 = two-texture blend,
    // 2 = multiplied, w: 1 = unlit material, 2 = unlit and $nofog, -1 = lit and $nofog
    flags: vec4<f32>,
    // x: 1 = relief map in t3, y: detail scale (0 = none), z: detail blend factor, w: shine
    extra: vec4<f32>,
    // x, y: scroll in picture widths a second along u and v, z: turn in degrees a second,
    // w (DX12 preview): parallax heights, bit 1 = t3.a (layer 1), bit 2 = t7.a (layer 2)
    motion: vec4<f32>,
    // x: stacked frames (1 = still), y: fps, z: shine mask (0 = none, 1 = t3.a, 2 = t1.a, 3 = 1 - t1.a, 4 = t5),
    // w: DX12 parallax center in [0, 1] when pbr.w > 0
    anim: vec4<f32>,
    // DX12 preview: x = active (0/1), y = relief & shine on (0/1), z = layer 2 normal in t7 (0/1),
    // w = opaque parallax depth in UV space (> 0 enables POM on the heights motion.w names; 0 = flat)
    pbr: vec4<f32>,
    // $blendmodulatetexture (t9) at (u, v, 1) dotted with bma.xyz and bmb.xyz; bma.w: 1 = on
    bma: vec4<f32>,
    bmb: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> p: WfParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var t1: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var s1: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var t2: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var s2: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(9) var t3: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(10) var s3: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(11) var t4: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(12) var s4: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(13) var t5: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(14) var s5: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(15) var t6: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(16) var t7: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(17) var t8: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(18) var t9: texture_2d<f32>;
// light data shared by every map material, laid out by lit.rs (flat f32 addressing)
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var<storage, read> L: array<vec4<f32>>;
@group(#{MATERIAL_BIND_GROUP}) @binding(6) var lm_tex: texture_2d_array<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(7) var lm_smp: sampler;
// build areas (cordon.rs): [0].x = count, then lo and hi per box; outside all of them the map is dimmed
@group(#{MATERIAL_BIND_GROUP}) @binding(8) var<storage, read> C: array<vec4<f32>>;

const SUN: vec3<f32> = vec3<f32>(0.42, 0.78, 0.46);

fn rd(i: u32) -> f32 {
    return L[i >> 2u][i & 3u];
}
fn rd3(i: u32) -> vec3<f32> {
    return vec3<f32>(rd(i), rd(i + 1u), rd(i + 2u));
}

// Source attenuation 1 / (c + l·d + q·d²) of world light `o`, with vrad's spot cone and the engine's hard radius
fn source_light(o: u32, wp: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let lp = rd3(o);
    let d = lp - wp;
    let dist2 = max(dot(d, d), 1.0);
    let dist = sqrt(dist2);
    let reach = rd(o + 7u);
    if (dist > reach) {
        return vec3<f32>(0.0);
    }
    let radius = rd(o + 11u);
    if (radius > 0.0 && dist > radius) {
        return vec3<f32>(0.0);
    }
    let dir = d / dist;
    let ndl = max(dot(n, dir), 0.0);
    if (ndl <= 0.0) {
        return vec3<f32>(0.0);
    }
    var ratio = 1.0 / max(rd(o + 8u) + rd(o + 9u) * dist + rd(o + 10u) * dist2, 1e-6);
    if (rd(o + 3u) > 1.5) {
        let sd = -dot(dir, rd3(o + 12u));
        let stopdot = rd(o + 15u);
        let stopdot2 = rd(o + 16u);
        if (sd <= stopdot2) {
            return vec3<f32>(0.0);
        }
        if (sd < stopdot) {
            var f = (sd - stopdot2) / max(stopdot - stopdot2, 1e-4);
            let ex = rd(o + 17u);
            if (ex != 0.0 && ex != 1.0) {
                f = pow(f, ex);
            }
            ratio = ratio * f;
        }
    }
    // vrad's _hardfalloff fade, so the fast view does not glow past where the bake stops
    let fs = rd(o + 18u);
    let fe = rd(o + 19u);
    if (fe > fs && dist > fs) {
        ratio = ratio * clamp((fe - dist) / (fe - fs), 0.0, 1.0);
    }
    return rd3(o + 4u) * ratio * ndl;
}

// Source ambient cube: +X -X +Y -Y +Z -Z in Source axes, weighted by the squared normal
fn cube(o: u32, ns: vec3<f32>) -> vec3<f32> {
    let n2 = ns * ns;
    let x = select(rd3(o + 3u), rd3(o), ns.x >= 0.0);
    let y = select(rd3(o + 9u), rd3(o + 6u), ns.y >= 0.0);
    let z = select(rd3(o + 15u), rd3(o + 12u), ns.z >= 0.0);
    return n2.x * x + n2.y * y + n2.z * z;
}

// world position covered from the sky (cave, crypt, house): no sky ambient in the fast view;
// `up` is the normal's up part, the slack under the cell's top as lit.rs `sky_slack`; under a roof its underside
// decides (lit.rs `SkyGrid::under`, stored after the tops)
fn sky_open(wp: vec3<f32>, up: f32) -> f32 {
    let off = u32(rd(19u));
    if (off == 0u) {
        return 1.0;
    }
    let cell = rd(23u);
    let gx = i32(floor((wp.x - rd(24u)) / cell));
    let gz = i32(floor((wp.z - rd(25u)) / cell));
    let w = i32(rd(26u));
    let h = i32(rd(27u));
    if (gx < 0 || gz < 0 || gx >= w || gz >= h) {
        return 1.0;
    }
    let top = rd(off + u32(gz * w + gx));
    let under = rd(off + u32(w * h) + u32(gz * w + gx));
    return select(1.0, 0.0, wp.y < top - (4.0 + 20.0 * min(abs(up), 1.0)) || wp.y < under);
}

fn point_lamp(off: u32, wp: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let d = L[off].xyz - wp;
    let rgb_range = L[off + 1u];
    let attn = L[off + 2u].xyz;
    let d2 = max(dot(d, d), 1.0);
    let dist = sqrt(d2);
    let denom = max(dot(attn, vec3<f32>(1.0, dist, d2)), 1e-6);
    let lambert = max(dot(n, d), 0.0) / (dist * denom);
    return rgb_range.xyz * select(0.0, lambert, dist <= rgb_range.w);
}

fn fast_light(wp: vec3<f32>, n: vec3<f32>, n_geo: vec3<f32>, ns: vec3<f32>, frag: vec4<f32>, view_z: f32) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    // a wall under the eaves still faces open sky: look a little way out from the surface
    // sideways only (lit.rs `sky_probe`): straight up, a floor under a low roof would look out over it
    let open = sky_open(wp + vec3<f32>(n_geo.x, 0.0, n_geo.z) * 64.0, n_geo.y);
    // sky ambient: the upper half of the cube sees the sky, sides half of it
    let amb = rd3(20u);
    let up = max(ns.z, 0.0);
    light += amb * open * (up * up + 0.5 * (ns.x * ns.x + ns.y * ns.y));
    if (rd(15u) > 0.5) {
        let ldir = rd3(12u);
        let ndl = max(dot(n, ldir), 0.0);
        if (ndl > 0.0) {
            var sh = 1.0;
            if (rd(28u) > 0.5 && lights.n_directional_lights > 0u) {
                sh = shadows::fetch_directional_shadow(0u, vec4<f32>(wp, 1.0), n_geo, view_z, frag.xy);
            }
            light += rd3(16u) * ndl * sh * open;
        }
    }
    // every world light through the coarse grid
    let lights_off = u32(rd(3u));
    let cell = rd(6u);
    let gw = i32(rd(7u));
    let gh = i32(rd(8u));
    let gx = i32(floor((wp.x - rd(4u)) / cell));
    let gz = i32(floor((wp.z - rd(5u)) / cell));
    let gy = i32(floor((wp.y - rd(31u)) / cell));
    if (gx >= 0 && gz >= 0 && gy >= 0 && gx < gw && gz < gh && gy < i32(rd(32u))) {
        let c = u32(rd(9u)) + u32((gy * gh + gz) * gw + gx) * 3u;
        let start = u32(rd(c));
        let split = u32(rd(c + 1u));
        let end = u32(rd(c + 2u));
        let list = u32(rd(10u));
        // Addresses of plain point lights are packed in groups of four, with a scalar tail.
        var j = start;
        for (; j + 4u <= split; j = j + 4u) {
            let addr = vec4<u32>(L[(list + j) >> 2u]);
            let a = point_lamp(addr.x, wp, n) + point_lamp(addr.y, wp, n);
            let b = point_lamp(addr.z, wp, n) + point_lamp(addr.w, wp, n);
            light += a + b;
        }
        for (; j < split; j = j + 1u) {
            light += point_lamp(u32(rd(list + j)), wp, n);
        }
        for (var k = split; k < end; k = k + 1u) {
            let li = u32(rd(list + k));
            light += source_light(lights_off + li * 20u, wp, n);
        }
    }
    // the nearest lights also exist as engine point lights with shadow maps: take the occluded share back
    let ci = clustering::view_fragment_cluster_index(frag.xy, view_z, false);
    let r = clustering::unpack_clusterable_object_index_ranges(ci);
    for (var i = r.first_point_light_index_offset; i < r.first_reflection_probe_index_offset; i = i + 1u) {
        let id = clustering::get_clusterable_object_id(i);
        let cl = &clustered_lights.data[id];
        let mine = i32((*cl).position_radius.w + 0.5) - 1;
        if (mine < 0 || ((*cl).flags & 1u) == 0u) {
            continue;
        }
        let contrib = source_light(lights_off + u32(mine) * 20u, wp, n);
        if (dot(contrib, vec3<f32>(1.0)) <= 0.0) {
            continue;
        }
        var vis = 1.0;
        if (i < r.first_spot_light_index_offset) {
            vis = shadows::fetch_point_shadow(id, vec4<f32>(wp, 1.0), n_geo, frag.xy);
        } else {
            vis = shadows::fetch_spot_shadow(id, vec4<f32>(wp, 1.0), n_geo, (*cl).shadow_map_near_z, frag.xy);
        }
        light -= contrib * (1.0 - vis);
    }
    return max(light, vec3<f32>(0.0));
}

// a model lit like the engine lights a prop: leaf ambient cube plus up to four world lights
fn prop_light(rec: u32, wp: vec3<f32>, n: vec3<f32>, ns: vec3<f32>) -> vec3<f32> {
    var light = cube(rec, ns);
    for (var k = 0u; k < 4u; k = k + 1u) {
        let o = rec + 20u + k * 10u;
        let kind = rd(o + 9u);
        if (kind < 0.5) {
            continue;
        }
        let col = rd3(o + 3u);
        if (kind > 2.5) {
            light += col * max(dot(n, rd3(o)), 0.0);
        } else {
            let d = rd3(o) - wp;
            let dist2 = max(dot(d, d), 1.0);
            let dist = sqrt(dist2);
            let att = 1.0 / max(rd(o + 6u) + rd(o + 7u) * dist + rd(o + 8u) * dist2, 1e-6);
            light += col * att * max(dot(n, d / dist), 0.0);
        }
    }
    return light;
}

// false colour of a light level, dark to bright; the legend in lit.rs uses the same stops
fn from_srgb(x: vec3<f32>) -> vec3<f32> {
    let lo = x / 12.92;
    let hi = pow((max(x, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, x <= vec3<f32>(0.04045));
}

/// Baked light as the LDR client (mat_hdr_level 0) gets it: the light is stored as a byte of
/// 127.5 * L^(1/2.2) (gamma 2.2, half range for overbright) and read back through an sRGB sampler, so
/// below byte 10 the sRGB toe lifts it. Daylight is as before; near-black rooms come out as bright as in
/// the game instead of a third of it. Checked against the client's own frames (light_capture.py).
fn ldr_lightmap(l: vec3<f32>) -> vec3<f32> {
    let b = min(round(pow(max(l, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)) * 127.5), vec3<f32>(255.0)) / 255.0;
    return from_srgb(b) * pow(2.0, 2.2);
}

fn heat(l: f32) -> vec3<f32> {
    // 0 at 2^-9 (a pitch-black corner), 1 at 2 (beside a torch)
    let x = clamp((log2(max(l, 1e-5)) + 9.0) / 10.0, 0.0, 1.0);
    let c0 = vec3<f32>(0.02, 0.02, 0.10);
    let c1 = vec3<f32>(0.25, 0.05, 0.55);
    let c2 = vec3<f32>(0.10, 0.45, 0.80);
    let c3 = vec3<f32>(0.20, 0.80, 0.35);
    let c4 = vec3<f32>(0.95, 0.85, 0.20);
    let c5 = vec3<f32>(1.00, 1.00, 1.00);
    if (x < 0.2) { return mix(c0, c1, x / 0.2); }
    if (x < 0.4) { return mix(c1, c2, (x - 0.2) / 0.2); }
    if (x < 0.6) { return mix(c2, c3, (x - 0.4) / 0.2); }
    if (x < 0.8) { return mix(c3, c4, (x - 0.6) / 0.2); }
    return mix(c4, c5, (x - 0.8) / 0.2);
}

// an animated picture keeps its frames stacked top to bottom: wrap v inside one frame, then step down to the current one.
// Half a texel off the frame's edges, so the filter never mixes in the next frame.
fn framed(uv1: vec2<f32>, a: vec4<f32>, t: f32) -> vec2<f32> {
    if (a.x <= 1.0) {
        return uv1;
    }
    let f = floor(fract(t * a.y / a.x) * a.x);
    let edge = 0.5 * a.x / f32(textureDimensions(t1).y);
    return vec2<f32>(uv1.x, (clamp(fract(uv1.y), edge, 1.0 - edge) + f) / a.x);
}

// tangent frame from screen-space position and UV derivatives: red along u, green along v (down the picture).
fn perturb_normal(n_geo: vec3<f32>, dp1: vec3<f32>, dp2: vec3<f32>, duv1: vec2<f32>, duv2: vec2<f32>, relief: vec3<f32>) -> vec3<f32> {
    let dp2perp = cross(n_geo, dp2);
    let dp1perp = cross(dp1, n_geo);
    let tu = dp2perp * duv1.x + dp1perp * duv2.x;
    let tv = dp2perp * duv1.y + dp1perp * duv2.y;
    let inv = inverseSqrt(max(max(dot(tu, tu), dot(tv, tv)), 1e-20));
    // two-channel maps (ATI2N) store no blue: the height comes back from red and green
    let rz = select(relief.z, sqrt(max(1.0 - dot(relief.xy, relief.xy), 0.0)), relief.z < -0.9);
    return normalize(tu * inv * relief.x + tv * inv * relief.y + n_geo * max(rz, 0.05));
}
// Bounded parallax occlusion mapping for opaque DX12 PBR materials, one layer or a two-layer blend.
// Normal map alpha stores height in [0, 1]; `depth` is dimensionless in material UV and `center` sits in [0, 1].
// Each layer gets its own eye-ray offset from screen-space position and UV derivatives (already V-flip, mirror and
// transform aware), and heights are read only via explicit `textureSampleGrad` whose footprint floors the pre-parallax
// surface derivatives at the bounded ray-layer UV step in texels (final albedo/normal/MRAO lookups keep the surface ones).

// UV offset across the full height range for one layer (zero when its frame is degenerate).
fn parallax_offset(eye: vec3<f32>, ndv: f32, n_geo: vec3<f32>, dp1: vec3<f32>, dp2: vec3<f32>, duv1: vec2<f32>, duv2: vec2<f32>, depth: f32) -> vec2<f32> {
    let duv_scale = length(duv1) * length(duv2);
    let uv_det = duv1.x * duv2.y - duv1.y * duv2.x;
    if (duv_scale <= 1e-12 || abs(uv_det) <= 1e-4 * duv_scale) {
        return vec2<f32>(0.0);
    }
    let dp2perp = cross(n_geo, dp2);
    let dp1perp = cross(dp1, n_geo);
    let tu = dp2perp * duv1.x + dp1perp * duv2.x;
    let tv = dp2perp * duv1.y + dp1perp * duv2.y;
    let max_t2 = max(dot(tu, tu), dot(tv, tv));
    if (max_t2 <= 1e-20) {
        return vec2<f32>(0.0);
    }
    let inv_t = inverseSqrt(max_t2);
    let vt = vec2<f32>(dot(eye, tu * inv_t), dot(eye, tv * inv_t));
    if (length(vt) <= 1e-5) {
        return vec2<f32>(0.0);
    }
    // Clamp extreme grazing slopes and fade smoothly to zero right at the silhouette edge.
    let slope_raw = vt / max(ndv, 0.2);
    let slope_len = length(slope_raw);
    let max_slope = 2.5;
    let slope = select(slope_raw, slope_raw * (max_slope / max(slope_len, 1e-5)), slope_len > max_slope);
    var off = slope * (depth * smoothstep(0.0, 0.15, ndv));
    let off_len = length(off);
    let max_off = 0.35;
    if (off_len > max_off) {
        off = off * (max_off / off_len);
    }
    return off;
}

// Height-only gradients: the pre-parallax footprint ellipse in texel space with both principal axes floored at the
// ray-layer UV step (in texels) only where undersampling (> 1 texel), suppressing heights above the step Nyquist.
fn height_grads(tex_dim_u: vec2<u32>, duv1: vec2<f32>, duv2: vec2<f32>, step_off: vec2<f32>) -> mat2x2<f32> {
    let tex_dim = max(vec2<f32>(tex_dim_u), vec2<f32>(1.0));
    let inv_tex_dim = vec2<f32>(1.0) / tex_dim;
    let g1 = duv1 * tex_dim;
    let g2 = duv2 * tex_dim;
    let cxx = g1.x * g1.x + g2.x * g2.x;
    let cyy = g1.y * g1.y + g2.y * g2.y;
    let cxy = g1.x * g1.y + g2.x * g2.y;
    let mid = 0.5 * (cxx + cyy);
    let half_diff = 0.5 * (cxx - cyy);
    let disc = sqrt(max(half_diff * half_diff + cxy * cxy, 0.0));
    let lam_max = mid + disc;
    let g_det = g1.x * g2.y - g1.y * g2.x;
    let lam_min = clamp((g_det * g_det) / max(lam_max, 1e-12), 0.0, max(lam_max, 0.0));
    let step_tex_raw = length(step_off * tex_dim);
    let max_step_tex = 16.0;
    let step_foot = select(0.0, min(step_tex_raw, max_step_tex), step_tex_raw > 0.0 && step_tex_raw < 1e12);
    if (lam_max >= 0.0 && lam_max < 1e16 && step_foot > 1.0) {
        let foot_max = max(sqrt(lam_max), step_foot);
        let foot_min = max(sqrt(lam_min), step_foot);
        let ev = select(vec2<f32>(cxy, disc - half_diff), vec2<f32>(half_diff + disc, cxy), half_diff >= 0.0);
        let ev_len2 = dot(ev, ev);
        let e1 = select(vec2<f32>(1.0, 0.0), ev * inverseSqrt(max(ev_len2, 1e-20)), ev_len2 > 1e-20 && disc > 1e-6 * lam_max);
        let e2 = vec2<f32>(-e1.y, e1.x);
        return mat2x2<f32>((e1 * foot_max) * inv_tex_dim, (e2 * foot_min) * inv_tex_dim);
    }
    return mat2x2<f32>(duv1, duv2);
}

struct PomLayers {
    uv1: vec2<f32>,
    off1: vec2<f32>,
    g1: mat2x2<f32>,
    uv2: vec2<f32>,
    off2: vec2<f32>,
    g2: mat2x2<f32>,
    // 0 = layer 1 only; else the vertex blend weight toward layer 2
    w: f32,
    use1: bool,
    use2: bool,
    center: f32,
}

// Height at ray layer `t`: each layer read at its own shifted UV; a layer without a height map rests at the center,
// so the blend flattens toward where that layer shows.
fn pom_height(l: PomLayers, t: f32) -> f32 {
    var h1 = l.center;
    if (l.use1 && l.w < 1.0) {
        h1 = textureSampleGrad(t3, s3, l.uv1 + (t - l.center) * l.off1, l.g1[0], l.g1[1]).a;
    }
    var h2 = l.center;
    if (l.use2 && l.w > 0.0) {
        h2 = textureSampleGrad(t7, s3, l.uv2 + (t - l.center) * l.off2, l.g2[0], l.g2[1]).a;
    }
    return mix(h1, h2, l.w);
}

// Searches from height 1 down to 0 along the eye ray through (uv, center) and returns the hit's ray height:
// a layer's parallaxed UV is `uv + (hit - center) * off` (heights above center shift along the eye's tangent direction).
fn parallax_hit(l: PomLayers, ndv: f32) -> f32 {
    // Continuous layer step across view angles avoids rounded layer-count boundary shimmer,
    // while keeping the hard 16-step budget and guaranteed height-0 traversal.
    let layers = mix(16.0, 8.0, clamp(ndv, 0.0, 1.0));
    let step_h = 1.0 / layers;
    let max_steps = 16u;
    var layer_h = 1.0;
    var cur_h = pom_height(l, layer_h);
    if (cur_h >= layer_h) {
        return layer_h;
    }
    var prev_layer_h = layer_h;
    var prev_h = cur_h;
    for (var step = 1u; step <= max_steps; step = step + 1u) {
        prev_layer_h = layer_h;
        prev_h = cur_h;
        layer_h = select(max(1.0 - f32(step) * step_h, 0.0), 0.0, step == max_steps);
        cur_h = pom_height(l, layer_h);
        if (cur_h >= layer_h || layer_h <= 0.0) {
            break;
        }
    }
    let prev_gap = max(prev_layer_h - prev_h, 0.0);
    let cur_gap = max(cur_h - layer_h, 0.0);
    let denom = prev_gap + cur_gap;
    let frac = select(1.0, clamp(prev_gap / max(denom, 1e-5), 0.0, 1.0), denom > 1e-5);
    return mix(prev_layer_h, layer_h, frac);
}
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let uv = vec3<f32>(in.uv, 1.0);
    var uv1 = vec2<f32>(dot(p.xf1a.xyz, uv), dot(p.xf1b.xyz, uv));
    if (any(p.motion.xyz != vec3<f32>(0.0))) {
        // the game's proxies: TextureScroll moves the texture matrix, TextureTransform turns it about the middle.
        // fract keeps the offset small: the clock wraps every hour and far offsets lose precision
        let a = radians(fract(p.motion.z * globals.time / 360.0) * 360.0);
        let cs = cos(a);
        let sn = sin(a);
        let d = uv1 - vec2<f32>(0.5);
        uv1 = vec2<f32>(cs * d.x - sn * d.y, sn * d.x + cs * d.y) + vec2<f32>(0.5) + fract(p.motion.xy * globals.time);
    }
    let uv2 = vec2<f32>(dot(p.xf2a.xyz, uv), dot(p.xf2b.xyz, uv));
    // every derivative and implicit-gradient sample before the first discard or non-uniform branch:
    // they need all four pixels of a quad
    let dp1 = dpdx(in.world_position.xyz);
    let dp2 = dpdy(in.world_position.xyz);
    let duv1 = dpdx(uv1);
    let duv2 = dpdy(uv1);
    let duv2_x = dpdx(uv2);
    let duv2_y = dpdy(uv2);
    let det = textureSample(t4, s4, uv1 * max(p.extra.y, 0.001)).rgb;
    let uvm = vec2<f32>(dot(p.bma.xyz, uv), dot(p.bmb.xyz, uv));
    let bm = textureSampleGrad(t9, s1, uvm, dpdx(uvm), dpdy(uvm)).rg;

    let n_geo = select(-normalize(in.world_normal), normalize(in.world_normal), front);
    let pbr_on = p.pbr.x > 0.5;
    let pbr_relief = p.pbr.y > 0.5;
    var blend_w = 0.0;
#ifdef VERTEX_COLORS
    if (p.flags.z > 0.5 && p.flags.z < 1.5) {
        blend_w = clamp(in.color.a, 0.0, 1.0);
        if (p.bma.w > 0.5) {
            // the game's $blendmodulatetexture: green is where the paint turns, red half the turn (heightmix.rs)
            let bm_lo = clamp(bm.g - bm.r, 0.0, 1.0);
            let bm_hi = clamp(bm.g + bm.r, 0.0, 1.0);
            if (bm_hi - bm_lo < 1e-4) {
                blend_w = select(0.0, 1.0, blend_w >= bm_hi);
            } else {
                let x = clamp((blend_w - bm_lo) / (bm_hi - bm_lo), 0.0, 1.0);
                blend_w = x * x * (3.0 - 2.0 * x);
            }
        }
    }
#endif
    let pom_mask = u32(max(p.motion.w, 0.0) + 0.5);
    let pom_use1 = (pom_mask & 1u) != 0u && p.extra.x > 0.5;
    let pom_use2 = (pom_mask & 2u) != 0u && p.pbr.z > 0.5 && blend_w > 0.0;
    let pom_on = pbr_on && pbr_relief && p.pbr.w > 0.0 && p.flags.x == 0.0 && p.flags.z < 1.5 && (pom_use1 || pom_use2);
    var uv1_sample = uv1;
    var uv2_sample = uv2;
    if (pom_on && dot(in.world_normal, in.world_normal) > 1e-20) {
        let to_eye = view.world_position - in.world_position.xyz;
        let eye_len2 = dot(to_eye, to_eye);
        let eye = to_eye * inverseSqrt(max(eye_len2, 1e-24));
        let ndv = dot(n_geo, eye);
        let g_n = cross(dp2, dp1);
        let g_len2 = dot(g_n, g_n);
        if (eye_len2 > 1e-12 && ndv > 1e-4 && g_len2 > 1e-20 && dot(n_geo, g_n) > 1e-4 * sqrt(g_len2)) {
            // every layer shifts to the ray's hit, also one without a height of its own
            let off1 = parallax_offset(eye, ndv, n_geo, dp1, dp2, duv1, duv2, p.pbr.w);
            let off2 = select(vec2<f32>(0.0), parallax_offset(eye, ndv, n_geo, dp1, dp2, duv2_x, duv2_y, p.pbr.w), blend_w > 0.0);
            if (dot(off1, off1) + dot(off2, off2) > 1e-12) {
                let step_h = 1.0 / mix(16.0, 8.0, clamp(ndv, 0.0, 1.0));
                var l: PomLayers;
                l.uv1 = uv1;
                l.off1 = off1;
                l.g1 = height_grads(textureDimensions(t3), duv1, duv2, off1 * step_h);
                l.uv2 = uv2;
                l.off2 = off2;
                l.g2 = height_grads(textureDimensions(t7), duv2_x, duv2_y, off2 * step_h);
                l.w = blend_w;
                l.use1 = pom_use1;
                l.use2 = pom_use2;
                l.center = clamp(p.anim.w, 0.0, 1.0);
                let hit = parallax_hit(l, ndv) - l.center;
                uv1_sample = uv1 + hit * off1;
                uv2_sample = uv2 + hit * off2;
            }
        }
    }
    let c2 = textureSampleGrad(t2, s2, uv2_sample, duv2_x, duv2_y);

    // the stacked frames sample with the plain picture's slopes: the jump at a frame's edge would pick the smallest mip
    let n1 = max(p.anim.x, 1.0);
    var c = textureSampleGrad(t1, s1, framed(uv1_sample, p.anim, globals.time), duv1 * vec2<f32>(1.0, 1.0 / n1), duv2 * vec2<f32>(1.0, 1.0 / n1));
    let base_a = select(1.0, c.a, p.flags.y >= 0.5);
    let relief_s = textureSampleGrad(t3, s3, uv1_sample, duv1, duv2);
    let relief = relief_s.rgb * 2.0 - vec3<f32>(1.0);
    let relief_a = relief_s.a;
    if (p.flags.y < 0.5) {
        c = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    if (p.flags.z > 1.5) {
        c = c * c2;
    }
    if (blend_w > 0.0) {
        c = vec4<f32>(mix(c.rgb, c2.rgb, blend_w), c.a);
    }
    if (p.extra.y > 0.0) {
        // $detailblendmode 0: base × 2 × detail, the detail read as stored (no sRGB curve, as the game samples it)
        c = vec4<f32>(c.rgb * mix(vec3<f32>(1.0), 2.0 * det, p.extra.z), c.a);
    }
    c = c * p.tint;
    if (p.flags.x > 0.0 && c.a < p.flags.x) {
        discard;
    }
    var mrao = vec3<f32>(0.0, 0.8, 1.0);
    if (pbr_on) {
        mrao = textureSampleGrad(t6, s3, uv1_sample, duv1, duv2).rgb;
        if (blend_w > 0.0) {
            let mrao2 = textureSampleGrad(t8, s3, uv2_sample, duv2_x, duv2_y).rgb;
            mrao = mix(mrao, mrao2, blend_w);
        }
        mrao = clamp(mrao, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    var n = n_geo;
    if (pbr_on) {
        if (pbr_relief) {
            var n1 = n_geo;
            if (p.extra.x > 0.5) {
                n1 = perturb_normal(n_geo, dp1, dp2, duv1, duv2, relief);
            }
            var n2 = n_geo;
            if (p.pbr.z > 0.5 && blend_w > 0.0) {
                let relief2 = textureSampleGrad(t7, s3, uv2_sample, duv2_x, duv2_y).rgb * 2.0 - vec3<f32>(1.0);
                n2 = perturb_normal(n_geo, dp1, dp2, duv2_x, duv2_y, relief2);
            }
            n = select(n1, normalize(mix(n1, n2, blend_w)), blend_w > 0.0);
        }
    } else if (p.extra.x > 0.5) {
        n = perturb_normal(n_geo, dp1, dp2, duv1, duv2, relief);
    }
    let sky = 0.5 + 0.5 * n.y;
    let flag = lights.ambient_color.a;
    // depth along the view: Source fogs and cuts the far view by it, not by the distance to the eye
    let depth = -dot(vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z), in.world_position);
    // ambient g: the light-level overlay (0, 1, 2 debug), +4 while the person has the far clip off
    let clip_off = lights.ambient_color.g > 3.5;
    let overlay = lights.ambient_color.g - select(0.0, 4.0, clip_off);
    if (flag < -0.5 && flag > -1.5) {
        // env_fog_controller farz: the game draws nothing of the map past it (lit.rs header 29, 0 = off)
        let farz = rd(29u);
        if (farz > 0.0 && !clip_off && depth > farz) {
            discard;
        }
    }
    var light = vec3<f32>(0.38 + 0.14 * sky + 0.62 * max(dot(n, normalize(SUN)), 0.0));
    var pbr_light = light;
    var spec_dir = normalize(SUN);
    var spec_col = vec3<f32>(0.62);
    var out = vec4<f32>(c.rgb * light, c.a);
    if (flag < -0.5 && flag > -1.5) {
        // game light (lit.rs): r = mode (baked 1, fast 2), g = light-level overlay,
        // b = HDR exposure, negative to hatch what the build lacks
        let mode = lights.ambient_color.r;
        let wp = in.world_position.xyz;
        let ns = vec3<f32>(n.x, -n.z, n.y);
        let view_z = dot(vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z), in.world_position);
        let tag = get_tag(in.instance_index);
        var baked = false;
        // in the build, but the game keeps no lightmap for it (water)
        var no_lightmap = false;
        light = vec3<f32>(0.0);
        if (p.flags.w > 0.5) {
            light = vec3<f32>(1.0);
            baked = true;
        } else if (mode > 0.5 && mode < 1.5) {
#ifdef VERTEX_UVS_B
            no_lightmap = in.uv_b.x < -1.5;
            if (in.uv_b.x >= 0.0) {
                let layer = floor(in.uv_b.x);
                light = textureSampleLevel(lm_tex, lm_smp, vec2<f32>(in.uv_b.x - layer, in.uv_b.y), i32(layer), 0.0).rgb;
                baked = true;
                if (p.extra.x > 0.5 || (pbr_on && pbr_relief && p.pbr.z > 0.5 && blend_w > 0.0)) {
                    // the lightmap holds no direction: shade the relief against light from above and in front
                    let ld = normalize(n_geo + vec3<f32>(0.0, 1.2, 0.0));
                    let rf = (0.45 + 0.55 * max(dot(n, ld), 0.0)) / (0.45 + 0.55 * max(dot(n_geo, ld), 0.0));
                    light = light * clamp(rf, 0.4, 1.6);
                }
            }
#endif
            if (!baked && tag > 0u) {
                light = prop_light(u32(rd(11u)) + (tag - 1u) * 60u, wp, n, ns);
                baked = true;
            }
        }
        if (!baked) {
            light = fast_light(wp, n, n_geo, ns, in.position, view_z);
        }
        // a map without a single world light: the engine sets mat_fullbright 1 (lit.rs header 30). The flag is
        // the editor's map; the baked view shows the last build, which may still have had its lights
        let full = rd(30u) > 0.5 && mode > 1.5;
        if (full) {
            light = vec3<f32>(1.0);
        }
        let eb = lights.ambient_color.b;
        let hatch = eb < 0.0;
        let expo = select(abs(eb), 1.0, abs(eb) < 0.01);
        var rgb = c.rgb * light * expo;
        pbr_light = light * expo;
        // models are lit per vertex in float, with no lightmap byte and so no sRGB toe: plain product
        if (mode > 0.5 && mode < 1.5 && baked && p.flags.w < 0.5 && tag == 0u && !full) {
            pbr_light = ldr_lightmap(light * expo);
            rgb = c.rgb * pbr_light;
        }
        // the fast light on blocks and ground is what their lightmap will hold after a build: the same byte
        // and toe, or a dark night comes out two to three times darker than the game shows it
        if (!baked && p.xf1a.w < 0.5 && !full) {
            pbr_light = ldr_lightmap(light * expo);
            rgb = c.rgb * pbr_light;
        }
        let open_s = sky_open(wp + vec3<f32>(n_geo.x, 0.0, n_geo.z) * 64.0, n_geo.y);
        if (rd(15u) > 0.5 && open_s > 0.5) {
            spec_dir = rd3(12u);
            spec_col = rd3(16u) * expo;
        } else {
            spec_dir = normalize(n_geo + vec3<f32>(0.0, 1.2, 0.0));
            spec_col = pbr_light * 0.45;
        }
        if (overlay > 0.5) {
            // light level overlay: the light that falls on the surface, albedo left out
            rgb = heat(dot(light, vec3<f32>(0.2126, 0.7152, 0.0722)));
        }
        if (mode > 0.5 && mode < 1.5 && !baked && !no_lightmap && hatch) {
            // not in the last build: faint diagonal hatching in world space
            let s = fract((wp.x + wp.y + wp.z) / 48.0);
            rgb = mix(rgb, vec3<f32>(0.55, 0.25, 0.65) * max(dot(rgb, vec3<f32>(0.33)), 0.04), select(0.0, 0.35, s < 0.5));
        }
        out = vec4<f32>(rgb, c.a);
        if (overlay > 1.5) {
            // debug: red = model with a light record, green = baked lightmap, blue = fast light
            out = vec4<f32>(select(0.0, 1.0, tag > 0u), select(0.0, 1.0, baked && tag == 0u), select(0.0, 1.0, !baked), 1.0);
        }
    } else if (lights.n_directional_lights > 0u && flag > -2.5) {
        // the night preview of env.rs
        let moon = lights.directional_lights[0];
        light = lights.ambient_color.rgb * (0.55 + 0.45 * sky) + moon.color.rgb * max(dot(n, moon.direction_to_light), 0.0);
        // unlit materials (sky room clouds, sprites) keep their own colour at night, as in the game
        if (p.flags.w > 0.5) {
            light = vec3<f32>(1.0);
        }
        pbr_light = light;
        spec_dir = moon.direction_to_light;
        spec_col = moon.color.rgb;
        out = vec4<f32>(c.rgb * light, c.a);
    }
    // ambient g is the overlay only under the game light; elsewhere it is a plain ambient colour
    let game_overlay = flag < -0.5 && flag > -1.5 && overlay > 0.5;
    if (pbr_on && !game_overlay) {
        // Editor DX12 PBR preview approximation: linear MRAO (R = metalness, G = roughness, B = ambient occlusion).
        // When material_relief is off (pbr_relief == false), keep companion color and AO while skipping bump/shine.
        let pbr_metal = mrao.r;
        let pbr_rough = clamp(mrao.g, 0.04, 1.0);
        let pbr_ao = mrao.b;
        if (!pbr_relief) {
            out = vec4<f32>(out.rgb * pbr_ao, out.a);
        } else {
            let diffuse = out.rgb * (1.0 - pbr_metal) * pbr_ao;
            let eye = normalize(view.world_position - in.world_position.xyz);
            let ndv = max(dot(n, eye), 0.001);
            let r = reflect(-eye, n);
            let f0 = mix(vec3<f32>(0.04), c.rgb, pbr_metal);
            let fres = f0 + (max(vec3<f32>(1.0 - pbr_rough), f0) - f0) * pow(1.0 - ndv, 5.0);
            let a = pbr_rough * pbr_rough;
            let a2 = a * a;
            let h_raw = spec_dir + eye;
            let h_len = length(h_raw);
            let h = select(n, h_raw / max(h_len, 1e-4), h_len > 1e-4);
            let ndh = max(dot(n, h), 0.0);
            let ndl = max(dot(n, spec_dir), 0.0);
            let denom = ndh * ndh * (a2 - 1.0) + 1.0;
            let ndf = a2 / max(3.14159265 * denom * denom, 1e-4);
            let k = (pbr_rough + 1.0) * (pbr_rough + 1.0) * 0.125;
            let gv = ndv / (ndv * (1.0 - k) + k);
            let gl = ndl / (ndl * (1.0 - k) + k);
            let f_dir = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - max(dot(h, eye), 0.0), 5.0);
            let direct_spec = min((ndf * gv * gl * f_dir) / max(4.0 * ndv * ndl, 0.001) * ndl * spec_col, vec3<f32>(4.0));
            let env_sky = vec3<f32>(0.78, 0.85, 0.96);
            let env_ground = vec3<f32>(0.24, 0.22, 0.20);
            let env_mid = vec3<f32>(0.48, 0.50, 0.53);
            let sharp_env = mix(env_ground, env_sky, clamp(0.5 + 0.5 * r.y, 0.0, 1.0));
            let env_col = mix(sharp_env, env_mid, a);
            let light_lum = min(dot(pbr_light, vec3<f32>(0.2126, 0.7152, 0.0722)), 2.5);
            let spec_ao = mix(pbr_ao * pbr_ao, 1.0, 0.25);
            let indirect_spec = env_col * fres * light_lum * (1.0 - 0.65 * pbr_rough) * spec_ao;
            out = vec4<f32>(diffuse + direct_spec * pbr_ao + indirect_spec, out.a);
        }
    }
    if (p.xf1b.w > 0.0 && !game_overlay) {
        // $selfillum: where the base alpha is opaque the game shows the picture itself in place of its lit colour
        out = vec4<f32>(mix(out.rgb, c.rgb, clamp(c.a, 0.0, 1.0) * p.xf1b.w), out.a);
    }
    let glass = !pbr_on && p.xf2a.w > 0.0 && !game_overlay;
    if (glass) {
        // see-through glass: the game makes it out mostly by what its cubemap reflects, kept by the blend
        // whatever the pane's own alpha. Here the sky above and the ground below, a little even where the
        // material has no $envmap, and not so dim in a dark room that the pane disappears
        var smask = 1.0;
        if (p.anim.z > 3.5) {
            smask = dot(textureSampleGrad(t5, s5, uv1, duv1, duv2).rgb, vec3<f32>(0.3333));
        }
        let eye = normalize(view.world_position - in.world_position.xyz);
        let r = reflect(-eye, n);
        let fres = pow(1.0 - clamp(abs(dot(n, eye)), 0.0, 1.0), 4.0);
        let around = mix(vec3<f32>(0.30, 0.28, 0.25), vec3<f32>(0.75, 0.82, 0.92), clamp(0.5 + 0.5 * r.y, 0.0, 1.0));
        let level = clamp(dot(light, vec3<f32>(0.3333)), 0.45, 1.5);
        let strength = max(p.extra.w * mix(0.4, 1.0, smask), 0.35) * (0.3 + 0.7 * fres);
        let refl = around * level * strength;
        let a0 = max(out.a, p.xf2a.w);
        // the blend scales colour by alpha: the reflection takes its share of the cover, the rest is divided back
        let a1 = a0 + (1.0 - a0) * clamp(max(refl.r, max(refl.g, refl.b)), 0.0, 0.8);
        out = vec4<f32>(min((out.rgb * a0 + refl) / a1, vec3<f32>(1.0)), a1);
    }
    if (!glass && !pbr_on && p.extra.w > 0.0 && !game_overlay) {
        // $envmap / model $phong: the game adds what the nearest reflection point saw; here the sky above and
        // the ground below, as bright as the light on the surface, stronger at a grazing look
        var smask = vec3<f32>(1.0);
        if (p.anim.z > 3.5) {
            smask = textureSampleGrad(t5, s5, uv1, duv1, duv2).rgb;
        } else if (p.anim.z > 2.5) {
            smask = vec3<f32>(1.0 - base_a);
        } else if (p.anim.z > 1.5) {
            smask = vec3<f32>(base_a);
        } else if (p.anim.z > 0.5) {
            smask = vec3<f32>(relief_a);
        }
        let eye = normalize(view.world_position - in.world_position.xyz);
        let r = reflect(-eye, n);
        let fres = 0.2 + 0.8 * pow(1.0 - max(dot(n, eye), 0.0), 4.0);
        let around = mix(vec3<f32>(0.30, 0.28, 0.25), vec3<f32>(0.75, 0.82, 0.92), clamp(0.5 + 0.5 * r.y, 0.0, 1.0));
        let level = min(dot(light, vec3<f32>(0.3333)), 2.0);
        out = vec4<f32>(out.rgb + around * level * p.extra.w * smask * fres, out.a);
    }
    // the fog binding exists only for views with DistanceFog
#ifdef DISTANCE_FOG
    let fog = bevy_pbr::mesh_view_bindings::fog;
    // flags.w: 2 unlit and $nofog, -1 lit and $nofog
    let nofog = p.flags.w > 1.5 || p.flags.w < -0.5;
    if (fog.mode == 1u && !nofog) {
        // Source's range fog: linear in depth from start to end, capped at the max density (alpha), not scaled by it
        let f = clamp(min(fog.base_color.a, (depth - fog.be.x) / max(fog.be.y - fog.be.x, 1.0)), 0.0, 1.0);
        // additive sprites and clouds fade out in the fog instead of turning its colour
        let to = select(fog.base_color.rgb, vec3<f32>(0.0), p.flags.x < -1.5);
        out = vec4<f32>(mix(out.rgb, to, f), out.a);
    }
#endif
    let n_areas = u32(C[0].x);
    if (n_areas > 0u) {
        let cw = in.world_position.xyz;
        var inside = false;
        for (var i = 0u; i < n_areas; i = i + 1u) {
            if (all(cw >= C[1u + 2u * i].xyz) && all(cw <= C[2u + 2u * i].xyz)) {
                inside = true;
                break;
            }
        }
        if (!inside) {
            let grey = dot(out.rgb, vec3<f32>(0.299, 0.587, 0.114));
            out = vec4<f32>(mix(out.rgb, vec3<f32>(grey), 0.75) * 0.4, out.a);
        }
    }
    if (p.flags.x < -1.5) {
        // additive: the pipeline blends premultiplied, so a zero alpha keeps what is behind
        out = vec4<f32>(out.rgb, 0.0);
    } else if (p.flags.x == 0.0) {
        // opaque materials never let base alpha drive framebuffer opacity (e.g. $basealphaenvmapmask)
        out = vec4<f32>(out.rgb, 1.0);
    }
    return out;
}
