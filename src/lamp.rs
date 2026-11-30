//! «Свет» tool settings: a kind of lamp with plain sliders, turned into a light entity on a click.

use bevy::prelude::*;

use crate::actions::{Action, Actions};
use crate::doc::{fmt_num, fmt_vec3, Ent};
use crate::lit::{Lit, Mode as LitMode};
use crate::icons::Icon;
use crate::scene::to_source;
use crate::tools::UNITS_PER_M;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Lantern,
    Torch,
    Window,
    Street,
}

pub struct KindInfo {
    pub kind: Kind,
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub icon: Icon,
    /// `_light` brightness at 100 %.
    pub brightness: f32,
    /// 0 cold, 0.5 white, 1 warm.
    pub warmth: f32,
    pub reach_m: f32,
    /// Height over the clicked ground, units.
    pub lift: f32,
}

pub const KINDS: [KindInfo; 4] = [
    KindInfo { kind: Kind::Lantern, key: "lantern", label: "Фонарь", hint: "Тёплый огонёк у двери, на столе, у телеги", icon: Icon::LampLantern, brightness: 120.0, warmth: 0.75, reach_m: 6.0, lift: 40.0 },
    KindInfo { kind: Kind::Torch, key: "torch", label: "Факел", hint: "Рыжий огонь на стене или у костра, светит дальше фонаря", icon: Icon::LampTorch, brightness: 220.0, warmth: 0.9, reach_m: 9.0, lift: 64.0 },
    KindInfo { kind: Kind::Window, key: "window", label: "Свет из окна", hint: "Холодный лунный свет в комнату: щёлкните по стене у окна изнутри", icon: Icon::LampWindow, brightness: 260.0, warmth: 0.2, reach_m: 8.0, lift: 0.0 },
    KindInfo { kind: Kind::Street, key: "street", label: "Уличный фонарь", hint: "Высокий фонарь над дорогой или площадью, светит широко", icon: Icon::LampStreet, brightness: 380.0, warmth: 0.65, reach_m: 14.0, lift: 128.0 },
];

pub fn info(k: Kind) -> &'static KindInfo {
    KINDS.iter().find(|i| i.kind == k).unwrap_or(&KINDS[0])
}

#[derive(Clone, Debug)]
pub struct Lamp {
    pub kind: Kind,
    /// Share of the kind's brightness, 0.1–3.
    pub power: f32,
    pub warmth: f32,
    pub reach_m: f32,
}

impl Default for Lamp {
    fn default() -> Self {
        let mut l = Lamp { kind: Kind::Lantern, power: 1.0, warmth: 0.0, reach_m: 0.0 };
        l.pick(Kind::Lantern);
        l
    }
}

/// Colour of a warmth: bluish moonlight, plain white, candle orange.
pub fn warmth_color(w: f32) -> [u8; 3] {
    let cold = Vec3::new(150.0, 175.0, 255.0);
    let white = Vec3::new(255.0, 245.0, 230.0);
    let warm = Vec3::new(255.0, 145.0, 55.0);
    let w = w.clamp(0.0, 1.0);
    let c = if w < 0.5 { cold.lerp(white, w * 2.0) } else { white.lerp(warm, (w - 0.5) * 2.0) };
    [c.x.round() as u8, c.y.round() as u8, c.z.round() as u8]
}

impl Lamp {
    pub fn pick(&mut self, k: Kind) {
        let i = info(k);
        self.kind = k;
        self.power = 1.0;
        self.warmth = i.warmth;
        self.reach_m = i.reach_m;
    }

    pub fn color(&self) -> [u8; 3] {
        warmth_color(self.warmth)
    }

    pub fn brightness(&self) -> f32 {
        (info(self.kind).brightness * self.power).round().max(1.0)
    }

    /// Where the light goes for a click at Bevy point `p` on a surface with normal `n`.
    pub fn origin(&self, p: Vec3, n: Vec3) -> Vec3 {
        match self.kind {
            // just off the wall, at the height of a window over the floor under the click
            Kind::Window => p + n.normalize_or(Vec3::Y) * 12.0,
            _ => p + Vec3::Y * info(self.kind).lift,
        }
    }

    /// The light entity for a click at Bevy point `p` on a surface with normal `n`.
    pub fn entity(&self, p: Vec3, n: Vec3) -> Ent {
        let o = to_source(self.origin(p, n));
        let c = self.color();
        let reach = self.reach_m * UNITS_PER_M;
        let mut kv: Vec<(String, String)> = vec![
            ("classname".into(), if self.kind == Kind::Window { "light_spot" } else { "light" }.into()),
            ("_light".into(), format!("{} {} {} {}", c[0], c[1], c[2], fmt_num(self.brightness()))),
            ("_lightHDR".into(), "-1 -1 -1 1".into()),
            ("_lightscaleHDR".into(), "1".into()),
            ("_fifty_percent_distance".into(), fmt_num((reach * 0.3).round())),
            ("_zero_percent_distance".into(), fmt_num(reach.round())),
            // the light ends at «Дальность» instead of a long faint tail
            ("_hardfalloff".into(), "1".into()),
            ("origin".into(), fmt_vec3(o)),
        ];
        if self.kind == Kind::Window {
            // into the room, a little down, as moonlight through a window falls
            let d = to_source(n.normalize_or(Vec3::Y));
            let flat = Vec2::new(d[0], d[1]);
            let yaw = if flat.length() > 0.2 { flat.y.atan2(flat.x).to_degrees() } else { 0.0 };
            // Hammer keeps both: `angles` pitch positive is down, vrad reads `pitch` with negative down
            let down: f32 = if flat.length() > 0.2 { 35.0 } else { 90.0 };
            kv.push(("angles".into(), format!("{} {} 0", fmt_num(down), fmt_num(yaw.round()))));
            kv.push(("pitch".into(), fmt_num(-down)));
            kv.push(("_inner_cone".into(), "35".into()));
            kv.push(("_cone".into(), "65".into()));
            kv.push(("_exponent".into(), "1".into()));
        }
        Ent { kv, subs: String::new() }
    }

    /// The «Поставить» action for a click at Bevy point `p` on a surface with normal `n`.
    pub fn place(&self, p: Vec3, n: Vec3) -> Action {
        let e = self.entity(p, n);
        let class = e.class().to_string();
        let mut kv = serde_json::Map::new();
        let mut pos = None;
        for (k, v) in &e.kv {
            match k.as_str() {
                "classname" => {}
                "origin" => pos = e.vec3("origin"),
                _ => {
                    kv.insert(k.clone(), serde_json::Value::String(v.clone()));
                }
            }
        }
        Action::Place { model: None, class: Some(class), pos, angles: None, skin: None, ground: false, color: None, brightness: None, kv: Some(kv) }
    }
}

/// A lamp put down in «Ровный свет» would show nothing: switch to the fast game light and say so.
pub fn show_light(world: &mut World) {
    if world.resource::<Lit>().mode != LitMode::Flat {
        return;
    }
    world.resource_mut::<Lit>().want = Some(LitMode::Fast);
    world.resource_mut::<Actions>().last_ui = Some("Включён вид «Как в игре (быстро)»: в нём сразу видно, что освещает источник. «Ровный свет» — переключатель внизу вида".into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_points_into_the_room() {
        let mut l = Lamp::default();
        l.pick(Kind::Window);
        // a wall facing Bevy +X is Source +X
        let e = l.entity(Vec3::new(0.0, 64.0, 0.0), Vec3::X);
        let get = |k: &str| e.kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(get("classname"), "light_spot");
        let parsed = crate::litbake::parse_light(1, "light_spot", &|k| e.kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone())).unwrap();
        assert!(parsed.dir.x > 0.7 && parsed.dir.z < -0.4, "{:?}", parsed.dir);
    }

    #[test]
    fn reach_is_where_light_ends() {
        let l = Lamp::default();
        let e = l.entity(Vec3::ZERO, Vec3::Y);
        let p = crate::litbake::parse_light(1, "light", &|k| e.kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone())).unwrap();
        let reach = l.reach_m * UNITS_PER_M;
        assert!((p.fade.1 - reach).abs() < 1.0);
    }
}
