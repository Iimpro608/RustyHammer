//! «Править при свете / Как в игре» in the corner of the 3D view: a map with its own light opens dark,
//! as in the game; this switch lights it evenly for editing. The choice belongs to the person (settings),
//! never to the map.

use bevy::prelude::*;

use crate::editor::Editor;
use crate::env::EnvState;
use crate::lit::{Lit, Mode};
use crate::settings::Settings;

pub fn add(app: &mut App) {
    app.add_systems(bevy_egui::EguiPrimaryContextPass, switch);
}

/// Even light is on: the flat view without the map's night.
pub fn even_now(env: &EnvState, lit: &Lit) -> bool {
    lit.mode == Mode::Flat && lit.want.is_none_or(|m| m == Mode::Flat) && !env.night
}

fn switch(
    mut contexts: bevy_egui::EguiContexts,
    ed: Option<Res<Editor>>,
    loaded: Res<crate::Loaded>,
    mut env: ResMut<EnvState>,
    mut lit: ResMut<Lit>,
    mut settings: ResMut<Settings>,
    uis: Option<Res<crate::ui::UiState>>,
    mut icons: Local<Option<crate::icons::IconSet>>,
) -> Result {
    use crate::icons::Icon;
    use crate::ui::theme;
    use bevy_egui::egui;
    let Some(ed) = ed else { return Ok(()) };
    if loaded.at.is_none() || !crate::env::has_weather(&ed) {
        return Ok(());
    }
    let Some(view) = uis.as_ref().and_then(|u| u.view_rect) else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2());
    let set = icons.get_or_insert_with(|| crate::icons::load(&ctx));
    let even = even_now(&env, &lit);
    let mut pick = None;
    let mut read = false;
    egui::Area::new(egui::Id::new("daylight"))
        .order(egui::Order::Middle)
        // the bottom corner: the top of the view holds the notices about the map
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(view.right_bottom() + egui::vec2(-10.0, -10.0))
        .constrain_to(view)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                let items = [
                    (Icon::GroupLight, "Править при свете", "Карта освещена ровно, всё видно. Только в вашем редакторе: на саму карту и игру не влияет"),
                    (Icon::Night, "Как в игре", "Ночь, туман и небо самой карты — так её увидит игрок"),
                ];
                let r = ui.scope(|ui| theme::segmented(ui, set, &items, if even { 0 } else { 1 }));
                theme::mark(ui.ctx(), "daylight:switch", r.response.rect);
                pick = r.inner;
                if !settings.daylight_hint_seen && !even {
                    ui.add_space(4.0);
                    ui.set_max_width(r.response.rect.width().max(260.0));
                    ui.label("Карта открыта тёмной, как в игре. Строить удобнее при ровном свете — переключатель выше. Карта от этого не меняется.");
                    let b = ui.button("Понятно");
                    theme::mark(ui.ctx(), "daylight:hint_ok", b.rect);
                    read = b.clicked();
                }
            });
        });
    if let Some(k) = pick {
        let want_even = k == 0;
        if want_even != even {
            if want_even {
                lit.want = (lit.mode != Mode::Flat).then_some(Mode::Flat);
                env.night = false;
            } else {
                env.night = true;
                env.sky = true;
            }
        }
        settings.daylight = want_even;
        read = true;
    }
    if read && !settings.daylight_hint_seen {
        settings.daylight_hint_seen = true;
    }
    Ok(())
}
