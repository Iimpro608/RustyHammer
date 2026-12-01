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

/// The view switch on the top bar: even light and the map's own light, the same as the corner switch. A map
/// without weather of its own has nothing to show as its night: its game look is the lamps and the sky.
pub fn toggle(world: &mut World) {
    let even = even_now(world.resource::<EnvState>(), world.resource::<Lit>());
    let weather = world.get_resource::<Editor>().is_some_and(|e| crate::env::has_weather(e));
    if even {
        if weather {
            let mut env = world.resource_mut::<EnvState>();
            env.night = true;
            env.sky = true;
        } else {
            world.resource_mut::<Lit>().want = Some(Mode::Fast);
        }
    } else {
        let mut lit = world.resource_mut::<Lit>();
        lit.want = (lit.mode != Mode::Flat).then_some(Mode::Flat);
        world.resource_mut::<EnvState>().night = false;
    }
    let mut s = world.resource_mut::<Settings>();
    s.daylight = !even;
    s.daylight_hint_seen = true;
}

/// The map's own light leaves the scene dark: the sun or moon of light_environment is weak (night, dusk,
/// a storm), or without it the fog is dark. The weather tiles score 397 for day and 211 for fog, 149 and
/// below for night, dusk and storm.
fn dark(ed: &Editor) -> bool {
    let nums = |v: Option<&str>| v.unwrap_or_default().split_whitespace().filter_map(|x| x.parse::<f32>().ok()).collect::<Vec<_>>();
    let find = |cls: &str| ed.doc.points().find(|(_, e)| e.class().eq_ignore_ascii_case(cls)).map(|(_, e)| e.clone());
    if let Some(le) = find("light_environment") {
        let l = nums(le.get("_light"));
        let score = l.iter().take(3).sum::<f32>() / 3.0 * l.get(3).copied().unwrap_or(200.0) / 255.0;
        return score < 170.0;
    }
    find("env_fog_controller").is_some_and(|f| {
        let c = nums(f.get("fogcolor"));
        c.len() >= 3 && (c[0] + c[1] + c[2]) / 3.0 < 100.0
    })
}

/// Areas over the bottom of the view the switch steps above when they reach under it: the «С чего начать»
/// tiles of an empty map and the lesson card.
const BELOW: [(&str, bevy_egui::egui::Order); 2] = [("starter_tiles", bevy_egui::egui::Order::Middle), ("lesson_card", bevy_egui::egui::Order::Foreground)];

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
    let hint = !settings.daylight_hint_seen && !even && dark(&ed);
    let mut pick = None;
    let mut read = false;
    // the bottom corner: the top of the view holds the notices about the map
    let id = egui::Id::new("daylight");
    let mut bottom = view.bottom() - 10.0;
    let mine = ctx.memory(|m| m.area_rect(id));
    for (other, order) in BELOW {
        let oid = egui::Id::new(other);
        let (shown, r) = ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(order, oid)), m.area_rect(oid)));
        if let (true, Some(r), Some(me)) = (shown, r, mine) {
            if r.max.x > view.right() - 10.0 - me.width() {
                bottom = bottom.min(r.top() - 8.0);
            }
        }
    }
    egui::Area::new(id)
        .order(egui::Order::Middle)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(egui::pos2(view.right() - 10.0, bottom))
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
                if hint {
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
