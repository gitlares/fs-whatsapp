//! The settings page.

use std::borrow::Cow;

use crate::app::App;
use crate::calls::DeviceKind;
use crate::i18n::Locale;
use crate::i18n::gettext;
use crate::macos::settings as native;
use crate::model::{Action, Dialog, Page};
use crate::privacy::{PrivacyChoice, PrivacyKind};
use crate::settings::{FontChoice, Settings, ThemeChoice, WallpaperColor};

/// A settings string with its English source, so the search finds a
/// translated setting by either wording.
#[derive(Clone, Debug, Default)]
struct Text {
    shown: Cow<'static, str>,
    source: Cow<'static, str>,
}

impl From<&'static str> for Text {
    fn from(text: &'static str) -> Self {
        Self {
            shown: text.into(),
            source: text.into(),
        }
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self {
            source: text.clone().into(),
            shown: text.into(),
        }
    }
}

/// Translates a settings string and keeps its English source for the search.
fn translated(locale: Locale, source: &'static str) -> Text {
    Text {
        shown: crate::i18n::gettext(locale, source),
        source: source.into(),
    }
}

/// The words a settings row is found by: its title and description, and for
/// rows that draw themselves, the labels of what they contain.
#[derive(Debug, Default)]
struct Row {
    title: Text,
    description: Text,
    keywords: Vec<Text>,
}

/// What a native control does with a change the person made to it.
type Handler = Box<dyn Fn(&mut App, native::Change)>;

/// One control of a native row, with what its change does.
struct NativeCtl {
    ctl: native::Ctl,
    handler: Option<Handler>,
}

/// One form shared by AppKit and the windowless layout fixture.
#[derive(Default)]
struct NativeRow {
    vertical: bool,
    note: bool,
    ctls: Vec<NativeCtl>,
}

impl From<Vec<NativeCtl>> for NativeRow {
    fn from(ctls: Vec<NativeCtl>) -> Self {
        Self {
            ctls,
            ..Self::default()
        }
    }
}

fn switch_ctl(on: bool, handler: impl Fn(&mut App, bool) + 'static) -> NativeCtl {
    NativeCtl {
        ctl: native::Ctl::new(native::Kind::Switch { on }),
        handler: Some(Box::new(move |app, change| {
            if let native::Change::Switch(on) = change {
                handler(app, on);
            }
        })),
    }
}

fn popup_ctl(
    items: Vec<String>,
    selected: i32,
    handler: impl Fn(&mut App, usize) + 'static,
) -> NativeCtl {
    NativeCtl {
        ctl: native::Ctl::new(native::Kind::Popup { items, selected }),
        handler: Some(Box::new(move |app, change| {
            if let native::Change::Index(index) = change {
                handler(app, index);
            }
        })),
    }
}

fn button_ctl(title: impl Into<String>, handler: impl Fn(&mut App) + 'static) -> NativeCtl {
    NativeCtl {
        ctl: native::Ctl::new(native::Kind::Button {
            title: title.into(),
        }),
        handler: Some(Box::new(move |app, change| {
            if let native::Change::Index(_) = change {
                handler(app);
            }
        })),
    }
}

/// A text field. The handler hears each edit, and whether it is the last one.
fn text_ctl(
    value: String,
    hint: String,
    secure: bool,
    handler: impl Fn(&mut App, String, bool) + 'static,
) -> NativeCtl {
    NativeCtl {
        ctl: native::Ctl::new(native::Kind::Text {
            value,
            hint,
            secure,
        }),
        handler: Some(Box::new(move |app, change| {
            if let native::Change::Text { value, finished } = change {
                handler(app, value, finished);
            }
        })),
    }
}

/// The settings search, folded like chat search so case and accents do not
/// matter.
struct Filter {
    needle: String,
}

impl Filter {
    fn new(query: &str) -> Self {
        Self {
            needle: crate::util::search_key(query.trim()),
        }
    }

    fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }

    fn finds(&self, text: &Text) -> bool {
        crate::util::search_key(&text.shown).contains(&self.needle)
            || crate::util::search_key(&text.source).contains(&self.needle)
    }

    /// Whether a row shows. A match on the section title keeps the whole
    /// section, as a match on the row keeps the row.
    fn shows(&self, section: &Text, row: &Row) -> bool {
        self.is_empty()
            || self.finds(section)
            || self.finds(&row.title)
            || self.finds(&row.description)
            || row.keywords.iter().any(|keyword| self.finds(keyword))
    }
}

enum Control {
    Form(NativeRow),
    /// A switch bound to a setting.
    Toggle(fn(&mut Settings) -> &mut bool),
    /// A switch bound to the active WhatsApp account.
    AccountToggle(fn(&mut crate::settings::AccountSettings) -> &mut bool),
}

/// A titled card of settings, drawn only when the search leaves a row in it.
struct Section {
    title: Text,
    entries: Vec<(Row, Control)>,
}

impl Section {
    fn new(title: Text) -> Self {
        Self {
            title,
            entries: Vec::new(),
        }
    }

    fn row(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        control: impl Into<NativeRow>,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            ..Row::default()
        };
        self.entries.push((row, Control::Form(control.into())));
    }

    fn toggle(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        field: fn(&mut Settings) -> &mut bool,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            ..Row::default()
        };
        self.entries.push((row, Control::Toggle(field)));
    }

    fn account_toggle(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        field: fn(&mut crate::settings::AccountSettings) -> &mut bool,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            ..Row::default()
        };
        self.entries.push((row, Control::AccountToggle(field)));
    }

    fn group(&mut self, start: usize, keywords: Vec<Text>) {
        for (row, _) in &mut self.entries[start..] {
            row.keywords.extend(keywords.iter().cloned());
        }
    }

    /// The rows the search leaves, in order.
    fn visible(self, filter: &Filter) -> (Text, Vec<(Row, Control)>) {
        let entries = self
            .entries
            .into_iter()
            .filter(|(row, _)| filter.shows(&self.title, row))
            .collect();
        (self.title, entries)
    }
}

type Handlers = Vec<Vec<Option<Handler>>>;

/// Convert a contiguous run of form rows into one AppKit card.
fn native_rows(
    app: &mut App,
    entries: &mut [(Row, Control)],
) -> Option<(Vec<native::Row>, Handlers)> {
    let mut rows = Vec::new();
    let mut handlers: Handlers = Vec::new();
    for (row, control) in entries.iter_mut() {
        let title = row.title.shown.to_string();
        let desc = row.description.shown.to_string();
        let ctls = match control {
            Control::Toggle(field) => {
                let field = *field;
                let on = *field(&mut app.settings);
                vec![switch_ctl(on, move |app, on| {
                    *field(&mut app.settings) = on;
                    app.actions.push(Action::SettingsChanged);
                })]
            }
            Control::AccountToggle(field) => {
                let field = *field;
                let on = *field(&mut app.account_mut().settings);
                vec![switch_ctl(on, move |app, on| {
                    *field(&mut app.account_mut().settings) = on;
                    app.account_mut().mark_settings_dirty();
                })]
            }
            Control::Form(form) => std::mem::take(&mut form.ctls),
        };
        let (vertical, note) = match control {
            Control::Form(form) => (form.vertical, form.note),
            _ => (false, false),
        };
        let mut described = Vec::new();
        let mut hooks = Vec::new();
        for NativeCtl { mut ctl, handler } in ctls {
            // A screen reader hears the row's title unless the control has a name.
            if ctl.access.is_empty() {
                ctl.access = match &ctl.kind {
                    native::Kind::Button { title: action } if action != &title => {
                        format!("{title}, {action}")
                    }
                    _ => title.clone(),
                };
            }
            described.push(ctl);
            hooks.push(handler);
        }
        rows.push(native::Row {
            title: if note { desc.clone() } else { title },
            desc: if note { String::new() } else { desc },
            vertical,
            note,
            ctls: described,
        });
        handlers.push(hooks);
    }
    Some((rows, handlers))
}

#[derive(Default)]
struct Window {
    owner: Option<crate::model::AccountId>,
    page: Option<Page>,
    profile: Option<(String, String)>,
    handlers: Vec<Handlers>,
    #[cfg(any(test, feature = "demo"))]
    choices: Vec<(String, native::Event)>,
}
thread_local! {
    static WINDOW: std::cell::RefCell<Window> = std::cell::RefCell::new(Window::default());
}

fn dispatch(app: &mut App, event: native::Event) {
    if event.slot == native::SLOTS {
        match (event.row, event.change) {
            (0, _) => app
                .actions
                .push(Action::Open(if app.page == Page::Wallpaper {
                    Page::Settings
                } else {
                    Page::Chats
                })),
            (1, native::Change::Text { value, .. }) if app.page == Page::Settings => {
                app.actions.push(Action::SearchSettings(value))
            }
            (2, native::Change::Index(index)) if app.page == Page::Wallpaper => {
                if let Some(&color) = WallpaperColor::choices(app.palette.dark).get(index) {
                    app.actions.push(Action::SetWallpaperColor(color));
                }
            }
            _ => {}
        }
        return;
    }
    if event.change == native::Change::Enter {
        if app.app_lock.form.as_ref().is_some_and(|form| !form.busy) && event.slot == 4 {
            app.actions.push(Action::SubmitAppLockForm)
        } else if event.slot == 6 {
            save_profile(app)
        }
        return;
    }
    // Release the borrow before invoking an edit of the profile draft.
    let mut handlers = WINDOW.with_borrow_mut(|state| std::mem::take(&mut state.handlers));
    if let Some(Some(handler)) = handlers
        .get_mut(event.slot)
        .and_then(|card| card.get_mut(event.row))
        .and_then(|row| row.get_mut(event.ctl))
    {
        handler(app, event.change);
    }
    WINDOW.with_borrow_mut(|state| state.handlers = handlers);
}

/// The offline tour uses the same menu indices and handlers as AppKit.
#[cfg(any(test, feature = "demo"))]
pub(crate) fn menu_choice(app: &mut App, label: &str, select: bool) -> bool {
    let event = WINDOW.with_borrow(|state| {
        state
            .choices
            .iter()
            .find(|(text, _)| text == label)
            .map(|(_, event)| event.clone())
    });
    let Some(event) = event else { return false };
    if select {
        dispatch(app, event);
    }
    true
}

pub fn apply_native(app: &mut App) {
    let events = native::take_events();
    if !matches!(app.page, Page::Settings | Page::Wallpaper)
        || WINDOW.with_borrow(|state| {
            state.owner.as_ref() != Some(&app.account().id)
                || state.page.as_ref() != Some(&app.page)
        })
    {
        WINDOW.with_borrow_mut(|state| *state = Window::default());
        return;
    }
    for event in events {
        dispatch(app, event)
    }
}

pub fn column([x, _, w, _]: [f32; 4]) -> [f32; 2] {
    let width = (w - 64.).clamp(0., 640.);
    [x + (w - width) / 2., width]
}

pub fn show(app: &mut App, rect: [f32; 4], covered: bool) {
    let locale = app.locale;
    let wallpaper = app.page == Page::Wallpaper;
    let focus = !covered && !wallpaper && std::mem::take(&mut app.focus_settings_search);
    let mut meta = serde_json::json!({
        "title": if wallpaper {gettext(locale,"Set chat wallpaper")} else {gettext(locale,"Settings")},
        "back": if wallpaper {gettext(locale,"Back to settings")} else {gettext(locale,"Back (Esc)")},
        "query":app.settings_search,"hint":gettext(locale,"Search settings"),
        "focus":focus,"hidden":covered,"width":column(rect)[1],"account":app.account().id,
        "empty":gettext(locale,"No settings match “{query}”.").replace("{query}",app.settings_search.trim()),
    });
    let groups = if wallpaper {
        let look = app.wallpaper();
        let dark = app.palette.dark;
        let selected = app.settings.wallpaper_color_for(dark);
        let colors = WallpaperColor::choices(dark)
            .iter()
            .map(|&color| {
                serde_json::json!({
                    "name":wallpaper_label(locale,color),
                    "color":super::wallpaper_color(color,&app.palette).to_array(),
                    "selected":color==selected, "theme":color==WallpaperColor::Theme
                })
            })
            .collect::<Vec<_>>();
        meta["preview"] = serde_json::json!({
            "generation":look.image,"title":gettext(locale,"Wallpaper preview"),"color":look.color,"ink":crate::wallpaper::doodle_ink(look.color),
            "image":app.account().settings.wallpaper_image.as_ref().map(|path|path.to_string_lossy()),
            "doodles":look.doodles,"colors":colors
        });
        let mut section = Section::new(Text::default());
        section.row(
            translated(locale, "Add doodles"),
            translated(locale, "Show the default doodles over the selected colour."),
            vec![switch_ctl(look.doodles, |app, on| {
                app.actions.push(Action::SetWallpaperDoodles(on))
            })],
        );
        let mut buttons = vec![button_ctl(
            gettext(locale, "Choose image…").into_owned(),
            |app| app.actions.push(Action::PickWallpaperImage),
        )];
        if app.account().settings.wallpaper_image.is_some() {
            buttons.push(button_ctl(
                gettext(locale, "Remove image").into_owned(),
                |app| app.actions.push(Action::RemoveWallpaperImage),
            ));
        }
        section.row(
            "",
            "",
            NativeRow {
                vertical: true,
                ctls: buttons,
                ..Default::default()
            },
        );
        vec![section]
    } else {
        sections(app)
    };
    let filter = Filter::new(if wallpaper { "" } else { &app.settings_search });
    let mut hooks = Vec::with_capacity(groups.len());
    native::begin(rect, meta);
    #[cfg(any(test, feature = "demo"))]
    let mut choices = Vec::new();
    for (slot, section) in groups.into_iter().enumerate() {
        let (title, mut entries) = section.visible(&filter);
        if entries.is_empty() {
            hooks.push(vec![]);
            continue;
        }
        let Some((rows, handlers)) = native_rows(app, &mut entries) else {
            continue;
        };
        #[cfg(any(test, feature = "demo"))]
        if slot == 0 {
            for (row, settings) in rows.iter().enumerate() {
                for (ctl, control) in settings.ctls.iter().enumerate() {
                    if let native::Kind::Popup { items, .. } = &control.kind {
                        for (index, name) in items.iter().enumerate() {
                            choices.push((
                                name.clone(),
                                native::Event {
                                    slot,
                                    row,
                                    ctl,
                                    change: native::Change::Index(index),
                                },
                            ));
                        }
                    }
                }
            }
        }
        hooks.push(handlers);
        native::submit(native::Frame {
            slot,
            title: title.shown.into_owned(),
            rows,
        });
    }
    WINDOW.with_borrow_mut(|state| {
        #[cfg(any(test, feature = "demo"))]
        {
            state.choices = choices;
        }
        state.handlers = hooks;
        state.owner = Some(app.account().id.clone());
        state.page = Some(app.page.clone());
    });
}

/// What the theme setting says under it while the catalogue loads or when
/// something went wrong. Each message is asked for by itself, so every
/// language can say it its own way, and through `translated`, so that the
/// search keeps its English words.
fn theme_status(locale: Locale, status: fastframe_theme::Status) -> Text {
    use fastframe_theme::{Problem, Status};
    match status {
        Status::Loading => translated(locale, "Loading local themes…"),
        Status::SelectedUnavailable => translated(
            locale,
            "The selected theme is unavailable. Keeping the last usable appearance. See the log for details.",
        ),
        Status::Problem(Problem::Unreadable) => translated(
            locale,
            "The themes folder could not be read. See the log for details.",
        ),
        Status::Problem(Problem::TooManyEntries) => translated(
            locale,
            "The themes folder has more than 512 entries. Keep fewer files there to list the custom palettes.",
        ),
        Status::Problem(Problem::TooManyThemes) => translated(
            locale,
            "Only 128 custom palettes can be listed. Keep fewer JSON files in the themes folder to see the rest.",
        ),
        Status::Problem(Problem::LoaderFailed | _) => translated(
            locale,
            "Custom themes could not be loaded. Run fs-whats reload-themes to try again.",
        ),
    }
}

/// Every settings section, in page order, with the rows this setup offers.
fn sections(app: &mut App) -> Vec<Section> {
    let locale = app.locale;
    let palette = app.palette;

    let mut appearance = Section::new(translated(locale, "Appearance"));
    let status = app
        .custom_themes
        .status(app.settings.custom_theme.as_deref());
    let detail = if let Some(status) = status {
        theme_status(locale, status)
    } else {
        Text::default()
    };
    appearance.row(
        translated(locale, "Theme"),
        detail,
        NativeRow {
            vertical: true,
            ctls: theme_native(app),
            ..Default::default()
        },
    );
    appearance.row(
        translated(locale, "Font"),
        translated(
            locale,
            "System is your desktop's interface font. Inter looks the same on every computer.",
        ),
        vec![popup_ctl(
            FontChoice::ALL
                .iter()
                .map(|&choice| font_name(locale, choice))
                .collect(),
            FontChoice::ALL
                .iter()
                .position(|&choice| choice == app.settings.font)
                .map_or(-1, |at| at as i32),
            |app, at| {
                if let Some(&choice) = FontChoice::ALL.get(at) {
                    app.actions.push(Action::SetFont(choice));
                }
            },
        )],
    );
    appearance.row(
        translated(locale, "Wallpaper"),
        Text::default(),
        vec![button_ctl(
            if app.account().settings.wallpaper_image.is_some() {
                crate::i18n::gettext(locale, "Image").into_owned()
            } else {
                wallpaper_label(locale, app.settings.wallpaper_color_for(palette.dark))
            },
            |app| app.actions.push(Action::Open(Page::Wallpaper)),
        )],
    );
    appearance.row(
        translated(locale, "Zoom"),
        keyed(translated(
            locale,
            "Ctrl+Plus and Ctrl+Minus work anywhere, and Ctrl+0 resets it.",
        )),
        vec![NativeCtl {
            ctl: native::Ctl::new(native::Kind::Stepper {
                text: format!("{:.0}%", app.settings.zoom * 100.0),
            })
            .access(crate::i18n::gettext(locale, "Zoom").into_owned()),
            handler: Some(Box::new(|app, change| {
                if let native::Change::Index(up) = change {
                    app.actions
                        .push(Action::ZoomBy(if up == 1 { 0.1 } else { -0.1 }));
                }
            })),
        }],
    );
    appearance.row(translated(locale, "Language"), "", language_native(app));

    let mut chats = Section::new(translated(locale, "Chats"));
    chats.toggle(
        translated(locale, "Enter sends"),
        keyed(translated(locale, "When off, Ctrl+Enter sends.")),
        |settings| &mut settings.enter_sends,
    );
    chats.account_toggle(
        translated(locale, "Download files automatically"),
        translated(
            locale,
            "Files up to 64 MiB download as they come into view.",
        ),
        |settings| &mut settings.auto_download,
    );
    chats.account_toggle(
        translated(locale, "Fetch older history"),
        translated(
            locale,
            "Asks your phone in the background for older messages in the open, pinned and ten most recent chats.",
        ),
        |settings| &mut settings.history_prefetch,
    );
    chats.row(
        translated(locale, "Keep chats archived"),
        translated(
            locale,
            "When off, a new message brings an archived chat back to the list.",
        ),
        vec![switch_ctl(app.settings.keep_chats_archived, |app, keep| {
            app.actions.push(Action::SetKeepChatsArchived(keep))
        })],
    );
    chats.row(
        translated(locale, "Locked chats code"),
        translated(
            locale,
            "Opens the Locked tab on this computer. It hides chats, it does not encrypt them.",
        ),
        lock_code_native(app),
    );
    let mut notifications = Section::new(translated(locale, "Notifications"));
    notifications.account_toggle(
        translated(locale, "Desktop notifications"),
        translated(
            locale,
            "For chats you are not looking at. Muted chats stay quiet.",
        ),
        |settings| &mut settings.notifications,
    );
    if app.account().settings.notifications {
        let (title, description) = sound_text(locale, false);
        notifications.toggle(
            translated(locale, "Show message content in notifications"),
            translated(locale, "When off, they say only “New message”."),
            |settings| &mut settings.notification_content,
        );
        notifications.row(title, description, sound_native(app, false));
        notifications.row(
            translated(locale, "Limit repeat notifications"),
            translated(
                locale,
                "After one notification, a chat stays quiet for 10 minutes. Opening the chat resets this. In groups, mentions and replies to you still notify.",
            ),
            vec![popup_ctl(
                crate::settings::NotificationLimit::ALL
                    .iter()
                    .map(|limit| limit.label(locale).into_owned())
                    .collect(),
                crate::settings::NotificationLimit::ALL
                    .iter()
                    .position(|&limit| limit == app.account().settings.limit_notifications)
                    .map_or(-1, |at| at as i32),
                |app, at| {
                    if let Some(&limit) = crate::settings::NotificationLimit::ALL.get(at) {
                        app.account_mut().settings.limit_notifications = limit;
                        app.account_mut().mark_settings_dirty();
                    }
                },
            )],
        );
        notifications.toggle(
            translated(locale, "Play sounds for group messages"),
            translated(
                locale,
                "When off, only mentions and replies to you make a sound.",
            ),
            |settings| &mut settings.group_sounds,
        );
        let (title, description) = sound_text(locale, true);
        notifications.row(title, description, sound_native(app, true));
    }

    let mut devices = Section::new(translated(locale, "Audio and video"));
    devices.row(
        translated(locale, "Microphone"),
        translated(locale, "For voice messages and calls."),
        vec![device_native(app, DeviceKind::Microphone)],
    );
    devices.row(
        translated(locale, "Speaker"),
        translated(
            locale,
            "For voice messages, videos, sounds and calls. A sound already playing finishes where it started.",
        ),
        vec![device_native(app, DeviceKind::Speaker)]);
    devices.row(
        translated(locale, "Camera"),
        translated(locale, "For video calls."),
        vec![device_native(app, DeviceKind::Camera)],
    );
    let mut privacy = Section::new(translated(locale, "Privacy"));
    let receipts_note = if app.account_receipts_off {
        translated(locale, "Off for your account, so only groups get them.")
    } else {
        translated(locale, "Let people see when you read their messages.")
    };
    privacy.account_toggle(
        translated(locale, "Send read receipts"),
        receipts_note,
        |settings| &mut settings.send_read_receipts,
    );
    privacy.account_toggle(
        translated(locale, "Show when you are typing"),
        "",
        |settings| &mut settings.send_typing,
    );
    app_lock_rows(app, &mut privacy);
    privacy.row(
        translated(locale, "Blocked contacts"),
        "",
        vec![button_ctl(
            crate::i18n::gettext(locale, "Manage").into_owned(),
            |app| {
                app.actions
                    .push(Action::ShowDialog(Dialog::BlockedContacts));
            },
        )],
    );
    // The account values live on the phone: they are shown once fetched and
    // edited only while connected with a fresh snapshot.
    let editable = app.is_connected() && app.account_privacy.editable();
    let note = if app.account_privacy.fetch_failed {
        Some(crate::i18n::gettext(
            locale,
            "Could not load your account privacy. Trying again when FS Whats reconnects.",
        ))
    } else if !app.is_connected() {
        Some(crate::i18n::gettext(
            locale,
            "Connect to WhatsApp to change your account privacy.",
        ))
    } else if !app.account_privacy.loaded {
        Some(crate::i18n::gettext(
            locale,
            "Loading your account privacy…",
        ))
    } else {
        None
    };
    if let Some(note) = note {
        privacy.row(
            "",
            note.into_owned(),
            NativeRow {
                note: true,
                ..Default::default()
            },
        );
    }
    for kind in PrivacyKind::ALL {
        let Some(current) = app.account_privacy.get(kind) else {
            continue;
        };
        let title = Text {
            shown: kind.label(locale),
            source: kind.label(Locale::English),
        };
        let mut description = Text {
            shown: kind.hint(locale),
            source: kind.hint(Locale::English),
        };
        // The people an Except list leaves out are chosen on the phone.
        if current == PrivacyChoice::Except {
            let note = translated(locale, "Change who is excluded on your phone.");
            let join = |hint: &str, note: &str| {
                if hint.is_empty() {
                    note.to_owned()
                } else {
                    format!("{hint} {note}")
                }
            };
            description = Text {
                shown: join(&description.shown, &note.shown).into(),
                source: join(&description.source, &note.source).into(),
            };
        }
        privacy.row(
            title,
            description,
            vec![privacy_native(app, kind, editable)],
        );
    }

    let mut system = Section::new(translated(locale, "System"));
    // A closed Mac app stays in the Dock, which brings its window back, so
    // on macOS the same setting decides only the menu-bar item.
    system.toggle(
        translated(locale, "Show in the menu bar"),
        keyed(translated(
            locale,
            "Closing the window keeps FS Whats in the Dock. Quit with Ctrl+Q.",
        )),
        |settings| &mut settings.keep_running_in_background,
    );
    if app.start_with_system.is_some() {
        system.row(
            translated(locale, "Start at login"),
            translated(locale, "Starts in the tray, without a window."),
            vec![switch_ctl(
                app.start_with_system.unwrap_or(false),
                |app, on| app.actions.push(Action::SetStartWithSystem(on)),
            )],
        );
    }
    system.toggle(
        translated(locale, "Check for updates"),
        if matches!(locale, Locale::Spanish) {
            "Sparkle busca versiones nuevas en GitHub cada día."
        } else {
            "Sparkle checks GitHub for new versions daily."
        },
        |settings| &mut settings.check_for_updates,
    );
    system.toggle(
        translated(locale, "Download updates automatically"),
        if matches!(locale, Locale::Spanish) {
            "Permitir que Sparkle descargue e instale actualizaciones automáticamente."
        } else {
            "Allow Sparkle to download and install updates automatically."
        },
        |settings| &mut settings.download_updates_automatically,
    );
    let environment = app
        .settings
        .proxy
        .is_empty()
        .then(crate::proxy::for_whatsapp)
        .flatten();
    let description = match environment {
        Some(proxy) => {
            let redacted = proxy.redacted();
            let text = translated(locale, "Using {proxy} from the environment.");
            Text {
                shown: text.shown.replace("{proxy}", &redacted).into(),
                source: text.source.replace("{proxy}", &redacted).into(),
            }
        }
        None => translated(
            locale,
            "For WhatsApp and media. Empty uses ALL_PROXY or HTTPS_PROXY.",
        ),
    };
    system.row(
        translated(locale, "Proxy"),
        description,
        vec![text_ctl(
            app.settings.proxy.clone(),
            "socks5h://127.0.0.1:9050".into(),
            false,
            |app, value, finished| {
                if finished {
                    app.actions.push(Action::SetProxy(value));
                }
            },
        )],
    );
    system.row(
        translated(locale, "GIPHY API key"),
        if crate::settings::BUILT_IN_GIPHY_KEY.is_some() {
            translated(
                locale,
                "For GIF search. Replaces the key this build includes.",
            )
        } else {
            translated(
                locale,
                "For GIF search. Get a free key at developers.giphy.com.",
            )
        },
        vec![text_ctl(
            app.settings.giphy_key.clone(),
            String::new(),
            false,
            |app, value, finished| {
                if !finished {
                    app.settings.giphy_key = value;
                    app.actions.push(Action::SettingsChanged);
                }
            },
        )],
    );

    let mut account_section = Section::new(translated(locale, "Account"));
    profile_rows(app, &mut account_section);

    let mut files = Section::new(translated(locale, "Files"));
    // The account on screen: each number keeps its own archive and media.
    let state = app.account().dirs.state.clone();
    let open_folder = crate::i18n::gettext(locale, "Open folder");
    files.row(
        translated(locale, "Message archive"),
        app.account().dirs.archive_db().display().to_string(),
        vec![button_ctl(open_folder.to_string(), move |app| {
            app.actions.push(Action::OpenFolder(state.clone()));
        })],
    );
    let media = app
        .settings
        .download_folder
        .clone()
        .unwrap_or_else(|| app.account().dirs.media_cache_dir());
    let path = media.display().to_string();
    let mut downloads = vec![
        button_ctl(open_folder.into_owned(), move |app| {
            let _ = std::fs::create_dir_all(&media);
            app.actions.push(Action::OpenFolder(media.clone()));
        }),
        button_ctl(
            crate::i18n::gettext(locale, "Change…").into_owned(),
            |app| {
                app.actions.push(Action::PickDownloadFolder);
            },
        ),
    ];
    if app.settings.download_folder.is_some() {
        downloads.push(button_ctl(
            crate::i18n::gettext(locale, "Use default").into_owned(),
            |app| {
                app.actions.push(Action::SetDownloadFolder(None));
            },
        ));
    }
    files.row(
        translated(locale, "Downloads"),
        path,
        NativeRow {
            vertical: true,
            ctls: downloads,
            ..Default::default()
        },
    );
    storage_rows(app, &mut files);
    let log = app.dirs.log_file();
    files.row(
        translated(locale, "Log"),
        log.display().to_string(),
        vec![button_ctl(
            crate::i18n::gettext(locale, "Open").into_owned(),
            move |app| {
                app.actions.push(Action::OpenLog(log.clone()));
            },
        )],
    );

    let mut about_section = Section::new(translated(locale, "About"));
    about_rows(locale, &mut about_section);

    vec![
        appearance,
        chats,
        notifications,
        devices,
        privacy,
        system,
        account_section,
        files,
        about_section,
    ]
}

/// The app lock: a password, how long FS Whats may go unused, and the form
/// that sets, changes, or removes the password.
fn app_lock_rows(app: &App, privacy: &mut Section) {
    use crate::app_lock::FormMode;
    let locale = app.locale;
    let enabled = app.settings.app_lock_hash.is_some();
    // The row's controls sit left to right here.
    let modes = if enabled {
        vec![
            (FormMode::Change, "Change password…"),
            (FormMode::TurnOff, "Turn off…"),
        ]
    } else {
        vec![(FormMode::Set, "Set password…")]
    };
    privacy.row(
        translated(locale, "App lock"),
        translated(
            locale,
            "Asks for a password at start and after a while unused. It keeps people using this computer out of your chats and encrypts nothing more. A forgotten password means unlinking.",
        ),
        modes
            .into_iter()
            .map(|(mode, label)| {
                button_ctl(
                    crate::i18n::gettext(locale, label).into_owned(),
                    move |app| {
                        app.actions.push(Action::AppLockForm(Some(mode)));
                    },
                )
            })
            .collect::<Vec<_>>()
    );

    if app.app_lock.form.is_some() {
        password_rows(app, privacy);
    }
    if enabled {
        privacy.row(
            translated(locale, "Lock after"),
            keyed(translated(
                locale,
                "Time without using FS Whats, also counted while it is in the tray. Ctrl+Shift+L locks it at once.",
            )),
            vec![popup_ctl(
                crate::settings::AutoLock::ALL
                    .iter()
                    .map(|after| after.label(locale).into_owned())
                    .collect(),
                crate::settings::AutoLock::ALL
                    .iter()
                    .position(|&after| after == app.settings.app_lock_after)
                    .map_or(-1, |at| at as i32),
                |app, at| {
                    if let Some(&after) = crate::settings::AutoLock::ALL.get(at) {
                        app.actions.push(Action::SetAutoLock(after));
                    }
                },
            )],
        );
    }
}

/// A translated description that names keys, with Cmd and Option on macOS.
/// The search still finds it by its English source.
fn keyed(text: Text) -> Text {
    Text {
        shown: super::keys::label(&text.shown).into(),
        source: text.source,
    }
}

/// The website's page on writing a theme.
const THEMES_GUIDE: &str =
    "https://github.com/gitlares/fs-whatsapp/blob/main/docs/_reference/themes.md";

fn wallpaper_label(locale: Locale, color: WallpaperColor) -> String {
    match color {
        WallpaperColor::Theme => {
            crate::i18n::pgettext(locale, "wallpaper colour", "Theme").into_owned()
        }
        color => color.label().to_owned(),
    }
}

fn password_rows(app: &App, section: &mut Section) {
    use crate::app_lock::{FormError, FormMode, MIN_PASSWORD_CHARS};
    let Some(form) = &app.app_lock.form else {
        return;
    };
    let locale = app.locale;
    let start = section.entries.len();
    let mode = form.mode;
    let count = MIN_PASSWORD_CHARS.to_string();
    let title = match mode {
        FormMode::Set => "Set an app lock password",
        FormMode::Change => "Change the app lock password",
        FormMode::TurnOff => "Turn off the app lock",
    };
    let mut fields = vec![];
    if mode != FormMode::Set {
        fields.push((
            0,
            gettext(locale, "Current password").into_owned(),
            &form.current,
        ));
    }
    if mode != FormMode::TurnOff {
        fields.push((
            1,
            gettext(locale, "New password, at least {count} characters").replace("{count}", &count),
            &form.new,
        ));
        fields.push((
            2,
            gettext(locale, "Type the new password again").into_owned(),
            &form.confirm,
        ));
    }
    for (index, hint, value) in fields {
        let mut ctl = text_ctl(value.clone(), hint.clone(), true, move |app, value, _| {
            if let Some(form) = app
                .app_lock
                .form
                .as_mut()
                .filter(|f| !f.busy && f.mode == mode)
            {
                match index {
                    0 => form.current = value,
                    1 => form.new = value,
                    _ => form.confirm = value,
                }
            }
        });
        ctl.ctl = ctl.ctl.disabled(form.busy).access(hint.clone());
        ctl.ctl.enter = true;
        section.row(hint, "", vec![ctl]);
    }
    let error = form
        .error
        .map(|error| match error {
            FormError::TooShort => {
                gettext(locale, "The password needs at least {count} characters.")
                    .replace("{count}", &count)
            }
            FormError::Mismatch => {
                gettext(locale, "The two new passwords are different.").into_owned()
            }
            FormError::WrongCurrent => gettext(locale, "Wrong password. Try again.").into_owned(),
        })
        .unwrap_or_default();
    let confirm = match mode {
        FormMode::Set => "Turn on",
        FormMode::Change => "Change password",
        FormMode::TurnOff => "Turn off",
    };
    let mut buttons = vec![
        button_ctl(gettext(locale, confirm).into_owned(), |app| {
            app.actions.push(Action::SubmitAppLockForm)
        }),
        button_ctl(gettext(locale, "Cancel").into_owned(), |app| {
            app.actions.push(Action::AppLockForm(None))
        }),
    ];
    for button in &mut buttons {
        button.ctl.enabled = !form.busy;
    }
    section.row(translated(locale, title), error, buttons);
    section.group(
        start,
        vec![
            translated(locale, "App lock"),
            translated(locale, "Lock after"),
        ],
    );
}

fn save_profile(app: &mut App) {
    if let Some((name, about)) = WINDOW.with_borrow_mut(|state| state.profile.take()) {
        let name = name.trim();
        let about = about.trim();
        let name =
            (!name.is_empty() && app.me_name.as_deref() != Some(name)).then(|| name.to_owned());
        let about =
            (app.me_about.as_deref().unwrap_or_default() != about).then(|| about.to_owned());
        if name.is_some() || about.is_some() {
            app.actions.push(Action::SetProfile { name, about })
        }
    }
}

fn profile_rows(app: &mut App, section: &mut Section) {
    let locale = app.locale;
    let me = app.me.clone().unwrap_or_default();
    let name = app
        .me_name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| gettext(locale, "Linked device").into_owned());
    let phone = crate::model::phone_of(&me)
        .map(crate::util::phone)
        .unwrap_or_else(|| me.clone());
    let path = app
        .avatar_full(&me)
        .or_else(|| app.avatar(&me))
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut picture = button_ctl("", |app| app.actions.push(Action::PickProfilePicture));
    picture.ctl.kind = native::Kind::Picture { path };
    picture.ctl.access = gettext(locale, "Change profile picture").into_owned();
    section.row(name, phone, vec![picture]);
    let edit = gettext(locale, "Edit your name and About").into_owned();
    let about = crate::i18n::pgettext(locale, "profile", "About").into_owned();
    if let Some((name, draft)) = WINDOW.with_borrow(|state| state.profile.clone()) {
        for (title, value, limit) in [
            (gettext(locale, "Your name").into_owned(), name, 25),
            (about.clone(), draft, 139),
        ] {
            let mut ctl = text_ctl(value, title.clone(), false, move |_, value, _| {
                WINDOW.with_borrow_mut(|state| {
                    if let Some(draft) = &mut state.profile {
                        let value = value.chars().take(limit).collect();
                        if limit == 25 {
                            draft.0 = value
                        } else {
                            draft.1 = value
                        }
                    }
                });
            });
            ctl.ctl.limit = limit as i32;
            ctl.ctl.enter = true;
            section.row(title, "", vec![ctl]);
        }
        section.row(
            "",
            "",
            vec![
                button_ctl(gettext(locale, "Save").into_owned(), save_profile),
                button_ctl(gettext(locale, "Cancel").into_owned(), |_| {
                    WINDOW.with_borrow_mut(|state| state.profile = None)
                }),
            ],
        );
    } else {
        section.row(
            about,
            app.me_about.clone().unwrap_or_default(),
            vec![button_ctl(edit, |app| {
                WINDOW.with_borrow_mut(|state| {
                    state.profile = Some((
                        app.me_name.clone().unwrap_or_default(),
                        app.me_about.clone().unwrap_or_default(),
                    ))
                })
            })],
        );
    }
    let leave = if app.has_several_accounts() {
        "Remove this account"
    } else {
        "Unlink this computer"
    };
    section.row(
        "",
        "",
        vec![
            button_ctl(gettext(locale, "Add account").into_owned(), |app| {
                app.actions.push(Action::AddAccount)
            }),
            button_ctl(gettext(locale, leave).into_owned(), |app| {
                let dialog = if app.has_several_accounts() {
                    Dialog::ConfirmRemoveAccount(app.account().id.clone())
                } else {
                    Dialog::ConfirmUnlink
                };
                app.actions.push(Action::ShowDialog(dialog))
            }),
        ],
    );
    section.group(
        0,
        vec![
            translated(locale, "Your name"),
            translated(locale, "About"),
            translated(locale, "Change profile picture"),
            translated(locale, "Unlink this computer"),
            translated(locale, "Add account"),
            translated(locale, "Remove this account"),
        ],
    );
}

fn about_rows(locale: Locale, section: &mut Section) {
    let logo = NativeCtl {
        ctl: native::Ctl::new(native::Kind::Logo),
        handler: None,
    };
    section.row(
        format!("FS Whats {}", env!("CARGO_PKG_VERSION")),
        "WhatsApp · macOS · Rust · AppKit",
        vec![logo],
    );
    section.row(
        "",
        "",
        NativeRow {
            vertical: true,
            ctls: vec![
                button_ctl(gettext(locale, "Keyboard shortcuts").into_owned(), |app| {
                    app.actions.push(Action::ShowDialog(Dialog::Shortcuts))
                }),
                button_ctl(gettext(locale, "About").into_owned(), |app| {
                    app.actions.push(Action::ShowDialog(Dialog::About))
                }),
                button_ctl(gettext(locale, "Source code").into_owned(), |app| {
                    app.actions
                        .push(Action::OpenUrl(env!("CARGO_PKG_REPOSITORY").to_owned()))
                }),
                button_ctl(
                    gettext(locale, "Built with love by {name}")
                        .replace("{name}", "Carmine Paolino"),
                    |app| {
                        app.actions
                            .push(Action::OpenUrl(super::widgets::AUTHOR_URL.to_owned()))
                    },
                ),
            ],
            ..Default::default()
        },
    );
    section.group(
        0,
        vec![
            "FS Whats".into(),
            translated(locale, "Keyboard shortcuts"),
            translated(locale, "Source code"),
        ],
    );
}

fn storage_rows(app: &App, section: &mut Section) {
    let locale = app.locale;
    let start = section.entries.len();
    let stats = app.storage_stats.unwrap_or_default();
    let total = stats.bytes_total();
    let mut clear = button_ctl(gettext(locale, "Clear…").into_owned(), |app| {
        let id = app.account().id.clone();
        app.actions
            .push(Action::ShowDialog(Dialog::ConfirmClearMediaCache(id)));
    });
    clear.ctl.enabled = total > 0 && !app.storage_clearing;
    let label = gettext(locale, "Storage used");
    let shown = if app.storage_stats.is_some() {
        format!("{label} · {}", crate::util::bytes(total))
    } else {
        label.into_owned()
    };
    let hint=gettext(locale,"Photos, videos, stickers and files {account} downloaded to this computer. Clearing them keeps your messages; attachments download again when you open them.").replace("{account}", &app.account().display_label(locale));
    section.row(shown, hint, vec![clear]);
    if app.storage_stats.is_some() {
        for (label, count, bytes, always) in [
            (
                crate::i18n::gettext(locale, "Images"),
                stats.images,
                stats.image_bytes,
                true,
            ),
            (
                crate::i18n::gettext(locale, "Videos and GIFs"),
                stats.videos,
                stats.video_bytes,
                true,
            ),
            (
                crate::i18n::gettext(locale, "Stickers"),
                stats.stickers,
                stats.sticker_bytes,
                true,
            ),
            (
                crate::i18n::gettext(locale, "Other"),
                stats.other,
                stats.other_bytes,
                false,
            ),
        ] {
            if always || count > 0 {
                let percent =
                    crate::model::StorageStats::bar_width(bytes, total, 100.).round() as u8;
                section.row(
                    label.into_owned(),
                    format!("{count} · {}", crate::util::bytes(bytes)),
                    vec![NativeCtl {
                        ctl: native::Ctl::new(native::Kind::Meter { percent }),
                        handler: None,
                    }],
                );
            }
        }
    }
    section.group(
        start,
        [
            "Storage used",
            "Media cache",
            "Images",
            "Videos and GIFs",
            "Stickers",
            "Other",
            "Clear…",
        ]
        .map(|text| translated(locale, text))
        .to_vec(),
    );
}

/// Title and description of the sound for new messages or for mentions and
/// replies to us.
fn sound_text(locale: Locale, mention: bool) -> (Text, Text) {
    if mention {
        (
            translated(locale, "Mention sound"),
            translated(locale, "When a group mentions you or replies to you."),
        )
    } else {
        (translated(locale, "Message sound"), Text::default())
    }
}

/// The devices of one kind the machine reports, as `(id, name)`.
fn listed_devices(app: &App, kind: DeviceKind) -> Vec<(String, String)> {
    let list = &app.call_devices;
    match kind {
        DeviceKind::Microphone => list
            .microphones
            .iter()
            .map(|device| (device.id.clone(), device.label.clone()))
            .collect(),
        DeviceKind::Speaker => list
            .speakers
            .iter()
            .map(|device| (device.id.clone(), device.label.clone()))
            .collect(),
        DeviceKind::Camera => list
            .cameras
            .iter()
            .map(|device| (device.id.clone(), device.label.clone()))
            .collect(),
    }
}

/// What a device picker shows for the current choice: the device's name, the
/// default, or, for a device that is not plugged in now, the name saved when
/// it was picked or last seen (its id, for a choice saved before names were)
/// and that it is not connected.
fn device_label(
    locale: Locale,
    devices: &crate::settings::DevicePreferences,
    kind: DeviceKind,
    listed: &[(String, String)],
) -> String {
    let Some(id) = devices.get(kind) else {
        return default_device_label(locale, kind);
    };
    if let Some((_, name)) = listed.iter().find(|(known, _)| known == id) {
        return name.clone();
    }
    let saved = devices.name(kind).unwrap_or(id).to_owned();
    // An empty list means discovery has not answered yet, not that nothing is
    // plugged in.
    if listed.is_empty() {
        return saved;
    }
    format!(
        "{saved} ({})",
        crate::i18n::gettext(locale, "not connected")
    )
}

/// The picker's first entry: the system default for sound, the first camera
/// for video, since a camera has no system default.
fn default_device_label(locale: Locale, kind: DeviceKind) -> String {
    match kind {
        DeviceKind::Camera => crate::i18n::gettext(locale, "First camera").into_owned(),
        DeviceKind::Microphone | DeviceKind::Speaker => {
            crate::i18n::gettext(locale, "System default").into_owned()
        }
    }
}

/// "Inter" is a name; "System" is a word.
fn font_name(locale: Locale, choice: FontChoice) -> String {
    match choice {
        FontChoice::System => crate::i18n::gettext(locale, "System").into_owned(),
        FontChoice::Inter => choice.label().to_owned(),
    }
}

/// The theme menu with the two buttons beneath it, as AppKit draws them.
fn theme_native(app: &App) -> Vec<NativeCtl> {
    let locale = app.locale;
    let choices: Vec<ThemeChoice> = ThemeChoice::ALL.to_vec();
    let customs: Vec<String> = app
        .custom_themes
        .picker_themes()
        .map(|theme| theme.filename.clone())
        .collect();
    let mut items: Vec<String> = choices
        .iter()
        .map(|choice| choice.said(locale).into_owned())
        .collect();
    items.extend(
        customs
            .iter()
            .map(|name| fastframe_theme::display_name(name).to_owned()),
    );
    let selected = match app.settings.custom_theme.as_deref() {
        Some(name) => customs
            .iter()
            .position(|custom| custom == name)
            .map(|at| at + choices.len()),
        None => choices
            .iter()
            .position(|&choice| choice == app.settings.theme),
    }
    .map_or(-1, |at| at as i32);
    vec![
        popup_ctl(items, selected, move |app, at| {
            if let Some(&choice) = choices.get(at) {
                app.actions.push(Action::SetTheme(choice));
            } else if let Some(custom) = customs.get(at - choices.len()) {
                app.actions.push(Action::SetCustomTheme(custom.clone()));
            }
        }),
        button_ctl(
            crate::i18n::gettext(locale, "Open themes folder").into_owned(),
            |app| app.actions.push(Action::OpenThemesFolder),
        ),
        button_ctl(
            crate::i18n::gettext(locale, "How to make a theme").into_owned(),
            |app| app.actions.push(Action::OpenUrl(THEMES_GUIDE.to_owned())),
        ),
    ]
}

/// The interface language menu.
fn language_native(app: &App) -> Vec<NativeCtl> {
    let locale = app.locale;
    let mut items = vec![crate::i18n::gettext(locale, "Auto").into_owned()];
    items.extend(Locale::ALL.iter().map(|each| each.label().to_owned()));
    let selected = match app.settings.interface_language {
        None => 0,
        Some(chosen) => Locale::ALL
            .iter()
            .position(|&each| each == chosen)
            .map_or(-1, |at| at as i32 + 1),
    };
    vec![popup_ctl(items, selected, |app, at| {
        let language = at
            .checked_sub(1)
            .and_then(|at| Locale::ALL.get(at))
            .copied();
        app.actions.push(Action::SetInterfaceLanguage(language));
    })]
}

/// How many times the locked chats code was cleared: the field is secure, so
/// Rust cannot read it back and tells AppKit to empty it by this number.
fn lock_code_epoch() -> &'static std::sync::atomic::AtomicU32 {
    static EPOCH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    &EPOCH
}

/// The locked chats code field and the button that clears the code. The
/// typed code is kept only in AppKit's field and as the hash in the settings.
fn lock_code_native(app: &App) -> Vec<NativeCtl> {
    use std::sync::atomic::Ordering;
    let locale = app.locale;
    let mut field = text_ctl(
        String::new(),
        crate::i18n::gettext(locale, "Secret code").into_owned(),
        true,
        |app, value, finished| {
            if !finished {
                app.actions
                    .push(Action::SetChatLockCode(Some(value.trim().to_owned())));
            }
        },
    );
    field.ctl = field.ctl.epoch(lock_code_epoch().load(Ordering::Relaxed));
    let mut ctls = vec![field];
    if app.settings.chat_lock_code_hash.is_some() {
        ctls.push(button_ctl(
            crate::i18n::gettext(locale, "Clear").into_owned(),
            |app| {
                lock_code_epoch().fetch_add(1, Ordering::Relaxed);
                app.actions.push(Action::SetChatLockCode(None));
            },
        ));
    }
    ctls
}

/// The sound menu, with a button that plays the current choice.
fn sound_native(app: &App, mention: bool) -> Vec<NativeCtl> {
    use crate::i18n::{gettext, pgettext};
    use crate::settings::NotificationSound;
    let locale = app.locale;
    let current = if mention {
        app.settings.mention_sound.clone()
    } else {
        app.settings.message_sound.clone()
    };
    let mut sounds: Vec<(NotificationSound, String)> = vec![
        (NotificationSound::Receive, "Fieltro".into()),
        (
            NotificationSound::Alert,
            gettext(locale, "Pidgin alert").into_owned(),
        ),
        (
            NotificationSound::System,
            gettext(locale, "System default").into_owned(),
        ),
        (
            NotificationSound::None,
            pgettext(locale, "sound", "None").into_owned(),
        ),
    ];
    // A file chosen earlier is listed first, so the menu can show it.
    if let NotificationSound::Custom(path) = &current {
        let name = path.file_name().map_or_else(
            || gettext(locale, "Custom").into_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        sounds.insert(0, (current.clone(), name));
    }
    let selected = sounds
        .iter()
        .position(|(sound, _)| *sound == current)
        .map_or(-1, |at| at as i32);
    let mut items: Vec<String> = sounds.iter().map(|(_, name)| name.clone()).collect();
    items.push(gettext(locale, "Choose a file…").into_owned());
    let mut ctls = Vec::new();
    if !matches!(current, NotificationSound::System | NotificationSound::None) {
        let playing = current.clone();
        ctls.push(button_ctl(
            gettext(locale, "Play").into_owned(),
            move |app| app.actions.push(Action::PreviewSound(playing.clone())),
        ));
    }
    ctls.push(popup_ctl(items, selected, move |app, at| {
        if let Some((sound, _)) = sounds.get(at) {
            app.actions.push(Action::SetNotificationSound {
                mention,
                sound: sound.clone(),
            });
        } else {
            app.actions.push(Action::PickNotificationSound { mention });
        }
    }));
    if let Some(last) = ctls.last_mut() {
        last.ctl.width = 170;
    }
    ctls
}

/// A microphone, speaker or camera picker from the devices the machine reports.
fn device_native(app: &App, kind: DeviceKind) -> NativeCtl {
    let locale = app.locale;
    let listed = listed_devices(app, kind);
    let current = app.settings.devices.get(kind).map(str::to_owned);
    let mut items = vec![default_device_label(locale, kind)];
    items.extend(listed.iter().map(|(_, name)| name.clone()));
    let at = current
        .as_deref()
        .map(|id| listed.iter().position(|(known, _)| known == id));
    let selected = match at {
        None => 0,
        Some(Some(at)) => at as i32 + 1,
        Some(None) => {
            // A device that is not plugged in is shown, and picking it again
            // changes nothing.
            items.push(device_label(locale, &app.settings.devices, kind, &listed));
            items.len() as i32 - 1
        }
    };
    let ids: Vec<String> = listed.into_iter().map(|(id, _)| id).collect();
    let mut ctl = popup_ctl(items, selected, move |app, at| {
        if at == 0 {
            app.actions.push(Action::SetPreferredDevice(kind, None));
        } else if let Some(id) = ids.get(at - 1) {
            app.actions
                .push(Action::SetPreferredDevice(kind, Some(id.clone())));
        }
    });
    ctl.ctl.width = 240;
    ctl
}

/// One account privacy category's picker. Disabled while the phone's values
/// are not editable or a write is in flight.
fn privacy_native(app: &App, kind: PrivacyKind, editable: bool) -> NativeCtl {
    let locale = app.locale;
    let current = app.account_privacy.get(kind);
    let choices: Vec<PrivacyChoice> = kind.choices().to_vec();
    let items: Vec<String> = choices
        .iter()
        .map(|choice| choice.label(locale).into_owned())
        .collect();
    let selected = current
        .and_then(|current| choices.iter().position(|&choice| choice == current))
        .map_or(-1, |at| at as i32);
    let pending = app.account_privacy.pending(kind);
    let mut ctl = popup_ctl(items, selected, move |app, at| {
        if let Some(&choice) = choices.get(at) {
            app.actions.push(Action::SetAccountPrivacy { kind, choice });
        }
    });
    ctl.ctl = ctl.ctl.width(220).disabled(!editable || pending);
    ctl
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picked device that is not plugged in shows the name saved for it,
    /// or its id when it was picked before names were saved; one that is
    /// listed shows its name now, and before the list arrives nothing is
    /// called unplugged.
    #[test]
    fn an_unplugged_device_is_shown_by_its_saved_name() {
        let locale = Locale::English;
        let listed = vec![("0".to_owned(), "Integrated Camera".to_owned())];
        let mut devices = crate::settings::DevicePreferences {
            camera: Some("usb-webcam".into()),
            camera_name: Some("USB Webcam".into()),
            ..Default::default()
        };
        assert_eq!(
            device_label(locale, &devices, DeviceKind::Camera, &listed),
            "USB Webcam (not connected)"
        );
        assert_eq!(
            device_label(locale, &devices, DeviceKind::Camera, &[]),
            "USB Webcam"
        );
        devices.camera_name = None;
        assert_eq!(
            device_label(locale, &devices, DeviceKind::Camera, &listed),
            "usb-webcam (not connected)"
        );
        devices.camera = Some("0".into());
        assert_eq!(
            device_label(locale, &devices, DeviceKind::Camera, &listed),
            "Integrated Camera"
        );
    }

    fn headless() -> (tempfile::TempDir, App) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        (directory, app)
    }

    /// Describes the section called `title` for AppKit, with what each control does.
    fn described(app: &mut App, title: &str) -> Option<(Vec<native::Row>, Handlers)> {
        let (_, mut entries) = sections(app)
            .into_iter()
            .find(|section| section.title.source == title)
            .expect("the section exists")
            .visible(&Filter::new(""));
        native_rows(app, &mut entries)
    }

    fn hear(app: &mut App, handlers: &Handlers, row: usize, ctl: usize, change: native::Change) {
        (handlers[row][ctl].as_ref().expect("a control that acts"))(app, change);
    }

    #[test]
    fn all_settings_are_native_including_forms_and_storage() {
        let (_directory, mut app) = headless();
        app.app_lock.form = Some(crate::app_lock::Form::new(crate::app_lock::FormMode::Set));
        assert!(sections(&mut app).len() <= native::SLOTS);
        for title in [
            "Appearance",
            "Chats",
            "Notifications",
            "Audio and video",
            "Privacy",
            "System",
            "Account",
            "Files",
            "About",
        ] {
            assert!(described(&mut app, title).is_some(), "{title}");
        }
        let (rows, hooks) = described(&mut app, "Privacy").unwrap();
        let index = rows
            .iter()
            .position(|row| row.title.starts_with("New password"))
            .unwrap();
        assert!(matches!(
            rows[index].ctls[0].kind,
            native::Kind::Text { secure: true, .. }
        ));
        hear(
            &mut app,
            &hooks,
            index,
            0,
            native::Change::Text {
                value: "fixture".into(),
                finished: false,
            },
        );
        assert_eq!(app.app_lock.form.as_ref().unwrap().new, "fixture");
    }

    #[test]
    fn file_actions_use_the_selected_folder() {
        let (directory, mut app) = headless();
        let folder = directory.path().join("Downloads");
        app.settings.download_folder = Some(folder.clone());
        let (rows, hooks) = described(&mut app, "Files").unwrap();
        assert_eq!(rows[1].title, "Downloads");
        assert!(rows[1].vertical);
        for index in 0..3 {
            hear(&mut app, &hooks, 1, index, native::Change::Index(0));
        }
        assert!(app.actions.contains(&Action::OpenFolder(folder)));
        assert!(app.actions.contains(&Action::PickDownloadFolder));
        assert!(app.actions.contains(&Action::SetDownloadFolder(None)));
        hear(
            &mut app,
            &hooks,
            rows.len() - 1,
            0,
            native::Change::Index(0),
        );
        assert!(app.actions.contains(&Action::OpenLog(app.dirs.log_file())));
    }

    #[test]
    fn a_native_switch_changes_the_same_setting_as_the_preference() {
        let (_directory, mut app) = headless();
        let was = app.settings.enter_sends;
        let (rows, handlers) = described(&mut app, "Chats").unwrap();
        assert_eq!(rows[0].title, "Enter sends");
        assert_eq!(
            rows[0].ctls[0].kind,
            native::Kind::Switch { on: was },
            "the switch starts at the setting"
        );
        hear(&mut app, &handlers, 0, 0, native::Change::Switch(!was));
        assert_eq!(app.settings.enter_sends, !was);
        assert!(app.actions.contains(&Action::SettingsChanged));
        // An account switch lands in the account's own settings.
        let auto = rows
            .iter()
            .position(|row| row.title == "Download files automatically")
            .unwrap();
        let before = app.account().settings.auto_download;
        hear(
            &mut app,
            &handlers,
            auto,
            0,
            native::Change::Switch(!before),
        );
        assert_eq!(app.account().settings.auto_download, !before);
        // Keep chats archived has an action of its own.
        let keep = rows
            .iter()
            .position(|row| row.title == "Keep chats archived")
            .unwrap();
        hear(&mut app, &handlers, keep, 0, native::Change::Switch(true));
        assert!(app.actions.contains(&Action::SetKeepChatsArchived(true)));
    }

    #[test]
    fn the_language_and_font_menus_pick_what_from_the_same_preferences() {
        let (_directory, mut app) = headless();
        let (rows, handlers) = described(&mut app, "Appearance").unwrap();
        let language = rows.iter().position(|row| row.title == "Language").unwrap();
        let native::Kind::Popup { items, selected } = &rows[language].ctls[0].kind else {
            panic!("a menu");
        };
        assert_eq!((items[0].as_str(), *selected), ("Auto", 0));
        assert_eq!(items.len(), Locale::ALL.len() + 1);
        hear(&mut app, &handlers, language, 0, native::Change::Index(0));
        hear(&mut app, &handlers, language, 0, native::Change::Index(2));
        assert!(app.actions.contains(&Action::SetInterfaceLanguage(None)));
        assert!(
            app.actions
                .contains(&Action::SetInterfaceLanguage(Some(Locale::ALL[1])))
        );
        let font = rows.iter().position(|row| row.title == "Font").unwrap();
        hear(&mut app, &handlers, font, 0, native::Change::Index(1));
        assert!(app.actions.contains(&Action::SetFont(FontChoice::Inter)));
    }

    #[test]
    fn the_zoom_arrows_step_the_zoom_by_a_tenth() {
        let (_directory, mut app) = headless();
        let (rows, handlers) = described(&mut app, "Appearance").unwrap();
        let zoom = rows.iter().position(|row| row.title == "Zoom").unwrap();
        assert!(matches!(
            &rows[zoom].ctls[0].kind,
            native::Kind::Stepper { text } if text == "100%"
        ));
        hear(&mut app, &handlers, zoom, 0, native::Change::Index(1));
        hear(&mut app, &handlers, zoom, 0, native::Change::Index(0));
        assert!(app.actions.contains(&Action::ZoomBy(0.1)));
        assert!(app.actions.contains(&Action::ZoomBy(-0.1)));
    }

    #[test]
    fn the_theme_row_stacks_its_menu_and_two_buttons() {
        let (_directory, mut app) = headless();
        let (rows, handlers) = described(&mut app, "Appearance").unwrap();
        let theme = &rows[0];
        assert!(theme.vertical);
        assert_eq!(theme.ctls.len(), 3);
        hear(&mut app, &handlers, 0, 0, native::Change::Index(0));
        hear(&mut app, &handlers, 0, 1, native::Change::Index(0));
        assert!(app.actions.contains(&Action::SetTheme(ThemeChoice::ALL[0])));
        assert!(app.actions.contains(&Action::OpenThemesFolder));
    }

    #[test]
    fn the_sound_menu_offers_a_file_and_plays_a_chosen_sound() {
        let (_directory, mut app) = headless();
        app.account_mut().settings.notifications = true;
        let (rows, handlers) = described(&mut app, "Notifications").unwrap();
        let sound = rows
            .iter()
            .position(|row| row.title == "Message sound")
            .unwrap();
        // A Play button, then the menu, which ends with "Choose a file…".
        assert_eq!(rows[sound].ctls.len(), 2);
        let native::Kind::Popup { items, .. } = &rows[sound].ctls[1].kind else {
            panic!("a menu");
        };
        assert!(items.iter().any(|item| item == "Fieltro"));
        assert_eq!(items.last().map(String::as_str), Some("Choose a file…"));
        hear(
            &mut app,
            &handlers,
            sound,
            1,
            native::Change::Index(items.len() - 1),
        );
        assert!(
            app.actions
                .contains(&Action::PickNotificationSound { mention: false })
        );
        hear(&mut app, &handlers, sound, 0, native::Change::Index(0));
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::PreviewSound(_)))
        );
    }

    #[test]
    fn a_device_menu_lists_the_default_first_and_picks_by_id() {
        let (_directory, mut app) = headless();
        app.call_devices.microphones = vec![crate::calls::AudioDevice {
            id: "studio".into(),
            label: "Studio".into(),
        }];
        let (rows, handlers) = described(&mut app, "Audio and video").unwrap();
        let native::Kind::Popup { items, selected } = &rows[0].ctls[0].kind else {
            panic!("a menu");
        };
        assert_eq!(items, &["System default", "Studio"]);
        assert_eq!(*selected, 0);
        assert_eq!(rows[0].ctls[0].width, 240);
        hear(&mut app, &handlers, 0, 0, native::Change::Index(1));
        hear(&mut app, &handlers, 0, 0, native::Change::Index(0));
        assert!(app.actions.contains(&Action::SetPreferredDevice(
            DeviceKind::Microphone,
            Some("studio".into())
        )));
        assert!(
            app.actions
                .contains(&Action::SetPreferredDevice(DeviceKind::Microphone, None))
        );
    }

    #[test]
    fn the_text_fields_commit_as_from_the_same_preferences() {
        let (_directory, mut app) = headless();
        let (rows, handlers) = described(&mut app, "System").unwrap();
        let proxy = rows.iter().position(|row| row.title == "Proxy").unwrap();
        let key = rows
            .iter()
            .position(|row| row.title == "GIPHY API key")
            .unwrap();
        let text = |value: &str, finished| native::Change::Text {
            value: value.into(),
            finished,
        };
        // The proxy waits for the end of the edit; the key follows each one.
        hear(&mut app, &handlers, proxy, 0, text("socks5h://x", false));
        assert!(app.actions.is_empty());
        hear(&mut app, &handlers, proxy, 0, text("socks5h://x", true));
        assert!(
            app.actions
                .contains(&Action::SetProxy("socks5h://x".into()))
        );
        hear(&mut app, &handlers, key, 0, text("abc", false));
        assert_eq!(app.settings.giphy_key, "abc");
        assert!(app.actions.contains(&Action::SettingsChanged));
    }

    #[test]
    fn the_locked_chats_code_is_typed_in_a_secure_field_and_cleared_by_a_button() {
        let (_directory, mut app) = headless();
        let (rows, handlers) = described(&mut app, "Chats").unwrap();
        let lock = rows
            .iter()
            .position(|row| row.title == "Locked chats code")
            .unwrap();
        assert_eq!(rows[lock].ctls.len(), 1, "no Clear without a code");
        let native::Kind::Text { value, secure, .. } = &rows[lock].ctls[0].kind else {
            panic!("a field");
        };
        assert!(*secure && value.is_empty(), "the code is never read back");
        hear(
            &mut app,
            &handlers,
            lock,
            0,
            native::Change::Text {
                value: " 1234 ".into(),
                finished: false,
            },
        );
        assert!(
            app.actions
                .contains(&Action::SetChatLockCode(Some("1234".into())))
        );
        app.settings.chat_lock_code_hash = Some("hash".into());
        let (rows, handlers) = described(&mut app, "Chats").unwrap();
        let before = rows[lock].ctls[0].epoch;
        assert_eq!(rows[lock].ctls.len(), 2);
        hear(&mut app, &handlers, lock, 1, native::Change::Index(0));
        assert!(app.actions.contains(&Action::SetChatLockCode(None)));
        let (rows, _) = described(&mut app, "Chats").unwrap();
        assert_ne!(rows[lock].ctls[0].epoch, before, "the field is emptied");
    }

    #[test]
    fn account_privacy_menus_wait_for_the_phone() {
        let (_directory, mut app) = headless();
        let (rows, _) = described(&mut app, "Privacy").unwrap();
        for row in rows.iter().filter(|row| {
            matches!(
                row.ctls.first().map(|c| &c.kind),
                Some(native::Kind::Popup { .. })
            )
        }) {
            assert!(
                !row.ctls[0].enabled,
                "{} is disabled while the phone has not answered",
                row.title
            );
        }
    }

    #[test]
    fn a_native_control_is_named_for_a_screen_reader() {
        let (_directory, mut app) = headless();
        let (rows, _) = described(&mut app, "Chats").unwrap();
        assert!(
            rows.iter()
                .all(|row| { row.ctls.iter().all(|ctl| !ctl.access.is_empty()) })
        );
    }

    fn titles(section: Section, filter: &Filter) -> Vec<String> {
        let (_, rows) = section.visible(filter);
        rows.into_iter()
            .map(|(row, _)| row.title.shown.into_owned())
            .collect()
    }

    fn window(locale: Locale) -> Section {
        let mut window = Section::new(translated(locale, "Notifications"));
        window.toggle("Check for updates", "Ask GitHub once a day.", |settings| {
            &mut settings.check_for_updates
        });
        let (title, description) = sound_text(locale, false);
        window.row(title, description, NativeRow::default());
        window.toggle(
            translated(locale, "Play sounds for group messages"),
            "",
            |settings| &mut settings.group_sounds,
        );
        window
    }

    #[test]
    fn an_empty_search_shows_every_row() {
        let filter = Filter::new("  ");
        assert!(filter.is_empty());
        assert_eq!(window(Locale::English).visible(&filter).1.len(), 3);
    }

    #[test]
    fn the_search_matches_titles_and_descriptions_ignoring_case_and_accents() {
        let rows = |query| titles(window(Locale::English), &Filter::new(query));
        assert_eq!(
            rows("SOUND"),
            ["Message sound", "Play sounds for group messages"]
        );
        assert_eq!(rows("github"), ["Check for updates"]);
        assert!(rows("proxy").is_empty(), "an empty section is left out");
        // German folds its umlauts, so "tone" finds "Töne".
        let german = |query| titles(window(Locale::German), &Filter::new(query));
        assert_eq!(german("tone"), ["Töne für Gruppennachrichten abspielen"]);
    }

    #[test]
    fn a_translated_setting_is_found_in_english_too() {
        let german = |query| titles(window(Locale::German), &Filter::new(query));
        assert_eq!(german("Nachrichtenton"), ["Nachrichtenton"]);
        assert_eq!(german("message sound"), ["Nachrichtenton"]);
    }

    /// What the theme setting says of a status is found in English too. It is
    /// asked for through `translated`, as the rows are: text asked for
    /// through `gettext` keeps no English words for the search.
    #[test]
    fn a_theme_status_is_found_in_english_too() {
        const SOURCE: &str = include_str!("settings.rs");
        // A checkout may hold the file's lines ended with CRLF.
        let source = SOURCE.replace("\r\n", "\n");
        let said = source
            .split("fn theme_status(")
            .nth(1)
            .and_then(|rest| rest.split("\n}\n").next())
            .expect("the function that says them");
        assert!(
            !said.contains("gettext("),
            "asked for through gettext, a status loses its English words: {said}"
        );
        let text = theme_status(Locale::German, fastframe_theme::Status::Loading);
        assert_eq!(text.source, "Loading local themes…");
        assert_eq!(
            text.shown,
            crate::i18n::gettext(Locale::German, "Loading local themes…")
        );
    }

    #[test]
    fn a_matching_section_title_keeps_all_its_rows() {
        let rows = titles(window(Locale::German), &Filter::new("notifications"));
        assert_eq!(rows.len(), 3);
        let rows = titles(window(Locale::German), &Filter::new("benachrichtigungen"));
        assert_eq!(rows.len(), 3);
        let rows = titles(window(Locale::Turkish), &Filter::new("bildirimler"));
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn blocks_are_found_by_their_keywords() {
        let mut account = Section::new(translated(Locale::English, "Account"));
        account.row("Profile", "", NativeRow::default());
        account.group(0, vec![translated(Locale::English, "Unlink this computer")]);
        assert_eq!(account.visible(&Filter::new("unlink")).1.len(), 1);
        let mut account = Section::new(translated(Locale::English, "Account"));
        account.row("Profile", "", NativeRow::default());
        assert!(account.visible(&Filter::new("unlink")).1.is_empty());
    }
}
