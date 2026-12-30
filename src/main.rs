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
    /// Serve MCP over stdin/stdout through the running FS Whats app.
    #[arg(long, exclusive = true)]
    mcp_stdio: bool,
    /// Supply a local agent's pending attachment via redirected stdin.
    #[arg(long, exclusive = true, value_name = "ID")]
    mcp_upload: Option<String>,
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
fn default_log_filter(verbose: bool) -> &'static str {
    if verbose {
        "info,fs-whats=debug,whatsapp_rust=debug,wacore=debug"
    } else {
        // env_logger treats '/' as a message-regex separator, so it cannot
        // select the literal target Client/AppState here. Enable Client INFO;
        // the protocol redactor reduces every such line to a fixed category.
        "warn,fs_whats=info,fs-whats=info,Client=info"
    }
}

/// Deletes a directory tree when dropped.
struct RemoveOnDrop(std::path::PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn main() -> anyhow::Result<()> {
    run()
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let discovered = paths::AppDirs::discover();
    if let Some(id) = cli.mcp_upload {
        return fs_whats::mcp_upload(&discovered.runtime, &id);
    }
    if cli.mcp_stdio {
        return fs_whats::mcp_stdio(&discovered.runtime);
    }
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
        dirs.adopt_previous_names()?;
    }
    // Do not open logs, settings, or either database unless their parent
    // directories have been created and secured successfully.
    dirs.ensure()?;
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
    logging.init()?;
    // Moving a single-account setup into its account folder needs the
    // keyring; when it cannot finish, the log says why.
    if !demo && let Err(error) = dirs.adopt_single_account() {
        log::error!("could not move the linked account into its folder: {error}");
        return Err(error.into());
    }
    // The name and icon volume mixers show for every sound FS Whats plays or records; set before
    // anything opens or lists a device.
    let _ = fastframe_audio::set_app_info(fastframe_audio::AppInfo {
        name: "FS Whats".into(),
        icon: Some("fs-whats".into()),
    });
    let settings = settings::Settings::load(&dirs.settings_file());
    fs_whats::util::prepare_phone_formats();

    #[allow(unused_mut)]
    let mut app = if demo {
        app::App::headless(dirs, settings).0
    } else {
        app::App::new(&waker, dirs, settings, app::AppOptions { tray: true })?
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
        hover: cli.demo_hover.as_deref().and_then(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some([x.parse().ok()?, y.parse().ok()?])
        }),
        path,
        due: std::time::Instant::now() + std::time::Duration::from_millis(cli.demo_shot_delay),
    });
    #[cfg(feature = "demo")]
    let demo_label_menu = cli
        .demo_page
        .as_deref()
        .is_some_and(|page| page.split(',').any(|part| part.trim() == "label-menu"));
    // The link, archive, and tray outlive windows. The shell recreates a
    // window when the tray, a notification, or another launch requests one;
    // without a tray a hidden start shows the window (App::start_hidden).
    // A link asked to be seen, so it overrides a hidden start: the chat it
    // named would otherwise open behind a tray nobody is looking at.
    let start_hidden = start_hidden(cli.start_hidden, target.is_some() || invite.is_some(), demo);
    fastframe_file::mark_ui_thread();
    let waker = app.process_waker();
    resident::run(&mut app, &waker, start_hidden, |app| {
        let geometry = if demo {
            settings::Geometry::default()
        } else {
            app.settings.window_geometry().restorable()
        };
        let [width, height] = geometry
            .size
            .or_else(demo_size_arg)
            .unwrap_or([1180., 780.]);
        let [x, y] = geometry.position.unwrap_or([f32::NAN; 2]);
        let params = [
            width as f64,
            height as f64,
            x as f64,
            y as f64,
            demo as u8 as f64,
            geometry.maximized as u8 as f64,
        ];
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

        let mut shell = Shell {
            app,
            first: true,
            minimized: false,
            failed: false,
            #[cfg(feature = "demo")]
            shot,
            #[cfg(feature = "demo")]
            open_label_menu: demo_label_menu,
            #[cfg(feature = "demo")]
            probed: 0,
            #[cfg(feature = "demo")]
            tour,
        };
        waker.attach(|delay| {
            // SAFETY: the scheduler takes no borrowed state and enqueues on the main thread.
            unsafe { fs_schedule_window(delay.as_secs_f64()) };
        });
        // SAFETY: AppKit runs synchronously on the main thread. It borrows shell
        // only in non-reentrant callbacks and removes its observers before returning.
        unsafe {
            fs_run_window(
                params.as_ptr(),
                std::ptr::from_mut(&mut shell).cast(),
                update,
                finish_window,
            )
        };
        anyhow::ensure!(!shell.failed, "window update failed");
        Ok::<(), anyhow::Error>(())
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

#[cfg(feature = "demo")]
use fs_whats::app::EventHost;
use fs_whats::{app::NativeHost, macos, ui};
use std::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn fs_run_window(
        params: *const f64,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void, *mut c_void, *mut f64, *const c_char) -> u32,
        finish: extern "C" fn(*mut c_void),
    );
    fn fs_schedule_window(delay: f64);
    #[cfg(feature = "demo")]
    fn fs_capture_window(path: *const c_char, x: f64, y: f64) -> bool;
}

struct Shell<'a> {
    app: &'a mut app::App,
    first: bool,
    minimized: bool,
    failed: bool,
    #[cfg(feature = "demo")]
    shot: Option<Shot>,
    #[cfg(feature = "demo")]
    open_label_menu: bool,
    #[cfg(feature = "demo")]
    probed: i32,
    #[cfg(feature = "demo")]
    tour: Option<fs_whats::demo::tour::Tour>,
}

extern "C" fn finish_window(context: *mut c_void) {
    // SAFETY: Swift invokes this once after the last update, before releasing
    // the content view borrowed by the native controls.
    let shell = unsafe { &mut *context.cast::<Shell<'_>>() };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shell.on_exit())).is_err() {
        shell.failed = true;
    }
}

extern "C" fn update(
    context: *mut c_void,
    root: *mut c_void,
    values: *mut f64,
    files: *const c_char,
) -> u32 {
    // SAFETY: WindowSession.draw lends these for this call only. The 9 doubles
    // carry size, scale, flags, time, input generation, pointer and next delay.
    let (shell, host, args) = unsafe {
        (
            &mut *context.cast::<Shell<'_>>(),
            macos::WindowHost::from_root(root),
            &mut *values.cast::<[f64; 9]>(),
        )
    };
    let dropped = if files.is_null() {
        Vec::new()
    } else {
        // SAFETY: Swift uses withCString for the duration of this call.
        serde_json::from_slice(unsafe { CStr::from_ptr(files) }.to_bytes()).unwrap_or_default()
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shell.draw(host, args, dropped)
    }))
    .unwrap_or_else(|_| {
        shell.failed = true;
        2
    })
}

#[cfg(feature = "demo")]
#[derive(Clone)]
struct Shot {
    hover: Option<[f64; 2]>,
    path: std::path::PathBuf,
    due: std::time::Instant,
}

#[cfg(feature = "demo")]
fn capture(path: &std::path::Path, hover: Option<[f64; 2]>) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let [x, y] = hover.unwrap_or([f64::NAN; 2]);
    // SAFETY: AppKit consumes the path synchronously while the window is live.
    unsafe { fs_capture_window(path.as_ptr(), x, y) }
}

impl Shell<'_> {
    fn draw(
        &mut self,
        host: macos::WindowHost<'_>,
        args: &mut [f64; 9],
        files: Vec<std::path::PathBuf>,
    ) -> u32 {
        let flags = args[3] as u32;
        let zoom = self.app.settings.zoom;
        let fullscreen = flags & 4 != 0;
        let mut ctx = NativeHost {
            minimized: flags & 2 != 0,
            just_minimized: flags & 2 != 0 && !self.minimized,
            unfocused: flags & 1 != 0,
            dark: flags & 8 != 0,
            closing: flags & 16 != 0,
            user_input: flags & 64 != 0,
            dragging: flags & 128 != 0,
            reduce_motion: flags & 256 != 0,
            search: flags & 512 != 0,
            now: args[4],
            generation: args[5] as u64,
            live: true,
            pressed: args[6]
                .is_finite()
                .then(|| [args[6] as f32 / zoom, args[7] as f32 / zoom]),
            ..Default::default()
        };
        self.minimized = ctx.minimized;
        if std::mem::take(&mut self.first) {
            install_dock_icon();
            self.app.attach(&ctx);
        }
        if flags & 32 != 0 {
            self.app.actions.push(fs_whats::model::Action::Quit);
        }
        #[cfg(feature = "demo")]
        if let Some(tour) = &mut self.tour {
            tour.drive(self.app);
        }
        self.app.background_frame(&ctx);
        ctx.closing |= ctx.command.get() & 2 != 0;
        let measured = if fullscreen {
            None
        } else {
            settings::Geometry::capture(host)
        };
        self.app.window_logic(&ctx, measured);
        if !ctx.minimized && !ctx.closing {
            let zoom = self.app.settings.zoom;
            let ppp = args[2] as f32 * zoom;
            let area = [0., 0., args[0] as f32 / zoom, args[1] as f32 / zoom];
            if !fullscreen {
                let bar = if self.app.is_linked() && !self.app.app_lock.is_locked() {
                    ui::appkit_bar_height(fs_whats::theme::TOP_BAR_HEIGHT, zoom) * zoom
                } else {
                    28.
                };
                ctx.inset = ui::align_traffic_lights(host, bar) / zoom;
            }
            fs_whats::backdrop::set_window_transparent(!fullscreen);
            fs_whats::backdrop::apply(host, &self.app.palette, !fullscreen);
            let panes = macos::split::begin(self.app, host, area[2], zoom, false);
            ui::background::sync(self.app, host, area, ppp);
            macos::header::begin();
            macos::call_controls::begin();
            macos::composer::begin();
            macos::photo_viewer::begin(self.app, host);
            ui::conversation::plan_history(self.app);
            self.app.frame_ui(&ctx, area, files);
            let media_overlay = self.app.media_overlay_up()
                || self.app.call_screen_up()
                || self.app.app_lock.is_locked();
            macos::split::finish(self.app, host);
            let inspector = panes.inspector_host(self.app, host);
            ui::inspector::sync(self.app, inspector, ppp, media_overlay);
            ui::chats::sync(self.app, ppp, panes.sidebar, media_overlay);
            fs_whats::macos::chat_list::sync(self.app, ppp, media_overlay, panes.sidebar);
            fs_whats::ui::accounts::sync(host, ppp, media_overlay);
            fs_whats::ui::login::sync(self.app, host, ppp);
            fs_whats::macos::rail::sync(ppp, panes.sidebar, media_overlay);
            fs_whats::macos::labels::sync(ppp, panes.sidebar, media_overlay);
            #[cfg(feature = "demo")]
            if self.open_label_menu
                && fs_whats::ui::labels::native_menu_available(self.app)
                && let Some(chat) = self.app.current_chat()
            {
                self.open_label_menu = false;
                fs_whats::ui::labels::open_native_menu(self.app, chat);
            }

            macos::header::sync(self.app, ppp, media_overlay, panes.detail);
            ui::conversation::sync_history(self.app, ppp, zoom, panes.detail);
            macos::call_controls::sync(self.app, ppp, false, host);
            ui::conversation::sync_composer(self.app, ppp, host);
            fs_whats::macos::label_manager::sync(self.app, host);
            fs_whats::macos::settings::sync(self.app, ppp, host);
            fs_whats::macos::info_column::sync(ppp, panes.inspector, host, media_overlay);
            fs_whats::macos::emoji_panel::sync(ppp, host, media_overlay);
            fs_whats::ui::communities::sync(self.app, ppp, media_overlay, host);
            fs_whats::ui::updates::sync(self.app, host, false);
            fs_whats::macos::photo_viewer::sync(self.app, host);
            fs_whats::ui::sync_playback(self.app, ppp, false, host);
            let sheet = fs_whats::ui::native_dialogs::sheet_spec(self.app);
            fs_whats::macos::sheet::sync(sheet.as_ref(), host);
            fs_whats::ui::lock::sync(self.app, host, ppp);

            ui::notices::sync(self.app, host, area, ppp);
            for startup in self
                .app
                .accounts
                .iter_mut()
                .filter_map(|a| a.backend.take_startup())
            {
                let _ = startup.send(());
            }
            #[cfg(feature = "demo")]
            {
                if let Some(tour) = &mut self.tour {
                    if let Some(path) = tour.observe(self.app) {
                        self.failed |= !capture(&path, None);
                    }
                    if tour.finished() && tour.capturing() {
                        ctx.close_window();
                    }
                } else {
                    fs_whats::demo::tour::respond(self.app);
                }
                self.drive_shot(&ctx);
            }
        }
        if let Some(delay) = ctx.deadline.get() {
            args[8] = delay.as_secs_f64();
        }
        ctx.command.get()
    }
    #[cfg(feature = "demo")]
    fn drive_shot(&mut self, ctx: &NativeHost) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };

        ctx.wake_after(std::time::Duration::from_millis(80));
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

        if std::time::Instant::now() >= shot.due {
            self.failed |= !capture(&shot.path, shot.hover);
            self.shot = None;
            ctx.close_window();
        }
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
        ui::notices::close();
        self.app.save_state();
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

#[test]
fn mcp_stdio_is_a_standalone_command() {
    let cli = Cli::try_parse_from(["fs-whats", "--mcp-stdio"]).unwrap();
    assert!(cli.mcp_stdio);
    let upload = Cli::try_parse_from(["fs-whats", "--mcp-upload", "id"]).unwrap();
    assert_eq!(upload.mcp_upload.as_deref(), Some("id"));
    assert!(Cli::try_parse_from(["fs-whats", "--mcp-upload", "id", "--mcp-stdio"]).is_err());
    assert!(Cli::try_parse_from(["fs-whats", "--mcp-upload", "id", "/private/file"]).is_err());
    assert!(Cli::try_parse_from(["fs-whats", "--mcp-stdio", "--start-hidden"]).is_err());
    assert!(Cli::try_parse_from(["fs-whats", "--mcp-stdio", "123456789"]).is_err());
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

    #[test]
    fn the_default_log_records_application_info() {
        assert!(matches(
            default_log_filter(false),
            log::Level::Info,
            "fs_whats::app"
        ));
        assert!(!matches(
            default_log_filter(false),
            log::Level::Debug,
            "fs_whats::app"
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
