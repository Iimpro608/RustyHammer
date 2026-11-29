//! Glows of the game-light views: env_sprite and env_fire as additive camera-facing cards, the way the
//! game draws them over the dark. Their own materials are not read: a soft disc in the sprite's colour.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::MainCam;
use crate::editor::Editor;
use crate::lit::{Lit, Mode};
use crate::litbake::bv;

#[derive(Component)]
struct Glow;

#[derive(Default)]
struct State {
    rev: Option<u64>,
    mesh: Option<Handle<Mesh>>,
    tex: Option<Handle<Image>>,
}

pub fn add(app: &mut App) {
    app.add_systems(Update, (sync.after(crate::actions::run_actions), face).chain());
}

fn disc() -> Image {
    const N: u32 = 64;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let dy = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let r = (dx * dx + dy * dy).sqrt();
            // bright core with a long soft edge, like the engine's glow sprites
            let a = ((1.0 - r).max(0.0)).powf(2.2);
            let v = (a * 255.0) as u8;
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    Image::new(Extent3d { width: N, height: N, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

fn num(s: Option<&str>, or: f32) -> f32 {
    s.and_then(|v| v.trim().parse().ok()).unwrap_or(or)
}

fn rgb(s: Option<&str>, or: [f32; 3]) -> [f32; 3] {
    let v: Vec<f32> = s.unwrap_or("").split_whitespace().filter_map(|t| t.parse().ok()).collect();
    if v.len() >= 3 { [v[0] / 255.0, v[1] / 255.0, v[2] / 255.0] } else { or }
}

fn sync(world: &mut World, mut st: Local<State>) {
    let lit = world.get_resource::<Lit>().map(|l| l.mode).unwrap_or(Mode::Flat);
    let rev = (lit != Mode::Flat).then(|| world.get_resource::<Editor>().map(|e| e.revision)).flatten();
    if rev == st.rev {
        return;
    }
    st.rev = rev;
    let old: Vec<Entity> = world.query_filtered::<Entity, With<Glow>>().iter(world).collect();
    for e in old {
        world.despawn(e);
    }
    if rev.is_none() {
        return;
    }
    let mesh = st.mesh.get_or_insert_with(|| world.resource_mut::<Assets<Mesh>>().add(Rectangle::new(1.0, 1.0))).clone();
    let tex = st.tex.get_or_insert_with(|| world.resource_mut::<Assets<Image>>().add(disc())).clone();
    // (origin, colour, size in units)
    let mut glows: Vec<([f32; 3], [f32; 3], f32)> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for (_, e) in ed.doc.points() {
            let Some(o) = e.get("origin") else { continue };
            let p: Vec<f32> = o.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            if p.len() < 3 {
                continue;
            }
            let at = [p[0], p[1], p[2]];
            if e.class().eq_ignore_ascii_case("env_sprite") {
                // rendermode 3 glow, 5 additive, 9 world-space glow; the others are not drawn as light
                if !matches!(num(e.get("rendermode"), 0.0) as i32, 3 | 5 | 9) {
                    continue;
                }
                let a = num(e.get("renderamt"), 255.0) / 255.0;
                let c = rgb(e.get("rendercolor"), [1.0; 3]);
                // the usual 64-pixel glow textures; `scale` is pixels to units
                glows.push((at, [c[0] * a, c[1] * a, c[2] * a], 64.0 * num(e.get("scale"), 1.0)));
            } else if e.class().eq_ignore_ascii_case("env_fire") {
                if num(e.get("spawnflags"), 0.0) as i32 & 1 == 0 {
                    continue;
                }
                let size = num(e.get("firesize"), 64.0);
                glows.push(([at[0], at[1], at[2] + size * 0.4], [1.0, 0.55, 0.2], size.max(8.0) * 1.5));
            }
        }
    }
    let mut mats = Vec::with_capacity(glows.len());
    for (_, c, _) in &glows {
        let m = StandardMaterial {
            base_color: Color::linear_rgb(c[0], c[1], c[2]),
            base_color_texture: Some(tex.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        };
        mats.push(world.resource_mut::<Assets<StandardMaterial>>().add(m));
    }
    for ((at, _, size), m) in glows.into_iter().zip(mats) {
        let tf = Transform::from_translation(bv(Vec3::from_array(at))).with_scale(Vec3::splat(size));
        world.spawn((Glow, Mesh3d(mesh.clone()), MeshMaterial3d(m), tf, bevy::light::NotShadowCaster));
    }
}

fn face(cam: Query<&GlobalTransform, With<MainCam>>, mut glows: Query<&mut Transform, With<Glow>>) {
    let Some(c) = cam.iter().next() else { return };
    let r = c.compute_transform().rotation;
    for mut t in &mut glows {
        t.rotation = r;
    }
}
