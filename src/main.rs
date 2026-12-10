// A release build is a window program: no console pops up when it is started from Explorer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod arrange;
mod assets;
mod drop;
mod lang;
mod fgd;
mod gameobj;
mod phy;
mod prefab;
mod bg;
mod brush;
mod bsp;
mod litbsp;
mod openings;
mod cutout;
mod modelcut;
mod tunnel;
mod shapecut;
mod freecut;
mod figure;
mod polyblock;
mod roundblock;
mod lightcheck;
mod lamp;
mod lit;
mod mapclip;
mod litbake;
mod litcheck;
mod litglow;
mod brushedit;
mod refusal;
mod stick;
mod reshape;
mod join;
mod edgestrip;
mod repeat;
mod pivot;
mod brushes;
mod build;
mod buildjob;
mod buildnav;
mod lessons;
mod catalog;
mod findwords;
mod content;
mod kit;
mod carry;
mod cmds;
mod mouse;
mod collab;
mod control;
mod crashcopy;
mod doc;
mod editor;
mod faces;
mod ground;
mod groundgrid;
mod hidden;
mod daylight;
mod discord;
mod env;
mod eyes;
mod foliage;
mod populate;
mod listen;
mod icons;
mod input;
mod kv;
mod layers;
mod license;
mod limits;
mod log;
mod material;
mod minimap;
mod modes;
mod model;
mod outline;
mod owner;
mod perf;
mod pick;
mod mapname;
mod plainbuild;
mod proplight;
mod shortmat;
mod gameview;
mod gaps;
mod bounds;
mod heightmap;
mod visgroups;
mod foreign;
mod leak;
mod ready;
mod cubemaps;
mod decal;
mod render;
mod names;
mod opt;
mod cordon;
mod scene;
mod settings;
mod sound;
mod stock;
mod tagger;
mod terrain;
mod textblock;
mod things;
mod outputs;
mod mech;
mod mechcount;
mod mechfix;
mod mechpair;
mod mechset;
mod mechspin;
mod mechzone;
mod modeldoor;
mod ladder;
mod mirror;
mod screen;
mod rope;
mod sculpt;
mod blockwall;
mod water;
mod groundsel;
mod groundadd;
mod groundsize;
mod points;
mod shape;
mod objhist;
mod road;
mod disp_stale;
mod disp_make;
mod disp_new;
mod paint;
mod autopaint;
mod shapes;
mod sky3d;
mod slots;
mod erosion;
mod trail;
mod texture;
mod thumbq;
mod idle;
mod tabs;
mod tools;
mod ui;
mod vfs;
mod work;
mod world;
mod world_ui;
mod zones;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::app::{AppExit, ScheduleRunnerPlugin};
use bevy::asset::embedded_asset;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::{ExitCondition, PresentMode};
use bevy::winit::WinitPlugin;

use actions::{Action, Actions};
use assets::Lib;
use catalog::Catalog;
use editor::{EntRoot, Ents, History, Selection, ViewState, WorldPart};
use layers::Layer;
use render::WfMaterial;
use scene::{Scene, SharedProgress};

#[derive(Resource)]
pub struct Cli {
    pub offscreen: bool,
    bench: Option<(f32, Option<PathBuf>)>,
    pub control_port: Option<u16>,
    pub shots_dir: PathBuf,
}

#[derive(Resource)]
pub struct AppPaths(pub scene::Paths);

/// Named viewpoints from the generator's shot list: key, Source eye position, pitch and yaw.
#[derive(Resource, Default)]
pub struct Places(pub Vec<(String, [f32; 3], [f32; 2])>);

pub const PLACE_NAMES: &[(&str, &str)] = &[
    ("hamlet_o1", "Хутор — сверху"),
    ("hamlet_street", "Хутор — улица"),
    ("hamlet_chapel_in", "Часовня"),
    ("crypt_approach", "Склеп — вход"),
    ("crypt_hall_mid", "Склеп — зал"),
    ("mill_o0", "Мельница"),
    ("bridge_hill", "Мост"),
    ("fort_road", "Форт — дорога"),
    ("fort_yard", "Форт — двор"),
    ("camp_b_o0", "Лагерь у леса"),
    ("camp_e_o0", "Лагерь Железного Зуба"),
    ("baggage_o0", "Брошенный обоз"),
    ("field_o0", "Вдовье поле"),
    ("hill_o0", "Холм"),
    ("ruins_approach", "Руины"),
    ("cave_mouth_far", "Пещера — вход"),
    ("cave_hall1", "Пещера — зал"),
    ("roadside_o0", "Придорожье"),
];

pub fn place_label(key: &str) -> &str {
    PLACE_NAMES.iter().find(|(k, _)| *k == key).map(|(_, l)| *l).unwrap_or(key)
}

#[derive(Resource)]
pub struct Loader {
    pub map: String,
    pub prog: SharedProgress,
    result: Arc<Mutex<Option<anyhow::Result<Scene>>>>,
    pub started: Instant,
    first: bool,
    /// Frames since the scene was read; the build after them holds the window for a moment.
    placing: u8,
}

#[derive(Resource, Default)]
pub struct Loaded {
    pub done: bool,
    pub at: Option<Instant>,
    pub load_s: f32,
    pub error: Option<String>,
    pub park_failed: bool,
}

#[derive(Component)]
pub struct MainCam;

#[derive(Resource, Clone, Copy)]
pub struct CamCtl {
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    /// Current flying velocity, for smooth starts and stops.
    pub vel: Vec3,
}

#[derive(Resource, Default)]
struct BenchState {
    started: Option<Instant>,
    frames: Vec<f32>,
}

#[derive(Resource)]
pub struct Autosave {
    pub every: Duration,
    pub last: Instant,
    pub revision: u64,
    pub file: PathBuf,
    pub last_written: Option<Instant>,
}

/// A copy of unsaved work left by an editor that did not close cleanly, found when the map was opened.
#[derive(Resource)]
pub struct Restore {
    pub file: PathBuf,
    pub age_min: u64,
    /// The copy was made against the map exactly as it is on disk: its changes can be put back over it.
    /// Otherwise the map has changed since and the copy can only be opened as a map of its own.
    pub same: bool,
    pub states: Vec<(u64, Option<doc::Ent>)>,
    pub solids: Vec<doc::SolidState>,
    pub world: Vec<(String, String)>,
    /// Keys and outputs of brush entities of the map, before and as the copy has them.
    pub heads: Vec<(u64, doc::Head, doc::Head)>,
    /// How many changes the copy itself says it holds, for a copy of another state of the map.
    pub said: usize,
}

impl Restore {
    pub fn count(&self) -> usize {
        if self.same { self.states.len() + self.solids.len() + self.world.len() + self.heads.len() } else { self.said }
    }
}

/// Called from the panic hook and after an error exit: unsaved work goes to the crash copy.
pub fn crash_autosave() {
    crashcopy::write_now("после сбоя");
}

/// The graphics driver took the device away (seen as nvlddmkm «Graphics Exception» with several editors and
/// compilers on one card). Bevy's default quits without a word and without the panic hook, so the crash copy
/// is written here first.
fn on_render_error(error: &bevy::render::error_handler::RenderError, main: &mut World, _render: &mut World) -> bevy::render::error_handler::RenderErrorPolicy {
    wlog!("СБОЙ видеокарты: {:?} {}; {}", error.ty, error.description, app::version::line());
    crashcopy::write_now("после сбоя видеокарты");
    main.write_message(AppExit::error());
    bevy::render::error_handler::RenderErrorPolicy::StopRendering
}

fn usage() -> ! {
    eprintln!(
        "rusty-hammer [<map.vmf>] [--mount <mount.cfg>] [--gmod <GarrysMod dir>]\n\
         \x20 --version | --build-id   print the version line or the bare build identifier and exit\n\
         \x20 without a map: the start screen; with --control, --headless or a shot: the Widows Field working copy\n\
         \x20 --wf   the Widows Field working copy (prepared by edits.py open when missing)\n\
         \x20 --start   the start screen even with --control\n\
         \x20 --control <port>   accept JSON commands on 127.0.0.1:<port> (0 = any free port)\n\
         \x20 --headless   no window; use with --control\n\
         \x20 --hidden   real window, but not shown\n\
         \x20 --shot <out.png> --pos x y z --ang pitch yaw   render one frame offscreen and exit\n\
         \x20 --shotlist <file>   lines: <out.png> x y z pitch yaw (Source coordinates)\n\
         \x20 --size W H   shot size (default 1600 900)\n\
         \x20 --bench <seconds> [--bench-out <file>]   offscreen frame-time run along a path\n\
         \x20 --stats   load only and print counts\n\
         \x20 --serve <map.vmf> [--port N] [--bind ADDR] [--code CODE]   shared editing server, no window"
    );
    std::process::exit(2)
}

/// Started from a terminal, a window program has no stdout; borrow the parent's console so
/// `--control`/`--headless` output and usage errors still show up there.
#[cfg(windows)]
fn attach_parent_console() {
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: plain Win32 call; fails harmlessly when there is no parent console or one is attached
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    #[cfg(windows)]
    attach_parent_console();
    {
        // the shared-editing server alone: no window, no graphics, no data folder of its own
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|a| a == "--serve") {
            #[cfg(feature = "licensed")]
            license::require_cli("--serve");
            std::process::exit(collab::headless::run_headless(&args[1..]));
        }
        // read by the publishing and install scripts, which name their folders by it
        match args.first().map(String::as_str) {
            Some("--build-id") => {
                println!("{}", app::version::ID);
                return;
            }
            Some("--version") => {
                println!("{}", app::version::line());
                return;
            }
            _ => {}
        }
    }
    bg::init_pool();
    let migration = app::early_init();
    log::init();
    #[cfg(feature = "licensed")]
    license::boot();
    if let Some(from) = &migration.from {
        wlog!("данные перенесены из {}: файлов {}, не скопировано {}", from.display(), migration.files, migration.skipped.len());
    }
    let mut paths = scene::default_paths();
    let mut file_given = false;
    let mut want_wf = false;
    let mut want_start = false;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut shots = Vec::new();
    let mut shot_out: Option<PathBuf> = None;
    let mut pos = None;
    let mut ang = None;
    let mut bench = None;
    let mut bench_out = None;
    let mut stats = false;
    let mut control: Option<u16> = None;
    let mut headless = false;
    let mut hidden = false;
    let (mut cli_mount, mut cli_gmod) = (None, None);
    let mut size = (1600u32, 900u32);
    let mut i = 0;
    let f = |s: &String| s.parse::<f32>().unwrap_or_else(|_| usage());
    while i < args.len() {
        match args[i].as_str() {
            "--mount" => {
                paths.mount_cfg = PathBuf::from(args.get(i + 1).unwrap_or_else(|| usage()));
                cli_mount = Some(paths.mount_cfg.clone());
                i += 2;
            }
            "--gmod" => {
                paths.gmod = PathBuf::from(args.get(i + 1).unwrap_or_else(|| usage()));
                cli_gmod = Some(paths.gmod.clone());
                i += 2;
            }
            "--shot" => {
                shot_out = Some(PathBuf::from(args.get(i + 1).unwrap_or_else(|| usage())));
                i += 2;
            }
            "--pos" if i + 3 < args.len() => {
                pos = Some([f(&args[i + 1]), f(&args[i + 2]), f(&args[i + 3])]);
                i += 4;
            }
            "--ang" if i + 2 < args.len() => {
                ang = Some((f(&args[i + 1]), f(&args[i + 2])));
                i += 3;
            }
            "--shotlist" => {
                let p = args.get(i + 1).unwrap_or_else(|| usage());
                let txt = std::fs::read_to_string(p).unwrap_or_else(|e| {
                    eprintln!("{p}: {e}");
                    std::process::exit(2)
                });
                for line in txt.lines() {
                    let t: Vec<&str> = line.split_whitespace().collect();
                    if t.len() >= 6 && !t[0].starts_with('#') {
                        let n = |k: usize| t[k].parse::<f32>().unwrap_or(0.0);
                        shots.push((PathBuf::from(t[0]), [n(1), n(2), n(3)], [n(4), n(5)]));
                    }
                }
                i += 2;
            }
            "--bench" => {
                bench = Some(f(args.get(i + 1).unwrap_or_else(|| usage())));
                i += 2;
            }
            "--control" => {
                control = Some(args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or_else(|| usage()));
                i += 2;
            }
            "--headless" => {
                headless = true;
                i += 1;
            }
            "--hidden" => {
                hidden = true;
                i += 1;
            }
            "--bench-out" => {
                bench_out = Some(PathBuf::from(args.get(i + 1).unwrap_or_else(|| usage())));
                i += 2;
            }
            "--size" if i + 2 < args.len() => {
                size = (f(&args[i + 1]) as u32, f(&args[i + 2]) as u32);
                i += 3;
            }
            "--stats" => {
                stats = true;
                i += 1;
            }
            "--light-check" => {
                #[cfg(feature = "licensed")]
                license::require_cli("--light-check");
                lightcheck::run(&args[i + 1..]);
                return;
            }
            "--inspect-material" => {
                #[cfg(feature = "licensed")]
                license::require_cli("--inspect-material");
                let m = args.get(i + 1).unwrap_or_else(|| usage());
                inspect_material(&paths.mount_cfg, &paths.gmod, m);
                return;
            }
            "--inspect-model" => {
                #[cfg(feature = "licensed")]
                license::require_cli("--inspect-model");
                let m = args.get(i + 1).unwrap_or_else(|| usage());
                inspect_model(&paths.mount_cfg, &paths.gmod, m);
                return;
            }
            "--wf" => {
                want_wf = true;
                i += 1;
            }
            "--start" => {
                want_start = true;
                i += 1;
            }
            "-h" | "--help" => usage(),
            a if !a.starts_with("--") => {
                paths.vmf = PathBuf::from(a);
                file_given = true;
                i += 1;
            }
            _ => usage(),
        }
    }
    if let Some(out) = shot_out {
        let p = pos.unwrap_or_else(|| usage());
        let (pitch, yaw) = ang.unwrap_or((0.0, 0.0));
        shots.push((out, p, [pitch, yaw]));
    }

    // a run without a window has no key screen: it works only with a valid permit
    #[cfg(feature = "licensed")]
    if stats || headless || bench.is_some() || !shots.is_empty() {
        license::require_cli("запуск без окна");
    }
    if stats {
        let prog = Arc::new(Mutex::new(scene::Progress::default()));
        let la = scene::LoadArgs { vmf: paths.vmf.clone(), mount_cfg: paths.mount_cfg.clone(), gmod: paths.gmod.clone() };
        match scene::load(&la, prog, None) {
            Ok(s) => println!("{:#?}", s.stats),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
        return;
    }

    let places = read_places(&paths.shots_json);
    let bench = bench.map(|secs| (secs, bench_out));
    let offscreen = headless || bench.is_some() || !shots.is_empty();
    // scripted runs without a file keep opening the working copy, as they always did
    #[allow(unused_mut)]
    let mut empty = !file_given && !want_wf && (want_start || (!offscreen && control.is_none()));
    // without access only the key screen is up; a map named on the command line waits for the key
    #[cfg(feature = "licensed")]
    if !license::ok() {
        if file_given {
            license::open_later(paths.vmf.clone());
        }
        empty = true;
    }
    lang::install();
    let initial_settings = settings::Settings::load();
    app::project::set_cli(cli_mount, cli_gmod);
    let mut projects = app::project::ProjectState::default();
    let loader = if empty {
        Loader::idle()
    } else {
        let l = app::project::locate(&paths, &paths.vmf);
        let c = app::project::content(&l);
        projects.pending = Some((l, c.key.clone()));
        spawn_loader(&paths, paths.vmf.clone(), None, Some(c), None, true)
    };
    let mut actions = Actions::new(Duration::from_secs(if offscreen { 8 } else { 3 }));
    for (path, pos, ang) in shots.drain(..) {
        actions.push(Action::Shot { path, pos: Some(pos), ang: Some(ang), width: Some(size.0), height: Some(size.1), even: false });
    }
    if offscreen && control.is_none() && bench.is_none() {
        actions.push(Action::Quit);
    }
    let control_port = match control {
        Some(port) => match control::start(port, actions.sender()) {
            Ok(p) => {
                wlog!("порт управления 127.0.0.1:{p}");
                Some(p)
            }
            Err(e) => {
                wlog!("порт управления 127.0.0.1:{port} не открыт: {e}");
                std::process::exit(1)
            }
        },
        None => None,
    };
    input::arm(control_port.is_some());
    let shots_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("shots")))
        .unwrap_or_else(|| PathBuf::from("shots"));
    let autosave_dir = std::env::var_os("WF_AUTOSAVE_DIR").map(PathBuf::from).unwrap_or_else(|| catalog::cache_dir().join("autosave"));
    crashcopy::init(autosave_dir);
    // a window keeps the tab list unless another window already does
    tabs::claim(!offscreen);
    let autosave_file = crashcopy::file_for(&paths.vmf);

    let mut app = App::new();
    let default_sampler = render::sampler();
    let image_plugin = ImagePlugin {
        default_sampler: match default_sampler {
            bevy::image::ImageSampler::Descriptor(d) => d,
            _ => unreachable!(),
        },
    };
    if offscreen {
        app.add_plugins(
            DefaultPlugins
                .set(image_plugin)
                .set(TaskPoolPlugin { task_pool_options: TaskPoolOptions::with_num_threads(bg::workers()) })
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(DefaultPlugins.set(image_plugin).set(TaskPoolPlugin { task_pool_options: TaskPoolOptions::with_num_threads(bg::workers()) }).set(WindowPlugin {
            primary_window: Some(Window {
                title: if input::port_only() { format!("{} — {}", app::NAME, input::MARK) } else { app::NAME.into() },
                // WF_SCALE stands in for the Windows display scaling, to check the editor at 125 % or 150 %
                // WF_WINDOW=2560x1440 sets the window size in pixels for the same kind of check
                resolution: {
                    let (w, h) = std::env::var("WF_WINDOW").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))).unwrap_or((1600, 900));
                    match std::env::var("WF_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
                        Some(f) => {
                            let f = f.clamp(0.5, 3.0);
                            let px = |v: u32| if std::env::var_os("WF_WINDOW").is_some() { v } else { (v as f32 * f) as u32 };
                            bevy::window::WindowResolution::new(px(w), px(h)).with_scale_factor_override(f)
                        }
                        None => (w, h).into(),
                    }
                },
                present_mode: PresentMode::AutoVsync,
                visible: !hidden,
                // a check's window comes up behind the window someone works in
                focused: !input::port_only(),
                ..default()
            }),
            close_when_requested: false,
            ..default()
        }));
    }
    app.insert_resource(bevy::render::error_handler::RenderErrorHandler(on_render_error));
    embedded_asset!(app, "wf.wgsl");
    embedded_asset!(app, "wf_prepass.wgsl");
    lit::add(&mut app);
    daylight::add(&mut app);
    groundgrid::add(&mut app);
    litcheck::add(&mut app);
    litglow::add(&mut app);
    eyes::add(&mut app);
    populate::add(&mut app);
    foliage::add(&mut app);
    listen::add(&mut app);
    world::add(&mut app);
    sky3d::add(&mut app);
    zones::add(&mut app);
    outline::add(&mut app);
    brushes::add(&mut app);
    mech::add(&mut app);
    ladder::add_systems(&mut app);
    faces::add(&mut app);
    build::add(&mut app);
    lessons::add(&mut app);
    terrain::add(&mut app);
    sculpt::add(&mut app);
    water::add(&mut app);
    groundsel::add(&mut app);
    groundsize::add(&mut app);
    groundadd::add(&mut app);
    shape::add(&mut app);
    bounds::add(&mut app);
    leak::add(&mut app);
    ready::add(&mut app);
    heightmap::add(&mut app);
    visgroups::add(&mut app);
    foreign::add(&mut app);
    decal::add(&mut app);
    disp_make::add(&mut app);
    disp_new::add(&mut app);
    paint::add(&mut app);
    autopaint::add(&mut app);
    shapes::add(&mut app);
    erosion::add(&mut app);
    trail::add(&mut app);
    input::add(&mut app);
    collab::client::add(&mut app);
    collab::room::add(&mut app);
    collab::content::add(&mut app);
    collab::srvwin::add(&mut app);
    perf::add(&mut app);
    if !offscreen {
        idle::add(&mut app);
    }
    app::add(&mut app);
    app.add_systems(Startup, move |world: &mut World| app::startup(world, empty));
    app.init_resource::<brushes::BrushViewRev>();
    app.add_plugins(MaterialPlugin::<WfMaterial>::default())
        .add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default())
        .insert_resource(ClearColor(Color::srgb(0.47, 0.52, 0.57)))
        .insert_resource(loader)
        .insert_resource(Cli { offscreen, bench, control_port, shots_dir })
        .insert_resource(sound::Sounds::with_dirs(vec![paths.wf.join("build/out/scripts")]))
        .insert_resource(AppPaths(paths))
        .insert_resource(projects)
        .insert_resource(places)
        .insert_resource(actions)
        .insert_resource(CamCtl { yaw: 0.0, pitch: 0.0, speed: 600.0, vel: Vec3::ZERO })
        .insert_resource(initial_settings)
        .init_resource::<env::EnvState>()
        .init_resource::<minimap::Minimap>()
        .init_resource::<drop::Dropping>()
        .init_resource::<tools::Groups>()
        .init_resource::<tools::Clip>()
        .init_resource::<tools::Figures>()
        .init_resource::<tools::StrokeState>()
        .insert_resource(Autosave { every: Duration::from_secs(180), last: Instant::now(), revision: 0, file: autosave_file, last_written: None })
        .insert_resource(Loaded { done: empty, ..default() })
        .init_resource::<BenchState>()
        .init_resource::<Ents>()
        .init_resource::<Selection>()
        .init_resource::<History>()
        .init_resource::<objhist::ObjHist>()
        .init_resource::<ViewState>()
        .init_resource::<hidden::HideSteps>()
        .init_resource::<work::Finder>()
        .init_resource::<work::Problems>()
        .init_resource::<mech::Preview>()
        .add_systems(Startup, setup_camera)
        .add_systems(Update, (poll_loader, catalog_poll, catalog::thumb_driver, actions::run_actions, autosave, apply_visibility, minimap::drive).chain())
        .add_systems(Update, settings::apply.after(poll_loader))
        .add_systems(Update, assets::reload_materials_on_setting.after(settings::apply).after(actions::run_actions))
        .add_systems(Update, refit_overview.after(poll_loader))
        .add_systems(Update, hidden::reconcile.after(actions::run_actions))
        .add_systems(Update, editor::trim_history.after(actions::run_actions))
        .add_systems(Update, drop::tick.after(actions::run_actions))
        .add_systems(Update, mapclip::watch.before(actions::run_actions))
        .add_systems(Update, collab::client::observe_history.after(actions::run_actions).before(editor::trim_history))
        .add_systems(Last, objhist_on_exit.after(crate::drop::on_exit))
        .add_systems(Last, (settings::auto_preset, settings::limit).chain())
        .add_systems(PostUpdate, ui::draw_selection);
    if offscreen {
        app.add_systems(Update, bench_driver.after(poll_loader));
    } else {
        ui::add(&mut app);
        limits::add(&mut app);
        opt::add(&mut app);
        cordon::add(&mut app);
        rope::add(&mut app);
        buildjob::add(&mut app);
        buildnav::add(&mut app);
    content::add(&mut app);
    kit::add(&mut app);
    repeat::add(&mut app);
    pivot::add(&mut app);
    // a check driven through the control port leaves the owner's Discord alone
    if control_port.is_none() {
        discord::add(&mut app);
    }
    #[cfg(feature = "licensed")]
    license::add(&mut app);
    }
    // an error exit is never the owner's choice (lost device, failed load): unsaved work goes to the crash copy
    let failed = app.run().is_error();
    discord::shutdown();
    // the next window to start keeps the tab list
    tabs::release();
    if failed {
        crash_autosave();
    } else {
        crashcopy::end_session();
    }
}

/// The things' histories go to disk before the editor stops.
fn objhist_on_exit(world: &mut World) {
    if world.get_resource::<Messages<bevy::app::AppExit>>().is_some_and(|m| !m.is_empty()) {
        objhist::shutdown(world);
    }
}

fn read_places(path: &Path) -> Places {
    let Ok(t) = std::fs::read_to_string(path) else { return Places::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { return Places::default() };
    let list = v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (key, _) in PLACE_NAMES {
        if let Some(s) = list.iter().find(|s| s["name"].as_str() == Some(key)) {
            let n = |a: &serde_json::Value, k: usize| a[k].as_f64().unwrap_or(0.0) as f32;
            let p = &s["position"];
            let a = &s["angles"];
            // shot positions are at the feet; the view is from eye height
            out.push((key.to_string(), [n(p, 0), n(p, 1), n(p, 2) + 64.0], [n(a, 0), n(a, 1)]));
        }
    }
    Places(out)
}

fn spawn_loader(paths: &scene::Paths, vmf: PathBuf, vfs: Option<Arc<vfs::Vfs>>, content: Option<app::project::Content>, tex_gen: Option<u64>, first: bool) -> Loader {
    let started = Instant::now();
    let prog: SharedProgress = Arc::new(Mutex::new(scene::Progress::default()));
    let result = Arc::new(Mutex::new(None));
    let la = scene::LoadArgs { vmf: vmf.clone(), mount_cfg: paths.mount_cfg.clone(), gmod: paths.gmod.clone() };
    // the working copy is made by the owner-edits script, as 1_open_map does
    let prep = (vmf == paths.edit_vmf() && !vmf.exists()).then(|| (paths.python.clone(), paths.edits_py.clone()));
    {
        let prog = prog.clone();
        let result = result.clone();
        crate::bg::spawn_waited(move || {
            let r = (|| {
                if !license::ok() {
                    anyhow::bail!("нет доступа: ключ не проверен");
                }
                if let Some((py, script)) = prep {
                    prog.lock().unwrap().stage = "Готовлю рабочую копию (edits.py open)".into();
                    let (code, lines) = owner::run(&py, &script, &["open", "--no-launch"]).map_err(|e| anyhow::anyhow!(e))?;
                    for l in &lines {
                        wlog!("[edits] {l}");
                    }
                    if code != 0 {
                        // the script's own last line says why in Russian; a traceback stays in the log
                        let why = lines.iter().rev().find(|l| !l.trim().is_empty() && !l.starts_with(' ') && !l.starts_with("Traceback")).cloned().unwrap_or_default();
                        anyhow::bail!("рабочая копия не собралась: {why}");
                    }
                }
                if !la.vmf.exists() {
                    anyhow::bail!("файл карты не найден: {} — откройте карту через 1_open_map.bat или укажите путь к .vmf", la.vmf.display());
                }
                let vfs = match (vfs, &content) {
                    (Some(v), _) => Some(v),
                    (None, Some(c)) => {
                        prog.lock().unwrap().stage = "Индекс контента проекта".into();
                        Some(Arc::new(app::project::build_vfs(c).map_err(|e| anyhow::anyhow!(e))?))
                    }
                    (None, None) => None,
                };
                if vfs.is_none() && !la.mount_cfg.exists() {
                    anyhow::bail!("не найден mount.cfg: {} — без него не найти модели и текстуры", la.mount_cfg.display());
                }
                if vfs.is_none() && !la.gmod.is_dir() {
                    anyhow::bail!("не найдена папка Garry's Mod: {} — укажите её ключом --gmod", la.gmod.display());
                }
                let mut s = scene::load(&la, prog.clone(), vfs)?;
                s.batch.tex_gen = tex_gen;
                Ok(s)
            })();
            if let Err(e) = &r {
                prog.lock().unwrap().failed = Some(e.to_string());
            }
            prog.lock().unwrap().finished = true;
            *result.lock().unwrap() = Some(r);
        });
    }
    Loader { map: vmf.display().to_string(), prog, result, started, first, placing: 0 }
}

impl Loader {
    /// Nothing to load: the start screen.
    fn idle() -> Loader {
        Loader { map: String::new(), prog: Arc::new(Mutex::new(scene::Progress::default())), result: Arc::new(Mutex::new(None)), started: Instant::now(), first: true, placing: 0 }
    }
}

/// Starts loading another file (or the same one again); the current map stays on screen until it is ready.
/// Another file than the one open is a fresh start: its own camera place and autosave.
pub fn start_reload(world: &mut World, vmf: PathBuf) {
    actions::drop_picture(world);
    let (content, vfs) = app::project::prepare(world, &vmf);
    let first = !world.get_resource::<editor::Editor>().is_some_and(|e| app::recent::same_path(&e.doc.path, &vmf));
    if first {
        app::retarget_autosave(world, &vmf);
    }
    // an offer was worked out against the map being replaced
    world.remove_resource::<Restore>();
    let tex_gen = vfs.as_ref().and_then(|_| world.get_resource::<Lib>().map(|l| l.tex_gen()));
    let loader = spawn_loader(&world.resource::<AppPaths>().0, vmf, vfs, Some(content), tex_gen, first);
    world.insert_resource(loader);
    *world.resource_mut::<Loaded>() = Loaded::default();
}

fn inspect_material(mount: &std::path::Path, gmod: &std::path::Path, mat: &str) {
    let vfs = vfs::Vfs::new(&vfs::read_mount_cfg(mount), gmod);
    let vmt = material::vmt_path(mat);
    println!("vmt: {vmt} origin={:?} source={:?}", vfs.origin(&vmt), vfs.source_of(&vmt));
    let d = material::resolve(&vfs, mat);
    println!("{d:#?}");
    for (label, path, xf) in [("base", d.base.as_deref(), d.xf1), ("base2", d.base2.as_deref(), d.xf2)] {
        let Some(p) = path else { continue };
        let bytes = vfs.read(p);
        let hdr = bytes.as_deref().and_then(texture::vtf_size);
        let gpu = bytes.as_deref().map(texture::load);
        let gpu_s = match &gpu {
            None => "missing".to_string(),
            Some(Ok(t)) => format!("{:?} src={}x{} gpu={}x{}", t.src_format, t.src_width, t.src_height, t.width, t.height),
            Some(Err(texture::TexError::Unsupported(f))) => format!("unsupported {f:?}"),
            Some(Err(texture::TexError::Parse(e))) => format!("parse error: {e}"),
        };
        println!("{label}: {p} origin={:?} source={:?} vtf_header={hdr:?} decoded=({gpu_s})", vfs.origin(p), vfs.source_of(p));
        if label == "base" {
            if let Some((w, h)) = hdr {
                let (su, sv) = xf.map(|m| ((m[0] * m[0] + m[1] * m[1]).sqrt(), (m[3] * m[3] + m[4] * m[4]).sqrt())).unwrap_or((1.0, 1.0));
                let rep_u = (w as f32 * 0.25) / su.max(1e-6);
                let rep_v = (h as f32 * 0.25) / sv.max(1e-6);
                println!("  expected_world_repeat_at_scale_0.25: raw=({:.2}, {:.2}) with_xf=({:.2}, {:.2})", w as f32 * 0.25, h as f32 * 0.25, rep_u, rep_v);
            }
        }
    }
    if let Some(s) = d.seamless_scale {
        println!("  seamless_scale={s} -> source_world_repeat={:.2} units (editor currently uses brush uaxis/vaxis instead)", 1.0 / s);
    }
}

fn inspect_model(mount: &std::path::Path, gmod: &std::path::Path, path: &str) {
    let vfs = vfs::Vfs::new(&vfs::read_mount_cfg(mount), gmod);
    let p = vfs::normalize(path);
    println!("{p}: origin={} source={:?}", vfs.origin(&p).unwrap_or_else(|| "not found".into()), vfs.source_of(&p));
    if let Some(mdl) = vfs.read(&p) {
        if mdl.get(0..4) == Some(b"IDST") && mdl.len() >= 152 {
            let v3 = |o: usize| [0, 4, 8].map(|k| f32::from_le_bytes([mdl[o + k], mdl[o + k + 1], mdl[o + k + 2], mdl[o + k + 3]]));
            let (hlo, hhi) = (v3(104), v3(116));
            let (vlo, vhi) = (v3(128), v3(140));
            let ext = |a: [f32; 3], b: [f32; 3]| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            println!("source_mdl_header: hull_min={hlo:?} hull_max={hhi:?} hull_ext={:?}", ext(hlo, hhi));
            println!("source_mdl_header: view_bbmin={vlo:?} view_bbmax={vhi:?} view_ext={:?}", ext(vlo, vhi));
        }
    }
    let base = p.strip_suffix(".mdl").unwrap_or(&p);
    if let Some(shape) = vfs.read(&format!("{base}.phy")).and_then(|b| phy::parse(&b)) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for pt in shape.hulls.iter().flatten() {
            let s = scene::to_source(Vec3::from_array(*pt) * 39.37008);
            for k in 0..3 {
                lo[k] = lo[k].min(s[k]);
                hi[k] = hi[k].max(s[k]);
            }
        }
        if lo[0] <= hi[0] {
            println!("source_phy_hull: pieces={} mass={:.2} min={lo:?} max={hi:?} ext={:?}", shape.hulls.len(), shape.mass, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
        }
    }
    match model::load(&vfs, &p) {
        Err(model::ModelError::Missing(w)) => println!("missing {w}"),
        Err(model::ModelError::Parse(e)) => println!("parse error: {e}"),
        Ok(m) => {
            let (mut alo, mut ahi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for sm in &m.meshes {
                for pt in &sm.pos {
                    for k in 0..3 {
                        alo[k] = alo[k].min(pt[k]);
                        ahi[k] = ahi[k].max(pt[k]);
                    }
                }
            }
            println!("static_prop={} physics_only={} skins={} lods={} tris={}", m.static_prop, m.physics_only, m.skins, m.lods, m.tris);
            if alo[0] <= ahi[0] {
                println!("render_vvd_combined: min={alo:?} max={ahi:?} ext={:?}", [ahi[0] - alo[0], ahi[1] - alo[1], ahi[2] - alo[2]]);
            }
            for (i, sm) in m.meshes.iter().enumerate() {
                let (lo, hi) = sm.pos.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))));
                println!("mesh {i}: {} verts, {} tris, min {lo:?} max {hi:?}", sm.pos.len(), sm.idx.len() / 3);
                for cands in &sm.materials {
                    let found = cands.iter().find(|c| vfs.exists(&material::vmt_path(c)));
                    let base = found.and_then(|c| material::resolve(&vfs, c).base);
                    let tex = base.as_ref().map(|b| match vfs.read(b).map(|bytes| texture::load(&bytes)) {
                        None => "missing".to_string(),
                        Some(Ok(t)) => format!("{:?} {}x{}", t.src_format, t.src_width, t.src_height),
                        Some(Err(texture::TexError::Unsupported(f))) => format!("unsupported {f:?}"),
                        Some(Err(texture::TexError::Parse(e))) => e,
                    });
                    println!("  material {cands:?} -> {found:?}, base {base:?}: {tex:?}");
                }
            }
        }
    }
}

fn setup_camera(mut commands: Commands, cli: Res<Cli>, mut images: ResMut<Assets<Image>>) {
    let proj = Projection::Perspective(PerspectiveProjection { fov: 62f32.to_radians(), near: 4.0, far: 60000.0, ..default() });
    let mut e = commands.spawn((
        Camera3d::default(),
        proj,
        Tonemapping::None,
        Transform::from_xyz(0.0, 2000.0, 0.0).looking_to(Vec3::NEG_Z, Vec3::Y),
        env::main_layers(),
        MainCam,
    ));
    if cli.offscreen {
        // without a window the main view still renders, so shots find warm pipelines;
        // the format matches the window swap chain and the shot targets
        let (w, h) = if cli.bench.is_some() { (1920, 1080) } else { (64, 64) };
        let img = Image::new_target_texture(w, h, TextureFormat::Bgra8UnormSrgb, None);
        e.insert(RenderTarget::Image(images.add(img).into()));
    }
}

pub fn place_camera(tf: &mut Transform, ctl: &mut CamCtl, pos: Vec3, src_pitch: f32, src_yaw: f32) {
    let d = scene::view_dir(src_pitch, src_yaw);
    ctl.yaw = (-d.x).atan2(-d.z);
    ctl.pitch = d.y.clamp(-1.0, 1.0).asin();
    tf.translation = pos;
    tf.rotation = Quat::from_euler(EulerRot::YXZ, ctl.yaw, ctl.pitch, 0.0);
}

fn poll_loader(world: &mut World) {
    if world.resource::<Loaded>().done {
        return;
    }
    // one frame with the last stage named, so the loading screen does not freeze on «Готово»
    let ready = world.resource::<Loader>().result.lock().unwrap().as_ref().is_some_and(|r| r.is_ok());
    if ready && world.resource::<Loader>().placing < 3 {
        let mut l = world.resource_mut::<Loader>();
        l.placing += 1;
        let mut g = l.prog.lock().unwrap();
        g.stage = "Расставляю объекты на сцене".into();
        g.done = 0;
        g.total = 0;
        return;
    }
    let Some(r) = world.resource::<Loader>().result.lock().unwrap().take() else { return };
    let (started, first) = {
        let l = world.resource::<Loader>();
        (l.started, l.first)
    };
    let mut loaded = Loaded { done: true, at: Some(Instant::now()), load_s: started.elapsed().as_secs_f32(), error: None, park_failed: false };
    // access may have ended while the map was loading; the map still open stays the one that can be saved
    if !license::ok() && world.get_resource::<editor::Editor>().is_some() {
        wlog!("загрузка отброшена: нет доступа");
        loaded.error = None;
        *world.resource_mut::<Loaded>() = loaded;
        return;
    }
    let r = if license::ok() { r } else { Err(anyhow::anyhow!("нет доступа: ключ не проверен")) };
    let scene = match r {
        Ok(s) => s,
        Err(e) => {
            wlog!("ошибка загрузки: {e}");
            loaded.error = Some(e.to_string());
            *world.resource_mut::<Loaded>() = loaded;
            let cli = world.resource::<Cli>();
            if cli.offscreen && cli.control_port.is_none() {
                world.write_message(AppExit::error());
            }
            return;
        }
    };
    if let Err(e) = tabs::leaving(world, &scene.doc.path) {
        wlog!("переключение вкладки отменено: {e}");
        tabs::load_failed();
        if let Some(old) = world.get_resource::<editor::Editor>().map(|ed| ed.doc.path.clone()) {
            world.resource_mut::<Loader>().map = old.display().to_string();
            if world.contains_resource::<Autosave>() {
                app::retarget_autosave(world, &old);
            }
        }
        if let Some(mut p) = world.get_resource_mut::<app::project::ProjectState>() {
            p.pending = None;
        }
        if let Some(mut s) = world.get_resource_mut::<app::Session>() {
            s.opening = None;
            s.error = None;
        }
        loaded.error = Some(e);
        loaded.park_failed = true;
        *world.resource_mut::<Loaded>() = loaded;
        return;
    }
    let t = Instant::now();
    // the previous map, if any
    let old: Vec<Entity> = world.query_filtered::<Entity, Or<(With<WorldPart>, With<EntRoot>)>>().iter(world).collect();
    for e in old {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
    let Scene { doc, terrain, vfs, batch, world: parts, world_bvh, water_bvh, spawn, stats, brush_boxes, brushes: brush_set, relief } = scene;
    world.insert_resource(work::BrushBoxes(brush_boxes, Vec::new()));
    // another project's content: the library of loaded models and textures starts over
    if world.get_resource::<Lib>().is_none_or(|l| !Arc::ptr_eq(&l.vfs, &vfs)) {
        let mut lib = world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<WfMaterial>>();
                Lib::new(vfs.clone(), &mut images, &mut meshes, &mut mats)
            })
        });
        lib.relief_applied = relief;
        world.insert_resource(lib);
    }
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<WfMaterial>>();
                let _s = info_span!("load_upload").entered();
                lib.upload(batch, &mut images, &mut meshes, &mut mats);
            })
        });
        lib.stats = stats;
        let missing = lib.mats[scene::MISSING_MODEL_MAT].clone();
        let _s = info_span!("load_world_parts").entered();
        for (m, key) in parts {
            let mat = lib.mats.get(&key.0).cloned().unwrap_or_else(|| missing.clone());
            let (mesh, aabb) = render::make_world_mesh(m);
            let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
            let layer = layers::of_world(&key.0);
            let zone = brushes::zone_faces(&key.0);
            let e = world.spawn((Mesh3d(h), MeshMaterial3d(mat), Transform::IDENTITY, aabb, WorldPart(layer), brushes::WorldChunk(key))).id();
            if zone {
                world.entity_mut(e).insert(brushes::ZoneFaces);
            }
        }
    });
    drop::map_replaced(world);
    // a screen of the last map waiting for its camera: the id may name another brush in this one
    if let Some(mut u) = world.get_resource_mut::<ui::UiState>() {
        u.thing.camera_for = None;
    }
    world.insert_resource(editor::Editor { doc, world_bvh, water_bvh, revision: 0, saved_revision: 0, touched: HashSet::new(), found: std::collections::HashMap::new(), unrecorded: None, forget: Vec::new(), recorded: HashSet::new(), opened_recorded: None });
    world.insert_resource(Ents::default());
    world.insert_resource(Selection::default());
    world.insert_resource(work::Finder::default());
    world.insert_resource(work::Problems::default());
    world.insert_resource(History::default());
    repeat::forget();
    pivot::forget();
    faces::forget(world);
    world.insert_resource(hidden::HideSteps::default());
    world.resource_mut::<ViewState>().hidden.clear();
    editor::read_recorded(world);
    info_span!("load_spawn_all").in_scope(|| editor::spawn_all(world));
    info_span!("load_brushes").in_scope(|| brushes::install(world, brush_set));
    info_span!("load_terrain").in_scope(|| terrain::install(world, terrain));
    {
        let mut a = world.resource_mut::<Autosave>();
        a.revision = 0;
        a.last = Instant::now();
    }
    let ents = world.resource::<Ents>().roots.len();
    wlog!("на сцене: {ents} точечных объектов, сборка {:.2} с", t.elapsed().as_secs_f32());
    {
        let l = world.resource::<Loader>();
        let mut g = l.prog.lock().unwrap();
        let t0 = *g.t0.get_or_insert(l.started);
        g.timings.push(("Сцена собрана (главный поток)".into(), t0.elapsed().as_secs_f32()));
        g.timings.push((format!("сборка на главном потоке {:.2} с", t.elapsed().as_secs_f32()), t0.elapsed().as_secs_f32()));
    }
    info_span!("load_groups").in_scope(|| tools::load_groups(world));
    info_span!("load_objhist").in_scope(|| objhist::load(world));
    minimap::cancel(world);
    {
        let mut m = world.resource_mut::<minimap::Minimap>();
        m.image = None;
        m.rendered_rev = None;
    }
    minimap::try_disk(world);
    crashcopy::clear(crashcopy::Clear::Replaced);

    if first {
        // the shot list belongs to the generator's map; any other map is looked at as a whole
        let wf = app::mode_of(world, &world.resource::<editor::Editor>().doc.path) == app::MapMode::WorkingCopy;
        let place = if wf { world.resource::<Places>().0.first().cloned() } else { None };
        let whole = overview(world).and_then(|(lo, hi)| Some((lo, hi, frame_overview(world, lo, hi)?)));
        let refit = if spawn.is_none() && place.is_none() { whole.map(|(lo, hi, _)| (lo, hi)) } else { None };
        let mut q = world.query_filtered::<&mut Transform, With<MainCam>>();
        let mut ctl = *world.resource::<CamCtl>();
        if let Ok(mut tf) = q.single_mut(world) {
            match (spawn, place, whole) {
                (Some((p, pitch, yaw)), _, _) => place_camera(&mut tf, &mut ctl, p, pitch, yaw),
                (None, Some((_, p, a)), _) => place_camera(&mut tf, &mut ctl, Vec3::from_array(scene::to_bevy32(p)), a[0], a[1]),
                (None, None, Some((_, _, (p, a)))) => place_camera(&mut tf, &mut ctl, Vec3::from_array(scene::to_bevy32(p)), a[0], a[1]),
                _ => place_camera(&mut tf, &mut ctl, Vec3::new(0.0, 2000.0, 0.0), 30.0, 0.0),
            }
        }
        *world.resource_mut::<CamCtl>() = ctl;
        if let Some((lo, hi)) = refit {
            let placed = world.query_filtered::<&Transform, With<MainCam>>().single(world).ok().copied();
            let view = world.resource::<ui::UiState>().view_rect;
            if let Some(placed) = placed {
                world.insert_resource(Refit { lo, hi, view, placed, until: Instant::now() + Duration::from_secs(3) });
            }
        }
    }
    let map_models: HashSet<String> = world.resource::<Ents>().pick.values().filter_map(|p| p.model.clone()).collect();
    if !world.contains_resource::<Catalog>() {
        let py = world.resource::<AppPaths>().0.python.clone();
        let tools = world.resource::<AppPaths>().0.edits_py.parent().map(Path::to_path_buf).unwrap_or_default();
        world.insert_resource(Catalog::new(&py, &tools, &map_models));
    }
    // a cached catalogue is ready at once, so catalog_poll never sees it change
    if world.resource::<Catalog>().ready() {
        editor::relayer(world);
    }
    if first {
        tabs::arrived(world);
    }
    // a shared map's copy is the server's, not something to put old work back over
    if first && !collab::active(world) {
        check_autosave(world);
    }
    *world.resource_mut::<Loaded>() = loaded;
}

/// The box of the whole map for the first view: brushes and terrain, without tool brushes (sky shell, clips)
/// and the 3D sky room, which lies far from the playable part. None for a map with nothing of the kind.
fn overview(world: &World) -> Option<([f32; 3], [f32; 3])> {
    let sky = sky3d::room_box(world);
    let in_sky = |lo: [f64; 3], hi: [f64; 3]| sky.is_some_and(|(a, b)| (0..3).all(|k| lo[k] >= a[k] - 1.0 && hi[k] <= b[k] + 1.0));
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for i in world.get_resource::<brushes::Brushes>()?.info.values() {
        let g = &i.geo;
        if g.tools || g.lo == g.hi || in_sky(g.lo, g.hi) {
            continue;
        }
        for k in 0..3 {
            lo[k] = lo[k].min(g.lo[k]);
            hi[k] = hi[k].max(g.hi[k]);
        }
    }
    (lo[0] <= hi[0]).then(|| (lo.map(|v| v as f32), hi.map(|v| v as f32)))
}

/// Eye and pitch/yaw that show the box whole in the 3D view as it is laid out now.
fn frame_overview(world: &mut World, lo: [f32; 3], hi: [f32; 3]) -> Option<([f32; 3], [f32; 2])> {
    let mut q = world.query_filtered::<(&Camera, &Projection), With<MainCam>>();
    let (size, fov) = q.single(world).ok().map(|(c, p)| (c.logical_viewport_size(), if let Projection::Perspective(p) = p { p.fov } else { 62f32.to_radians() }))?;
    let size = size.unwrap_or(Vec2::new(1600.0, 900.0));
    // the 3D view is what the panels leave of the window; the camera itself spans the whole window
    let view = world.resource::<ui::UiState>().view_rect.map(|r| (Vec2::new(r.min.x, r.min.y), Vec2::new(r.max.x, r.max.y))).unwrap_or((Vec2::ZERO, size));
    Some(frame_box(lo, hi, fov, size, view))
}

/// A first overview placed while the 3D view still had the layout of the screen before (the start screen has
/// no side panels): framed again once the map's own panels are up, unless the camera was moved meanwhile.
#[derive(Resource)]
pub(crate) struct Refit {
    lo: [f32; 3],
    hi: [f32; 3],
    view: Option<bevy_egui::egui::Rect>,
    placed: Transform,
    until: Instant,
}

fn refit_overview(world: &mut World) {
    let Some(r) = world.get_resource::<Refit>() else { return };
    let (lo, hi, was, placed, until) = (r.lo, r.hi, r.view, r.placed, r.until);
    let now_tf = world.query_filtered::<&Transform, With<MainCam>>().single(world).ok().copied();
    if Instant::now() > until || now_tf != Some(placed) {
        world.remove_resource::<Refit>();
        return;
    }
    let view = world.resource::<ui::UiState>().view_rect;
    if view == was {
        return;
    }
    let Some((p, a)) = frame_overview(world, lo, hi) else { return };
    let mut ctl = *world.resource::<CamCtl>();
    let mut q = world.query_filtered::<&mut Transform, With<MainCam>>();
    let Ok(mut tf) = q.single_mut(world) else { return };
    place_camera(&mut tf, &mut ctl, Vec3::from_array(scene::to_bevy32(p)), a[0], a[1]);
    let placed = *tf;
    *world.resource_mut::<CamCtl>() = ctl;
    let mut r = world.resource_mut::<Refit>();
    r.view = view;
    r.placed = placed;
}

/// Eye and Source pitch/yaw for a view from the south-west, 40° down, at which the box's centre lands in the
/// middle of `view` (window pixels, y down) and every corner inside it, for a camera with vertical `fov`
/// spanning a window of `size`. The view is off the window's centre (panels on one side), so the eye is
/// moved sideways rather than turned: the angles stay the same for every map.
fn frame_box(lo: [f32; 3], hi: [f32; 3], fov: f32, size: Vec2, view: (Vec2, Vec2)) -> ([f32; 3], [f32; 2]) {
    let (pitch, yaw) = (40.0f32, 45.0f32);
    let (p, y) = (pitch.to_radians(), yaw.to_radians());
    let c = Vec3::from_array([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0));
    let f = Vec3::new(p.cos() * y.cos(), p.cos() * y.sin(), -p.sin());
    let r = Vec3::new(y.sin(), -y.cos(), 0.0);
    let u = r.cross(f);
    let ty = (fov / 2.0).tan();
    let tx = ty * size.x / size.y.max(1.0);
    // the view's middle and half size in normalised device units (y up); a little margin so the map does not touch the edges
    let ndc = |px: f32, len: f32| px / len.max(1.0) * 2.0 - 1.0;
    let (ax, bx) = (ndc(view.0.x, size.x), ndc(view.1.x, size.x));
    let (ay, by) = (-ndc(view.1.y, size.y), -ndc(view.0.y, size.y));
    let (mx, my) = ((ax + bx) / 2.0, (ay + by) / 2.0);
    let (hx, hy) = (((bx - ax) / 2.0 * 0.9).max(0.1), ((by - ay) / 2.0 * 0.9).max(0.1));
    let mut d = 256.0f32;
    for i in 0..8 {
        let q = Vec3::from_array([0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] })) - c;
        let (x, yv, z) = (q.dot(r), q.dot(u), q.dot(f));
        // with the eye moved by -m·t·d sideways, a corner at depth d + z lands at x / (t (d + z)) + m d / (d + z)
        d = d.max((x - mx * tx * z).abs() / (hx * tx) - z).max((yv - my * ty * z).abs() / (hy * ty) - z).max(64.0 - z);
    }
    let eye = c - f * d - r * (mx * tx * d) - u * (my * ty * d);
    (eye.to_array(), [pitch, yaw])
}

/// What it takes to turn one state of a map into another, as edits.
pub struct Changes {
    pub states: Vec<(u64, Option<doc::Ent>)>,
    pub solids: Vec<doc::SolidState>,
    /// Keys and outputs of brush entities, before and after.
    pub heads: Vec<(u64, doc::Head, doc::Head)>,
    pub world: Vec<(String, String)>,
    /// The build areas' block as the copy has it, when it differs from the map's.
    pub cordons: Option<Option<String>>,
}

impl Changes {
    pub fn count(&self) -> usize {
        self.states.len() + self.solids.len() + self.heads.len() + self.world.len() + usize::from(self.cordons.is_some())
    }
}

/// What `auto` — the same map with unsaved work over it — changes in `cur`. `world_kv` are the world keys
/// the copy holds.
pub fn changes_between(auto: &doc::Doc, cur: &doc::Doc, world_kv: Vec<(String, String)>) -> Changes {
    let mut states = Vec::new();
    for (id, e) in auto.points() {
        if cur.get(id) != Some(e) {
            if cur.get(id).is_some() && !cur.is_point(id) {
                continue;
            }
            states.push((id, Some(e.clone())));
        }
    }
    let auto_ids: HashSet<u64> = auto.points().map(|(id, _)| id).collect();
    for (id, _) in cur.points() {
        if !auto_ids.contains(&id) {
            states.push((id, None));
        }
    }
    // brushes, with the entity each one belongs to; a brush entity the map lacks comes as a new one
    let mut solids: Vec<doc::SolidState> = Vec::new();
    for (id, owner) in auto.solids() {
        let text = auto.solid(id).map(str::to_string);
        if cur.solid(id).map(str::to_string) == text {
            continue;
        }
        let owner = match owner {
            &doc::SolidOwner::Entity(e) if !cur.has_slot(e) => doc::SolidOwner::New { id: e, kv: auto.owner_kv(owner).unwrap_or_default(), conn: auto.owner_conn(owner) },
            o => o.clone(),
        };
        solids.push((id, text, owner));
    }
    let auto_solids: HashSet<u64> = auto.solids().map(|(id, _)| id).collect();
    for (id, owner) in cur.solids() {
        if !auto_solids.contains(&id) {
            solids.push((id, None, owner.clone()));
        }
    }
    // a brush entity of the map whose keys or outputs changed while its brushes stayed
    let heads: Vec<(u64, doc::Head, doc::Head)> = auto
        .heads()
        .into_iter()
        .filter(|(id, _)| cur.has_slot(*id) && cur.is_brush_ent(*id))
        .filter_map(|(id, h)| cur.head(id).filter(|b| *b != h).map(|b| (id, b, h)))
        .collect();
    let world = world_kv.into_iter().filter(|(k, v)| cur.world_key(k).as_deref() != Some(v.as_str())).collect();
    let cordons = Some(auto.cordons_text()).filter(|c| *c != cur.cordons_text());
    Changes { states, solids, heads, world, cordons }
}

/// Puts changes worked out by [`changes_between`] over the open map as one undo step.
pub fn lay_back(world: &mut World, label: &str, c: Changes) -> Result<usize, String> {
    let n = c.count();
    // a material no brush of the saved map has is not loaded: without this the brushes that come back have
    // no faces
    let mats: std::collections::BTreeSet<String> = c
        .solids
        .iter()
        .filter_map(|(_, t, _)| t.as_deref())
        .flat_map(|t| t.lines())
        .filter_map(|l| {
            let p: Vec<&str> = l.split('"').collect();
            (p.len() >= 5 && p[1] == "material").then(|| p[3].to_string())
        })
        .collect();
    for m in &mats {
        brushes::ensure_material(world, m);
    }
    let from = world.resource::<editor::History>().undo.len();
    let r = (|| {
        if !c.states.is_empty() || !c.solids.is_empty() {
            editor::apply_mixed(world, label, c.states, c.solids)?;
        }
        if !c.heads.is_empty() {
            editor::apply_full(world, label, Vec::new(), c.heads, None)?;
        }
        for (k, v) in c.world {
            editor::apply_world_key(world, label, &k, v)?;
        }
        if let Some(after) = c.cordons {
            let mut ed = world.resource_mut::<editor::Editor>();
            let before = ed.doc.cordons_text();
            ed.doc.set_cordons(after.clone());
            ed.revision += 1;
            world.resource_mut::<editor::History>().undo.push(editor::Group { label: label.to_string(), cordons: Some((before, after)), ..Default::default() });
        }
        Ok::<(), String>(())
    })();
    // whatever went in is one step: one Ctrl+Z takes all of it back
    let mut h = world.resource_mut::<editor::History>();
    if h.undo.len() > from + 1 {
        let rest: Vec<editor::Group> = h.undo.drain(from + 1..).collect();
        let g = &mut h.undo[from];
        for r in rest {
            g.changes.extend(r.changes);
            g.solids.extend(r.solids);
            g.forget.extend(r.forget);
            g.world.extend(r.world);
            g.heads.extend(r.heads);
            g.shells.extend(r.shells);
            g.groups.extend(r.groups);
            if r.cordons.is_some() {
                g.cordons = r.cordons;
            }
        }
    }
    r.map(|()| n)
}

/// Nothing of this document is left to offer back: it was saved or undone to its file (`discarded` false),
/// or the owner chose to throw the changes away (then the copy is set aside as .discarded.vmf).
pub fn drop_autosave(_world: &mut World, discarded: bool) {
    crashcopy::clear(if discarded { crashcopy::Clear::Discarded } else { crashcopy::Clear::Saved });
}

/// Copies of unsaved work left by editors that are gone are offered back when their map is opened: the
/// newest one made against the map as it is on disk first, then one made against another state of it.
pub fn check_autosave(world: &mut World) {
    let Some(ed) = world.get_resource::<editor::Editor>() else { return };
    let doc_path = ed.doc.path.clone();
    let stem = doc_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    // builds before per-editor copies wrote one <map>.autosave.vmf
    let legacy = [format!("{}.autosave.vmf", catalog::copy_key(&stem, &doc_path)), format!("{}.autosave.vmf", world.resource::<AppPaths>().0.map_name)];
    let found = crashcopy::find(&doc_path, &legacy);
    if found.is_empty() {
        return;
    }
    let map_time = std::fs::metadata(&doc_path).and_then(|m| m.modified()).ok();
    let mut other: Option<Restore> = None;
    for f in found {
        let age_min = f.modified.elapsed().map(|e| e.as_secs() / 60).unwrap_or(0);
        let ed = world.resource::<editor::Editor>();
        let (auto, id) = match crashcopy::load(&f.file, &ed.doc) {
            // the map already holds work laid back from its tab: a copy left by another window was made
            // without it, and laying it over would undo that work, so it opens as a map of its own
            crashcopy::Kept::Same(_, id) if ed.doc.is_dirty() => {
                if other.is_none() {
                    other = Some(Restore { file: f.file, age_min, same: false, states: Vec::new(), solids: Vec::new(), world: Vec::new(), heads: Vec::new(), said: id.changes });
                }
                continue;
            }
            crashcopy::Kept::Same(auto, id) => (auto, id),
            crashcopy::Kept::Other { said, marked } => {
                // an unmarked copy older than the map is what the map was before it was saved
                if !marked && f.legacy && map_time.is_none_or(|m| f.modified <= m) {
                    continue;
                }
                if other.is_none() {
                    other = Some(Restore { file: f.file, age_min, same: false, states: Vec::new(), solids: Vec::new(), world: Vec::new(), heads: Vec::new(), said });
                }
                continue;
            }
            crashcopy::Kept::Unreadable => {
                wlog!("копия несохранённой работы {} не читается — пропускаю", f.file.display());
                continue;
            }
        };
        let Changes { states, solids, heads, world: world_keys, .. } = changes_between(&auto, &ed.doc, id.world);
        if states.is_empty() && solids.is_empty() && world_keys.is_empty() && heads.is_empty() {
            crashcopy::remove(&f.file);
            continue;
        }
        wlog!("найдена копия несохранённой работы над этой картой: {} ({} вещей, {} блоков, {} настроек мира)", f.file.display(), states.len(), solids.len(), world_keys.len());
        world.insert_resource(Restore { file: f.file, age_min, same: true, states, solids, world: world_keys, heads, said: id.changes });
        return;
    }
    if let Some(r) = other {
        wlog!("найдена копия несохранённой работы над другим состоянием этой карты: {}", r.file.display());
        world.insert_resource(r);
    }
}

fn catalog_poll(world: &mut World, mut logged: Local<Option<String>>, mut seen: Local<Option<(u64, std::path::PathBuf)>>, mut files_for: Local<Option<(usize, u64, std::path::PathBuf)>>) {
    let Some(was_ready) = world.get_resource::<Catalog>().map(|c| c.ready()) else { return };
    if was_ready {
        // models the mounted content has no file for get no tile; another project's mounts bring them back
        if let Some(vfs) = world.get_resource::<assets::Lib>().map(|l| l.vfs.clone()) {
            // another map changes what is on it, and a model on the map is kept even without a file
            let path = world.get_resource::<editor::Editor>().map(|e| e.doc.path.clone()).unwrap_or_default();
            let key = (std::sync::Arc::as_ptr(&vfs) as usize, world.resource::<Catalog>().loads, path);
            if *files_for != Some(key.clone()) {
                *files_for = Some(key);
                let models: HashSet<String> = world.get_resource::<Ents>().map(|e| e.pick.values().filter_map(|p| p.model.clone()).collect()).unwrap_or_default();
                let mut c = world.resource_mut::<Catalog>();
                c.set_installed(&vfs);
                c.refresh_on_map(&models);
                c.drop_missing(&vfs);
            }
        }
        // placing, deleting or opening another map changes which models are on it
        let now = world.get_resource::<editor::Editor>().map(|e| (e.revision, e.doc.path.clone()));
        if now.is_some() && *seen != now {
            let first = seen.is_none();
            *seen = now;
            if !first {
                let models: HashSet<String> = world.get_resource::<Ents>().map(|e| e.pick.values().filter_map(|p| p.model.clone()).collect()).unwrap_or_default();
                world.resource_mut::<Catalog>().refresh_on_map(&models);
            }
        }
        let idle = world.resource::<Catalog>().tag_state == catalog::TagState::Idle;
        if idle {
            if let Some(vfs) = world.get_resource::<assets::Lib>().map(|l| l.vfs.clone()) {
                world.resource_mut::<Catalog>().start_tagging(vfs);
            }
        } else {
            world.resource_mut::<Catalog>().poll_tagging();
        }
        return;
    }
    if world.resource::<Catalog>().export_done() {
        let map_models: HashSet<String> = world.get_resource::<Ents>().map(|e| e.pick.values().filter_map(|p| p.model.clone()).collect()).unwrap_or_default();
        world.resource_mut::<Catalog>().poll_export(&map_models);
    }
    if world.resource::<Catalog>().ready() {
        *logged = None;
        editor::relayer(world);
        wlog!("каталог: {} моделей", world.resource::<Catalog>().items.len());
    } else if let catalog::LoadState::Failed(e) = &world.resource::<Catalog>().state {
        // the state stays Failed until «Повторить»: one line per failure, not per frame
        if logged.as_deref() != Some(e.as_str()) {
            wlog!("каталог не собран: {e}");
            *logged = Some(e.clone());
        }
    } else {
        *logged = None;
    }
}

/// Keeps the crash copy in step with the document: a snapshot of the unsaved changes for the background
/// writer, and no copy at all once nothing is unsaved.
fn autosave(world: &mut World, mut seen: Local<Option<(u64, u64)>>, mut snapped: Local<Option<Instant>>, mut gave: Local<Option<Instant>>) {
    // in shared editing the server keeps every change; a crash copy of the local copy would only offer
    // stale work against the next map that comes
    if collab::active(world) {
        return;
    }
    // copies thrown by «Набросать» hang in the air until the fall ends: the crash copy waits for it
    if world.get_resource::<drop::Dropping>().is_some_and(|d| d.active()) {
        return;
    }
    let Some(ed) = world.get_resource::<editor::Editor>() else { return };
    let now = (ed.revision, ed.doc.epoch);
    let mut file = None;
    if *seen != Some(now) {
        if !ed.doc.is_dirty() {
            *seen = Some(now);
            crashcopy::clear(crashcopy::Clear::Saved);
            tabs::clean(&ed.doc.path);
        } else if snapped.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            // the snapshot clones every changed brush: twice a second at most while a stroke changes them each frame
            *seen = Some(now);
            *snapped = Some(Instant::now());
            file = Some(crashcopy::snapshot(&ed.doc));
        }
    }
    // the map's file changed under the editor, so the copy cannot be rebuilt from it: the whole map is
    // rendered here instead, which holds a frame on a big map
    let every = world.resource::<Autosave>().every;
    if crashcopy::wants_full() && gave.is_none_or(|t| t.elapsed() >= every) {
        *gave = Some(Instant::now());
        crashcopy::give_full(&world.resource::<editor::Editor>().doc);
    }
    let written = crashcopy::written_at();
    let mut a = world.resource_mut::<Autosave>();
    if let Some(f) = file {
        a.file = f;
    }
    if a.last_written != written {
        a.last_written = written;
    }
}

/// What is drawn: layer switches, the only-my-edits filter and the foliage distance; hidden entities keep
/// their own state, selected ones always show. What is not drawn is not picked either.
fn apply_visibility(
    mut tick: Local<u32>,
    mut view: ResMut<ViewState>,
    sel: Res<Selection>,
    ents: Res<Ents>,
    cam: Query<&Transform, (With<MainCam>, Without<EntRoot>)>,
    mut q: Query<(&EntRoot, &Transform, &mut Visibility), Without<WorldPart>>,
    mut wq: Query<(&WorldPart, &mut Visibility, Option<&brushes::ZoneFaces>), Without<EntRoot>>,
) {
    *tick += 1;
    let fading = view.foliage_distance > 0.0;
    if !view.is_changed() && !sel.is_changed() && !ents.is_changed() && !(fading && *tick % 8 == 0) {
        return;
    }
    let Ok(c) = cam.single() else { return };
    let d2 = view.foliage_distance * view.foliage_distance;
    let mut culled = HashSet::new();
    for (root, tf, mut vis) in &mut q {
        if view.hidden.contains(&root.id) {
            continue;
        }
        let layer = ents.layer.get(&root.id).copied().unwrap_or(Layer::Other);
        let show = !ents.backstage.contains(&root.id) && sel.ids.contains(&root.id)
            || (!ents.backstage.contains(&root.id) && !view.layers_off.contains(&layer)
                && (!view.only_mine || ents.mine.contains(&root.id))
                && !(fading && layer.is_foliage() && tf.translation.distance_squared(c.translation) > d2));
        if !show {
            culled.insert(root.id);
        }
        let want = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
    let quiet = view.zones_quiet();
    for (wp, mut vis, zone) in &mut wq {
        let want = if view.layers_off.contains(&wp.0) || (quiet && zone.is_some()) { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
    }
    if culled != view.culled {
        view.bypass_change_detection().culled = culled;
    }
}

fn bench_driver(
    cli: Res<Cli>,
    loaded: Res<Loaded>,
    time: Res<Time>,
    mut st: ResMut<BenchState>,
    mut cam: Query<&mut Transform, With<MainCam>>,
    mut ctl: ResMut<CamCtl>,
    ents: Res<Ents>,
    mut exit: MessageWriter<AppExit>,
    lit: Res<lit::Lit>,
) {
    let Some((secs, out)) = &cli.bench else { return };
    let Some(at) = loaded.at else { return };
    if !loaded.done || at.elapsed() < Duration::from_secs(8) || lit.busy() {
        return;
    }
    let Ok(mut tf) = cam.single_mut() else { return };
    let started = *st.started.get_or_insert_with(Instant::now);
    let t = started.elapsed().as_secs_f32();
    if t > 0.5 {
        st.frames.push(time.delta_secs());
    }
    // fly over the hamlet, the field and the mill at walking height and above
    let path: [([f32; 3], f32, f32); 6] = [
        ([-1494.0, -10732.0, 60.0], 0.0, 2.0),
        ([1550.0, -10542.0, 300.0], 10.0, 60.0),
        ([-300.0, -1900.0, 600.0], 10.0, 80.0),
        ([6528.0, 3136.0, 200.0], 5.0, 45.0),
        ([9740.0, 10160.0, 100.0], 5.0, -105.0),
        ([-8905.0, 10769.0, 700.0], 5.0, 90.0),
    ];
    let u = (t / secs).clamp(0.0, 0.9999) * (path.len() - 1) as f32;
    let k = u.floor() as usize;
    let a = path[k];
    let b = path[k + 1];
    let w = u - k as f32;
    let lerp = |x: f32, y: f32| x + (y - x) * w;
    let p = [lerp(a.0[0], b.0[0]), lerp(a.0[1], b.0[1]), lerp(a.0[2], b.0[2])];
    place_camera(&mut tf, &mut ctl, Vec3::from_array(scene::to_bevy32(p)), lerp(a.1, b.1), lerp(a.2, b.2));
    if t >= *secs {
        let mut v = st.frames.clone();
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len().max(1);
        let avg = v.iter().sum::<f32>() / n as f32;
        let p99 = v[((n as f32 * 0.99) as usize).min(n - 1)];
        let worst = v.last().copied().unwrap_or(0.0);
        let s = format!(
            "bench 1920x1080 offscreen: {} frames in {:.1} s, avg {:.2} ms ({:.0} fps), p99 {:.2} ms, worst {:.2} ms; load {:.1} s; point entities {}\n",
            v.len(),
            secs,
            avg * 1000.0,
            1.0 / avg.max(1e-6),
            p99 * 1000.0,
            worst * 1000.0,
            loaded.load_s,
            ents.roots.len()
        );
        eprint!("{s}");
        if let Some(o) = out {
            let _ = std::fs::write(o, &s);
        }
        exit.write(AppExit::Success);
    }
}
