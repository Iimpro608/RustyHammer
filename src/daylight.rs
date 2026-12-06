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

/// The view switch on the top bar: even light and the map's own light (the fast game view), the same as the
/// corner switch.
pub fn toggle(world: &mut World) {
    let even = even_now(world.resource::<EnvState>(), world.resource::<Lit>());
    if even {
        world.resource_mut::<Lit>().want = Some(Mode::Fast);
    } else {
        let mut lit = world.resource_mut::<Lit>();
        lit.want = (lit.mode != Mode::Flat).then_some(Mode::Flat);
        world.resource_mut::<EnvState>().night = false;
    }
    let mut s = world.resource_mut::<Settings>();
    s.daylight = !even;
    s.daylight_hint_seen = true;
    // a light chosen here answers the corner's offer too, also when the corner card is away for lack of room
    s.game_view_hint_seen = true;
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
    // no lamp either: the game draws the map fullbright
    let lamps = ed.doc.points().any(|(_, e)| e.class().eq_ignore_ascii_case("light") || e.class().eq_ignore_ascii_case("light_spot"));
    lamps && crate::world::fog_controller(&ed.doc).is_some_and(|(_, f)| {
        let c = nums(f.get("fogcolor"));
        c.len() >= 3 && (c[0] + c[1] + c[2]) / 3.0 < 100.0
    })
}

/// Areas over the bottom of the view the switch steps above when they reach under it: the «С чего начать»
/// tiles of an empty map, the lesson cards, and the keys panel of the other corner once a narrow view (a large
/// interface) brings the two together, and the open tool column in a view so narrow that it reaches the corner.
const BELOW: [(&str, bevy_egui::egui::Order); 6] = [("starter_tiles", bevy_egui::egui::Order::Middle), ("lesson_card", bevy_egui::egui::Order::Tooltip), ("lesson_end", bevy_egui::egui::Order::Foreground), ("lesson_offer", bevy_egui::egui::Order::Foreground), ("keys_now", bevy_egui::egui::Order::Middle), ("tool_group_row", bevy_egui::egui::Order::Middle)];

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
    if icons.as_ref().is_some_and(|s| s.stale(&ctx)) {
        *icons = None;
    }
    let set = icons.get_or_insert_with(|| crate::icons::load(&ctx));
    let even = even_now(&env, &lit);
    let game = lit.mode != Mode::Flat || lit.want.is_some_and(|m| m != Mode::Flat);
    // the flat view's night preview, the way a map with weather opens: the game light is offered once
    // a small view (a large interface) keeps only the switch: the offer and the hint wait for a bigger window
    // and while a lesson step is up they wait too: they would sit over what the step asks to press or reach
    let roomy = view.width() >= 480.0 && view.height() >= 500.0 && !crate::lessons::pointing(&ctx);
    let offer = !settings.game_view_hint_seen && !even && !game && roomy;
    let hint = !settings.daylight_hint_seen && game && dark(&ed) && roomy;
    let mut pick = None;
    let mut read = false;
    let mut show_game = false;
    let mut offer_read = false;
    // the bottom corner: the top of the view holds the notices about the map
    let id = egui::Id::new("daylight");
    let mut bottom = view.bottom() - 10.0;
    let mine = ctx.memory(|m| m.area_rect(id));
    // the first frame it shows it has no size yet: the width it takes with the offer under it
    let me_w = mine.map_or(280.0, |r| r.width());
    let mut others = Vec::new();
    let mut tiles = false;
    for (other, order) in BELOW {
        let oid = egui::Id::new(other);
        let (shown, r) = ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(order, oid)), m.area_rect(oid)));
        if let (true, Some(r)) = (shown, r) {
            tiles |= other == "starter_tiles";
            // the keys fold to their title line when this card needs the room: counted as folded, or the two would
            // take turns, each judging by the other's last frame
            others.push(if other == "keys_now" { egui::Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 26.0), r.max) } else { r });
            if r.max.x > view.right() - 10.0 - me_w {
                bottom = bottom.min(r.top() - 8.0);
            }
        }
    }
    // «С чего начать» comes first for a newcomer: the offer and the hint wait until the tiles are put away
    let (offer, hint) = (offer && !tiles, hint && !tiles);
    // stacked over a lesson card and the keys it climbs into the middle of a small view, onto the thing the
    // step is about: during a lesson it waits at the top right
    let (pivot, at) = if crate::lessons::pointing(&ctx) && bottom < view.bottom() - 10.0 {
        (egui::Align2::RIGHT_TOP, egui::pos2(view.right() - 10.0, view.top() + 10.0))
    } else {
        (egui::Align2::RIGHT_BOTTOM, egui::pos2(view.right() - 10.0, bottom))
    };
    // no room left above what stands at the bottom, or stacked so high it would cover the middle of the view, where
    // the work is aimed and clicked: the top right corner, and when that is taken too the corner switch stays away
    // for now (the same switch is on the top bar), never over a panel where a click would miss
    let over_middle = |h: f32| egui::Rect::from_min_max(egui::pos2(view.right() - 10.0 - me_w, bottom - h), egui::pos2(view.right() - 10.0, bottom)).contains(view.center());
    let (pivot, at) = match mine.map(|r| r.height()) {
        Some(h) if pivot == egui::Align2::RIGHT_BOTTOM && (bottom - h < view.top() + 10.0 || over_middle(h)) => (egui::Align2::RIGHT_TOP, egui::pos2(view.right() - 10.0, view.top() + 10.0)),
        _ => (pivot, at),
    };
    if pivot == egui::Align2::RIGHT_TOP {
        let h = mine.map_or(40.0, |r| r.height());
        let spot = egui::Rect::from_min_size(egui::pos2(view.right() - 10.0 - me_w, view.top() + 10.0), egui::vec2(me_w, h));
        if others.iter().any(|r| r.intersects(spot)) {
            return Ok(());
        }
    }
    let card = egui::Area::new(id)
        .order(egui::Order::Middle)
        .pivot(pivot)
        .fixed_pos(at)
        .constrain_to(view)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                let items = [
                    (Icon::Daylight, "Править при свете", "Карта освещена ровно, всё видно. Только в вашем редакторе: на саму карту и игру не влияет"),
                    (Icon::Night, "Как в игре", "Свет самой карты — луна, фонари, туман и небо: так её увидит игрок"),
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
                if offer {
                    ui.add_space(4.0);
                    ui.set_max_width(r.response.rect.width().max(260.0));
                    ui.label("У карты своя погода — показать как в игре? С фонарями и тенями, но на большой карте медленнее.");
                    ui.horizontal(|ui| {
                        let yes = ui.button("Показать");
                        theme::mark(ui.ctx(), "daylight:offer_yes", yes.rect);
                        let no = ui.button("Не надо");
                        theme::mark(ui.ctx(), "daylight:offer_no", no.rect);
                        show_game = yes.clicked();
                        offer_read = show_game || no.clicked();
                    });
                }
            });
        });
    theme::mark(&ctx, "daylight:card", card.response.rect);
    if let Some(k) = pick {
        let want_even = k == 0;
        if want_even && !even {
            lit.want = (lit.mode != Mode::Flat).then_some(Mode::Flat);
            env.night = false;
        } else if !want_even && !game {
            // the game's light with its lamps; the flat night preview has only the moon
            show_game = true;
        }
        settings.daylight = want_even;
        read = true;
    }
    if show_game {
        lit.want = Some(Mode::Fast);
        offer_read = true;
    }
    if read && !settings.daylight_hint_seen {
        settings.daylight_hint_seen = true;
    }
    if offer_read && !settings.game_view_hint_seen {
        settings.game_view_hint_seen = true;
    }
    Ok(())
}
