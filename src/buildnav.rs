//! «Собрать навигацию» of «Собрать карту»: after a good build NavGen makes the map's .nav — the same run as the
//! button in «Оптимизация» (`opt::nav`), so the .nav lies beside the map and goes into the game with it. The build
//! window shows it as its last step; NavGen failing leaves the built map as it is.

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::buildjob::BuildUi;
use crate::opt::nav::{Done, InGame};
use crate::settings::Settings;
use crate::ui::theme;

pub const AREA: &str = "Для «Области» навигация не собирается: ботам нужна вся карта, а область — только кусок для быстрого взгляда.";
const ABOUT: &str = "Чтобы боты и NPC ходили по карте. После карты программа NavGen соберёт файл навигации (.nav) — обычно от 10 секунд до минуты; он ляжет рядом с картой и в игру вместе с ней.";

/// The navigation of one build.
#[derive(Clone, Debug, Default)]
pub enum Step {
    #[default]
    Off,
    /// Starts once the map is built.
    Waiting,
    /// NavGen's run of this build, by its number.
    Running(u64),
    Finished(Result<Done, String>),
    /// Not made, and why.
    Skipped(String),
}

impl Step {
    pub fn asked(on: bool, mode: &str) -> Step {
        match (on, mode) {
            (false, _) => Step::Off,
            (true, "area") => Step::Skipped(AREA.into()),
            _ => Step::Waiting,
        }
    }

    pub fn off(&self) -> bool {
        matches!(self, Step::Off)
    }

    /// The step itself says what went into the game: the build's line about the .nav it found would be about the old one.
    pub fn tells_game(&self) -> bool {
        matches!(self, Step::Waiting | Step::Running(_) | Step::Finished(Ok(_)))
    }

    /// The build's work is not over yet: the game is opened only after it.
    pub fn pending(&self) -> bool {
        matches!(self, Step::Waiting | Step::Running(_))
    }
}

/// Why NavGen cannot be run here, in words; None when it can.
pub fn missing(st: &Settings) -> Option<String> {
    let exe = crate::opt::nav::exe_of(st);
    if exe.is_file() {
        None
    } else if exe.as_os_str().is_empty() {
        Some("Нужна программа NavGen, а её на этом компьютере нет. Укажите, где лежит NavGen.exe: «Настройки» → «Игра и папки» → «Программа NavGen».".into())
    } else {
        Some(format!("Программы NavGen нет там, где указано: {}. Исправьте путь: «Настройки» → «Игра и папки» → «Программа NavGen».", exe.display()))
    }
}

/// A new build is not started while navigation runs or is still to come: NavGen reads the built map, and a new
/// build would replace that file and this job's launch of the game.
pub fn busy(world: &World) -> Option<&'static str> {
    let pending = world.get_resource::<BuildUi>().and_then(|b| b.job.as_ref()).is_some_and(|j| j.nav.pending());
    (pending || crate::opt::nav::with(|n| n.running.is_some())).then_some("Сейчас собирается навигация — дождитесь её или остановите, потом соберите карту.")
}

pub fn add(app: &mut App) {
    app.add_systems(Update, (remember, chain));
}

/// The choice is kept between runs; whether NavGen is there is looked at when the dialog opens and when the
/// settings change, not every frame.
fn remember(mut b: ResMut<BuildUi>, st: Option<ResMut<Settings>>, mut seen: Local<Option<bool>>, mut was_open: Local<bool>) {
    let Some(mut st) = st else { return };
    if *seen != Some(st.build_nav) {
        // first frame, or the settings were changed elsewhere (reset to defaults): they win
        b.nav = st.build_nav;
        *seen = Some(st.build_nav);
    } else if b.nav != st.build_nav {
        st.build_nav = b.nav;
        *seen = Some(b.nav);
        if let Err(e) = st.save() {
            crate::wlog!("настройки не записаны: {e}");
        }
    }
    if b.dialog && (!*was_open || st.is_changed()) {
        let off = missing(&st);
        if b.nav_off != off {
            b.nav_off = off;
        }
    }
    *was_open = b.dialog;
}

/// Starts NavGen when the build it waits for ends well, and takes its result when it is done.
fn chain(world: &mut World) {
    let Some((step, state)) = world.get_resource::<BuildUi>().and_then(|b| b.job.as_ref()).filter(|j| j.nav.pending()).map(|j| (j.nav.clone(), j.state.clone())) else { return };
    let next = if let Step::Running(id) = step {
        // the result of this run, not of whatever ran last: the shared one is cleared on a map switch
        let Some(r) = crate::opt::nav::with(|n| n.ended.as_ref().filter(|(e, _)| *e == id).map(|(_, r)| r.clone())) else { return };
        Step::Finished(r)
    } else {
        let st = state.lock().unwrap();
        let Some(code) = st.exit else { return };
        let (good, cancelled) = (code == 0 && st.error.is_none() && !st.cancelled, st.cancelled);
        // the map this build made and where it put it: the open map may be another one by now
        let out = st.finished.as_ref().and_then(|f| f.get("out")?.as_str().map(std::path::PathBuf::from));
        let target = st.finished.as_ref().and_then(|f| f.get("installed")?.as_str().map(std::path::PathBuf::from));
        drop(st);
        match out {
            _ if cancelled => Step::Skipped("Сборка отменена — навигация не собиралась.".into()),
            Some(out) if good => match missing(world.resource::<Settings>()) {
                Some(why) => Step::Skipped(why),
                None => match crate::opt::nav::start_for(world, out, target) {
                    Ok(id) => Step::Running(id),
                    Err(e) => Step::Finished(Err(e)),
                },
            },
            _ => Step::Skipped("Карта не собралась — навигация не собиралась.".into()),
        }
    };
    if let Some(job) = world.resource_mut::<BuildUi>().job.as_mut() {
        job.nav = next;
    }
}

/// The one row of «Собрать карту».
pub fn row(ui: &mut egui::Ui, b: &mut BuildUi, icons: Option<&crate::icons::IconSet>) {
    let why = if b.mode == "area" { Some(AREA.to_string()) } else { b.nav_off.clone() };
    let mut on = b.nav && why.is_none();
    ui.add_enabled_ui(why.is_none(), |ui| {
        ui.horizontal(|ui| {
            let tex = icons.and_then(|i| i.tex.get(crate::icons::Icon::BuildNav.id()));
            let r = match tex {
                Some(t) => ui.checkbox(&mut on, (egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(theme::TEXT), "Собрать навигацию")),
                None => ui.checkbox(&mut on, "Собрать навигацию"),
            };
            theme::mark(ui.ctx(), "build:nav", r.rect);
            r.on_hover_text(ABOUT);
            ui.label(theme::faint("чтобы ходили боты и NPC"));
        });
    });
    if why.is_none() {
        b.nav = on;
    }
    let text = match &why {
        Some(w) => egui::RichText::new(w).size(12.5).color(theme::TEXT_DIM),
        None if b.nav => theme::faint("После карты, обычно от 10 секунд до минуты. Файл .nav ляжет рядом с картой и в игру вместе с ней."),
        None => return,
    };
    let r = ui.add(egui::Label::new(text).wrap());
    theme::mark(ui.ctx(), if why.is_some() { "build:nav:off" } else { "build:nav:about" }, r.rect);
}

fn secs(s: f64) -> String {
    format!("{:.0} с", s.max(1.0))
}

/// The step in the build window, under the compilers' stages.
pub fn step(ui: &mut egui::Ui, nav: &Step, actions: &mut Actions) {
    if nav.off() {
        return;
    }
    // the stage and the time are two labels: each is a line of its own for the dictionary
    let mut time = None;
    let (words, col) = match nav {
        Step::Waiting => ("ждёт карту".to_string(), theme::TEXT_FAINT),
        Step::Running(_) => {
            let (line, sec) = crate::opt::nav::with(|n| (n.line.clone(), n.running.as_ref().map_or(0.0, |r| r.0.elapsed().as_secs_f64())));
            time = Some(secs(sec));
            (if line.is_empty() { "идёт".to_string() } else { line }, theme::ACCENT)
        }
        Step::Finished(Ok(d)) => (format!("готово, {}", secs(d.sec)), theme::AXIS[1]),
        Step::Finished(Err(_)) => ("не удалась".to_string(), theme::ERROR),
        Step::Skipped(_) => ("не собиралась".to_string(), theme::TEXT_FAINT),
        Step::Off => return,
    };
    let row = ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Навигация").size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if matches!(nav, Step::Running(_)) {
                let s = ui.small_button("Остановить");
                theme::mark(ui.ctx(), "job:nav:stop", s.rect);
                if s.clicked() {
                    actions.push(Action::Opt(crate::opt::OptReq { op: "nav_stop".into(), ..Default::default() }));
                }
                ui.spinner();
            }
            if let Some(t) = &time {
                ui.label(egui::RichText::new(t).size(12.5).color(theme::TEXT_DIM));
            }
            ui.label(egui::RichText::new(words).size(12.5).color(col));
        });
    });
    theme::mark(ui.ctx(), "job:nav:step", row.response.rect);
    match nav {
        Step::Running(_) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)),
        Step::Finished(Ok(d)) => done(ui, d),
        Step::Finished(Err(e)) => {
            let r = ui.add(egui::Label::new(egui::RichText::new(format!("Карта собрана и в порядке, а навигацию собрать не вышло. {e}")).size(12.5).color(theme::WARN)).wrap());
            theme::mark(ui.ctx(), "job:nav:error", r.rect);
        }
        Step::Skipped(why) => {
            let r = ui.add(egui::Label::new(theme::faint(why)).wrap());
            theme::mark(ui.ctx(), "job:nav:skipped", r.rect);
        }
        _ => {}
    }
}

fn done(ui: &mut egui::Ui, d: &Done) {
    let r = ui.add(
        egui::Label::new(theme::dim(format!(
            "Навигация для ботов: областей — {}, переходов между ними — {}. Файл: {}.",
            crate::limits::fmt_n(d.areas as f64),
            crate::limits::fmt_n(d.links as f64),
            d.nav.display()
        )))
        .wrap(),
    );
    theme::mark(ui.ctx(), "job:nav:result", r.rect);
    let game = match &d.in_game {
        Some(InGame::Put(_)) => Some((egui::RichText::new("Навигация положена и в игру, рядом с картой.").size(12.5).color(theme::AXIS[1]), false)),
        Some(InGame::Other(p)) => Some((egui::RichText::new(format!("В игре ({}) лежит другая сборка этой карты — навигация туда не положена.", p.display())).size(12.5).color(theme::WARN), true)),
        Some(InGame::Failed(e)) => Some((egui::RichText::new(e).size(12.5).color(theme::WARN), true)),
        None => None,
    };
    if let Some((text, _)) = game {
        let r = ui.add(egui::Label::new(text).wrap());
        theme::mark(ui.ctx(), "job:nav:game", r.rect);
    }
    for (k, n) in d.notes.iter().take(3).enumerate() {
        let r = ui.add(egui::Label::new(egui::RichText::new(&n.text).size(12.5).color(theme::WARN)).wrap());
        theme::mark(ui.ctx(), format!("job:nav:note:{k}"), r.rect);
    }
    if !d.notes.is_empty() {
        ui.label(theme::faint("Что с этим сделать — «Оптимизация» → «Навигация для ботов»: там у строк есть кнопки."));
    }
}

/// The step for the control port.
pub fn json(nav: &Step) -> Value {
    match nav {
        Step::Off => Value::Null,
        Step::Waiting => json!({"state": "waiting"}),
        Step::Running(_) => crate::opt::nav::with(|n| json!({"state": "running", "line": n.line, "sec": n.running.as_ref().map(|r| r.0.elapsed().as_secs())})),
        Step::Finished(Ok(d)) => json!({
            "state": "done", "areas": d.areas, "links": d.links, "nav": d.nav, "sec": d.sec, "spawns": d.spawns, "reached": d.reached,
            "notes": d.notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>(),
            "in_game": d.in_game.as_ref().map(|g| match g {
                InGame::Put(p) => json!({"put": p}),
                InGame::Other(p) => json!({"other": p}),
                InGame::Failed(e) => json!({"failed": e}),
            }),
        }),
        Step::Finished(Err(e)) => json!({"state": "failed", "error": e}),
        Step::Skipped(why) => json!({"state": "skipped", "why": why}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_build_makes_no_navigation_and_says_why() {
        assert!(Step::asked(false, "full").off());
        assert!(matches!(Step::asked(true, "draft"), Step::Waiting));
        assert!(matches!(Step::asked(true, "full"), Step::Waiting));
        assert!(matches!(Step::asked(true, "area"), Step::Skipped(ref w) if w == AREA));
        assert!(Step::asked(true, "draft").pending() && !Step::asked(true, "area").pending());
    }

    #[test]
    fn a_missing_navgen_is_said_with_where_to_set_it() {
        let st = Settings { navgen_exe: "Z:/нет/NavGen.exe".into(), ..Default::default() };
        let why = missing(&st).unwrap();
        assert!(why.contains("Z:/нет/NavGen.exe") && why.contains("«Программа NavGen»"), "{why}");
    }
}
