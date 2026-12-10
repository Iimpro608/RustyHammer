//! The connection, trust and account dialogs of a standing server.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;

use super::client::{self, Collab, CollabReq, Phase};
use super::proto::{Mode, Role};
use super::room::{Dlg, Room};
use crate::icons::Icon;
use crate::settings::{SavedServer, Settings};
use crate::ui::theme;

pub(super) const CHANGED_HELP: &str = "Так бывает, если хозяин заново установил сервер, — или если кто-то подменил сервер, чтобы узнать ваш пароль. Спросите хозяина, какой отпечаток сейчас. Не уверены — не подключайтесь.";
pub(super) const CHANGED_TITLE: &str = "Отпечаток сервера изменился!";

#[derive(Default)]
struct LoginForm {
    addr: String,
    user: String,
    pass: String,
    repeat: String,
    invite: String,
    invite_on: bool,
    show: bool,
    waiting: bool,
}

#[derive(Default)]
struct PasswordForm {
    old: String,
    new: String,
    repeat: String,
    waiting: bool,
    done: Option<(Instant, String)>,
}

#[derive(Default)]
pub(super) struct ServerUi {
    login: LoginForm,
    password: PasswordForm,
    uploading: bool,
    was_empty: bool,
}

pub(super) fn open_server(world: &World, r: &mut Room) {
    let c = world.resource::<Collab>();
    if c.phase == Phase::NoMap {
        r.panel = true;
        open_upload(world, r);
        return;
    }
    let mut form = LoginForm::default();
    if c.mode == Mode::Accounts && c.phase == Phase::Refused {
        form.addr.clone_from(&c.addr);
        form.user.clone_from(&c.name);
    } else {
        let settings = world.resource::<Settings>();
        if !settings.server_addr.is_empty() {
            form.addr.clone_from(&settings.server_addr);
            form.user.clone_from(&settings.server_user);
        } else if let Some(last) = settings.servers.first() {
            form.addr.clone_from(&last.addr);
            form.user.clone_from(&last.user);
        }
    }
    r.server.login = form;
    r.error = None;
    r.dlg = Some(Dlg::Server);
}

pub(super) fn open_upload(world: &World, r: &mut Room) {
    r.server.uploading = false;
    r.error = None;
    r.dlg = Some(if world.resource::<Collab>().phase == Phase::NoMap { Dlg::NoMap } else { Dlg::Upload });
}

pub(super) fn open_password(r: &mut Room) {
    r.server.password = PasswordForm::default();
    r.error = None;
    r.dlg = Some(Dlg::Password);
}

pub(super) fn sync(world: &World, r: &mut Room) {
    let c = world.resource::<Collab>();
    let empty = c.phase == Phase::NoMap;
    if c.phase == Phase::Off && matches!(r.dlg, Some(Dlg::Trust | Dlg::NoMap | Dlg::Upload | Dlg::Password)) {
        r.server = ServerUi::default();
        r.dlg = None;
        r.panel = false;
        r.error = None;
        return;
    }
    if c.phase == Phase::Trust && r.dlg != Some(Dlg::Trust) {
        let f = &mut r.server.login;
        f.addr.clone_from(&c.addr);
        f.user.clone_from(&c.name);
        f.waiting = true;
        r.dlg = Some(Dlg::Trust);
    } else if empty && !r.server.was_empty {
        r.server.login = LoginForm::default();
        r.panel = true;
        open_upload(world, r);
    } else if r.server.login.waiting {
        match c.phase {
            Phase::Live => {
                r.server.login = LoginForm::default();
                r.dlg = None;
                r.panel = true;
                r.error = None;
            }
            Phase::Refused => {
                if c.refusal.as_deref() == Some(client::CHANGED_FINGERPRINT) {
                    r.server.login = LoginForm::default();
                    r.dlg = None;
                    r.error = None;
                    return;
                }
                let f = &mut r.server.login;
                f.waiting = false;
                if c.refusal.as_deref() == Some(client::BAD_LOGIN) {
                    f.pass.clear();
                    f.repeat.clear();
                }
                r.dlg = Some(Dlg::Server);
                r.error.clone_from(&c.refusal);
            }
            Phase::Off => {
                r.server.login = LoginForm::default();
                r.dlg = None;
            }
            Phase::Connecting | Phase::Hello | Phase::Loading if r.dlg == Some(Dlg::Trust) => r.dlg = Some(Dlg::Server),
            _ => {}
        }
    }
    r.server.was_empty = empty;
}

pub(super) fn show(world: &mut World, ctx: &egui::Context, r: &mut Room, dlg: Dlg) {
    match dlg {
        Dlg::Server => server_window(world, ctx, r, theme::work_rect().intersect(ctx.viewport_rect())),
        Dlg::Trust => trust_window(world, ctx, r),
        Dlg::Upload | Dlg::NoMap => upload_window(world, ctx, r, dlg == Dlg::NoMap),
        Dlg::Password => password_window(world, ctx, r),
        _ => {}
    }
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.set_width((ui.ctx().content_rect().width() - 48.0).clamp(180.0, 430.0));
    ui.label(egui::RichText::new(text).strong().size(16.0));
    ui.add_space(4.0);
}

fn marked(ui: &egui::Ui, id: &str, response: &egui::Response) {
    let rect = response.rect.intersect(ui.clip_rect());
    if rect.is_positive() { theme::mark(ui.ctx(), id, rect); }
}

fn button(ui: &mut egui::Ui, id: &str, text: &str, accent: bool) -> bool {
    let mut label = egui::RichText::new(text);
    if accent { label = label.color(theme::ACCENT); }
    let b = ui.button(label);
    marked(ui, id, &b);
    b.clicked()
}

fn field(ui: &mut egui::Ui, id: &str, text: &mut String, password_mask: Option<bool>, hint: &str) {
    let width = if password_mask.is_some() { 195.0 } else { 210.0 };
    let edit = egui::TextEdit::singleline(text).id_salt(id).password(password_mask.unwrap_or(false)).hint_text(hint).desired_width(width);
    // A grid hands a cell last frame's column width (40 on the first frame), and a text field shrinks to
    // what it is given, so the column never grows; a cell of a set width breaks that loop.
    let mut out = ui.allocate_ui(egui::vec2(width, ui.spacing().interact_size.y), |ui| edit.show(ui)).inner;
    // The field's undo history lives in the context and would survive closing or clearing the form.
    if password_mask.is_some() { out.state.clear_undoer(); }
    marked(ui, id, &out.response);
}

fn spinner(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| { ui.spinner(); ui.label(text); });
}

fn saved_rows(ui: &mut egui::Ui, saved: &[SavedServer], f: &mut LoginForm) -> Option<usize> {
    let mut forget = None;
    egui::ScrollArea::vertical().id_salt("server_addresses").min_scrolled_height(0.0).show(ui, |ui| {
        for (k, s) in saved.iter().enumerate() {
            let name = if s.server_name.is_empty() { &s.addr } else { &s.server_name };
            let mut job = egui::text::LayoutJob::default();
            for (line, size, color) in [
                (name.clone(), 14.0, theme::TEXT),
                (format!("\n{} · {}", s.addr, s.user), 12.0, theme::TEXT_DIM),
                (format!("\n{}", client::fingerprint_words(&s.fingerprint).1), 12.0, theme::TEXT_FAINT),
            ] {
                job.append(&line, 0.0, egui::TextFormat::simple(egui::FontId::proportional(size), color));
            }
            ui.horizontal(|ui| {
                let size = egui::vec2(ui.available_width() - 70.0, 0.0);
                let b = ui.add_sized(size, egui::Button::new(job).wrap());
                marked(ui, &format!("together:srv:saved:{k}"), &b);
                if b.clicked() {
                    *f = LoginForm { addr: s.addr.clone(), user: s.user.clone(), ..Default::default() };
                }
                let b = ui.small_button("Забыть").on_hover_text("Забыть только адрес и отпечаток на этом компьютере. Ваша учётная запись останется на сервере.");
                marked(ui, &format!("together:srv:forget:{k}"), &b);
                if b.clicked() { forget = Some(k); }
            });
        }
    });
    forget
}

fn server_window(world: &mut World, ctx: &egui::Context, r: &mut Room, area: egui::Rect) {
    let c = world.resource::<Collab>();
    let phase = c.phase;
    let saved = &world.resource::<Settings>().servers;
    let f = &mut r.server.login;
    let mut forget = None;
    let mut go = false;
    let mut cancel = false;
    let id = egui::Id::new("together_server");
    let frame = egui::Frame::popup(&ctx.global_style());
    egui::Modal::new(id).area(egui::Modal::default_area(id).constrain_to(area)).frame(frame).show(ctx, |ui| {
        ui.set_max_height(area.height() - frame.total_margin().sum().y);
        heading(ui, "Подключиться к серверу");
        ui.add_enabled_ui(!f.waiting, |ui| {
            let b = ui.checkbox(&mut f.invite_on, "У меня код приглашения");
            marked(ui, "together:srv:invite_on", &b);
            egui::Grid::new("server_login_fields").spacing([8.0, 5.0]).show(ui, |ui| {
                ui.label("Адрес сервера");
                field(ui, "together:srv:addr", &mut f.addr, None, "например 203.0.113.5:41414");
                ui.end_row();
                if f.invite_on {
                    ui.label("Код приглашения");
                    field(ui, "together:srv:invite", &mut f.invite, None, "");
                    ui.end_row();
                }
                ui.label(if f.invite_on { "Придумайте имя" } else { "Имя" });
                field(ui, "together:srv:user", &mut f.user, None, "");
                ui.end_row();
                ui.label(if f.invite_on { "Придумайте пароль" } else { "Пароль" });
                field(ui, "together:srv:pass", &mut f.pass, Some(!f.show), "");
                let b = ui.toggle_value(&mut f.show, "показать");
                marked(ui, "together:srv:show", &b);
                ui.end_row();
                if f.invite_on {
                    ui.label("Повторите пароль");
                    field(ui, "together:srv:pass2", &mut f.repeat, Some(!f.show), "");
                    ui.end_row();
                }
            });
            if f.invite_on {
                ui.label(theme::dim("Код даёт хозяин сервера. Имя и пароль вы придумываете сами: потом входите с ними"));
            }
        });
        if f.waiting {
            let progress = match phase {
                Phase::Hello if c.me.is_none() => "проверяю имя и пароль…",
                Phase::Hello | Phase::Loading => "получаю карту…",
                _ => "подключаюсь…",
            };
            spinner(ui, progress);
        } else if let Some(err) = &r.error {
            // a refusal says what to do next (update the server, the editor): it must be read whole
            ui.add(egui::Label::new(egui::RichText::new(err).color(theme::WARN)).wrap());
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!f.waiting, |ui| {
                go = button(ui, "together:srv:go", "Подключиться", true);
            });
            cancel = button(ui, "together:srv:cancel", if f.waiting { "Прервать" } else { "Отмена" }, false);
        });
        if !saved.is_empty() {
            theme::section(ui, "Запомненные серверы");
            let rows = ui.add_enabled_ui(!f.waiting, |ui| saved_rows(ui, saved, f));
            marked(ui, "together:srv:list", &rows.response);
            forget = rows.inner;
        }
    });
    if let Some(k) = forget {
        let mut settings = world.resource_mut::<Settings>();
        let saved = settings.servers.remove(k);
        if settings.server_addr == saved.addr {
            settings.server_addr.clear();
            settings.server_user.clear();
        }
    }
    if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if f.waiting || (phase == Phase::Refused && world.resource::<Collab>().cache.is_none()) {
            let _ = client::request(world, CollabReq::Leave);
        }
        *f = LoginForm::default();
        r.dlg = None;
        r.error = None;
    } else if !f.waiting && (go || ctx.input(|i| i.key_pressed(egui::Key::Enter))) {
        if f.invite_on && f.repeat != f.pass {
            r.error = Some("Пароли не совпадают. Введите один и тот же пароль в обоих полях.".into());
            return;
        }
        let req = CollabReq::Server { addr: f.addr.clone(), user: f.user.clone(), password: f.pass.clone(), invite: f.invite_on.then(|| f.invite.clone()) };
        r.error = client::request(world, req).err();
        f.waiting = r.error.is_none();
        f.show = false;
    }
}

fn fingerprint(ui: &mut egui::Ui, hex: &str) {
    let (words, _) = client::fingerprint_words(hex);
    let groups: Vec<_> = words.split_whitespace().collect();
    for line in groups.chunks(4) {
        let font = egui::FontId::new(16.0, egui::FontFamily::Name("fingerprint".into()));
        ui.label(egui::RichText::new(line.join(" ")).font(font));
    }
}

fn trust_window(world: &mut World, ctx: &egui::Context, r: &mut Room) {
    let Some(ask) = &world.resource::<Collab>().trust else { return };
    let changed = ask.changed_from.is_some();
    let decline = changed && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let mut answer = None;
    egui::Modal::new("together_trust".into()).show(ctx, |ui| {
        heading(ui, "Отпечаток сервера");
        if let Some(old) = &ask.changed_from {
            ui.label(egui::RichText::new(CHANGED_TITLE).color(theme::WARN).strong());
            ui.label("Раньше:");
            fingerprint(ui, old);
            ui.label("Сейчас:");
        } else {
            ui.strong("Первое подключение к этому серверу");
            ui.label("Отпечаток сервера — как его подпись. Сверьте его с тем, что скажет хозяин сервера (он видит отпечаток в окне сервера и в файле «data/tls/fingerprint.txt»). Совпадает — нажмите «Доверять». Редактор запомнит его и в следующий раз проверит сам.");
        }
        fingerprint(ui, &ask.fingerprint);
        if button(ui, "together:trust:copy", "Копировать", false) {
            ctx.copy_text(client::fingerprint_words(&ask.fingerprint).0);
        }
        if changed { ui.label(CHANGED_HELP); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if button(ui, "together:trust:no", "Не подключаться", changed) { answer = Some(false); }
            if button(ui, "together:trust:yes", if changed { "Доверять новому" } else { "Доверять" }, !changed) { answer = Some(true); }
        });
    });
    if decline || ctx.input(|i| i.key_pressed(egui::Key::Escape)) { answer = Some(false); }
    if let Some(yes) = answer {
        r.error = client::request(world, CollabReq::Trust { yes }).err();
        r.dlg = Some(Dlg::Server);
    }
}

fn upload_window(world: &mut World, ctx: &egui::Context, r: &mut Room, empty: bool) {
    let c = world.resource::<Collab>();
    let online = matches!(c.phase, Phase::NoMap | Phase::Live);
    let can_upload = online && c.role == Role::Owner;
    if r.server.uploading {
        if let Some((ok, text)) = &c.uploaded {
            r.server.uploading = false;
            if *ok {
                let text = text.clone();
                r.dlg = None;
                r.error = None;
                crate::ui::modebar::say(world, text, None);
                return;
            }
            r.error = Some(text.clone());
        } else if !online {
            r.server.uploading = false;
            r.error = Some("Связь оборвалась до ответа сервера. После подключения проверьте, какая карта открылась.".into());
        }
    }
    let map = client::open_map_name(world);
    let mut go = false;
    let mut open = false;
    let mut cancel = false;
    egui::Modal::new("together_upload".into()).show(ctx, |ui| {
        heading(ui, if empty { "На сервере ещё нет карты" } else { "Отправить карту на сервер" });
        if let Some(name) = &map {
            if empty {
                ui.label(format!("Отправьте открытую карту «{name}», чтобы участники могли её менять."));
            } else {
                ui.label(format!("Карта на сервере заменится той, что открыта у вас сейчас: «{name}». Прежняя останется в копиях на сервере. Все, кто подключён, переподключатся и получат новую карту."));
            }
        } else {
            ui.label("Откройте карту (Файл → Открыть…), потом «Онлайн» → «Отправить карту на сервер…»");
        }
        if r.server.uploading {
            spinner(ui, "Отправляю карту…");
        } else if let Some(text) = &r.error {
            ui.colored_label(theme::WARN, text);
        } else if !can_upload {
            ui.colored_label(theme::WARN, if online { "Отправить карту может только хозяин сервера." } else { "Сейчас нет связи с сервером." });
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(name) = &map {
                let label = if empty { format!("Отправить «{name}»") } else { "Отправить".into() };
                ui.add_enabled_ui(can_upload && !r.server.uploading, |ui| {
                    let text = egui::RichText::new(label).color(theme::ACCENT);
                    let icons = &world.resource::<crate::ui::UiState>().icons;
                    let image = icons.tex.get(Icon::UploadMap.id())
                        .map(|t| egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(theme::ACCENT));
                    let b = ui.add(egui::Button::opt_image_and_text(image, Some(text.into())).wrap());
                    marked(ui, "together:upload:go", &b);
                    go = b.clicked();
                });
            } else if empty {
                open = button(ui, "together:upload:open", "Открыть карту…", true);
            }
            if !r.server.uploading {
                cancel = button(ui, "together:upload:cancel", "Отмена", false);
            }
        });
    });
    if open {
        use crate::app::{AppReq, DialogKind};
        world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::App(AppReq::Dialog { kind: DialogKind::Open }));
    }
    if open || cancel || (!r.server.uploading && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        r.dlg = None;
        r.error = None;
    } else if go {
        r.error = client::request(world, CollabReq::UploadOpen).err();
        r.server.uploading = r.error.is_none();
    }
}

fn password_window(world: &mut World, ctx: &egui::Context, r: &mut Room) {
    let c = world.resource::<Collab>();
    let online = c.mode == Mode::Accounts && matches!(c.phase, Phase::NoMap | Phase::Live);
    let f = &mut r.server.password;
    if f.waiting {
        if let Some((ok, text)) = &c.password_done {
            f.waiting = false;
            if *ok {
                *f = PasswordForm { done: Some((Instant::now(), text.clone())), ..Default::default() };
            } else {
                r.error = Some(text.clone());
                f.old.clear();
            }
        } else if !online {
            f.waiting = false;
            r.error = Some("Связь оборвалась до ответа сервера. Проверьте пароль при следующем входе.".into());
        }
    }
    let mut go = false;
    let mut close = false;
    egui::Modal::new("together_password".into()).show(ctx, |ui| {
        heading(ui, "Сменить пароль");
        if let Some((at, text)) = &f.done {
            ui.label(text);
            let left = Duration::from_secs(2).saturating_sub(at.elapsed());
            close = button(ui, "together:password:done", "Готово", true) || left.is_zero();
            ctx.request_repaint_after(left);
            return;
        }
        ui.add_enabled_ui(!f.waiting, |ui| {
            egui::Grid::new("server_password_fields").spacing([8.0, 5.0]).show(ui, |ui| {
                for (label, id, value) in [
                    ("Старый пароль", "together:password:old", &mut f.old),
                    ("Новый пароль", "together:password:new", &mut f.new),
                    ("Повторите пароль", "together:password:repeat", &mut f.repeat),
                ] {
                    ui.label(label);
                    field(ui, id, value, Some(true), "");
                    ui.end_row();
                }
            });
        });
        if f.waiting {
            spinner(ui, "Меняю пароль…");
        } else if let Some(err) = &r.error {
            ui.colored_label(theme::WARN, err);
        } else if !online {
            ui.colored_label(theme::WARN, "Сейчас нет связи с сервером.");
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(online && !f.waiting, |ui| {
                go = button(ui, "together:password:go", "Сменить пароль", true);
            });
            if !f.waiting {
                close = button(ui, "together:password:cancel", "Отмена", false);
            }
        });
    });
    if close || (!f.waiting && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        *f = PasswordForm::default();
        r.dlg = None;
        r.error = None;
    } else if go {
        if f.old.is_empty() {
            r.error = Some("Введите старый пароль.".into());
        } else if f.new != f.repeat {
            r.error = Some("Новые пароли не совпадают. Введите их ещё раз.".into());
        } else {
            r.error = client::request(world, CollabReq::Password { old: f.old.clone(), new: f.new.clone() }).err();
            f.waiting = r.error.is_none();
        }
    }
}

#[cfg(test)]
pub(super) fn layout_input(scale: f32) -> (egui::RawInput, egui::Rect) {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0) / scale);
    let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
    let work = egui::Rect::from_x_y_ranges(screen.x_range(), 38.0..=screen.bottom() - 26.0);
    (input, work)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_fields_and_actions_fit_above_saved_servers_at_each_scale() {
        let mut world = World::new();
        world.init_resource::<Collab>();
        let mut settings = Settings::default();
        for k in 0..12 {
            settings.remember_server(SavedServer {
                addr: format!("сервер-{k}.example.test:41414"), server_name: "Учебная карта".into(),
                user: "Александр".into(), fingerprint: "ab".repeat(32), last: k,
            });
        }
        world.insert_resource(settings);
        let mut r = Room::default();
        open_server(&world, &mut r);
        assert_eq!(r.server.login.addr, "сервер-11.example.test:41414");
        let long_error = "Ошибка подключения. ".repeat(30);
        let many_lines = format!(
            "Сервер отказал в подключении.\nПричина: неверный отпечаток.\n{}\nСпросите хозяина сервера и попробуйте снова.",
            "ab".repeat(40),
        );
        for count in [12, 3, 2, 1, 0] {
            world.resource_mut::<Settings>().servers.truncate(count);
            // 1.25 is the largest scale the settings offer.
            for scale in [1.0, 1.25] {
                let ctx = egui::Context::default();
                theme::setup(&ctx);
                let (input, work) = layout_input(scale);
                for invite in [false, true] {
                    r.server.login.invite_on = invite;
                    for error in [None, Some(client::BAD_LOGIN), Some(long_error.as_str()), Some(many_lines.as_str())] {
                        r.error = error.map(str::to_owned);
                        for _ in 0..3 {
                            ctx.run_ui(input.clone(), |_| {
                                theme::take_marks(&ctx);
                                server_window(&mut world, &ctx, &mut r, work);
                            }).textures_delta.clear();
                        }
                        let visible = |mark: &str| {
                            let rect = theme::marked(&ctx, &format!("together:srv:{mark}"))
                                .unwrap_or_else(|| panic!("{scale} {count} {invite} {error:?}: {mark}"));
                            assert!(work.contains_rect(rect), "{scale} {mark} {rect:?}");
                            rect
                        };
                        let field_h = visible("addr").height();
                        for mark in ["user", "pass", "invite", "pass2"] {
                            if invite || matches!(mark, "user" | "pass") {
                                assert!((visible(mark).height() - field_h).abs() < 1.0, "{scale} {mark}");
                            }
                        }
                        for mark in ["invite_on", "show", "go", "cancel"] {
                            assert!(visible(mark).height() >= ctx.global_style().spacing.interact_size.y - 1.0, "{scale} {mark}");
                        }
                        let modal = ctx.memory(|m| m.area_rect("together_server")).unwrap();
                        assert!(modal.width() <= 460.0 && work.expand(0.5).contains_rect(modal), "{scale} {modal:?}");
                        if count > 0 {
                            let list = visible("list");
                            assert!(modal.contains_rect(list) && list.top() >= visible("go").bottom(), "{scale} {list:?}");
                            visible("saved:0");
                            visible("forget:0");
                        }
                        if count == 12 {
                            assert!(theme::marked(&ctx, "together:srv:saved:11").is_none());
                            assert!((modal.height() - work.height()).abs() < 1.0, "{scale} {modal:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn login_refusal_clears_password_once_and_empty_server_allows_local_open() {
        let mut world = World::new();
        world.init_resource::<Collab>();
        let mut r = Room::default();
        let f = &mut r.server.login;
        f.addr = "example.test".into();
        f.user = "Ирина".into();
        f.pass = "первый пароль".into();
        f.waiting = true;
        let mut c = world.resource_mut::<Collab>();
        c.mode = Mode::Accounts;
        c.phase = Phase::Refused;
        c.refusal = Some(client::BAD_LOGIN.into());
        sync(&world, &mut r);
        assert_eq!(r.json()["dialog"], "server");
        assert!(r.server.login.pass.is_empty());
        assert_eq!(r.server.login.user, "Ирина");
        r.server.login.pass = "другой пароль".into();
        sync(&world, &mut r);
        assert_eq!(r.server.login.pass, "другой пароль");

        world.resource_mut::<Collab>().phase = Phase::NoMap;
        sync(&world, &mut r);
        assert_eq!(r.json()["dialog"], "nomap");
        assert!(!client::active(&world));
        r.dlg = None;
        sync(&world, &mut r);
        assert!(r.dlg.is_none());
        for phase in [Phase::Loading, Phase::Live, Phase::Lost] {
            world.resource_mut::<Collab>().phase = phase;
            assert!(client::active(&world));
        }
    }

    #[test]
    fn enter_declines_changed_fingerprint() {
        let mut world = World::new();
        world.init_resource::<Collab>();
        let mut c = world.resource_mut::<Collab>();
        c.phase = Phase::Trust;
        c.mode = Mode::Accounts;
        c.trust = Some(client::TrustAsk { addr: "example.test".into(), fingerprint: "ab".repeat(32), changed_from: Some("cd".repeat(32)) });
        let mut r = Room::default();
        sync(&world, &mut r);
        assert_eq!(r.json()["dialog"], "trust");
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        for scale in [1.0, 1.25, 1.5] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0) / scale);
            for _ in 0..3 {
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |_| {
                    trust_window(&mut world, &ctx, &mut r);
                }).textures_delta.clear();
            }
            let modal = ctx.memory(|m| m.area_rect("together_trust")).unwrap();
            assert!(screen.contains_rect(modal), "{scale}: {modal:?}");
        }
        let key = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        ctx.run_ui(egui::RawInput { events: vec![key], ..Default::default() }, |_| trust_window(&mut world, &ctx, &mut r)).textures_delta.clear();
        assert_eq!(world.resource::<Collab>().phase, Phase::Refused);
    }
}
