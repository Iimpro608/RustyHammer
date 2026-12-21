//! The flat views docked into the work area beside the 3D view: «3D и вид сверху» puts the view from above in a
//! column on the right, «Четыре вида» adds the front view under the 3D one and the side view under the top one.
//! The borders between them are dragged. The 3D camera's lens is moved onto what is left for the 3D view, so its
//! middle and its picking are where the view is.

use bevy::camera::SubCameraView;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;

use super::geom::{self, Axis, Layout};
use super::{Scene, view_ui};
use crate::ui::extra::Cx;
use crate::ui::{UiState, theme};

pub fn add(app: &mut App) {
    app.add_systems(PostUpdate, sync_lens.before(bevy::camera::CameraUpdateSystems));
    app.add_systems(Update, judge_tilt);
}

/// Whether the front and side views may tip the selection over, judged as the 3D rings judge it.
fn judge_tilt(world: &mut World) {
    let some = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
    let docked = world.get_resource::<UiState>().is_some_and(|u| Axis::ALL[1..].iter().any(|a| u.extra.ortho.get(*a).shown));
    let ok = some && docked && crate::ui::handles::tilts(world);
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        if u.extra.ortho.tilt != ok {
            u.extra.ortho.tilt = ok;
        }
    }
}

/// The 3D cameras' lens is moved onto the 3D view: its middle and its height are the view's, not the window's.
/// Mirrors `sync_lens`, for whatever works out what the camera shows from the window's size.
pub fn lens_on(world: &World) -> bool {
    let docked = world.get_resource::<crate::settings::Settings>().is_some_and(|s| Layout::parse(&s.view_layout) != Layout::Only3d);
    let start = world.get_resource::<crate::app::Session>().is_some_and(|s| s.start);
    docked && !start && world.get_resource::<UiState>().is_some_and(|u| u.view_rect.is_some())
}

/// Under this size of the work area, points, the flat views stay out: neither they nor the 3D view would be usable.
const CRAMPED: [f32; 2] = [360.0, 240.0];

/// Width of the strip a border is grabbed by, points.
const BORDER: f32 = 6.0;

/// Shows the docked views of the chosen layout in `root` before the 3D view takes the rest. Called every frame
/// with a map open, docked or not.
pub fn docked(root: &mut egui::Ui, u: &mut UiState, cx: &mut Cx, sc: Scene, mut zones: Option<&mut crate::zones::Top>) {
    u.extra.ortho.begin(sc.bk, cx.ed.doc.epoch);
    let l = Layout::parse(&cx.settings.view_layout);
    let area = root.available_rect_before_wrap();
    // a folded or very narrow window: the 3D view keeps it all
    if l == Layout::Only3d || area.width() < CRAMPED[0] || area.height() < CRAMPED[1] {
        return;
    }
    let (w, h) = u.extra.ortho.dock_live.unwrap_or((cx.settings.view2d_w, cx.settings.view2d_h));
    let (w, h) = geom::dock_sizes(Vec2::new(area.width(), area.height()), w, h);
    let margin = 3;
    let frame = egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(margin));
    let col = egui::Panel::right("view2d_col").exact_size(w).resizable(false).frame(frame).show(root, |ui| {
        if l == Layout::Four {
            let side_frame = egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 0, right: 0, top: margin, bottom: 0 });
            egui::Panel::bottom("view2d_side").exact_size(h - margin as f32).resizable(false).frame(side_frame).show(ui, |ui| view_ui(ui, u, cx, Axis::Side, sc, None));
        }
        view_ui(ui, u, cx, Axis::Top, sc, zones.as_deref_mut());
    });
    theme::mark(root.ctx(), "view2d:col", col.response.rect);
    if l == Layout::Four {
        let low = egui::Panel::bottom("view2d_front").exact_size(h).resizable(false).frame(frame).show(root, |ui| view_ui(ui, u, cx, Axis::Front, sc, None));
        theme::mark(root.ctx(), "view2d:low", low.response.rect);
    }
    // the borders: between the 3D view and the column, and above the lower row
    let x = col.response.rect.left();
    let mut live = (w, h);
    let mut done = false;
    // the grab strips lie on the flat views' side: a press there is never also a press in the 3D view
    let v_rect = egui::Rect::from_min_max(egui::pos2(x, area.top()), egui::pos2(x + BORDER, area.bottom()));
    let vr = root.interact(v_rect, egui::Id::new("view2d_split_v"), egui::Sense::drag());
    theme::mark(root.ctx(), "view2d:split_v", v_rect);
    if vr.hovered() || vr.dragged() {
        root.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        root.painter().line_segment([egui::pos2(x, area.top()), egui::pos2(x, area.bottom())], egui::Stroke::new(2.0, theme::ACCENT));
    }
    if vr.dragged() {
        live.0 -= vr.drag_delta().x;
    }
    done |= vr.drag_stopped();
    if l == Layout::Four {
        let y = area.bottom() - h;
        let h_rect = egui::Rect::from_min_max(egui::pos2(area.left(), y), egui::pos2(x, y + BORDER));
        let hr = root.interact(h_rect, egui::Id::new("view2d_split_h"), egui::Sense::drag());
        theme::mark(root.ctx(), "view2d:split_h", h_rect);
        if hr.hovered() || hr.dragged() {
            root.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            root.painter().line_segment([egui::pos2(area.left(), y), egui::pos2(x, y)], egui::Stroke::new(2.0, theme::ACCENT));
        }
        if hr.dragged() {
            live.1 -= hr.drag_delta().y;
        }
        done |= hr.drag_stopped();
    }
    if live != (w, h) || u.extra.ortho.dock_live.is_some() {
        u.extra.ortho.dock_live = Some(geom::dock_sizes(Vec2::new(area.width(), area.height()), live.0, live.1));
    }
    // the settings are written once the border is let go, not every frame of the drag
    if done {
        if let Some((w, h)) = u.extra.ortho.dock_live.take() {
            cx.settings.view2d_w = w;
            cx.settings.view2d_h = h;
        }
    }
}

/// Moves the lens of the 3D cameras onto the 3D view's cell while flat views are docked.
fn sync_lens(
    u: Option<Res<UiState>>,
    set: Res<crate::settings::Settings>,
    session: Option<Res<crate::app::Session>>,
    win: Query<&Window, With<PrimaryWindow>>,
    mut cams: Query<&mut Camera, Or<(With<crate::MainCam>, With<crate::outline::MaskCam>, With<crate::sky3d::SkyCam>)>>,
) {
    let want = (|| {
        if Layout::parse(&set.view_layout) == Layout::Only3d || session.as_ref().is_some_and(|s| s.start) {
            return None;
        }
        let r = u.as_ref()?.view_rect?;
        let w = win.single().ok()?;
        let (full_size, offset, size) = geom::lens(Vec2::new(w.width(), w.height()), r)?;
        Some(SubCameraView { full_size, offset, size })
    })();
    for mut c in &mut cams {
        if c.sub_camera_view != want {
            c.sub_camera_view = want;
        }
    }
}
