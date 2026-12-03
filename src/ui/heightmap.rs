//! The «Рельеф из карты высот» window: the picture, a turning 3D look at the ground it makes, how high the
//! mountains go and how smooth, then «Создать»; «Авто-краска» comes next, and the ground can go back out as
//! a picture.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use egui::{Color32, Sense, Stroke, pos2, vec2};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
use super::{Tool, UiState};
use crate::actions::{Action, Actions};
use crate::heightmap::{DISP_LIMIT, HEIGHTS, HeightmapReq, HeightmapState, Heights, SMOOTH};

/// Vertices across the preview.
const P: usize = 56;

#[derive(Default)]
pub struct Preview {
    key: Option<(String, u64, usize, u64, u64)>,
    /// P×P heights above the ground in map units, row 0 south.
    z: Vec<f64>,
    /// Width and depth of the ground in map units.
    size: (f64, f64),
}

impl Preview {
    fn update(&mut self, h: &Heights, path: &str, height: f64, smooth: usize, size: (f64, f64)) {
        let key = (path.to_string(), height.to_bits(), smooth, size.0.to_bits(), size.1.to_bits());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let mut z: Vec<f64> = (0..P * P).map(|k| h.at((k % P) as f64 / (P - 1) as f64, 1.0 - (k / P) as f64 / (P - 1) as f64)).collect();
        // the window's grid is coarser than the ground's, so fewer passes blur as much
        for _ in 0..smooth.div_ceil(2) {
            let src = z.clone();
            for j in 0..P {
                for i in 0..P {
                    let (mut s, mut c) = (0.0, 0.0);
                    for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (0, 0)] {
                        let (x, y) = (i as i64 + di, j as i64 + dj);
                        if x >= 0 && y >= 0 && (x as usize) < P && (y as usize) < P {
                            s += src[y as usize * P + x as usize];
                            c += 1.0;
                        }
                    }
                    z[j * P + i] = s / c;
                }
            }
        }
        self.z = z.into_iter().map(|v| v * height).collect();
        self.size = size;
        self.key = Some(key);
    }

    fn paint(&self, p: &egui::Painter, rect: egui::Rect, yaw: f32, height: f64) {
        p.rect_filled(rect, 6.0, Color32::from_rgb(17, 18, 20));
        if self.z.is_empty() {
            return;
        }
        let span = self.size.0.max(self.size.1);
        let (c, s) = (yaw.cos() as f64, yaw.sin() as f64);
        let tilt: f64 = 0.62;
        let scale = rect.width() as f64 * 0.62 / span;
        let centre = rect.center() + vec2(0.0, rect.height() * 0.08);
        let at = |i: usize, j: usize| -> (egui::Pos2, f64) {
            let x = (i as f64 / (P - 1) as f64 - 0.5) * self.size.0;
            let y = (j as f64 / (P - 1) as f64 - 0.5) * self.size.1;
            let z = self.z[j * P + i];
            let (xr, yr) = (x * c - y * s, x * s + y * c);
            // the eye looks from the south, a little above
            let sx = xr;
            let sy = yr * tilt.sin() - z * tilt.cos();
            // nearer to the eye: further south on screen and higher up
            (pos2(centre.x + (sx * scale) as f32, centre.y + (sy * scale) as f32), yr * tilt.cos() + z * tilt.sin())
        };
        let cell = self.size.0 / (P - 1) as f64;
        let light = {
            let l = [-0.45f64, -0.35, 0.82];
            let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
            [l[0] / n, l[1] / n, l[2] / n]
        };
        let colour = |i: usize, j: usize| -> Color32 {
            let z = |i: usize, j: usize| self.z[j.min(P - 1) * P + i.min(P - 1)];
            let dx = (z(i + 1, j) - z(i.saturating_sub(1), j)) / (2.0 * cell);
            let dy = (z(i, j + 1) - z(i, j.saturating_sub(1))) / (2.0 * cell);
            let n = (dx * dx + dy * dy + 1.0).sqrt();
            let lit = 0.35 + 0.65 * ((-dx * light[0] - dy * light[1] + light[2]) / n).max(0.0);
            let steep = (dx * dx + dy * dy).sqrt();
            let t = if height > 0.0 { z(i, j) / height } else { 0.0 };
            // dark earth low, grass on the gentle middle, bare rock high or steep
            let earth = [72.0, 60.0, 44.0];
            let grass = [86.0, 100.0, 58.0];
            let rock = [128.0, 124.0, 116.0];
            let mix = |a: [f64; 3], b: [f64; 3], k: f64| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
            let base = mix(mix(earth, grass, (t * 3.0).clamp(0.0, 1.0)), rock, ((t - 0.55) * 2.5).clamp(0.0, 1.0).max((steep - 0.6).clamp(0.0, 1.0)));
            Color32::from_rgb((base[0] * lit) as u8, (base[1] * lit) as u8, (base[2] * lit) as u8)
        };
        let pts: Vec<(egui::Pos2, f64)> = (0..P * P).map(|k| at(k % P, k / P)).collect();
        let cols: Vec<Color32> = (0..P * P).map(|k| colour(k % P, k / P)).collect();
        let mut quads: Vec<(f64, usize)> = (0..(P - 1) * (P - 1)).map(|q| {
            let (i, j) = (q % (P - 1), q / (P - 1));
            let k = j * P + i;
            ((pts[k].1 + pts[k + 1].1 + pts[k + P].1 + pts[k + P + 1].1) / 4.0, k)
        }).collect();
        quads.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut mesh = egui::Mesh::default();
        for (_, k) in quads {
            let base = mesh.vertices.len() as u32;
            for v in [k, k + 1, k + P + 1, k + P] {
                mesh.colored_vertex(pts[v].0, cols[v]);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        p.add(egui::Shape::mesh(mesh));
    }
}

fn choice(ui: &mut egui::Ui, w: f32, h: f32, on: bool, label: &str, mark: String) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    theme::mark(ui.ctx(), mark, rect);
    let p = ui.painter();
    let fill = if on { ACCENT_BG } else if r.hovered() { SURFACE_HI } else { SURFACE };
    p.rect(rect, 7, fill, if on { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, theme::LINE) }, egui::StrokeKind::Inside);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(15.0), if on { ACCENT } else { TEXT });
    r.clicked()
}

fn req(op: &str) -> HeightmapReq {
    HeightmapReq { op: op.into(), ..Default::default() }
}

fn grouped(n: f64) -> String {
    let s = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    if n < 0.0 { format!("−{out}") } else { out }
}

#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut st: ResMut<HeightmapState>,
    ed: Option<Res<crate::editor::Editor>>,
    s: Res<crate::app::Session>,
    mut actions: ResMut<Actions>,
    mut u: ResMut<UiState>,
    mut prev: Local<Preview>,
    mut height_drag: Local<Option<f64>>,
) -> Result {
    if !st.open {
        return Ok(());
    }
    let Some(ed) = ed else { return Ok(()) };
    if s.start {
        st.open = false;
        return Ok(());
    }
    st.refresh(&ed);
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = true;
    let st = &mut *st;
    let win = egui::Window::new("Рельеф из карты высот")
        .id(egui::Id::new("heightmap_window"))
        .constrain_to(theme::work_rect())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(theme::work_rect().left_top() + vec2(24.0, 24.0));
    theme::fit_window(&ctx, win, egui::Id::new("heightmap_window"))
        .show(&ctx, |ui| {
            let work_h = theme::work_rect().height();
            let tight = work_h < 720.0;
            let w = 420.0f32;
            ui.set_width(w);
            theme::mark(ui.ctx(), "hm:window", ui.max_rect());
            let a = match &st.area {
                Some(Ok(a)) => a.clone(),
                Some(Err(e)) => {
                    ui.label(egui::RichText::new(e).size(14.0).color(TEXT_DIM));
                    return;
                }
                None => return,
            };
            let size = (a.hi[0] - a.lo[0], a.hi[1] - a.lo[1]);
            if !tight {
                ui.label(egui::RichText::new(format!("Серая картинка ляжет на всю землю карты, {} × {}: светлое — горы, тёмное — низины.", grouped(size.0), grouped(size.1))).size(13.0).color(TEXT_DIM));
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Выбрать картинку…").size(15.0)).min_size(vec2(170.0, 34.0)));
                theme::mark(ui.ctx(), "hm:pick", b.rect);
                if b.clicked() {
                    actions.push(Action::Heightmap(HeightmapReq { op: "pick".into(), what: Some("image".into()), ..Default::default() }));
                }
                match &st.img {
                    Some((p, h)) => {
                        let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(egui::RichText::new(name).size(14.0).color(TEXT)).truncate());
                            ui.label(egui::RichText::new(format!("{} × {}, {} бит", h.w, h.h, h.bits)).size(12.0).color(TEXT_FAINT));
                        });
                    }
                    None => {
                        ui.label(egui::RichText::new("PNG в оттенках серого или RAW 16 бит").size(12.5).color(TEXT_FAINT));
                    }
                }
            });
            ui.add_space(6.0);

            // the ground it makes, turned by dragging
            // what is left of the screen after the controls and a two-line note
            let ph = (work_h - 450.0).clamp(96.0, 230.0);
            let (rect, r) = ui.allocate_exact_size(vec2(w, ph), Sense::drag());
            theme::mark(ui.ctx(), "hm:preview", rect);
            if r.dragged() {
                st.yaw += r.drag_delta().x * 0.01;
            }
            let p = ui.painter_at(rect);
            if let Some((path, h)) = &st.img {
                prev.update(h, &path.to_string_lossy(), st.height, SMOOTH[st.smooth].2, size);
                prev.paint(&p, rect, st.yaw, st.height);
                p.text(rect.right_bottom() + vec2(-8.0, -6.0), egui::Align2::RIGHT_BOTTOM, "тяните — повернуть", egui::FontId::proportional(11.5), TEXT_FAINT);
            } else {
                p.rect_filled(rect, 6.0, Color32::from_rgb(17, 18, 20));
                p.text(rect.center(), egui::Align2::CENTER_CENTER, "Здесь будет земля из картинки", egui::FontId::proportional(14.0), TEXT_FAINT);
            }

            ui.add_space(6.0);
            ui.label(egui::RichText::new("Высота гор").size(14.0).color(TEXT_DIM));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (code, label, v) in HEIGHTS {
                    let on = (st.height - v.min(a.max_height)).abs() < 0.5;
                    if choice(ui, (w - 16.0) / 3.0, if tight { 30.0 } else { 36.0 }, on, label, format!("hm:height:{code}")) {
                        actions.push(Action::Heightmap(HeightmapReq { op: "set".into(), preset: Some(code.into()), ..Default::default() }));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = w - 120.0;
                let mut v = height_drag.unwrap_or(st.height);
                let r = ui.add(egui::Slider::new(&mut v, 64.0..=a.max_height.max(64.0)).show_value(false));
                theme::mark(ui.ctx(), "hm:height", r.rect);
                ui.label(egui::RichText::new(format!("{} ед.", grouped(v))).size(13.0).color(TEXT));
                if r.changed() {
                    *height_drag = Some(v);
                    st.height = v;
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    *height_drag = None;
                    actions.push(Action::Heightmap(HeightmapReq { op: "set".into(), height: Some((v / 16.0).round() * 16.0), ..Default::default() }));
                }
            });

            ui.add_space(4.0);
            ui.label(egui::RichText::new("Сгладить").size(14.0).color(TEXT_DIM));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (k, (code, label, _)) in SMOOTH.iter().enumerate() {
                    if choice(ui, (w - 16.0) / 3.0, if tight { 30.0 } else { 36.0 }, st.smooth == k, label, format!("hm:smooth:{code}")) {
                        actions.push(Action::Heightmap(HeightmapReq { op: "set".into(), smooth: Some((*code).into()), ..Default::default() }));
                    }
                }
            });

            ui.add_space(8.0);
            let plan = st.plan();
            let count = plan.map(|p| p.total).unwrap_or(a.tiles.len() + a.others);
            let fits = count <= DISP_LIMIT;
            let r = ui.label(
                egui::RichText::new(if fits { format!("Участков рельефа {} из {}", grouped(count as f64), grouped(DISP_LIMIT as f64)) } else { format!("Участков рельефа {} из {} — столько движок не соберёт", grouped(count as f64), grouped(DISP_LIMIT as f64)) })
                    .size(13.5)
                    .color(if fits { TEXT } else { theme::ERROR }),
            );
            theme::mark(ui.ctx(), "hm:count", r.rect);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can = st.img.is_some() && fits;
                let b = ui.add_enabled(can, egui::Button::new(egui::RichText::new("Создать").size(17.0).color(Color32::from_rgb(30, 24, 16))).fill(ACCENT).min_size(vec2(150.0, 40.0)));
                theme::mark(ui.ctx(), "hm:create", b.rect);
                if b.clicked() {
                    actions.push(Action::Heightmap(req("create")));
                }
                if st.made {
                    let b = ui.add(egui::Button::new(egui::RichText::new("Авто-краска →").size(16.0).color(ACCENT)).stroke(Stroke::new(1.5, ACCENT)).min_size(vec2(170.0, 40.0)))
                        .on_hover_text("Камень на склонах, трава на ровном, грязь у воды");
                    theme::mark(ui.ctx(), "hm:autopaint", b.rect);
                    if b.clicked() {
                        u.tool = Tool::Terrain;
                        u.terrain.brush = crate::sculpt::Brush::Auto;
                        st.open = false;
                    }
                }
            });
            ui.add_space(4.0);
            let b = ui.add(egui::Button::new(egui::RichText::new("Сохранить высоты в картинку…").size(13.5)).frame(false));
            theme::mark(ui.ctx(), "hm:export", b.rect);
            if b.clicked() {
                actions.push(Action::Heightmap(HeightmapReq { op: "pick".into(), what: Some("export".into()), ..Default::default() }));
            }
            if let Some((n, bad)) = &st.note {
                ui.add_space(4.0);
                let r = ui.add(egui::Label::new(egui::RichText::new(n).size(13.0).color(if *bad { theme::ERROR } else { theme::WARN })).wrap());
                theme::mark(ui.ctx(), "hm:note", r.rect);
            }
        });
    if !open {
        st.open = false;
    }
    Ok(())
}
