//! What is drawn over the 3D view: entity markers (fanned out or counted when they stack), sprites at
//! their size, the hover label and the pick list for overlapping things.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Rect, vec2};

use super::theme::{self, ACCENT, ACCENT_BG, TEXT, TEXT_DIM};
use super::{UiState, browser, card};
use crate::assets::Lib;
use crate::catalog::Catalog;
use crate::editor::{self, Ents, Selection, ViewState};
use crate::icons::{self, Icon};
use crate::names;
use crate::settings::Settings;

/// A second click this close to the first (points) steps to the next thing under it.
pub const CYCLE_PT: f32 = 8.0;

/// Markers closer than this on screen (pixels, at marker size 1) count as one stack.
const STACK_PX: f32 = 18.0;
/// Stacks up to this many fan out; bigger ones become a badge with a count.
const FAN_MAX: usize = 4;

pub struct PickList {
    /// Where the click was, in points.
    pub at: egui::Pos2,
    pub ids: Vec<u64>,
    pub cur: usize,
}

#[derive(Default)]
pub struct Overlay {
    /// Marker positions on screen with their pick radius.
    pub hits: Vec<(u64, egui::Pos2, f32)>,
    /// Count badges: centre, radius, members.
    pub badges: Vec<(egui::Pos2, f32, Vec<u64>)>,
    pub hover: Vec<u64>,
    pub pick: Option<PickList>,
    /// The last plain click and what was under it: a click on the same spot takes the next one.
    pub cycle: Option<PickList>,
    /// When the last plain click in the view was.
    pub clicked_at: Option<std::time::Instant>,
    /// Where the pick list was drawn last frame, and since when the pointer has rested on it.
    pub pick_rect: Option<Rect>,
    pub pick_hover_since: Option<std::time::Instant>,
}

pub fn title(ed: &editor::Editor, cat: Option<&Catalog>, id: u64) -> String {
    match ed.doc.get(id) {
        Some(e) => {
            if let (Some(m), Some(c)) = (crate::scene::prop_model(e), cat) {
                return format!("{}: {}", names::class_ru(e.class()), c.display(&m));
            }
            names::title_line(e, |m| cat.and_then(|c| c.own_name(m)))
        }
        None => format!("№{id}"),
    }
}

/// Everything under a window point: count badges, markers, then the model hit by the ray together
/// with whatever box contains the hit point. Closest or smallest first.
pub fn candidates(world: &World, at: Vec2, ray: Option<Ray3d>) -> Vec<u64> {
    candidates_split(world, at, ray).0
}

/// [`candidates`], and how many of them at the front are markers or count badges.
pub fn candidates_split(world: &World, at: Vec2, ray: Option<Ray3d>) -> (Vec<u64>, usize) {
    let (mut out, markers) = candidates_any(world, at, ray);
    // a work mode picks only its own kind of thing: the rest is not there for the pointer
    if crate::modes::current(world) != crate::modes::Mode::All {
        let mut k = 0;
        let mut kept_markers = 0;
        out.retain(|id| {
            let ok = crate::modes::ent_ok(world, *id);
            if ok && k < markers {
                kept_markers += 1;
            }
            k += 1;
            ok
        });
        return (out, kept_markers);
    }
    (out, markers)
}

/// [`candidates_split`] whatever the work mode.
pub fn candidates_any(world: &World, at: Vec2, ray: Option<Ray3d>) -> (Vec<u64>, usize) {
    let u = world.resource::<UiState>();
    let p = egui::pos2(at.x / u.zoom, at.y / u.zoom);
    let mut out: Vec<u64> = Vec::new();
    for (c, r, ids) in &u.overlay.badges {
        if c.distance(p) <= *r {
            out.extend(ids.iter().copied());
        }
    }
    let mut icons: Vec<(u64, f32)> = u.overlay.hits.iter().filter(|(_, q, r)| q.distance(p) <= *r).map(|(id, q, _)| (*id, q.distance(p))).collect();
    icons.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.extend(icons.into_iter().map(|x| x.0));
    let mut seen = std::collections::HashSet::new();
    out.retain(|id| seen.insert(*id));
    let markers = out.len();
    if let Some(r) = ray {
        let o = r.origin;
        let d = *r.direction;
        if let Some(h) = editor::cast(world, o, d, &Default::default(), true) {
            if let Some(id) = h.id {
                out.push(id);
            }
            if h.id.is_some() {
                let hp = o + d * h.t;
                let ents = world.resource::<Ents>();
                let view = world.resource::<ViewState>();
                let mut inside: Vec<(u64, f32)> = ents
                    .pick
                    .iter()
                    .filter(|(id, _)| !view.hidden.contains(id) && !view.culled.contains(id))
                    .filter(|(_, pi)| {
                        let lo = pi.lo - Vec3::splat(4.0);
                        let hi = pi.hi + Vec3::splat(4.0);
                        hp.cmpge(lo).all() && hp.cmple(hi).all()
                    })
                    .map(|(id, pi)| (*id, (pi.hi - pi.lo).max(Vec3::splat(1.0)).element_product()))
                    .collect();
                inside.sort_by(|a, b| a.1.total_cmp(&b.1));
                out.extend(inside.into_iter().map(|x| x.0));
            }
        }
    }
    let mut models = out.split_off(markers);
    models.retain(|id| seen.insert(*id));
    out.extend(models);
    (out, markers)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_markers(
    ctx: &egui::Context,
    u: &mut UiState,
    view_rect: Rect,
    cam: &Camera,
    gt: &GlobalTransform,
    ed: &editor::Editor,
    ents: &Ents,
    view: &ViewState,
    sel: &Selection,
    set: &Settings,
    lib: Option<&Lib>,
    game_light: bool,
) {
    u.overlay.hits.clear();
    u.overlay.badges.clear();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "ent_icons".into())).with_clip_rect(view_rect);
    let eye = gt.translation();
    let fov = match cam.clip_from_view().y_axis.y {
        f if f > 0.0 => f,
        _ => 1.0,
    };
    // points per unit at distance 1: the projection spans the camera's whole picture (the window), whatever part
    // of it the 3D view takes
    let focal = cam.logical_viewport_size().map_or(view_rect.height(), |s| s.y / u.zoom) * 0.5 * fov;
    let range = set.marker_range;
    struct M {
        id: u64,
        pos: egui::Pos2,
        dist: f32,
    }
    let mut ms: Vec<M> = Vec::new();
    for id in ents.markers.iter() {
        if view.hidden.contains(id) || view.culled.contains(id) {
            continue;
        }
        let Some(p) = ents.pick.get(id) else { continue };
        // a spawn's box stands on its origin: its icon goes in the middle of the box, not at the feet
        let o = p.world_from_local.transform_point3((p.local_min + p.local_max) * 0.5);
        let dist2 = o.distance_squared(eye);
        if dist2 > 9.0 * range * range {
            continue;
        }
        let dist = dist2.sqrt();
        let Ok(sp) = cam.world_to_viewport(gt, o) else { continue };
        let pos = egui::pos2(sp.x / u.zoom, sp.y / u.zoom);
        if !view_rect.expand(40.0).contains(pos) {
            continue;
        }
        // sprites show at their own size whatever the marker range
        if let Some(e) = ed.doc.get(*id) {
            let c = e.class();
            if (c.eq_ignore_ascii_case("env_sprite") || c.eq_ignore_ascii_case("env_glow")) && dist < range * 3.0 {
                if let Some(l) = lib {
                    draw_sprite(&painter, u, l, e, pos, dist, focal);
                }
            }
        }
        if !set.markers || dist > range {
            continue;
        }
        // the game's light is the view of how the map looks: a helper point behind a wall or a roof would
        // show through it as a grey disc there; one picked (from the list, by a frame) still shows, to see
        // where it is
        if game_light && u.occluded.contains(id) && !sel.ids.contains(id) {
            continue;
        }
        ms.push(M { id: *id, pos, dist });
    }
    // nearer markers first, so stacks are seeded from them and drawn last
    ms.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    let k = set.marker_size;
    let cell = STACK_PX * k;
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, m) in ms.iter().enumerate() {
        grid.entry(((m.pos.x / cell).floor() as i32, (m.pos.y / cell).floor() as i32)).or_default().push(i);
    }
    let mut taken = vec![false; ms.len()];
    let mut stacks: Vec<Vec<usize>> = Vec::new();
    for i in 0..ms.len() {
        if taken[i] {
            continue;
        }
        let gx = (ms[i].pos.x / cell).floor() as i32;
        let gy = (ms[i].pos.y / cell).floor() as i32;
        let mut st = vec![i];
        taken[i] = true;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = grid.get(&(gx + dx, gy + dy)) {
                    for &j in v {
                        if !taken[j] && ms[j].pos.distance(ms[i].pos) < cell {
                            taken[j] = true;
                            st.push(j);
                        }
                    }
                }
            }
        }
        stacks.push(st);
    }
    let selected_c = Color32::from_rgb(255, 200, 80);
    let hover: std::collections::HashSet<u64> = u.overlay.hover.iter().take(1).copied().collect();
    for st in stacks.iter().rev() {
        let size_of = |m: &M| ((26.0 - m.dist / range * 12.0).max(13.0)) * k;
        if st.len() > FAN_MAX {
            let c = ms[st[0]].pos;
            let ids: Vec<u64> = st.iter().map(|&i| ms[i].id).collect();
            let mut kinds: HashMap<Icon, usize> = HashMap::new();
            for id in &ids {
                if let Some(e) = ed.doc.get(*id) {
                    *kinds.entry(names::icon_of(e.class(), false)).or_default() += 1;
                }
            }
            let icon = kinds.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(Icon::EntGeneric);
            let r = 15.0 * k;
            let any_sel = ids.iter().any(|id| sel.ids.contains(id));
            painter.circle_filled(c, r, Color32::from_black_alpha(190));
            painter.circle_stroke(c, r, egui::Stroke::new(if any_sel { 2.0 } else { 1.0 }, if any_sel { selected_c } else { Color32::from_gray(120) }));
            icons::paint(&painter, Rect::from_center_size(c - vec2(0.0, 3.0 * k), vec2(r, r)), icon, browser::kind_tint(icon), &u.icons);
            let badge = c + vec2(r * 0.8, -r * 0.8);
            let txt = ids.len().to_string();
            let g = painter.layout_no_wrap(txt, egui::FontId::proportional(11.0 * k.max(0.8)), Color32::BLACK);
            let br = Rect::from_center_size(badge, g.size() + vec2(8.0, 2.0));
            painter.rect_filled(br, 8, ACCENT);
            painter.galley(br.min + vec2(4.0, 1.0), g, Color32::BLACK);
            u.overlay.badges.push((c, r + 2.0, ids));
            continue;
        }
        let n = st.len();
        let centre = st.iter().fold(egui::Vec2::ZERO, |a, &i| a + ms[i].pos.to_vec2()) / n as f32;
        for (slot, &i) in st.iter().enumerate() {
            let m = &ms[i];
            let size = size_of(m);
            let pos = if n == 1 {
                m.pos
            } else {
                let a = slot as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let rad = size * 0.72 * (n as f32 / 3.0).max(1.0);
                let q = centre.to_pos2() + vec2(a.cos(), a.sin()) * rad;
                painter.line_segment([m.pos, q], egui::Stroke::new(1.0, Color32::from_white_alpha(70)));
                q
            };
            if n > 1 {
                painter.circle_filled(m.pos, 2.0, Color32::from_white_alpha(140));
            }
            let Some(e) = ed.doc.get(m.id) else { continue };
            let icon = names::icon_of(e.class(), false);
            let faint = u.occluded.contains(&m.id);
            let base = browser::ent_tint(e);
            let col = if faint { base.gamma_multiply(0.35) } else { base };
            let selected = sel.ids.contains(&m.id);
            let hovered = hover.contains(&m.id);
            painter.circle_filled(pos, size * 0.62, Color32::from_black_alpha(if faint { 70 } else { 150 }));
            if selected {
                painter.circle_stroke(pos, size * 0.70, egui::Stroke::new(2.5, selected_c));
                painter.circle_stroke(pos, size * 0.86, egui::Stroke::new(1.0, selected_c.gamma_multiply(0.5)));
            } else if hovered {
                painter.circle_stroke(pos, size * 0.68, egui::Stroke::new(1.5, Color32::from_white_alpha(200)));
            }
            icons::paint(&painter, Rect::from_center_size(pos, vec2(size, size)).shrink(size * 0.14), icon, col, &u.icons);
            u.overlay.hits.push((m.id, pos, (size * 0.6).max(10.0)));
        }
    }
}

fn draw_sprite(p: &egui::Painter, u: &mut UiState, lib: &Lib, e: &crate::doc::Ent, pos: egui::Pos2, dist: f32, focal: f32) {
    let mat = e.get("model").unwrap_or("");
    if mat.is_empty() {
        return;
    }
    let Some((tex, size)) = card::sprite_texture(p.ctx(), &mut u.card.sprites, lib, mat) else { return };
    let scale = e.get("scale").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(1.0).max(0.001);
    // env_sprite draws its texture at `scale` world units per pixel
    let world = size[0].max(size[1]) as f32 * scale;
    let px = (world * focal / dist.max(1.0)).clamp(2.0, 420.0);
    let rc: Vec<f32> = e.get("rendercolor").unwrap_or("255 255 255").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let amt = e.get("renderamt").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(255.0).clamp(0.0, 255.0);
    let c = |k: usize| rc.get(k).copied().unwrap_or(255.0).clamp(0.0, 255.0) as u8;
    let tint = Color32::from_rgba_unmultiplied(c(0), c(1), c(2), (amt * 0.85) as u8);
    p.image(tex, Rect::from_center_size(pos, vec2(px, px)), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
}

/// Label next to the cursor naming what is under it.
pub fn hover_label(ctx: &egui::Context, u: &UiState, ed: &editor::Editor, cat: Option<&Catalog>, cursor: egui::Pos2) {
    let Some(&first) = u.overlay.hover.first() else { return };
    if u.overlay.pick.is_some() {
        return;
    }
    let n = u.overlay.hover.len();
    // after a click on stacked things, name the one chosen and how to reach the next
    let cyc = u.overlay.cycle.as_ref().filter(|c| c.at.distance(cursor) < CYCLE_PT);
    let (first, more) = match cyc {
        Some(c) => (c.ids[c.cur], 0),
        None => (first, n - 1),
    };
    let mut text = title(ed, cat, first);
    if let Some(c) = cyc {
        text = format!("{text}   ·   {}", crate::cmds::fill(&format!("{} из {} — {{mouse:left}}: следующее", c.cur + 1, c.ids.len())));
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "hover_label".into()));
    let g = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), TEXT);
    let extra = (more > 0).then(|| painter.layout_no_wrap(format!("+{more}"), egui::FontId::proportional(12.0), Color32::BLACK));
    let w = g.size().x + 34.0 + extra.as_ref().map(|x| x.size().x + 14.0).unwrap_or(0.0);
    let r = Rect::from_min_size(theme::beside_cursor(cursor, vec2(w, 24.0), vec2(16.0, 14.0)), vec2(w, 24.0));
    painter.rect(r, 6, Color32::from_rgba_unmultiplied(22, 23, 26, 235), egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    if let Some(e) = ed.doc.get(first) {
        let icon = names::icon_of(e.class(), e.get("model").is_some());
        icons::paint(&painter, Rect::from_center_size(r.left_center() + vec2(14.0, 0.0), vec2(14.0, 14.0)), icon, browser::ent_tint(e), &u.icons);
    }
    painter.galley(r.left_center() + vec2(26.0, -g.size().y / 2.0), g.clone(), TEXT);
    if let Some(x) = extra {
        let br = Rect::from_min_size(egui::pos2(r.left() + 30.0 + g.size().x, r.center().y - 8.0), x.size() + vec2(8.0, 2.0));
        painter.rect_filled(br, 8, ACCENT);
        painter.galley(br.min + vec2(4.0, 1.0), x, Color32::BLACK);
    }
}

/// The list of things under the last click; returns the one chosen in it.
pub fn pick_list(ctx: &egui::Context, u: &mut UiState, ed: &editor::Editor, cat: Option<&Catalog>) -> Option<u64> {
    // The list opens beside the thing just clicked, where the next press often lands to drag it: it takes
    // presses only once the pointer has rested on it, until then they go through to the view.
    let inside = ctx.input(|i| i.pointer.hover_pos()).zip(u.overlay.pick_rect).is_some_and(|(p, r)| r.contains(p));
    if !inside {
        u.overlay.pick_hover_since = None;
    } else if u.overlay.pick_hover_since.is_none() {
        u.overlay.pick_hover_since = Some(std::time::Instant::now());
    }
    let armed = u.overlay.pick_hover_since.is_some_and(|t| t.elapsed().as_secs_f32() > 0.25);
    if inside && !armed {
        ctx.request_repaint();
    }
    let pick = u.overlay.pick.as_ref()?;
    let mut chosen = None;
    let set = &u.icons;
    let view = theme::view_rect();
    let area = egui::Area::new(egui::Id::new("pick_list")).order(egui::Order::Foreground).interactable(armed).fixed_pos(pick.at + vec2(14.0, 10.0)).constrain_to(view).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(6).show(ui, |ui| {
            ui.set_max_width(360.0_f32.min(view.width() - 24.0).max(200.0));
            ui.label(theme::faint(format!("Здесь {} — выберите строку · ↑ ↓ или Tab · Enter — готово · Esc — закрыть", pick.ids.len())));
            // the list is kept inside the view by moving it up, so it may take the view's height less its header
            theme::fit_scroll(ui, "pick_list", ui.cursor().top() + view.height() - 60.0, |ui| {
            for (k, id) in pick.ids.iter().enumerate().take(24) {
                let on = k == pick.cur;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(240.0), 24.0), egui::Sense::click());
                theme::mark(ui.ctx(), format!("pick:{k}"), r);
                ui.painter().rect_filled(r, 4, if on { ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { Color32::TRANSPARENT });
                if let Some(e) = ed.doc.get(*id) {
                    let icon = names::icon_of(e.class(), e.get("model").is_some());
                    icons::paint(ui.painter(), Rect::from_center_size(r.left_center() + vec2(12.0, 0.0), vec2(14.0, 14.0)), icon, browser::ent_tint(e), set);
                }
                let t = title(ed, cat, *id);
                ui.painter().with_clip_rect(r).text(r.left_center() + vec2(26.0, 0.0), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(13.0), if on { TEXT } else { Color32::from_gray(205) });
                ui.painter().text(r.right_center() - vec2(6.0, 0.0), egui::Align2::RIGHT_CENTER, format!("№{id}"), egui::FontId::proportional(11.0), TEXT_DIM);
                if resp.clicked() {
                    chosen = Some(k);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            });
            if pick.ids.len() > 24 {
                ui.label(theme::faint(format!("и ещё {}", pick.ids.len() - 24)));
            }
        });
    });
    u.overlay.pick_rect = Some(area.response.rect);
    let k = chosen?;
    let p = u.overlay.pick.as_mut()?;
    p.cur = k;
    Some(p.ids[k])
}
