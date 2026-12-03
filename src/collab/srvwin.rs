//! The standing server's journal and the owner's people window.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy_egui::egui;

use super::client::{self, Collab, CollabReq, JournalFilter, Phase};
use super::proto::{AdminAct, JOURNAL_PAGE, JournalEntry, Mode, Peer, REVERT_MAX, Role, UserInfo};
use crate::app::time::{self, Local};
use crate::brushes::BrushSel;
use crate::doc::{Doc, NetKey};
use crate::editor::{Editor, Selection};
use crate::icons::{Icon, IconSet};
use crate::ui::theme;

const OPEN_JOURNAL: &str = "srvwin_open_journal";
const OPEN_ADMIN: &str = "srvwin_open_admin";
const GONE: &str = "этой вещи уже нет на карте";
const NO_PLACE: &str = "У этой правки нет отдельного места на карте";

// The menu can also post the flag directly.
#[allow(dead_code)]
pub fn open_journal(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN_JOURNAL), true));
}

#[allow(dead_code)]
pub fn open_admin(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(OPEN_ADMIN), true));
}

#[derive(Resource, Default)]
struct Windows {
    journal: Option<Journal>,
    admin: Option<Admin>,
    connected: bool,
}

pub fn add_status(world: &World, status: &mut serde_json::Value) {
    let w = world.get_resource::<Windows>();
    let journal = w.and_then(|w| w.journal.as_ref());
    let admin = w.and_then(|w| w.admin.as_ref());
    // Only the owner's one-time display receives the code, including after a password reset.
    if let Some(reply) = status["admin_done"].as_object_mut() {
        reply.remove("invite");
    }
    status["srvwin"] = serde_json::json!({
        "journal_open": journal.is_some(),
        "admin_open": admin.is_some(),
        "journal_rows": journal.map_or(0, |j| j.rows.len()),
        "invite_shown": w.is_some_and(|w| w.connected) && admin.is_some_and(|a| a.code.is_some()),
    });
}

pub fn add(app: &mut App) {
    app.init_resource::<Windows>()
        .add_systems(Update, drive.after(client::pump))
        .add_systems(bevy_egui::EguiPrimaryContextPass, draw);
}

fn context(world: &mut World) -> Option<egui::Context> {
    let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
    Some(q.single_mut(world).ok()?.into_inner().get_mut().clone())
}

fn drive(world: &mut World) {
    let (journal, admin) = context(world).map(|ctx| ctx.data_mut(|d| {
        (d.remove_temp::<bool>(egui::Id::new(OPEN_JOURNAL)).unwrap_or(false),
         d.remove_temp::<bool>(egui::Id::new(OPEN_ADMIN)).unwrap_or(false))
    })).unwrap_or_default();
    world.resource_scope(|world, mut w: Mut<Windows>| {
        let c = world.resource::<Collab>();
        if c.mode != Mode::Accounts || matches!(c.phase, Phase::Off | Phase::Refused)
            || (matches!(c.phase, Phase::Connecting | Phase::Trust) && c.lost_since.is_none()) {
            *w = Windows::default();
            return;
        }
        if c.role != Role::Owner {
            w.admin = None;
        }
        if !matches!(c.phase, Phase::Live | Phase::NoMap) {
            w.connected = false;
            return;
        }
        let resumed = !w.connected;
        w.connected = true;
        if journal {
            w.journal.get_or_insert_with(Journal::default);
        }
        if admin && c.role == Role::Owner {
            w.admin.get_or_insert_with(Admin::default);
        }
        if let Some(j) = &mut w.journal {
            if journal || resumed {
                j.reload();
            }
            j.update(world);
        }
        if let Some(a) = &mut w.admin {
            if resumed {
                a.confirm = None;
                a.act = None;
                a.busy = false;
            }
            a.refresh |= admin || resumed;
            a.update(world);
        }
    });
}

fn draw(world: &mut World) {
    let w = world.resource::<Windows>();
    if !w.connected || (w.journal.is_none() && w.admin.is_none()) {
        return;
    }
    let Some(ctx) = context(world) else { return };
    world.resource_scope(|world, mut w: Mut<Windows>| {
        if let Some(j) = &mut w.journal && !j.show(world, &ctx) {
            w.journal = None;
        }
        let icons = &world.resource::<crate::ui::UiState>().icons;
        if let Some(a) = &mut w.admin && !a.show(world.resource::<Collab>(), icons, &ctx) {
            w.admin = None;
        }
    });
}

fn window<'a>(ctx: &egui::Context, title: &'a str, id: &str, width: f32) -> egui::Window<'a> {
    let work = theme::view_rect().intersect(ctx.viewport_rect());
    let area = if work.is_finite() && work.width() > 200.0 && work.height() > 200.0 { work } else { ctx.viewport_rect() };
    let width = width.min(area.width() - 24.0);
    egui::Window::new(title).id(egui::Id::new(id))
        .collapsible(false).resizable(false)
        .default_width(width).min_width(width).max_width(width)
        .max_height((area.height() - 52.0).max(80.0))
        .default_pos(area.center_top() + egui::vec2(-width * 0.5, 8.0))
        .constrain_to(area)
}

fn mark(ui: &egui::Ui, name: &str, r: egui::Response) -> egui::Response {
    let rect = r.rect.intersect(ui.clip_rect());
    if rect.is_positive() {
        theme::mark(ui.ctx(), name, rect);
    }
    r
}

fn button(ui: &mut egui::Ui, name: &str, text: &str) -> egui::Response {
    let r = ui.button(text);
    mark(ui, name, r)
}

fn loading(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label("загружаю…");
    });
}

fn peer_name(p: &Peer) -> &str {
    if p.user.is_empty() { &p.name } else { &p.user }
}

fn peers(c: &Collab) -> impl Iterator<Item = &Peer> {
    c.me.iter().chain(c.peers.values().map(|p| &p.peer))
}

fn color(p: &Peer) -> egui::Color32 {
    let [r, g, b] = p.color;
    egui::Color32::from_rgb(r, g, b)
}

fn stamp(secs: u64) -> Option<Local> {
    UNIX_EPOCH.checked_add(Duration::from_secs(secs)).map(time::local)
}

fn day(t: Local) -> String {
    const MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
    format!("{} {}", t.d, MONTHS[usize::from(t.mo.clamp(1, 12) - 1)])
}

fn when(t: Local, today: Option<Local>) -> String {
    let hm = format!("{:02}:{:02}", t.h, t.mi);
    if today.is_some_and(|n| (n.y, n.mo, n.d) == (t.y, t.mo, t.d)) { hm } else { format!("{} {hm}", day(t)) }
}

#[derive(Clone, Copy)]
enum Page { Newest, Before(u64) }

#[derive(Default)]
struct Journal {
    rows: BTreeMap<u64, JournalEntry>,
    names: BTreeSet<String>,
    who: Option<String>,
    thing: Option<u64>,
    next: Option<Page>,
    waiting: Option<JournalFilter>,
    seen: Option<Instant>,
    last_head: Option<(Instant, u64)>,
    paged: bool,
    more: bool,
    pick: Option<NetKey>,
    note: Option<String>,
    owners_rev: Option<u64>,
    owners: BTreeSet<u64>,
}

fn map(world: &World) -> Option<&Doc> {
    (world.resource::<Collab>().phase == Phase::Live && crate::app::has_map(world))
        .then(|| &world.resource::<Editor>().doc)
}

fn selected(world: &World) -> Option<u64> {
    let doc = map(world)?;
    let ent = world.get_resource::<Selection>().and_then(|s| s.ids.first().copied());
    if let Some(id) = ent.filter(|id| doc.get(*id).is_some()) {
        return Some(id);
    }
    let brushes = world.get_resource::<BrushSel>()?;
    brushes.seed.filter(|id| brushes.ids.contains(id)).or_else(|| brushes.ids.first().copied())
        .filter(|id| doc.solid(*id).is_some())
}

fn chip_cut(len: usize, more: u32) -> (usize, Option<String>) {
    let shown = len.min(6);
    let rest = (len - shown) as u64 + u64::from(more);
    (shown, (rest > 0).then(|| format!("ещё {rest}")))
}

impl Journal {
    fn reload(&mut self) {
        self.rows.clear();
        self.paged = false;
        self.more = false;
        self.waiting = None;
        self.next = Some(Page::Newest);
        self.pick = None;
        self.note = None;
    }

    fn update(&mut self, world: &mut World) {
        let doc = map(world);
        let rev = doc.map(Doc::solids_rev);
        if self.owners_rev != rev {
            self.owners_rev = rev;
            self.owners = doc.into_iter().flat_map(|d| d.solids().filter_map(|(_, o)| o.entity())).collect();
        }
        if let Some(key) = self.pick.take() {
            self.note = self.focus(world, &key).err();
        }
        let selected = selected(world);
        if self.thing.is_some() && self.thing != selected {
            self.thing = selected;
            self.reload();
        }
        let c = world.resource::<Collab>();
        let view = &c.journal;
        if self.next.is_none() && self.seen != Some(view.at) {
            self.seen = Some(view.at);
            let (before, who, thing) = &view.asked;
            if *who == self.who && *thing == self.thing &&
                (self.waiting.as_ref() == Some(&view.asked) || (self.waiting.is_none() && before.is_none())) {
                self.waiting = None;
                // Many changes between two newest pages can leave a gap. Paging must restart at that gap.
                if before.is_none() && (!self.paged || !view.entries.iter().any(|e| self.rows.contains_key(&e.seq))) {
                    self.rows.clear();
                    self.paged = false;
                }
                self.paged |= before.is_some();
                if before.is_some() || !self.paged {
                    self.more = view.more && !view.entries.is_empty();
                }
                for e in &view.entries {
                    self.names.insert(e.user.clone());
                    self.rows.insert(e.seq, e.clone());
                }
                // Live additions go into the client's unfiltered newest page only.
                if before.is_some() && self.who.is_none() && self.thing.is_none() {
                    self.next = Some(Page::Newest);
                }
            }
        }
        if self.waiting.is_none() && (self.who.is_some() || self.thing.is_some())
            && self.last_head.is_some_and(|(at, seq)| seq != c.seq && at.elapsed() >= Duration::from_secs(10)) {
            self.next.get_or_insert(Page::Newest);
        }
        let Some(page) = self.next.take() else { return };
        let before = match page {
            Page::Newest => { self.last_head = Some((Instant::now(), c.seq)); None }
            Page::Before(n) => Some(n),
        };
        self.seen = Some(view.at);
        let user = self.who.clone();
        self.waiting = Some((before, user.clone(), self.thing));
        let req = CollabReq::Journal { before, user, thing: self.thing, limit: Some(JOURNAL_PAGE) };
        if let Err(e) = client::request(world, req) {
            self.note = Some(e);
            self.waiting = None;
        }
    }

    fn exists(&self, doc: Option<&Doc>, key: &NetKey) -> bool {
        let (Some(doc), Some(id)) = (doc, key.held_id()) else { return false };
        match key {
            NetKey::Solid(_) => doc.solid(id).is_some(),
            NetKey::Ent(_) if doc.is_point(id) => doc.get(id).is_some(),
            NetKey::Head(_) | NetKey::Ent(_) => self.owners.contains(&id),
            _ => false,
        }
    }

    fn focus(&self, world: &mut World, key: &NetKey) -> Result<(), String> {
        let id = key.held_id().ok_or(NO_PLACE)?;
        if !self.exists(map(world), key) { return Err(GONE.into()); }
        let point = world.resource::<Editor>().doc.is_point(id);
        if matches!(key, NetKey::Solid(_)) {
            crate::modes::follow(world, &[], &[id]);
            crate::brushes::select(world, vec![id], false, Some(id), None);
        } else {
            if point { crate::modes::follow(world, &[id], &[]); }
            crate::mech::select_entity(world, id);
        }
        let ids = if point { vec![id] } else { world.resource::<BrushSel>().ids.iter().copied().collect() };
        crate::actions::focus_ids(world, &ids).map(|_| ()).map_err(|_| "Не удалось показать место на карте".into())
    }

    fn show(&mut self, world: &World, ctx: &egui::Context) -> bool {
        let c = world.resource::<Collab>();
        let sel = selected(world);
        let doc = map(world);
        let today = time::local(SystemTime::now());
        let mut open = true;
        window(ctx, "Кто что сделал", "together_journal", 420.0).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, "journal:refresh", "Обновить").clicked() { self.reload(); }
                open = !button(ui, "journal:close", "Закрыть").clicked();
            });
            ui.horizontal_wrapped(|ui| {
                let mut changed = false;
                let combo = egui::ComboBox::from_id_salt("journal_who")
                    .selected_text(self.who.as_deref().unwrap_or("Все")).truncate().show_ui(ui, |ui| {
                        let mut names: BTreeSet<&str> = self.names.iter().map(String::as_str).collect();
                        names.extend(peers(c).map(peer_name));
                        names.extend(c.people.iter().flat_map(|p| p.users.iter().map(|u| u.name.as_str())));
                        if !c.name.is_empty() { names.insert(&c.name); }
                        let r = ui.selectable_value(&mut self.who, None, "Все");
                        changed |= mark(ui, "journal:who:all", r).changed();
                        for (k, n) in names.into_iter().filter(|n| !n.is_empty()).enumerate() {
                            let r = ui.selectable_value(&mut self.who, Some(n.to_owned()), n);
                            changed |= mark(ui, &format!("journal:who:{k}"), r).changed();
                        }
                    });
                mark(ui, "journal:who", combo.response);
                if let Some(id) = sel {
                    let mut only = self.thing.is_some();
                    let r = ui.checkbox(&mut only, "Только эта вещь");
                    if mark(ui, "journal:thing", r).changed() {
                        self.thing = only.then_some(id);
                        changed = true;
                    }
                }
                if changed { self.reload(); }
            });
            if let Some(s) = &self.note { ui.label(theme::dim(s)); }
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                if self.waiting.is_some() || self.next.is_some() { loading(ui); }
                else if self.rows.is_empty() { ui.label("Пока никто ничего не менял"); }
                let mut picked = None;
                for (row, e) in self.rows.values().rev().enumerate() {
                    ui.separator();
                    let fill = if e.reverts.is_some() { theme::ACCENT_BG } else { egui::Color32::TRANSPARENT };
                    egui::Frame::NONE.fill(fill).inner_margin(3).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut name = egui::RichText::new(&e.user).strong();
                            if let Some(p) = peers(c).find(|p| peer_name(p) == e.user) { name = name.color(color(p)); }
                            ui.label(name);
                            if let Some(t) = stamp(e.at) { ui.label(theme::dim(when(t, Some(today)))); }
                        });
                        ui.add(egui::Label::new(&e.what).wrap());
                        if let Some(name) = &e.reverts { ui.label(format!("отменены правки: {name}")); }
                        ui.horizontal_wrapped(|ui| {
                            let (shown, rest) = chip_cut(e.things.len(), e.more);
                            for (k, t) in e.things.iter().take(shown).enumerate() {
                                let exists = self.exists(doc, &t.key);
                                let label = egui::RichText::new(&t.label).small();
                                let label = if exists { label } else { label.color(theme::TEXT_FAINT) };
                                let tip = if exists { "Выбрать и показать на карте" } else if t.key.held_id().is_none() { NO_PLACE } else { GONE };
                                let r = ui.add(egui::Button::new(label).wrap()).on_hover_text(tip);
                                if mark(ui, &format!("journal:thing:{row}:{k}"), r).clicked() {
                                    picked = Some(t.key.clone());
                                }
                            }
                            if let Some(rest) = rest { ui.label(theme::dim(rest)); }
                        });
                    });
                }
                if picked.is_some() { self.pick = picked; }
                if self.more && self.waiting.is_none() && self.next.is_none()
                    && button(ui, "journal:more", "Показать раньше").clicked()
                    && let Some((&n, _)) = self.rows.first_key_value() {
                    self.next = Some(Page::Before(n));
                }
            });
        });
        open
    }
}

#[derive(Default)]
struct Admin {
    invite_role: Role,
    code: Option<String>,
    copied: bool,
    done: u64,
    note: Option<(bool, String)>,
    refresh: bool,
    busy: bool,
    act: Option<AdminAct>,
    confirm: Option<AdminAct>,
}

impl Admin {
    fn update(&mut self, world: &mut World) {
        let mut c = world.resource_mut::<Collab>();
        if self.done != c.admin_done_count {
            self.done = c.admin_done_count;
            if let Some((ok, text, invite)) = &mut c.admin_done {
                self.note = Some((*ok, text.clone()));
                if *ok && let Some(code) = invite.take() {
                    self.code = Some(code);
                    self.copied = false;
                }
                // The client refreshes people after a successful action.
                self.refresh |= self.busy && !*ok;
            }
            self.busy = false;
        }
        if self.refresh {
            self.refresh = false;
            if let Err(e) = client::request(world, CollabReq::People) {
                self.note = Some((false, e));
            }
        }
        if let Some(act) = self.act.take() {
            match client::request(world, CollabReq::Admin { act }) {
                Ok(_) => self.busy = true,
                Err(e) => self.note = Some((false, e)),
            }
        }
    }

    fn show(&mut self, c: &Collab, icons: &IconSet, ctx: &egui::Context) -> bool {
        let mut open = true;
        window(ctx, "Люди сервера", "together_admin", 520.0).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if button(ui, "admin:refresh", "Обновить").clicked() { self.refresh = true; }
                open = !button(ui, "admin:close", "Закрыть").clicked();
            });
            let page = if self.code.is_some() { "code" } else if self.confirm.is_some() { "confirm" } else { "people" };
            egui::ScrollArea::vertical().id_salt(page).auto_shrink([false, true]).show(ui, |ui| {
                if let Some((ok, text)) = &self.note {
                    let line = egui::RichText::new(text);
                    ui.add(egui::Label::new(if *ok { line } else { line.color(theme::WARN) }).wrap());
                }
                if self.code.is_some() {
                    self.invite_box(ui);
                } else if self.confirm.is_some() {
                    self.confirmation(ui);
                } else {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        theme::section(ui, "Пригласить");
                        ui.horizontal_wrapped(|ui| {
                            role_combo(ui, "admin:invite:role", &mut self.invite_role);
                            let b = theme::chip(ui, icons, Some(Icon::Invite), "Создать приглашение", None, false);
                            if mark(ui, "admin:invite:go", b).clicked() {
                                self.act = Some(AdminAct::Invite { role: self.invite_role });
                            }
                        });
                        let Some(people) = &c.people else { loading(ui); return };
                        if !people.invites.is_empty() {
                            theme::section(ui, "Открытые приглашения");
                            for (k, inv) in people.invites.iter().enumerate() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(format!("{}…", inv.hint));
                                    ui.label(inv.role.word());
                                    if let Some(user) = &inv.for_user { ui.label(format!("для {user}")); }
                                    if let Some(t) = stamp(inv.expires) { ui.label(theme::dim(format!("до {}", day(t)))); }
                                    if button(ui, &format!("admin:invite:cancel:{k}"), "Отменить").clicked() {
                                        self.act = Some(AdminAct::CancelInvite { hint: inv.hint.clone() });
                                    }
                                });
                            }
                        }
                        theme::section(ui, "Люди");
                        for (k, u) in people.users.iter().enumerate() {
                            ui.push_id(("user", &u.name), |ui| self.person(ui, c, k, u));
                            ui.separator();
                        }
                    });
                }
            });
        });
        open
    }

    fn person(&mut self, ui: &mut egui::Ui, c: &Collab, k: usize, u: &UserInfo) {
        let me = c.me.as_ref().map(peer_name).unwrap_or(&c.name);
        let myself = me == u.name || (c.me.is_none() && me.to_lowercase() == u.name.to_lowercase());
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            let tint = if u.online {
                peers(c).find(|p| peer_name(p) == u.name).map(color).unwrap_or(theme::ACCENT)
            } else { theme::TEXT_FAINT };
            ui.painter().circle_filled(r.center(), 4.0, tint);
            ui.strong(&u.name);
            if myself { ui.label(theme::dim("(вы)")); }
            if u.blocked { ui.colored_label(theme::WARN, "заблокирован"); }
        });
        ui.horizontal_wrapped(|ui| {
            let seen = if u.online { "сейчас здесь".into() }
                else if u.last_seen == 0 { "ещё не входил(а)".into() }
                else { stamp(u.last_seen).map(|t| format!("был(а) {}", when(t, None))).unwrap_or_default() };
            ui.label(theme::dim(seen));
            ui.label(theme::dim(format!("Правок: {}", u.changes)));
        });
        ui.add_enabled_ui(!myself, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut role = u.role;
                let r = role_combo(ui, &format!("admin:role:{k}"), &mut role);
                if myself { r.on_disabled_hover_text("Это вы"); }
                if role != u.role {
                    let act = AdminAct::SetRole { user: u.name.clone(), role };
                    if role == Role::Owner { self.confirm = Some(act); } else { self.act = Some(act); }
                }
                let mut action = |mark: &str, label: &str, tip: &str| {
                    let r = button(ui, &format!("admin:{mark}:{k}"), label);
                    let r = if myself { r.on_disabled_hover_text("Это вы") } else if !tip.is_empty() { r.on_hover_text(tip) } else { r };
                    r.clicked()
                };
                if action("kick", "Выгнать", "Отключить сейчас; сможет войти снова") {
                    self.act = Some(AdminAct::Kick { user: u.name.clone() });
                }
                if action("block", if u.blocked { "Разблокировать" } else { "Заблокировать" }, "") {
                    if u.blocked { self.act = Some(AdminAct::Unblock { user: u.name.clone() }); }
                    else { self.confirm = Some(AdminAct::Block { user: u.name.clone() }); }
                }
                if action("reset", "Сбросить пароль", "") {
                    self.confirm = Some(AdminAct::ResetPassword { user: u.name.clone() });
                }
                if action("revert", "Отменить его правки…", "") {
                    self.confirm = Some(AdminAct::Revert { user: u.name.clone(), count: Some(20), since: None });
                }
            });
        });
    }

    fn confirmation(&mut self, ui: &mut egui::Ui) {
        let Some(act) = &mut self.confirm else { return };
        let (question, yes) = match act {
            AdminAct::SetRole { user, .. } => (format!("Сделать {user} хозяином? Он(а) сможет всё то же, что вы"), "Сделать хозяином"),
            AdminAct::Block { user } => (format!("Заблокировать {user}? Он(а) не сможет войти, пока вы не разблокируете"), "Заблокировать"),
            AdminAct::ResetPassword { user } => (format!("Старый пароль {user} перестанет работать. Вы получите код: скажите его человеку, он придумает новый пароль"), "Сбросить пароль"),
            AdminAct::Revert { user, .. } => (format!("Отменить правки {user}?"), "Отменить правки"),
            _ => return,
        };
        ui.add(egui::Label::new(question).wrap());
        if let AdminAct::Revert { count, .. } = act {
            ui.horizontal_wrapped(|ui| {
                ui.label("последние");
                let r = ui.add(egui::DragValue::new(count.get_or_insert(20)).range(1..=REVERT_MAX));
                mark(ui, "admin:revert:n", r);
                ui.label("правок");
            });
        }
        ui.horizontal_wrapped(|ui| {
            if button(ui, "admin:confirm:go", yes).clicked() { self.act = self.confirm.take(); }
            if button(ui, "admin:confirm:cancel", "Назад").clicked() { self.confirm = None; }
        });
    }

    fn invite_box(&mut self, ui: &mut egui::Ui) {
        let Some(code) = &self.code else { return };
        let done = egui::Frame::NONE.fill(theme::ACCENT_BG).inner_margin(8).show(ui, |ui| {
            let fixed = egui::FontFamily::Name("fingerprint".into());
            let family = if ui.fonts(|f| f.definitions().families.contains_key(&fixed)) { fixed } else { egui::FontFamily::Monospace };
            ui.label(egui::RichText::new(code).font(egui::FontId::new(22.0, family)).strong());
            ui.add(egui::Label::new("Скажите этот код человеку. В Rusty Hammer: «Править вместе» → «Подключиться к серверу…» → «У меня код приглашения». Код действует 7 дней и только один раз. Здесь он показан только сейчас.").wrap());
            ui.horizontal_wrapped(|ui| {
                if button(ui, "admin:invite:copy", if self.copied { "Скопировано" } else { "Копировать" }).clicked() {
                    ui.ctx().copy_text(code.clone());
                    self.copied = true;
                }
                button(ui, "admin:invite:done", "Готово").clicked()
            }).inner
        }).inner;
        if done { self.code = None; }
    }
}

fn role_combo(ui: &mut egui::Ui, name: &str, role: &mut Role) -> egui::Response {
    let r = egui::ComboBox::from_id_salt(name).selected_text(role.word()).show_ui(ui, |ui| {
        for (key, value) in [("viewer", Role::Viewer), ("editor", Role::Editor), ("owner", Role::Owner)] {
            let r = ui.selectable_value(role, value, value.word());
            mark(ui, &format!("{name}:{key}"), r);
        }
    });
    mark(ui, name, r.response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_shows_the_clock_and_other_days_include_the_date() {
        let at = Local { y: 2026, mo: 12, d: 2, h: 14, mi: 5, s: 0 };
        assert_eq!(when(at, Some(Local { h: 20, ..at })), "14:05");
        assert_eq!(when(at, Some(Local { d: 3, ..at })), "2 дек 14:05");
        assert_eq!(when(at, Some(Local { y: 2027, ..at })), "2 дек 14:05");
    }

    #[test]
    fn six_chips_and_the_rest_including_things_omitted_by_the_server() {
        assert_eq!(chip_cut(0, 0), (0, None));
        assert_eq!(chip_cut(6, 0), (6, None));
        assert_eq!(chip_cut(7, 0), (6, Some("ещё 1".into())));
        assert_eq!(chip_cut(20, 3), (6, Some("ещё 17".into())));
    }

    #[test]
    fn the_invitation_is_visible_once_and_stays_out_of_status() {
        let mut world = World::new();
        let mut c = Collab::default();
        c.admin_done_count = 1;
        c.admin_done = Some((true, "Приглашение готово".into(), Some("TEST-CODE".into())));
        world.insert_resource(c);
        assert!(!client::status(&world).to_string().contains("TEST-CODE"));
        let mut a = Admin::default();
        a.update(&mut world);
        assert_eq!(a.code.as_deref(), Some("TEST-CODE"));
        world.insert_resource(Windows { admin: Some(a), connected: true, ..Default::default() });
        let status = client::status(&world);
        assert_eq!(status["srvwin"]["invite_shown"], true);
        assert!(!status.to_string().contains("TEST-CODE"));
        let mut reopened = Admin::default();
        reopened.update(&mut world);
        assert!(reopened.code.is_none());
    }

    #[test]
    fn long_lists_scroll_within_the_window_at_each_scale() {
        let mut world = World::new();
        let mut c = Collab::default();
        let mut j = Journal::default();
        let mut a = Admin::default();
        let mut people = super::super::proto::People::default();
        for seq in 1..=40 {
            let name = format!("Александр Александрович {seq}");
            people.users.push(UserInfo { name: name.clone(), role: Role::Editor, online: false,
                blocked: false, last_seen: 1_700_000_000, changes: seq });
            j.rows.insert(seq, JournalEntry { seq, at: 1_700_000_000, user: name, what: "Правка карты ".repeat(24),
                things: vec![super::super::proto::ThingRef { key: NetKey::Ent(seq), label: "Свет ".repeat(16) }],
                more: 0, reverts: None });
        }
        c.people = Some(people);
        world.insert_resource(c);
        for scale in [1.0, 1.25, 1.5] {
            let ctx = egui::Context::default();
            theme::setup(&ctx);
            let icons = crate::icons::load(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0) / scale);
            for _ in 0..3 {
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |_| {
                    theme::take_marks(&ctx);
                    j.show(&world, &ctx);
                    a.show(world.resource::<Collab>(), &icons, &ctx);
                }).textures_delta.clear();
            }
            for (id, limit) in [("together_journal", 420.0), ("together_admin", 520.0)] {
                let rect = ctx.memory(|m| m.area_rect(egui::Id::new(id))).unwrap();
                assert!(screen.contains_rect(rect) && rect.width() <= limit + 1.0, "{scale} {id} {rect:?}");
            }
            for mark in ["journal:thing:0:0", "admin:invite:go", "admin:role:0"] {
                assert!(theme::marked(&ctx, mark).is_some(), "{scale} {mark}");
            }
            assert!(theme::marked(&ctx, "journal:thing:39:0").is_none());
            assert!(theme::marked(&ctx, "admin:role:39").is_none());
        }
    }
}
