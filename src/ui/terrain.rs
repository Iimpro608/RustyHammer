//! What kind of surface is under the cursor when it is not a thing: «Рельеф», «Вода» or «Блок», as a label
//! next to the cursor, so a hump of terrain is told from a rock model at a glance.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, TEXT};
use super::{Tool, UiState};
use crate::brushes::Brushes;
use crate::editor::Editor;
use crate::icons::{self, Icon};
use crate::layers::{self, Layer};
use crate::scene::to_source;
use crate::terrain::Terrain;
use crate::MainCam;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Terrain,
    Water,
    Block,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Terrain => "Рельеф",
            Kind::Water => "Вода",
            Kind::Block => "Блок",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Kind::Terrain => Icon::KindTerrain,
            Kind::Water => Icon::KindWater,
            Kind::Block => Icon::KindBlock,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Kind::Terrain => "terrain",
            Kind::Water => "water",
            Kind::Block => "block",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Surface {
    pub kind: Kind,
    /// The brush (for terrain, the brush whose side is displaced).
    pub solid: u64,
    pub text: String,
}

/// The surface under the cursor, refreshed when the cursor or the map moves.
#[derive(Resource, Default)]
pub struct SurfaceHover {
    pub at: Option<Vec2>,
    pub surface: Option<Surface>,
    key: Option<(Vec2, Vec3, u64, u64)>,
}

fn short(material: &str) -> String {
    material.rsplit('/').next().unwrap_or(material).to_ascii_lowercase()
}

/// What a Bevy-space ray meets first among terrain, water and brushes; entities are not looked at.
pub fn surface_at(world: &World, o: Vec3, d: Vec3) -> Option<Surface> {
    let ter = world.get_resource::<Terrain>().and_then(|t| t.pick(o, d).map(|(i, h)| (i, h, t)));
    let (os, ds) = (to_source(o), to_source(d));
    let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
    let brush = world.get_resource::<Brushes>().and_then(|b| b.ray(os, ds, &HashSet::new(), false).map(|(id, t)| (id, t as f32, b)));
    let water = world.get_resource::<Editor>().and_then(|e| e.water_bvh.ray(o, d, 1e7)).map(|h| h.t);
    let tt = ter.as_ref().map_or(f32::MAX, |x| x.1);
    let bt = brush.as_ref().map_or(f32::MAX, |x| x.1);
    let wt = water.unwrap_or(f32::MAX);
    if tt == f32::MAX && bt == f32::MAX && wt == f32::MAX {
        return None;
    }
    if tt <= bt && tt <= wt {
        let (i, _, t) = ter.unwrap();
        let p = &t.patches[i];
        return Some(Surface { kind: Kind::Terrain, solid: p.solid, text: format!("Рельеф · {}", short(&p.material)) });
    }
    let (id, b) = match brush {
        Some((id, t, b)) if t <= wt + 1.0 => (id, b),
        _ => return Some(Surface { kind: Kind::Water, solid: 0, text: "Вода".into() }),
    };
    let mats = &b.info[&id].key.mats;
    let water_brush = mats.iter().any(|m| layers::of_world(m) == Layer::Water);
    if water_brush {
        return Some(Surface { kind: Kind::Water, solid: id, text: "Вода".into() });
    }
    let m = mats.iter().find(|m| !m.starts_with("TOOLS/")).map(|m| short(m)).unwrap_or_default();
    Some(Surface { kind: Kind::Block, solid: id, text: if m.is_empty() { "Блок".into() } else { format!("Блок · {m}") } })
}

/// Recomputes the surface under the cursor when the cursor, the camera or the terrain changed.
pub fn hover(world: &mut World) {
    if world.get_resource::<Editor>().is_none() {
        return;
    }
    let pos = world.resource::<crate::input::Pointer>().pos;
    let (tool_ok, over_ui) = {
        let u = world.resource::<UiState>();
        (matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate), u.over_ui)
    };
    let Some(pos) = pos.filter(|_| tool_ok && !over_ui) else {
        let mut h = world.resource_mut::<SurfaceHover>();
        h.surface = None;
        h.key = None;
        return;
    };
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let Ok((cam, gt)) = q.single(world) else { return };
    let Ok(r) = cam.viewport_to_world(gt, pos) else { return };
    let trev = world.get_resource::<Terrain>().map_or(0, |t| t.rev);
    let brev = world.get_resource::<Brushes>().map_or(0, |b| b.rev);
    let key = (pos, gt.translation(), trev, brev);
    if world.resource::<SurfaceHover>().key == Some(key) {
        return;
    }
    let s = surface_at(world, r.origin, *r.direction);
    let mut h = world.resource_mut::<SurfaceHover>();
    h.key = Some(key);
    h.at = Some(pos);
    h.surface = s;
}

/// The label next to the cursor, when no thing is under it.
pub fn label(mut contexts: EguiContexts, u: Res<UiState>, h: Res<SurfaceHover>, view: Res<crate::terrain::TerrainView>, mut actions: ResMut<crate::actions::Actions>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if actions.ui_report.is_object() {
        actions.ui_report["surface"] = h.surface.as_ref().map_or(serde_json::Value::Null, |s| serde_json::json!({"kind": s.kind.code(), "solid": s.solid, "text": s.text}));
        actions.ui_report["terrain_view"] = serde_json::json!(view.on);
        actions.ui_report["surface_label"] = serde_json::json!(false);
    }
    if !u.overlay.hover.is_empty() || u.overlay.pick.is_some() || u.over_ui {
        return Ok(());
    }
    let (Some(s), Some(c), Some(view)) = (&h.surface, u.cursor, u.view_rect) else { return Ok(()) };
    let cp = egui::pos2(c.x / u.zoom, c.y / u.zoom);
    let vr = egui::Rect::from_min_max((view.min.to_vec2() / u.zoom).to_pos2(), (view.max.to_vec2() / u.zoom).to_pos2());
    if !vr.contains(cp) {
        return Ok(());
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "surface_label".into()));
    let g = painter.layout_no_wrap(s.text.clone(), egui::FontId::proportional(13.0), TEXT);
    let w = g.size().x + 34.0;
    let r = egui::Rect::from_min_size(cp + egui::vec2(16.0, 14.0), egui::vec2(w, 24.0));
    painter.rect(r, 6, egui::Color32::from_rgba_unmultiplied(22, 23, 26, 235), egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    icons::paint(&painter, egui::Rect::from_center_size(r.left_center() + egui::vec2(14.0, 0.0), egui::vec2(14.0, 14.0)), s.kind.icon(), kind_tint(s.kind), &u.icons);
    painter.galley(r.left_center() + egui::vec2(26.0, -g.size().y / 2.0), g, TEXT);
    theme::mark(&ctx, "surface_label", r);
    if actions.ui_report.is_object() {
        actions.ui_report["surface_label"] = serde_json::json!(true);
    }
    Ok(())
}

pub fn kind_tint(k: Kind) -> egui::Color32 {
    match k {
        Kind::Terrain => egui::Color32::from_rgb(196, 168, 108),
        Kind::Water => egui::Color32::from_rgb(110, 170, 220),
        Kind::Block => egui::Color32::from_rgb(170, 170, 175),
    }
}
