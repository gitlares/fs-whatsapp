//! Desktop entry point.

use fs_whats::{app, backend, paths, settings, single_instance};

use clap::Parser;
use fs_whats::settings::WindowSettings;
mod file_picker;
mod resident;

/// A fast, native WhatsApp client.
#[derive(Debug, Parser)]
#[command(name = "fs-whats", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Control>,
    /// Log more from the WhatsApp library.
    #[arg(short, long)]
    verbose: bool,
    /// Start in the tray without opening a window, when the tray is available
    /// and FS Whats keeps running in the background. For login autostart.
    #[arg(long)]
    start_hidden: bool,

    /// Start with offline sample chats.
    #[cfg(feature = "demo")]
    #[arg(long)]
    demo: bool,

    /// Prepare an offline, scripted tour. Press Space to play or replay it.
    #[cfg(feature = "demo")]
    #[arg(long, conflicts_with = "demo_page")]
    demo_tour: bool,

    /// Start the tour automatically after this many milliseconds.
    #[cfg(feature = "demo")]
    #[arg(long, requires = "demo_tour", value_name = "MS")]
    demo_tour_delay: Option<u64>,

    /// Save pointer and shortcut timing for video captions (demo tour only).
    #[cfg(feature = "demo")]
    #[arg(long, requires = "demo_tour", value_name = "PATH")]
    demo_tour_events: Option<std::path::PathBuf>,

    /// Which tour to play: `launch` (41 seconds), `whats-new` (what 0.16
    /// added, 86 seconds), `calls` (39 seconds; `FS_WHATS_DEMO_CALL_FEEDS`
    /// puts video clips in its call tiles) or `whats-new-21` (what 0.21
    /// added, 49 seconds). `FS_WHATS_DEMO_FONT=inter` draws any tour in the
    /// bundled Inter.
    #[cfg(feature = "demo")]
    #[arg(
        long,
        requires = "demo_tour",
        value_name = "NAME",
        default_value = "launch",
        value_parser = clap::builder::PossibleValuesParser::new(fs_whats::demo::tour::Script::NAMES),
    )]
    demo_tour_script: String,

    /// Play the tour at once on a virtual clock, save every frame as a PNG in
    /// this directory, and quit when it ends.
    #[cfg(feature = "demo")]
    #[arg(
        long,
        requires = "demo_tour",
        conflicts_with = "demo_tour_delay",
        value_name = "DIR"
    )]
    demo_tour_frames: Option<std::path::PathBuf>,

    /// Frames per second for `--demo-tour-frames` (default 30).
    #[cfg(feature = "demo")]
    #[arg(long, requires = "demo_tour_frames", value_name = "FPS", value_parser = clap::value_parser!(u32).range(1..=120))]
    demo_fps: Option<u32>,

    /// Demo view: `chat`, `phone-menu`, `empty`, `settings`, `login`,
    /// `pair`, `shortcuts`, `about`, `info`, `mention`, `voice-presence`, `light`, or a comma-separated
    /// mix such as `chat,light`.
    #[cfg(feature = "demo")]
    #[arg(long)]
    demo_page: Option<String>,

    /// Save the demo window as a PNG and exit. Implies `--demo`.
    #[cfg(feature = "demo")]
    #[arg(long, value_name = "PATH")]
    demo_shot: Option<std::path::PathBuf>,
    /// Screenshot window size as WxH logical points.
    #[arg(long, value_name = "WxH")]
    demo_size: Option<String>,

    /// A number, a `wa.me` link, or a `whatsapp://` URI naming the chat to
    /// open. Brings the running copy's window forward on that chat.
    #[arg(value_name = "TARGET")]
    target: Option<String>,

    /// Delay before taking the screenshot, in milliseconds.
    #[cfg(feature = "demo")]
    #[arg(long, value_name = "MS", default_value_t = 1500)]
    demo_shot_delay: u64,

    /// Hold a synthetic pointer at `X,Y` (logical points) to capture hover
    /// states in demo screenshots without moving the real cursor.
    #[cfg(feature = "demo")]
    #[arg(long, value_name = "X,Y")]
    demo_hover: Option<String>,
}

#[derive(Debug, clap::Subcommand)]
enum Control {
    /// Reload palettes in an already-running FS Whats without showing its window.
    ReloadThemes,
    /// Quit an already-running FS Whats, which closing its window leaves in the tray.
    Quit,
}

impl Control {
    /// The request the running copy is sent.
    fn verb(&self) -> &'static str {
        match self {
            Control::ReloadThemes => "reload-themes",
            Control::Quit => "quit",
        }
    }
}

/// The exit code and the line for stderr after `command` was sent. Quitting
/// when nothing runs is what was asked for, so it succeeds quietly; a copy
/// too old to take the request is left running, with a pointer to its tray.
fn control(command: &Control, sent: single_instance::Sent) -> (i32, Option<String>) {
    use single_instance::Sent;
    match (command, sent) {
        (_, Sent::Taken) | (Control::Quit, Sent::NotRunning) => (0, None),
        (Control::ReloadThemes, Sent::NotRunning) => (
            1,
            Some("FS Whats is not running, so there are no themes to reload.".to_owned()),
        ),
        (Control::ReloadThemes, Sent::Older) => (
            1,
            Some("The running FS Whats is too old to reload themes from the command line.".to_owned()),
        ),
        (Control::Quit, Sent::Older) => (
            1,
            Some(
                "The running FS Whats is too old to quit from the command line; use Quit in its tray menu."
                    .to_owned(),
            ),
        ),
        (_, Sent::Failed(error)) => (1, Some(format!("Could not reach the running FS Whats: {error}"))),
    }
}

/// Default log filter, used when `RUST_LOG` is unset.
///
/// `fastframe_fonts` logs, once at startup, which installed face draws each
/// script Inter lacks, which is what a report of odd Arabic or CJK text
/// needs first.
fn default_log_filter(verbose: bool) -> &'static str {
    if verbose {
        "info,fs-whats=debug,whatsapp_rust=debug,wacore=debug"
    } else {
        // env_logger treats '/' as a message-regex separator, so it cannot
        // select the literal target Client/AppState here. Enable Client INFO;
        // the protocol redactor reduces every such line to a fixed category.
        "warn,fs-whats=info,fastframe_fonts=info,Client=info"
    }
}

/// Deletes a directory tree when dropped.
struct RemoveOnDrop(std::path::PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn main() -> eframe::Result<()> {
    run()
}

fn run() -> eframe::Result<()> {
    let cli = Cli::parse();
    let discovered = paths::AppDirs::discover();
    // A control command only talks to the running copy: whatever the answer,
    // it never starts FS Whats and never stops a process itself.
    if let Some(command) = &cli.command {
        let (code, message) = control(
            command,
            single_instance::send(&discovered.runtime, command.verb()),
        );
        if let Some(message) = message {
            eprintln!("{message}");
        }
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }
    // A number, a `wa.me` link, or the `whatsapp://` URI the desktop entry
    // passes. Read before the single-instance guard, because it changes the
    // verb: a running copy is asked to open the chat instead of to show.
    let target = cli.target.as_deref().and_then(fs_whats::target::parse);
    // A group invite link names a group, not a number: it opens the invite
    // dialog instead of a chat.
    let invite = cli
        .target
        .as_deref()
        .and_then(fs_whats::safety::group_invite_code);
    if let Some(argument) = cli.target.as_deref()
        && target.is_none()
        && invite.is_none()
    {
        eprintln!("FS Whats cannot read a phone number or group invite link from {argument}");
        std::process::exit(2);
    }
    fs_whats_core::file_request::install(file_picker::present);
    let waker = backend::Waker::default();
    #[cfg(feature = "demo")]
    let demo = cli.demo || cli.demo_shot.is_some() || cli.demo_tour;
    #[cfg(not(feature = "demo"))]
    let demo = false;
    // Keep one linked instance. Demo runs do not participate.
    let instance = if demo {
        None
    } else {
        // A hidden start must not surface a copy that is already running.
        let verb = match (&target, &invite) {
            (Some(request), _) => request.verb(),
            (None, Some(code)) => format!("invite {code}"),
            (None, None) if cli.start_hidden => "ping".to_owned(),
            (None, None) => "show".to_owned(),
        };
        match single_instance::acquire(&discovered.runtime, &waker, &verb) {
            single_instance::Outcome::Only(guard) => Some(guard),
            single_instance::Outcome::Surfaced
                if cli.start_hidden && target.is_none() && invite.is_none() =>
            {
                eprintln!("FS Whats is already running");
                return Ok(());
            }
            single_instance::Outcome::Surfaced => {
                eprintln!(
                    "FS Whats or FastsApp is already running; asked it to {}",
                    if target.is_some() {
                        "open the chat"
                    } else if invite.is_some() {
                        "show the group invite"
                    } else {
                        "show its window"
                    }
                );
                return Ok(());
            }
            single_instance::Outcome::Outdated => {
                eprintln!(
                    "FS Whats is already running, but that copy is too old to open the link; \
                     asked it to show its window instead. Quit it and try again to open the link."
                );
                return Ok(());
            }
            single_instance::Outcome::Unanswered => {
                eprintln!("FS Whats is already running but did not answer");
                return Ok(());
            }
        }
    };
    let default_filter = default_log_filter(cli.verbose);
    // A demo must not create empty FS Whats directories that would prevent a
    // later real launch from adopting the existing FastsApp session.
    let demo_root = demo.then(|| {
        std::env::temp_dir().join(format!(
            "fs-whats-demo-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_millisecond(),
        ))
    });
    let dirs = match &demo_root {
        Some(root) => paths::AppDirs::under(root),
        None => discovered,
    };
    // A demo's folders are throwaway; remove them when the run returns.
    let _demo_root = demo_root.map(RemoveOnDrop);
    if !demo {
        dirs.adopt_previous_names()
            .map_err(|error| eframe::Error::AppCreation(error.into()))?;
    }
    // Do not open logs, settings, or either database unless their parent
    // directories have been created and secured successfully.
    dirs.ensure()
        .map_err(|error| eframe::Error::AppCreation(error.into()))?;
    let logging = fastframe_log::Logging::new("fs-whats", env!("CARGO_PKG_VERSION"))
        .filter(default_filter)
        .panic_log(dirs.panic_log())
        .redact(redact_protocol);
    // Write desktop-session logs to disk. Demo runs use stderr so they do not
    // replace a live session's log.
    let logging = if demo {
        logging
    } else {
        logging.file(dirs.log_file())
    };
    logging
        .init()
        .map_err(|error| eframe::Error::AppCreation(error.into()))?;
    // Moving a single-account setup into its account folder needs the
    // keyring; when it cannot finish, the log says why.
    if !demo && let Err(error) = dirs.adopt_single_account() {
        log::error!("could not move the linked account into its folder: {error}");
        return Err(eframe::Error::AppCreation(error.into()));
    }
    // The name and icon volume mixers show for every sound FS Whats plays or records; set before
    // anything opens or lists a device.
    let _ = fastframe_audio::set_app_info(fastframe_audio::AppInfo {
        name: "FS Whats".into(),
        icon: Some("fs-whats".into()),
    });
    let settings = settings::Settings::load(&dirs.settings_file());
    fs_whats::util::prepare_phone_formats();
    let demo_persistence = demo.then(|| dirs.state.join("window.ron"));

    #[allow(unused_mut)]
    let mut app = if demo {
        app::App::headless(dirs, settings).0
    } else {
        app::App::new(&waker, dirs, settings, app::AppOptions { tray: true })
            .map_err(|error| eframe::Error::AppCreation(error.into()))?
    };
    if let Some(guard) = &instance {
        if let Some(error) = guard.legacy_unavailable() {
            log::info!("not answering launches from 0.15 and earlier: {error}");
        }
        app.set_remote_control(guard);
    }
    // The first launch owns the slot, so no verb reached a running copy and
    // the chat is opened here. The app drains its queue after the frame.
    if let Some(request) = &target {
        app.actions.push(fs_whats::model::Action::StartChat {
            name: request.display_name(),
            id: request.chat.clone(),
            dismiss_dialog: true,
        });
        if let Some(text) = &request.text {
            app.actions.push(fs_whats::model::Action::PrefillComposer {
                chat: request.chat.clone(),
                text: text.clone(),
            });
        }
    }
    if let Some(code) = &invite {
        app.actions.push(fs_whats::model::Action::OpenUrl(format!(
            "https://chat.whatsapp.com/{code}"
        )));
    }
    #[cfg(feature = "demo")]
    if demo {
        fs_whats::demo::populate(&mut app);
        fs_whats::demo::apply_flags(&mut app, cli.demo_page.as_deref());
        // A plain demo wears the sample labels, so the chips and the dots show.
        if cli.demo_page.is_none() && !cli.demo_tour {
            fs_whats::demo::labels_sample(&mut app);
        }
        if cli.demo_tour {
            tour_script(&cli.demo_tour_script).prepare(&mut app);
        }
    }
    #[cfg(feature = "demo")]
    let shot = cli.demo_shot.clone().map(|path| Shot {
        path,
        due: std::time::Instant::now() + std::time::Duration::from_millis(cli.demo_shot_delay),
        asked: false,
        image: Default::default(),
    });
    #[cfg(feature = "demo")]
    let demo_hover = cli.demo_hover.as_deref().and_then(|value| {
        let (x, y) = value.split_once(',')?;
        Some(egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?))
    });
    #[cfg(feature = "demo")]
    let demo_label_menu = cli
        .demo_page
        .as_deref()
        .is_some_and(|page| page.split(',').any(|part| part.trim() == "label-menu"));
    #[cfg(feature = "demo")]
    let demo_popup = cli
        .demo_page
        .as_deref()
        .and_then(fs_whats::demo::page_popup);
    // The link, archive, and tray outlive windows. The shell recreates a
    // window when the tray, a notification, or another launch requests one;
    // without a tray a hidden start shows the window (App::start_hidden).
    // A link asked to be seen, so it overrides a hidden start: the chat it
    // named would otherwise open behind a tray nobody is looking at.
    let start_hidden = start_hidden(cli.start_hidden, target.is_some() || invite.is_some(), demo);
    fastframe_file::mark_ui_thread();
    let waker = app.process_waker();
    resident::run(&mut app, &waker, start_hidden, |app| {
        let repaint = waker.clone();
        // The latest geometry lives in the app waiting in the shell, so
        // a reopened window (menu bar, notification, theme change) uses
        // what the last one remembered, not what the process started
        // with. Demo runs keep their fixed screenshot size.
        // Decided as each window is made: it cannot become transparent
        // later.
        let transparent = {
            fs_whats::backdrop::transparent_window(
                app.palette.vibrant(),
                app.palette.window.a() < 255,
            )
        };
        fs_whats::backdrop::set_window_transparent(transparent);
        let geometry = if demo_persistence.is_some() {
            settings::Geometry::default()
        } else {
            app.settings.window_geometry()
        };
        #[cfg(feature = "demo")]
        let shot = shot.clone();
        #[cfg(feature = "demo")]
        let tour = cli.demo_tour.then(|| {
            fs_whats::demo::tour::Tour::scripted(
                tour_script(&cli.demo_tour_script),
                cli.demo_tour_delay.map(std::time::Duration::from_millis),
                cli.demo_tour_events.clone(),
                cli.demo_tour_frames
                    .clone()
                    .map(|dir| fs_whats::demo::tour::Capture {
                        dir,
                        fps: cli.demo_fps.unwrap_or(30),
                    }),
            )
        });
        eframe::run_native(
            "FS Whats",
            native_options(demo_persistence.clone(), geometry, transparent),
            Box::new(move |cc| {
                install_dock_icon();
                let ctx = cc.egui_ctx.clone();
                repaint.attach(move |delay| ctx.request_repaint_after(delay));
                if let Some(state) = &cc.wgpu_render_state {
                    log::info!("FS Whats renderer: {:?}", state.adapter.get_info().backend);
                }
                app.attach(&cc.egui_ctx);
                Ok(Box::new(Shell {
                    app,
                    transparent,
                    #[cfg(feature = "demo")]
                    shot,
                    #[cfg(feature = "demo")]
                    hover: demo_hover,
                    #[cfg(feature = "demo")]
                    probed: 0,
                    #[cfg(feature = "demo")]
                    open_popup: demo_popup,
                    #[cfg(feature = "demo")]
                    open_label_menu: demo_label_menu,
                    #[cfg(feature = "demo")]
                    tour,
                }))
            }),
        )
    })?;
    drop(instance);
    Ok(())
}

/// Summarises the WhatsApp library's lines, which can quote protocol
/// payloads, into fixed categories.
fn redact_protocol(
    record: &log::Record<'_>,
    message: &str,
) -> Option<std::borrow::Cow<'static, str>> {
    use fs_whats::diagnostics::{is_protocol_target, protocol_summary};
    (is_protocol_target(record.target())
        || is_protocol_target(record.module_path().unwrap_or_default()))
    .then(|| protocol_summary(message))
}

/// Whether the first window starts in the tray.
///
/// A link overrides a hidden start: the chat it named would otherwise open
/// behind a tray nobody is looking at. Demos always open visibly.
fn start_hidden(requested: bool, has_target: bool, demo: bool) -> bool {
    requested && !has_target && !demo
}

/// Parses `--demo-size WxH`.
fn demo_size_arg() -> Option<[f32; 2]> {
    let value = std::env::args()
        .skip_while(|arg| arg != "--demo-size")
        .nth(1)?;
    let (w, h) = value.split_once('x')?;
    Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
}

/// The tour `--demo-tour-script` names; clap has already checked the name.
#[cfg(feature = "demo")]
fn tour_script(name: &str) -> fs_whats::demo::tour::Script {
    fs_whats::demo::tour::Script::from_name(name).unwrap_or_default()
}

fn native_options(
    demo_persistence: Option<std::path::PathBuf>,
    geometry: settings::Geometry,
    transparent: bool,
) -> eframe::NativeOptions {
    let default_size = demo_size_arg().unwrap_or([1180.0, 780.0]);
    let demo = demo_persistence.is_some();
    let viewport = egui::ViewportBuilder::default()
        .with_title(if demo { "FS Whats Demo" } else { "FS Whats" })
        .with_app_id(if demo {
            "fs-whats-demo".to_owned()
        } else {
            "fs-whats".to_owned()
        });
    // The remembered size and position, from the settings, over the default
    // size. Demo runs keep their fixed screenshot size.
    let geometry = if demo {
        settings::Geometry::default()
    } else {
        geometry.restorable()
    };
    let mut viewport = viewport.with_inner_size(geometry.size.unwrap_or(default_size));
    if let Some(origin) = geometry.position {
        viewport = viewport.with_position(origin);
    }
    if geometry.maximized {
        viewport = viewport.with_maximized(true);
    }
    let viewport = viewport
        .with_min_inner_size([720.0, 300.0])
        .with_icon(app_icon())
        // macOS uses a full-size content view under the traffic lights.
        .with_fullsize_content_view(true)
        // Transparent where the Messages theme can show the desktop through
        // its sidebar; every other theme paints the window opaque.
        .with_transparent(transparent)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        .with_decorations(true);
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::METAL;
    setup.power_preference = wgpu::PowerPreference::LowPower;
    let descriptor = setup.device_descriptor;
    setup.device_descriptor = std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..descriptor(adapter)
    });
    eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup),
            surface: eframe::SurfaceConfig::LOW_LATENCY,
            ..Default::default()
        },
        persistence_path: demo_persistence,
        // The settings remember the window (settings::Geometry),
        // in logical pixels. eframe's own copy is in points at the zoom of the
        // time, and opened smaller at every launch with the interface zoomed,
        // since its zoom comes back only once the window exists.
        persist_window: false,
        ..Default::default()
    }
}

/// A visible session borrows the app until the window loop returns.
struct Shell<'a> {
    transparent: bool,
    app: &'a mut app::App,
    #[cfg(feature = "demo")]
    shot: Option<Shot>,
    #[cfg(feature = "demo")]
    tour: Option<fs_whats::demo::tour::Tour>,
    #[cfg(feature = "demo")]
    hover: Option<egui::Pos2>,
    /// The composer probe's last step, so each runs once.
    #[cfg(feature = "demo")]
    probed: i32,
    #[cfg(feature = "demo")]
    open_popup: Option<egui::Id>,
    #[cfg(feature = "demo")]
    open_label_menu: bool,
}

/// Pending screenshot request.
#[cfg(feature = "demo")]
#[derive(Clone)]
struct Shot {
    path: std::path::PathBuf,
    due: std::time::Instant,
    asked: bool,
    /// The picture, once the window has drawn it.
    image: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

#[cfg(feature = "demo")]
impl Shell<'_> {
    fn demo_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(tour) = &mut self.tour {
            tour.input(self.app, ctx, input);
        }
        // Moves the pointer only while it is elsewhere: each move restarts
        // egui's tooltip delay, so a fake pointer that kept moving in place
        // would never show one.
        if let Some(pos) = self.hover
            && ctx.input(|input| input.pointer.latest_pos()) != Some(pos)
        {
            input.events.push(egui::Event::PointerMoved(pos));
        }
    }

    fn drive_shot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        ctx.request_repaint();
        // The composer's checks drive the live capsule with real events at
        // fixed distances before the picture, and log what AppKit reports.
        if std::env::var_os("FS_WHATS_COMPOSER_PROBE").is_some() {
            let left = shot
                .due
                .saturating_duration_since(std::time::Instant::now());
            let step = match left.as_millis() {
                5000..5500 => 5,
                4000..4500 => 1,
                3000..3500 => 2,
                2000..2500
                    if std::env::var("FS_WHATS_COMPOSER_PROBE").is_ok_and(|v| v == "send") =>
                {
                    3
                }
                1000..1500 => 4,
                _ => 0,
            };
            if step != 0 && self.probed != step {
                self.probed = step;
                if step == 4 {
                    log::info!(
                        "composer probe: draft after the keys is {:?} ({} chars)",
                        self.app.composer,
                        self.app.composer.chars().count()
                    );
                } else {
                    log::info!(
                        "composer probe {step}: {}",
                        fs_whats::macos::composer::probe(step)
                    );
                }
            }
        }
        if std::env::var_os("FS_WHATS_SETTINGS_PROBE").is_some() {
            let left = shot
                .due
                .saturating_duration_since(std::time::Instant::now());
            let step = match left.as_millis() {
                5000..5500 => 1,
                4500..5000 => 5,
                4000..4500 => 2,
                3500..4000 => 3,
                3000..3500 => 4,
                _ => 0,
            };
            if step != 0 && self.probed != 200 + step {
                self.probed = 200 + step;
                log::info!(
                    "settings probe {step}: {}",
                    fs_whats::macos::settings::probe(step)
                );
            }
        }
        // The info column's checks: FS_WHATS_INFO_PROBE is a list of
        // `step[:id]` run in order, one every half second before the picture.
        if let Ok(plan) = std::env::var("FS_WHATS_INFO_PROBE") {
            let left = shot
                .due
                .saturating_duration_since(std::time::Instant::now())
                .as_millis();
            let steps: Vec<&str> = plan.split(',').collect();
            let slot = (7000u128.saturating_sub(left) / 500) as usize;
            if left < 7000 && slot < steps.len() && self.probed != 400 + slot as i32 {
                self.probed = 400 + slot as i32;
                let (step, target) = steps[slot].split_once(':').unwrap_or((steps[slot], ""));
                log::info!(
                    "info probe {step}:{target}: {}",
                    fs_whats::macos::info_column::probe(step.parse().unwrap_or(1), target)
                );
            }
        }
        // The dialog sheets' checks: FS_WHATS_SHEET_PROBE is a list of
        // `step[:arg]` run in order, one every half second before the picture.
        if let Ok(plan) = std::env::var("FS_WHATS_SHEET_PROBE") {
            let left = shot
                .due
                .saturating_duration_since(std::time::Instant::now())
                .as_millis();
            let steps: Vec<&str> = plan.split(',').collect();
            let slot = (7000u128.saturating_sub(left) / 500) as usize;
            if left < 7000 && slot < steps.len() && self.probed != 300 + slot as i32 {
                self.probed = 300 + slot as i32;
                let (step, arg) = steps[slot].split_once(':').unwrap_or((steps[slot], "0"));
                log::info!(
                    "sheet probe {step}:{arg}: {}",
                    fs_whats::macos::sheet::probe(
                        step.parse().unwrap_or(1),
                        arg.parse().unwrap_or(0)
                    )
                );
            }
        }
        // The label manager's checks drive the live sheet with its own
        // controls at fixed distances before the picture.
        if std::env::var_os("FS_WHATS_MANAGER_PROBE").is_some() {
            let left = shot
                .due
                .saturating_duration_since(std::time::Instant::now());
            let step = match left.as_millis() {
                6000..6500 => 6,
                5000..5500 => 1,
                4500..5000 => 2,
                4000..4500 => 3,
                3500..4000 => 4,
                3000..3500 => 7,
                2500..3000
                    if std::env::var("FS_WHATS_MANAGER_PROBE").is_ok_and(|v| v == "close") =>
                {
                    5
                }
                _ => 0,
            };
            if step != 0 && self.probed != 100 + step {
                self.probed = 100 + step;
                log::info!(
                    "label manager probe {step}: {}",
                    fs_whats::macos::label_manager::probe(step)
                );
            }
        }
        if !shot.asked && std::time::Instant::now() >= shot.due {
            let taken = std::sync::Arc::clone(&shot.image);
            ctx.request_screenshot(move |image| {
                *taken.lock().unwrap_or_else(|p| p.into_inner()) = Some(image);
            });
            shot.asked = true;
        }
        let image = shot.image.lock().unwrap_or_else(|p| p.into_inner()).take();
        let Some(image) = image else {
            return;
        };
        let [width, height] = image.resolution().map(|side| side as u32);
        let pixels: Vec<u8> = image
            .pixels()
            .iter()
            .flat_map(|pixel| pixel.to_srgba_unmultiplied())
            .collect();
        match image::RgbaImage::from_raw(width, height, pixels) {
            Some(mut buffer) => {
                // The window's AppKit list and rail are not part of egui's frame.
                if let Some((list, x, y)) = fs_whats::macos::chat_list::snapshot() {
                    image::imageops::overlay(&mut buffer, &list, x, y);
                }
                if let Some((rail, x, y)) = fs_whats::macos::rail::snapshot() {
                    image::imageops::overlay(&mut buffer, &rail, x, y);
                }
                if let Some((controls, x, y)) = fs_whats::macos::call_controls::snapshot() {
                    image::imageops::overlay(&mut buffer, &controls, x, y);
                }
                if let Some((composer, x, y)) = fs_whats::macos::composer::snapshot() {
                    image::imageops::overlay(&mut buffer, &composer, x, y);
                }
                for (card, x, y) in fs_whats::macos::settings::snapshot() {
                    image::imageops::overlay(&mut buffer, &card, x, y);
                }
                if let Some((column, x, y)) = fs_whats::macos::info_column::snapshot() {
                    image::imageops::overlay(&mut buffer, &column, x, y);
                }
                if let Some((panel, x, y)) = fs_whats::macos::emoji_panel::snapshot() {
                    image::imageops::overlay(&mut buffer, &panel, x, y);
                }
                fs_whats::ui::login::overlay(&mut buffer);
                if let Some((sheet, x, y)) = fs_whats::macos::sheet::snapshot() {
                    image::imageops::overlay(&mut buffer, &sheet, x, y);
                }
                if let Some((sheet, x, y)) = fs_whats::macos::label_manager::snapshot() {
                    image::imageops::overlay(&mut buffer, &sheet, x, y);
                }
                for (chips, x, y) in fs_whats::macos::labels::snapshot() {
                    image::imageops::overlay(&mut buffer, &chips, x, y);
                }
                fs_whats::ui::accounts::overlay(&mut buffer);
                match buffer.save(&shot.path) {
                    Ok(()) => log::info!("wrote {}x{} to {}", width, height, shot.path.display()),
                    Err(error) => log::error!("could not write {}: {error}", shot.path.display()),
                }
            }
            None => log::error!("the frame buffer did not match {width}x{height}"),
        }
        self.shot = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

fn watch_frame(phase: &str, update: impl FnOnce()) {
    let start = std::time::Instant::now();
    update();
    let elapsed = start.elapsed();
    if elapsed >= std::time::Duration::from_millis(250) {
        log::warn!("Slow window {phase} ({elapsed:?})");
    }
}

impl eframe::App for Shell<'_> {
    /// What shows where the interface paints nothing: the window colour, or
    /// nothing while the window has a material, so it shows.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if fs_whats::backdrop::active() {
            [0.0; 4]
        } else {
            fs_whats::backdrop::clear_color(self.app.palette.window.to_normalized_gamma_f32())
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, _input: &mut egui::RawInput) {
        #[cfg(feature = "demo")]
        self.demo_input(_ctx, _input);
        fs_whats::ui::keys::control_input(self.app, _input);
        fs_whats::ui::conversation::composer_input(_ctx, _input);
        fs_whats::ui::keys::menu_edits(_input);
    }

    /// Does not persist egui interaction state across windows. The zoom and
    /// the window's geometry live in the settings: egui's memory would bring
    /// back a zoom that scales the remembered geometry a second time.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let host = fs_whats::macos::WindowHost::new(frame);
        watch_frame("logic", || self.window_logic(ctx, host));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let host = fs_whats::macos::WindowHost::new(frame);
        let ctx = ui.ctx();
        let panes = fs_whats::macos::split::begin(
            self.app,
            host,
            ctx.content_rect().width(),
            ctx.zoom_factor(),
            egui::Popup::is_any_open(ctx),
        );
        fs_whats::macos::header::begin();
        fs_whats::macos::call_controls::begin();
        fs_whats::macos::composer::begin();
        fs_whats::macos::photo_viewer::begin(self.app, host);
        fs_whats::ui::conversation::plan_history(self.app, ui.ctx());
        watch_frame("draw", || self.window_ui(ui));
        // Actions in window_ui may have opened a full-window viewer this frame.
        let media_overlay = self.app.media_overlay_up();
        fs_whats::macos::split::finish(self.app, host);
        fs_whats::ui::pane::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            media_overlay || egui::Popup::is_any_open(ui.ctx()),
            host,
        );
        fs_whats::ui::widgets::sync_search(self.app, ui.ctx(), host);
        fs_whats::macos::new_chat::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            egui::Popup::is_any_open(ui.ctx()),
            panes.sidebar,
        );
        fs_whats::macos::chat_list::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            egui::Popup::is_any_open(ui.ctx()),
            panes.sidebar,
        );
        fs_whats::ui::accounts::sync(host, ui.ctx().pixels_per_point(), media_overlay);
        fs_whats::ui::login::sync(self.app, host, ui.ctx().pixels_per_point());
        fs_whats::macos::rail::sync(ui.ctx().pixels_per_point(), panes.sidebar, media_overlay);
        fs_whats::macos::labels::sync(ui.ctx().pixels_per_point(), panes.sidebar, media_overlay);
        #[cfg(feature = "demo")]
        if self.open_label_menu
            && fs_whats::ui::labels::native_menu_available(self.app)
            && let Some(chat) = self.app.current_chat()
        {
            self.open_label_menu = false;
            fs_whats::ui::labels::open_native_menu(self.app, chat);
        }
        fs_whats::macos::header::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            fs_whats::ui::conversation::header_covered(ui.ctx()),
            panes.detail,
        );
        fs_whats::ui::conversation::sync_history(self.app, ui.ctx(), panes.detail);
        fs_whats::macos::call_controls::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            egui::Popup::is_any_open(ui.ctx()),
            host,
        );
        fs_whats::ui::conversation::sync_composer(self.app, ui.ctx(), host);
        fs_whats::macos::label_manager::sync(self.app, host);
        fs_whats::macos::settings::sync(self.app, ui.ctx().pixels_per_point(), host);
        fs_whats::macos::info_column::sync(
            ui.ctx().pixels_per_point(),
            panes.inspector,
            host,
            media_overlay,
        );
        fs_whats::macos::emoji_panel::sync(ui.ctx().pixels_per_point(), host, media_overlay);
        fs_whats::ui::communities::sync(
            self.app,
            ui.ctx().pixels_per_point(),
            media_overlay || egui::Popup::is_any_open(ui.ctx()),
            host,
        );
        fs_whats::ui::updates::sync(self.app, host, egui::Popup::is_any_open(ui.ctx()));
        fs_whats::macos::photo_viewer::sync(self.app, host);
        fs_whats::ui::sync_playback(
            self.app,
            ui.ctx().pixels_per_point(),
            egui::Popup::is_any_open(ui.ctx()),
            host,
        );
        let sheet = fs_whats::ui::native_dialogs::sheet_spec(self.app);
        fs_whats::macos::sheet::sync(sheet.as_ref(), host);
        fs_whats::ui::lock::sync(self.app, host, ui.ctx().pixels_per_point());
    }

    /// Saves essential state before the window closes.
    fn on_exit(&mut self) {
        fs_whats::macos::chat_search::close();
        fs_whats::macos::emoji_panel::close();
        fs_whats::macos::chat_list::close();
        fs_whats::ui::login::close();
        fs_whats::macos::rail::close();
        fs_whats::macos::labels::close();
        fs_whats::macos::header::close();
        fs_whats::macos::photo_viewer::close();
        fs_whats::macos::history::close();
        fs_whats::macos::call_controls::close();
        fs_whats::macos::composer::close();
        fs_whats::macos::label_manager::close();
        fs_whats::macos::settings::close();
        fs_whats::macos::sheet::close();
        fs_whats::macos::info_column::close();
        self.app.save_state();
    }
}

impl Shell<'_> {
    fn window_logic(&mut self, ctx: &egui::Context, host: fs_whats::macos::WindowHost<'_>) {
        let app = &mut *self.app;
        #[cfg(feature = "demo")]
        if let Some(tour) = self.tour.as_mut() {
            tour.drive(app, ctx);
        }
        app.background_frame(ctx);
        let fullscreen = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
        // During transitions either report may arrive first. Never save the
        // temporary full-screen Space as the next ordinary window.
        let measured = if fullscreen {
            None
        } else {
            settings::Geometry::capture(host)
        };
        app.window_logic(ctx, measured);
        // The chat header is 60 points and zooms; the linking screen keeps
        // AppKit's own 28-point strip.
        let title_bar = if app.is_linked() && !app.app_lock.is_locked() {
            fs_whats::ui::appkit_bar_height(fs_whats::theme::TOP_BAR_HEIGHT, ctx.zoom_factor())
        } else {
            28.0 / ctx.zoom_factor()
        };
        fs_whats::ui::align_traffic_lights(host, ctx, title_bar);
        // Full-screen Spaces have no desktop behind the material. Exported
        // frames also lack AppKit's backing view, so paint the theme's panel
        // there instead of saving a translucent tint over an empty background.
        let allow_material = self.transparent && !fullscreen;
        #[cfg(feature = "demo")]
        let allow_material = allow_material
            && self.shot.is_none()
            && !self
                .tour
                .as_ref()
                .is_some_and(fs_whats::demo::tour::Tour::capturing);
        fs_whats::backdrop::apply(host, &app.palette, allow_material);
        #[cfg(feature = "demo")]
        {
            // Keep requesting the configured screenshot size until it is applied.
            if self.shot.is_some()
                && let Some([w, h]) = demo_size_arg()
            {
                let now = ctx.input(|input| input.raw.screen_rect.map(|rect| rect.size()));
                if now.is_none_or(|now| (now.x - w).abs() > 1.0 || (now.y - h).abs() > 1.0) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                }
            }
            self.drive_shot(ctx);
        }
    }

    fn window_ui(&mut self, ui: &mut egui::Ui) {
        let app = &mut *self.app;
        #[cfg(feature = "demo")]
        if let Some(popup) = self.open_popup.take() {
            egui::Popup::open_id(ui.ctx(), popup);
        }
        app.frame_ui(ui);
        app.match_window_transparency(ui.ctx(), self.transparent);
        for startup in app
            .accounts
            .iter_mut()
            .filter_map(|account| account.backend.take_startup())
        {
            let _ = startup.send(());
        }
        #[cfg(feature = "demo")]
        match self.tour.as_mut() {
            Some(tour) => tour.observe(app, ui.ctx()),
            // A demo without a tour still answers the interface's commands
            // itself, since there is no backend to answer them.
            None => fs_whats::demo::tour::respond(app),
        }
    }
}

/// Set the live Dock and application-switcher image after AppKit has
/// launched. This also covers unbundled demos and stale icons after updates.
fn install_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main) = MainThreadMarker::new() else {
        log::warn!("Dock icon installation requires the main thread");
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../packaging/macos/FS-Wink-Plano.png"));
    let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
        log::warn!("Could not load FS Wink");
        return;
    };
    let app = NSApplication::sharedApplication(main);
    // SAFETY: the image is non-null and the application retains it on the main thread.
    unsafe { app.setApplicationIconImage(Some(&icon)) };
    app.dockTile().display();
}

fn app_icon() -> egui::IconData {
    {
        // AppKit owns the image installed in the window creation callback.
        egui::IconData::default()
    }
}

#[cfg(test)]
mod target_cli_tests {
    use super::*;

    /// The argument the desktop entry's `%U` passes, and the shapes a reader
    /// types or pastes, all reach the same chat.
    #[test]
    fn a_target_argument_names_a_chat() {
        for argument in [
            "whatsapp://send?phone=20123456789",
            "https://wa.me/20123456789",
            "+20123456789",
        ] {
            let cli = Cli::try_parse_from(["fs-whats", argument]).unwrap();
            let request = fs_whats::target::parse(cli.target.as_deref().unwrap()).unwrap();
            assert_eq!(request.chat, "20123456789@s.whatsapp.net", "{argument}");
            assert_eq!(request.text, None, "{argument}");
        }
    }

    #[test]
    fn an_invite_argument_is_recognised() {
        for argument in [
            "https://chat.whatsapp.com/KqTP1zA4tFJLolS2usUzpA",
            "chat.whatsapp.com/KqTP1zA4tFJLolS2usUzpA",
            "whatsapp://chat/?code=KqTP1zA4tFJLolS2usUzpA",
            "whatsapp://chat?code=KqTP1zA4tFJLolS2usUzpA",
        ] {
            let cli = Cli::try_parse_from(["fs-whats", argument]).unwrap();
            assert_eq!(
                cli.target
                    .as_deref()
                    .and_then(fs_whats::safety::group_invite_code),
                Some("KqTP1zA4tFJLolS2usUzpA".into()),
                "{argument}"
            );
        }
    }

    /// A share link's template reaches the app decoded, both through the
    /// first launch's own queue and over the socket to a running copy.
    #[test]
    fn a_target_argument_carries_its_template() {
        let cli = Cli::try_parse_from([
            "fs-whats",
            "whatsapp://send?phone=20123456789&text=Hi%20there",
        ])
        .unwrap();
        let request = fs_whats::target::parse(cli.target.as_deref().unwrap()).unwrap();
        assert_eq!(request.text.as_deref(), Some("Hi there"));
        // What the second launch sends is what the running copy reads back.
        let verb = request.verb();
        assert!(verb.starts_with("open 20123456789@s.whatsapp.net\t"));
        assert_eq!(
            fs_whats::target::Request::from_verb(verb.strip_prefix("open ").unwrap()),
            Some(request)
        );
    }

    /// `reload-themes` is a subcommand and a number is not: clap must not
    /// read one as the other. The subcommand takes no chat, so asking for
    /// both is refused rather than half-honoured.
    #[test]
    fn the_subcommand_and_the_target_stay_apart() {
        assert!(matches!(
            Cli::try_parse_from(["fs-whats", "reload-themes"])
                .unwrap()
                .command,
            Some(Control::ReloadThemes)
        ));
        assert!(Cli::try_parse_from(["fs-whats", "reload-themes", "20123456789"]).is_err());
        let cli = Cli::try_parse_from(["fs-whats", "wa.me/20123456789"]).unwrap();
        assert!(cli.command.is_none());
        assert_eq!(cli.target.as_deref(), Some("wa.me/20123456789"));
    }

    /// `quit` is the subcommand, not a chat to open, and takes no chat.
    #[test]
    fn quit_is_a_subcommand() {
        let cli = Cli::try_parse_from(["fs-whats", "quit"]).unwrap();
        assert!(matches!(cli.command, Some(Control::Quit)));
        assert!(cli.target.is_none());
        assert_eq!(Control::Quit.verb(), "quit");
        assert!(Cli::try_parse_from(["fs-whats", "quit", "20123456789"]).is_err());
    }

    /// Quitting succeeds when the running copy takes it and, quietly, when
    /// nothing runs. A copy too old to take it is left running and the
    /// command fails, pointing at the tray.
    #[test]
    fn quit_reports_what_the_running_copy_did() {
        use single_instance::Sent;
        assert_eq!(control(&Control::Quit, Sent::Taken), (0, None));
        assert_eq!(control(&Control::Quit, Sent::NotRunning), (0, None));
        let (code, message) = control(&Control::Quit, Sent::Older);
        assert_eq!(code, 1);
        assert!(message.unwrap().contains("tray menu"));
        let failed = Sent::Failed(std::io::ErrorKind::TimedOut.into());
        assert_eq!(control(&Control::Quit, failed).0, 1);
        assert_eq!(control(&Control::ReloadThemes, Sent::NotRunning).0, 1);
        assert_eq!(control(&Control::ReloadThemes, Sent::Taken), (0, None));
    }

    /// A launch with nothing to open still works: the target is optional.
    #[test]
    fn a_launch_without_a_target_still_parses() {
        let cli = Cli::try_parse_from(["fs-whats"]).unwrap();
        assert!(cli.target.is_none());
        let cli = Cli::try_parse_from(["fs-whats", "--start-hidden"]).unwrap();
        assert!(cli.start_hidden);
        assert!(cli.target.is_none());
    }

    /// A link asked to be seen: `--start-hidden` with a chat to open must not
    /// leave the chat behind a tray nobody is looking at.
    #[test]
    fn a_link_overrides_a_hidden_start() {
        assert!(!start_hidden(true, true, false), "a link is shown");
        assert!(start_hidden(true, false, false), "autostart stays hidden");
        assert!(!start_hidden(false, false, false));
        assert!(!start_hidden(true, false, true), "a demo is its own run");
    }
}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;

    #[test]
    fn tour_cli_accepts_manual_and_delayed_starts() {
        let cli = Cli::try_parse_from(["fs-whats", "--demo-tour"]).unwrap();
        assert!(cli.demo_tour);
        assert!(cli.demo_tour_delay.is_none());
        let cli =
            Cli::try_parse_from(["fs-whats", "--demo-tour", "--demo-tour-delay", "5000"]).unwrap();
        assert_eq!(cli.demo_tour_delay, Some(5000));
        assert!(Cli::try_parse_from(["fs-whats", "--demo-tour-delay", "5000"]).is_err());
        assert!(Cli::try_parse_from(["fs-whats", "--demo-tour", "--demo-page", "login",]).is_err());
    }

    #[test]
    fn tour_cli_picks_a_script_and_a_frame_capture() {
        let cli = Cli::try_parse_from(["fs-whats", "--demo-tour"]).unwrap();
        assert_eq!(
            tour_script(&cli.demo_tour_script),
            fs_whats::demo::tour::Script::Launch
        );
        let cli = Cli::try_parse_from([
            "fs-whats",
            "--demo-tour",
            "--demo-tour-script",
            "whats-new",
            "--demo-tour-frames",
            "frames",
            "--demo-fps",
            "60",
        ])
        .unwrap();
        assert_eq!(
            tour_script(&cli.demo_tour_script),
            fs_whats::demo::tour::Script::WhatsNew
        );
        assert_eq!(
            cli.demo_tour_frames.as_deref(),
            Some(std::path::Path::new("frames"))
        );
        assert_eq!(cli.demo_fps, Some(60));
        assert!(
            Cli::try_parse_from(["fs-whats", "--demo-tour", "--demo-tour-script", "other"])
                .is_err()
        );
        assert!(Cli::try_parse_from(["fs-whats", "--demo-tour-script", "whats-new"]).is_err());
        assert!(Cli::try_parse_from(["fs-whats", "--demo-tour", "--demo-fps", "30"]).is_err());
        assert!(
            Cli::try_parse_from([
                "fs-whats",
                "--demo-tour",
                "--demo-tour-frames",
                "frames",
                "--demo-tour-delay",
                "5000",
            ])
            .is_err()
        );
    }
}

#[cfg(test)]
mod log_filter_tests {
    use super::*;

    fn matches(filter: &str, level: log::Level, target: &str) -> bool {
        let logger = env_logger::Builder::new().parse_filters(filter).build();
        logger.matches(
            &log::Record::builder()
                .level(level)
                .target(target)
                .args(format_args!("fixture"))
                .build(),
        )
    }

    /// Every log names the face chosen for each fallback script, without
    /// asking a reporter to start with `--verbose`.
    #[test]
    fn the_default_log_records_the_fallback_fonts() {
        assert!(matches(
            default_log_filter(false),
            log::Level::Info,
            "fastframe_fonts::system"
        ));
        assert!(!matches(
            default_log_filter(false),
            log::Level::Debug,
            "fastframe_fonts::system"
        ));
    }

    #[test]
    fn default_log_records_protocol_recovery_lifecycle_and_redacts_other_client_info() {
        let filter = default_log_filter(false);
        assert!(matches(filter, log::Level::Info, "Client/AppState"));
        assert!(!matches(filter, log::Level::Info, "AppState"));
        // env_logger cannot select a literal target containing '/'. The
        // broader Client INFO target must remain inside the redaction boundary.
        assert!(matches(filter, log::Level::Info, "Client/Message"));
        let record = log::Record::builder()
            .level(log::Level::Info)
            .target("Client/Message")
            .module_path(Some("whatsapp_rust::client::message"))
            .args(format_args!("private"))
            .build();
        assert_eq!(
            redact_protocol(&record, "private 12345@s.whatsapp.net"),
            Some(std::borrow::Cow::Borrowed(
                "protocol diagnostic (private details omitted)"
            ))
        );
    }

    #[test]
    fn app_state_info_is_redacted_even_with_a_custom_log_target() {
        let record = log::Record::builder()
            .args(format_args!("private 12345@s.whatsapp.net"))
            .level(log::Level::Info)
            .target("Client/AppState")
            .module_path(Some("whatsapp_rust::client::app_state"))
            .build();
        assert_eq!(
            redact_protocol(
                &record,
                "Recovered the regular_low collection from the primary device: 12345@s.whatsapp.net"
            ),
            Some(std::borrow::Cow::Borrowed(
                "app-state regular_low recovery reply applied by library"
            ))
        );
    }

    #[test]
    fn verbose_keeps_arboard_warnings() {
        assert!(matches(
            default_log_filter(true),
            log::Level::Warn,
            "arboard::platform::osx"
        ));
    }
}
