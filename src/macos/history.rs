//! One AppKit text view (`swift/History.swift`). Rust reserves the transcript's rectangle (the one
//! `App::selection_view` tracks); AppKit draws the bubbles, scrolls anchored at
//! the bottom, selects across rows and frosts the header and composer bands.
//! The rows are plain data built from the open chat's real messages
//! (`history_rows`). Swift keeps this document mounted under menus and sheets.
//! Headless fixtures, the call screen and the app lock opt out.

/// The font request for the native transcript. Availability is resolved by
/// AppKit, so a missing local font never changes the saved preference.
pub(crate) fn uses_inter(app: &crate::app::App) -> bool {
    app.settings.font == crate::settings::FontChoice::Inter
}

/// Deterministic offline content for `--demo-page history-spike`.
#[cfg(any(test, feature = "demo"))]
pub mod synthetic {
    /// Messages in the whole synthetic chat.
    pub const TOTAL: usize = 5_000;
    /// Seconds between two messages.
    const STEP: i64 = 540;

    const WORDS: &[&str] = &[
        "hola",
        "vale",
        "mañana",
        "reunión",
        "revisamos",
        "el",
        "diseño",
        "con",
        "calma",
        "gracias",
        "enviado",
        "llego",
        "tarde",
        "foto",
        "archivo",
        "perfecto",
        "no",
        "sé",
        "si",
        "podemos",
        "ver",
        "lo",
        "después",
        "café",
        "trabajo",
        "proyecto",
        "cambio",
        "versión",
        "pronto",
        "ok",
        "😀",
        "claro",
        "te",
        "aviso",
        "luego",
        "semana",
        "próxima",
        "listo",
        "dime",
        "algo",
    ];

    fn hash(mut x: u64) -> u64 {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// Message `index` of the chat (0 is the oldest): who sent it, when, what.
    pub fn message(index: usize, now: i64) -> (bool, i64, String) {
        let h = hash(index as u64);
        let own = h & 1 == 1;
        let long = (h >> 8) % 10;
        let count = match long {
            0..=4 => 1 + (h >> 16) % 4,
            5..=8 => 6 + (h >> 16) % 14,
            _ => 24 + (h >> 16) % 40,
        };
        let mut text = String::new();
        for word in 0..count {
            if word > 0 {
                text.push(' ');
            }
            text.push_str(WORDS[(hash(h ^ word) % WORDS.len() as u64) as usize]);
        }
        if (h >> 40).is_multiple_of(23) {
            text.push_str("\nsegunda línea del mensaje");
        }
        let age = (TOTAL - index) as i64 * STEP + (h >> 50) as i64 % 120;
        (own, now - age, text)
    }
}

mod native {
    mod carousel;
    mod choices;
    mod media;
    use crate::app::App;
    use crate::macos::WindowHost;
    use crate::macos::chat_list::FfiStr;
    use crate::macos::history_rows::{self, Change, Held, Kind, Look, Row, Tick};
    use crate::model::AccountId;
    use std::collections::HashSet;
    use std::rc::Rc;
    use std::time::Duration;
    use std::{cell::Cell, cell::RefCell, ffi::c_void};

    // Borrowed strings live in State::sent through the synchronous call.
    // The link token identifies a target within the current window, never a URL supplied by AppKit.
    #[repr(C)]
    struct FfiSpan {
        text: FfiStr,
        link: u64,
        flags: u8,
    }

    fn link_token(row: u64, span: &crate::markup::Span) -> u64 {
        use std::hash::{Hash, Hasher};
        let Some(url) = &span.link else {
            return 0;
        };
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        (row, url, &span.text).hash(&mut hash);
        hash.finish() | 1
    }

    fn runs(row: &Row) -> impl Iterator<Item = FfiSpan> + '_ {
        row.spans
            .iter()
            .chain(row.quote.iter().flat_map(|q| q.spans.iter()))
            .map(|span| span_record(row.key, span))
    }

    fn span_record(key: u64, span: &crate::markup::Span) -> FfiSpan {
        FfiSpan {
            text: FfiStr::of(&span.text),
            link: link_token(key, span),
            flags: u8::from(span.bold)
                | (u8::from(span.italic) << 1)
                | (u8::from(span.strike) << 2)
                | (u8::from(span.mono) << 3)
                | (u8::from(span.mention) << 4)
                | (u8::from(span.quote && span.text.starts_with('▎')) << 5),
        }
    }

    #[repr(C)]
    struct FfiItem {
        key: u64,
        kind: u8,
        own: u8,
        tick: u8,
        flags: u8,
        timestamp: i64,
        text: FfiStr,
        name: FfiStr,
        quote: FfiStr,
        reactions: FfiStr,
        footer: FfiStr,
        header: FfiStr,
        name_rgba: [u8; 4],
        spans: *const FfiSpan,
        span_count: usize,
        media: *const media::FfiMedia,
        quote_spans: *const FfiSpan,
        quote_count: usize,
        tint: [u8; 4],
        forwarded: FfiStr,
        call_detail: FfiStr,
        album_len: u8,
        selectable: u8,
        choices: *const choices::FfiChoice,
        choice_count: usize,
        slides: *const carousel::FfiSlide,
        slide_count: usize,
    }

    #[repr(C)]
    struct FfiFrame {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        ppp: f64,
        inset_top: f64,
        inset_bottom: f64,
        hidden: u8,
        chip: FfiChip,
        band: FfiBand,
        bottom_band: FfiBand,
        hint: FfiHint,
        mode: u8,
        items: *const FfiItem,
        item_count: usize,
        reuse_start: usize,
        reuse_count: usize,
        scroll_bottom: u8,
        scroll_key: u64,
        page: i8,
        background: [u8; 4],
        bubble_in: [u8; 4],
        bubble_out: [u8; 4],
        text: [u8; 4],
        dim: [u8; 4],
        pill: [u8; 4],
        pill_text: [u8; 4],
        link: [u8; 4],
        mention: [u8; 4],
        audio_key: u64,
        progress: f32,
        speed: f32,
        playing: u8,
        movie: crate::macos::movie::Movie,
        save_all: FfiStr,
        download_all: FfiStr,
        motion_key: u64,
        elapsed: u32,
        selected: *const u64,
        selected_count: usize,
        cutouts: *const f64,
        cutout_count: usize,
        selecting: u8,
        blocked: u8,
        same_chat: u8,
        auto_download: u8,
        shade: [u8; 4],
        highlight: u64,
        cursor: u64,
        status: FfiStr,
        drop_title: FfiStr,
        drop_chat: FfiStr,
        list_label: FfiStr,
        newest: FfiStr,
        unread: u32,
        tail: u8,
    }

    #[repr(C)]
    struct FfiChip {
        shown: u8,
        glass: [f64; 4],
        avatar: [f64; 4],
        radius: f64,
        title: FfiStr,
        subtitle: FfiStr,
        picture: FfiStr,
        initials: FfiStr,
        fill: [u8; 4],
        text: [u8; 4],
        sub: [u8; 4],
        on_avatar: [u8; 4],
        badge: u8,
        dots: [[u8; 4]; 3],
        dot_count: usize,
    }

    #[repr(C)]
    struct FfiBand {
        shown: u8,
        rect: [f64; 4],
        ease: f64,
        veil: [u8; 4],
    }

    #[repr(C)]
    struct FfiHint {
        shown: u8,
        row: [f64; 4],
        close: [f64; 4],
        keys: [f64; 4],
        text: FfiStr,
        color: [u8; 4],
    }

    #[repr(C)]
    #[derive(Default)]
    struct FfiState {
        offset: f64,
        max_offset: f64,
        messages: i64,
        at_bottom: u8,
        exists: u8,
        top_key: u64,
        bottom_key: u64,
        video_visible: u8,
    }

    /// A menu's entries: the words (empty for a separator) and what choosing one does.
    type MenuEntries = Vec<(String, Option<crate::model::Action>)>;

    type Notify = extern "C" fn(i32, i64);

    unsafe extern "C" {
        fn fs_history(
            view: *mut c_void,
            frame: *const FfiFrame,
            state: *mut FfiState,
            notify: Notify,
            inter: bool,
        ) -> bool;
        fn fs_history_remove(view: *mut c_void);
        fn fs_history_window_shot_after(
            view: *mut c_void,
            path: *const std::ffi::c_char,
            seconds: f64,
        );
    }

    #[derive(Default)]
    struct State {
        inter: bool,
        host: usize,
        /// The chat and the rows (only the window's) the native view holds now.
        chat: String,
        account: Option<AccountId>,
        revision: u64,
        sent: Rc<Vec<Row>>,
        held: Option<Held>,
        /// What the view reported last: the rows at its top and bottom, and whether it is at the end.
        top: Option<u64>,
        bottom: Option<u64>,
    }

    /// Compact positions only. Resolve the window after layout, once the
    /// transcript has supplied this frame's scroll requests.
    struct Plan {
        account: AccountId,
        chat: String,
        revision: u64,
        slots: Rc<Vec<history_rows::Slot>>,
        divider: Option<(String, u32)>,
    }

    impl Plan {
        fn matches(&self, state: &State) -> bool {
            state.account.as_ref() == Some(&self.account) && state.chat == self.chat
        }

        fn rows(&self, app: &App, range: std::ops::Range<usize>) -> Option<Vec<Row>> {
            let chat = app.current_chat()?;
            if self.account != app.core.id || self.chat != chat.id {
                return None;
            }
            let messages = &app.conversations.get(&self.chat)?.messages;
            let name_of = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
            let slots = &self.slots[range];
            let rows = history_rows::materialize(
                slots,
                messages,
                &history_rows::Context {
                    group: chat.is_group(),
                    locale: app.locale,
                    name_of: &name_of,
                    mention_name: &|id| app.mention_name(id),
                    me: app.me.as_deref(),
                    chat_name: &chat.name,
                    my_name: app.me_name.as_deref().unwrap_or_default(),
                    starred: app.stars.get(&self.chat),
                    divider: self
                        .divider
                        .as_ref()
                        .map(|(id, count)| (id.as_str(), *count)),
                },
            )?;
            let rows = {
                let mut rows = rows;
                for (row, slot) in rows.iter_mut().zip(slots) {
                    if row.kind == Kind::Message {
                        row.choices = choices::list(app, &messages[slot.source], chat.can_send());
                    }
                }
                rows
            };
            Some(rows)
        }
    }

    #[derive(Default)]
    struct IndexCache {
        revision: Option<u64>,
        slots: Option<Rc<Vec<history_rows::Slot>>>,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
        static HINT: RefCell<Option<super::Hint>> = const { RefCell::new(None) };
        static EVENTS: RefCell<Vec<(i32, i64)>> = const { RefCell::new(Vec::new()) };
        static CHIP: RefCell<Option<super::Chip>> = const { RefCell::new(None) };
        static BAND: RefCell<Option<super::Band>> = const { RefCell::new(None) };
        static FIELD_BOTTOM: Cell<Option<f32>> = const { Cell::new(None) };
        static UNDER: Cell<f32> = const { Cell::new(0.0) };
        static COVERING: Cell<bool> = const { Cell::new(false) };
        static PLAN: RefCell<Option<Plan>> = const { RefCell::new(None) };
        static CACHE: RefCell<IndexCache> = RefCell::new(IndexCache::default());
        static MENU: RefCell<Option<MenuEntries>> = const { RefCell::new(None) };
        static EDGES: Cell<(Option<u64>, Option<u64>)> = const { Cell::new((None, None)) };
        static REQUESTS: RefCell<Requests> = RefCell::new(Requests::default());
    }

    /// What the screen asked of the list's scroll this frame.
    #[derive(Default)]
    struct Requests {
        list_label: String,
        bottom: bool,
        key: u64,
        page: i8,
        highlight: u64,
        cursor: u64,
    }

    impl Requests {
        fn is_cursor_jump(&self) -> bool {
            self.cursor != 0 && self.key == self.cursor
        }
    }

    /// Reuse the already resolved chat title. The label expires with the
    /// visible frame and is discarded on lock or an account switch.
    pub fn list_label(label: String) {
        REQUESTS.with_borrow_mut(|requests| requests.list_label = label);
    }

    /// A focus ring persists, but only a keyboard move requests a reveal.
    /// Wheel scrolling must remain independent of the keyboard cursor.
    pub fn keyboard_cursor(message: Option<&str>, reveal: bool) {
        REQUESTS.with_borrow_mut(|requests| {
            requests.cursor = message.map_or(0, history_rows::key_of);
            if reveal && requests.cursor != 0 {
                requests.key = requests.cursor;
            }
        });
    }

    /// Count the visible rows only on a page key. Skip date/unread pills
    /// and count each album once, just as TextKit lays them out.
    pub fn page_rows(app: &App, chat: &str) -> Option<usize> {
        STATE.with_borrow(|state| {
            if !covering() || state.chat != chat || state.account.as_ref() != Some(&app.core.id) {
                return None;
            }
            let (top, bottom) = (state.top?, state.bottom?);
            let mut at = state.sent.iter().position(|r| r.key == top)?;
            let mut count = 0usize;
            while let Some(row) = state.sent.get(at) {
                count += usize::from(matches!(row.kind, Kind::Message | Kind::Notice));
                if row.key == bottom {
                    return Some(count.max(1));
                }
                at += usize::from(row.album_len.max(1));
            }
            None
        })
    }

    /// Only AppKit lays out the native transcript. Keep the screen's clipping,
    /// scroll routing and one-shot commands without measuring rows twice.
    pub fn reserve(app: &mut App, chat: &str, under: f32, field_bottom: Option<f32>) {
        UNDER.set(under);
        FIELD_BOTTOM.set(field_bottom);
        let Some(conversation) = app.conversations.get_mut(chat) else {
            return;
        };
        // The initial request is driven by opening the chat. A pending jump
        // belongs to the first populated window, not to the loading state.
        if conversation.messages.is_empty() {
            return;
        }
        let waiting = conversation.loading_older || conversation.fetching_phone;
        if !waiting {
            conversation.keep_place = None;
        }
        let anchor = app.scroll_anchor.as_deref().map(history_rows::key_of);
        let loaded = anchor.is_some_and(|key| {
            PLAN.with_borrow(|plan| {
                plan.as_ref()
                    .is_some_and(|p| p.slots.iter().any(|slot| slot.key == key))
            })
        });
        if loaded || !waiting {
            app.scroll_anchor = None;
        }
        if app
            .jump_highlight
            .as_ref()
            .is_some_and(|jump| jump.chat == chat)
            && app.scroll_anchor.is_none()
        {
            if let Some(jump) = &app.jump_highlight {
                REQUESTS.with_borrow_mut(|r| r.highlight = history_rows::key_of(&jump.message));
            }
            app.jump_highlight = None;
        }
        let forced = std::mem::take(&mut app.scroll_to_bottom_forced);
        let page = app.scroll_page.take();
        let divider = app
            .unread_divider
            .as_mut()
            .filter(|d| d.chat == chat && !d.placed);
        REQUESTS.with_borrow_mut(|requests| {
            use crate::model::Scroll;
            // Keep the request until sync.
            requests.bottom |= forced || matches!(page, Some(Scroll::Bottom));
            if loaded {
                requests.key = anchor.unwrap_or_default();
            } else if divider.is_some() && !waiting && !requests.bottom && requests.key == 0 {
                requests.key = PLAN.with_borrow(|plan| {
                    plan.as_ref()
                        .and_then(|p| p.slots.iter().find(|slot| slot.kind == Kind::Divider))
                        .map_or(0, |slot| slot.key)
                });
            }
            if (requests.key != 0 || requests.bottom)
                && let Some(divider) = divider
            {
                divider.placed = true;
            }
            if let Some(scroll) = page {
                requests.page = match scroll {
                    Scroll::PageUp => -1,
                    Scroll::PageDown => 1,
                    Scroll::Top => -2,
                    Scroll::Bottom => 2,
                };
            }
        });
    }

    extern "C" fn notify(kind: i32, value: i64) {
        if matches!(kind, 9 | 15 | 16 | 21 | 35) {
            crate::swift_bridge::history_menu_host().remember_click();
        }
        EVENTS.with_borrow_mut(|events| events.push((kind, value)));
        crate::macos::wake_process();
    }

    /// The header's title chip, which the native history draws as system glass
    /// over the messages. Registered each frame, taken by `sync`.
    pub fn chip(chip: super::Chip) {
        CHIP.with_borrow_mut(|slot| *slot = Some(chip));
    }

    /// The header's frost band (its rectangle, how far the frost eases off at
    /// the bottom, and the veil's colour), drawn natively over the messages.
    pub fn band(band: super::Band) {
        BAND.with_borrow_mut(|slot| *slot = Some(band));
    }

    /// The hint row under the composer, drawn natively over the history.
    pub fn hint(hint: super::Hint) {
        HINT.with_borrow_mut(|slot| *slot = Some(hint));
    }

    /// Whether the native history is drawing over the transcript this frame.
    pub fn covering() -> bool {
        COVERING.get()
    }

    /// `FS_WHATS_WINDOW_SHOT_ONLY=<png>`: the system's image of this window a few seconds
    /// after the first frame, with the spike off or on, for comparing the two.
    fn window_shot(view: *mut c_void) {
        thread_local! {
            static DONE: Cell<bool> = const { Cell::new(false) };
        }
        let Some(path) = std::env::var_os("FS_WHATS_WINDOW_SHOT_ONLY") else {
            return;
        };
        if !DONE.get() {
            DONE.set(true);
            if let Ok(path) = std::ffi::CString::new(path.to_string_lossy().as_bytes()) {
                // SAFETY: the view is the live window's content view; AppKit copies the path.
                unsafe { fs_history_window_shot_after(view, path.as_ptr(), 9.0) };
            }
        }
    }

    /// Called after layout: hosts, moves or hides the history over the
    /// transcript's rectangle.
    fn blocked(app: &App, popup: bool) -> bool {
        app.dropping
            || app.dialog.is_some()
            || app.reaction_target.is_some()
            || app.chat_search_calendar
            || app.picker.is_some()
            || popup
    }

    pub fn sync(
        app: &mut App,
        viewport: super::Viewport,
        host: WindowHost<'_>,
        wake: impl Fn(Duration),
    ) {
        let Some(view) = host.view() else {
            return;
        };
        window_shot(view);
        let rect = viewport.visible;
        STATE.with_borrow_mut(|state| {
            state.host = view as usize;
        });
        let plan = PLAN.with_borrow_mut(Option::take).filter(|plan| {
            app.accounts.get(app.active).is_some()
                && plan.account == app.core.id
                && app.open_chat.as_deref() == Some(&plan.chat)
                && !app.media_overlay_up()
                && !app.call_screen_up()
                && !app.app_lock.is_locked()
        });
        let available = plan.is_some() && rect.is_some();
        // Discard queued actions before hiding or changing accounts. A
        // temporary popup in the same chat can reuse the current text rows.
        if !available {
            EVENTS.with_borrow_mut(Vec::clear);
            MENU.with_borrow_mut(Option::take);
            EDGES.set((None, None));
            REQUESTS.with_borrow_mut(std::mem::take);
            STATE.with_borrow_mut(|state| {
                if state.account.is_some()
                    && (app.app_lock.is_locked()
                        || app.accounts.get(app.active).is_none()
                        || state.account.as_ref() != Some(&app.core.id)
                        || app.open_chat.as_ref() != Some(&state.chat))
                {
                    state.account = None;
                    state.chat.clear();
                    state.held = None;
                    state.sent = Rc::default();
                    CACHE.with_borrow_mut(|cache| *cache = IndexCache::default());
                }
            });
        }
        let Some([x, y, width, height]) = rect else {
            hide(view);
            return;
        };
        if std::env::var_os("FS_WHATS_NATIVE_HISTORY_TEST").is_some()
            && app.toasts.is_empty()
            && STATE.with_borrow(|state| state.sent.is_empty())
        {
            app.toasts.push(crate::model::Toast {
                message: "Toast de prueba".to_owned(),
                kind: crate::model::ToastKind::Error,
                created: std::time::Instant::now(),
            });
        }
        let pending = app.actions.len();
        if blocked(app, viewport.popup) {
            EVENTS.with_borrow_mut(Vec::clear);
            MENU.with_borrow_mut(Option::take);
        } else if available && let Some((chat, id)) = app.open_message_menu.take() {
            app.reveal_cursor = false;
            if app.open_chat.as_ref() == Some(&chat)
                && let Some(entries) = message_menu(app, &chat, &id)
            {
                keyboard_cursor(Some(&id), true);
                MENU.with_borrow_mut(|menu| *menu = Some(entries));
            }
        }
        drain_events(app);
        // App::frame_ui already consumed this frame's actions. A native click
        // must take effect even when the mouse stops and no timer is running.
        if app.actions.len() > pending {
            wake(Duration::ZERO);
        }
        // The native view holds only a window of rows around what is on screen: the
        // slice below, recentred when the reader nears its edge or jumps.
        let requests = REQUESTS.with_borrow_mut(std::mem::take);
        let (up_key, down_key) = EDGES.replace((None, None));
        let (edge_up, edge_down) = (up_key.is_some(), down_key.is_some());
        let inter = super::uses_inter(app);
        let same_chat = plan
            .as_ref()
            .is_some_and(|p| STATE.with_borrow(|state| p.matches(state)));
        let mut reuse = 0..0;
        let update = match &plan {
            Some(plan) => STATE.with_borrow_mut(|state| {
                let new_chat = !plan.matches(state);
                if plan.slots.is_empty() {
                    // Clear the preceding chat exactly once. No synthetic row,
                    // scroll anchor or request for an older page in an empty chat.
                    let reset = new_chat || !state.sent.is_empty();
                    if reset {
                        state.account = Some(plan.account.clone());
                        state.chat.clone_from(&plan.chat);
                        state.sent = Rc::default();
                        state.held = None;
                        state.top = None;
                        state.bottom = None;
                    }
                    state.revision = plan.revision;
                    return Some((u8::from(reset), 0, 0, false, 0));
                }
                let look = Look {
                    top: up_key.or(state.top),
                    bottom: down_key.or(state.bottom),
                    edge_up,
                    edge_down,
                    target: if requests.page == -2 {
                        plan.slots.first().map(|slot| slot.key)
                    } else if !new_chat && requests.is_cursor_jump()
                        && state.sent.iter().any(|row| row.key == requests.key)
                    {
                        // Moving within the loaded window must not replace
                        // every row (and its selection) on each arrow key.
                        None
                    } else {
                        (requests.key != 0).then_some(requests.key)
                    },
                    want_tail: requests.bottom || (new_chat && requests.key == 0 && requests.page != -2),
                };
                let (first, last, held) = history_rows::window(
                    &plan.slots,
                    if new_chat { None } else { state.held },
                    look,
                );
                let ask_older = edge_up && first == 0;
                // Rebuild the visible TextKit rows on a font switch, keeping
                // the current chat window and its reading position.
                let reset = new_chat || state.inter != inter;
                if !reset && state.revision == plan.revision && state.held == Some(held) {
                    return Some((0, 0, 0, ask_older, first));
                }
                if std::env::var_os("FS_WHATS_NATIVE_HISTORY_TEST").is_some() {
                    eprintln!("history: window {first}..{last} of {}, edges {edge_up} {edge_down}, top {:?}", plan.slots.len(), look.top.and_then(|key| plan.slots.iter().position(|row| row.key == key)));
                }
                let slice = plan.rows(app, first..last)?;
                let slice = if app.selection.is_some() {
                    let mut split = slice;
                    for row in &mut split {
                        row.album_len = 0;
                    }
                    split
                } else {
                    slice
                };
                if !reset && (edge_up || edge_down) && state.revision == plan.revision {
                    reuse = history_rows::reusable_text(&state.sent, &slice);
                }
                state.held = Some(held);
                state.revision = plan.revision;
                state.inter = inter;
                let change = if reset {
                    Change::Reset
                } else {
                    history_rows::diff(&state.sent, &slice)
                };
                let total = slice.len();
                let result = match change {
                    Change::Same => (0, 0, 0),
                    Change::Append(n) => (2, total - n, total),
                    Change::Prepend(n) => (3, 0, n),
                    Change::Reset => (1, 0, total),
                };
                if !matches!(change, Change::Same) {
                    state.chat.clone_from(&plan.chat);
                    state.account = Some(plan.account.clone());
                    state.sent = Rc::new(slice);
                }
                Some((result.0, result.1, result.2, ask_older, first))
            }),
            None => Some((0, 0, 0, false, 0)),
        };
        let Some((mode, send_from, send_to, ask_older, _first)) = update else {
            MENU.with_borrow_mut(Option::take);
            hide(view);
            wake(Duration::ZERO);
            return;
        };
        // AppKit can call back during the FFI call. Keep the same allocation
        // alive without holding a RefCell borrow or copying message strings.
        let sent = STATE.with_borrow(|state| state.sent.clone());
        let rows = &sent[send_from..send_to];
        let palette = &app.palette;
        let spans: Vec<_> = rows.iter().flat_map(runs).collect();
        let mut remaining = spans.as_slice();
        // Resolve only the transmitted slice. Slot indices are valid for this
        // revision and never cross the ABI or outlive a prepend.
        let cards: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                row.media?;
                let plan = plan.as_ref()?;
                let slot = plan.slots.get(_first + send_from + i)?;
                let message = app
                    .conversations
                    .get(&plan.chat)?
                    .messages
                    .get(slot.source)?;
                if row.id != message.id {
                    return None;
                }
                Some((row.key, media::Card::new(message)?))
            })
            .collect();
        let records: Vec<_> = cards.iter().map(|(k, c)| (*k, c.ffi())).collect();
        let mut attachments = records.iter().peekable();
        let forwarded = crate::i18n::gettext(app.locale, "Forwarded");
        let choice_records: Vec<_> = rows
            .iter()
            .flat_map(|r| r.choices.iter().map(choices::ffi))
            .collect();
        let mut remaining_choices = choice_records.as_slice();
        let slide_spans: Vec<_> = rows
            .iter()
            .flat_map(|r| {
                r.slides
                    .iter()
                    .flat_map(move |s| s.spans.iter().map(move |span| span_record(r.key, span)))
            })
            .collect();
        let slide_buttons: Vec<_> = rows
            .iter()
            .flat_map(|r| {
                r.slides
                    .iter()
                    .flat_map(|s| s.buttons.iter().map(choices::ffi))
            })
            .collect();
        let (previous, next) = (
            crate::i18n::gettext(app.locale, "Previous card"),
            crate::i18n::gettext(app.locale, "Next card"),
        );
        let slide_records = {
            let mut spans = slide_spans.as_slice();
            let mut buttons = slide_buttons.as_slice();
            let mut records = Vec::new();
            for (i, row) in rows
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.slides.is_empty())
            {
                // The same plan and range that materialized the rows owns their images.
                let p = plan.as_ref().expect("active history");
                let message =
                    &app.conversations[&p.chat].messages[p.slots[_first + send_from + i].source];
                let crate::model::Content::Interactive {
                    card: Some(parent), ..
                } = &message.content
                else {
                    unreachable!()
                };
                for (slide, card) in row.slides.iter().zip(&parent.carousel) {
                    records.push(carousel::FfiSlide {
                        spans: spans
                            .split_off(..slide.spans.len())
                            .expect("child spans")
                            .as_ptr(),
                        span_count: slide.spans.len(),
                        buttons: buttons
                            .split_off(..slide.buttons.len())
                            .expect("child buttons")
                            .as_ptr(),
                        button_count: slide.buttons.len(),
                        image: media::FfiMedia::slide(card),
                        picture: slide.picture,
                        picture_label: FfiStr::of(&slide.picture_label),
                        previous: FfiStr::of(&previous),
                        next: FfiStr::of(&next),
                    });
                }
            }
            records
        };
        let mut remaining_slides = slide_records.as_slice();
        let items: Vec<FfiItem> = rows
            .iter()
            .enumerate()
            .map(|(_index, row)| {
                // One contiguous run buffer for the entire update. No allocation
                // for plain messages, including the common no-change frame.
                let row_spans = remaining
                    .split_off(..row.spans.len())
                    .expect("one run per span");
                let quote_spans = remaining
                    .split_off(..row.quote.as_ref().map_or(0, |q| q.spans.len()))
                    .expect("one run per quote span");
                let flags = u8::from(row.edited) | (u8::from(row.starred) << 1);
                let flags = flags | row.flags;
                FfiItem {
                    key: row.key,
                    kind: match row.kind {
                        Kind::Message => 0,
                        Kind::Separator => 1,
                        Kind::Divider | Kind::Notice => 2,
                    },
                    own: u8::from(row.own),
                    tick: match row.tick {
                        Tick::None => 0,
                        Tick::Pending => 1,
                        Tick::Sent => 2,
                        Tick::Delivered => 3,
                        Tick::Read => 4,
                        Tick::Failed => 5,
                    },
                    flags,
                    timestamp: row.timestamp,
                    text: FfiStr::of(&row.text),
                    name: row.name.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
                    quote: row
                        .quote
                        .as_ref()
                        .map_or(FfiStr::EMPTY, |q| FfiStr::of(&q.name)),
                    quote_spans: quote_spans.as_ptr(),
                    quote_count: quote_spans.len(),
                    forwarded: if row.flags & 4 != 0 {
                        FfiStr::of(&forwarded)
                    } else {
                        FfiStr::EMPTY
                    },
                    album_len: row.album_len,
                    choices: remaining_choices
                        .split_off(..row.choices.len())
                        .expect("one record per choice")
                        .as_ptr(),
                    choice_count: row.choices.len(),
                    slides: remaining_slides
                        .split_off(..row.slides.len())
                        .expect("one record per slide")
                        .as_ptr(),
                    slide_count: row.slides.len(),
                    selectable: u8::from(
                        row.kind == Kind::Message
                            && plan
                                .as_ref()
                                .and_then(|p| {
                                    let slot = p.slots.get(_first + send_from + _index)?;
                                    app.conversations.get(&p.chat)?.messages.get(slot.source)
                                })
                                .is_some_and(|m| {
                                    m.id == row.id && crate::app::can_select(&m.content)
                                }),
                    ),
                    call_detail: row.call_detail.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
                    tint: (if let Some(q) = &row.quote {
                        let bubble = if row.own {
                            palette.bubble_out
                        } else {
                            palette.bubble_in
                        };
                        crate::ui::conversation::quote_tint(
                            palette, bubble, q.mine, q.direct, &q.sender,
                        )
                    } else if row.flags & 64 != 0 {
                        palette.danger
                    } else {
                        palette.accent
                    })
                    .to_srgba_unmultiplied(),
                    reactions: FfiStr::of(&row.reactions),
                    footer: FfiStr::of(&row.footer),
                    header: FfiStr::of(&row.copy_header),
                    name_rgba: palette.avatar(row.name_hue).to_srgba_unmultiplied(),
                    spans: row_spans.as_ptr(),
                    span_count: row_spans.len(),
                    media: attachments
                        .next_if(|(k, _)| *k == row.key)
                        .map_or(std::ptr::null(), |(_, card)| card),
                }
            })
            .collect();
        let chip_data = CHIP.with_borrow_mut(Option::take);
        let rect4 = |rect: [f32; 4]| rect.map(f64::from);
        let chip = match &chip_data {
            Some(data) => FfiChip {
                shown: 1,
                glass: rect4(data.glass),
                avatar: rect4(data.avatar),
                radius: f64::from(data.radius),
                title: FfiStr::of(&data.title),
                subtitle: FfiStr::of(&data.subtitle),
                picture: data.picture.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
                initials: FfiStr::of(&data.initials),
                fill: data.fill,
                text: data.text,
                sub: data.sub,
                on_avatar: [255, 255, 255, 255],
                badge: u8::from(data.badge),
                dots: std::array::from_fn(|i| data.dots.get(i).copied().unwrap_or_default()),
                dot_count: data.dots.len().min(3),
            },
            None => FfiChip {
                shown: 0,
                glass: [0.0; 4],
                avatar: [0.0; 4],
                radius: 0.0,
                title: FfiStr::EMPTY,
                subtitle: FfiStr::EMPTY,
                picture: FfiStr::EMPTY,
                initials: FfiStr::EMPTY,
                fill: [0; 4],
                text: [0; 4],
                sub: [0; 4],
                on_avatar: [0; 4],
                badge: 0,
                dots: [[0; 4]; 3],
                dot_count: 0,
            },
        };
        // Above and across the composer: the messages that pass under it are frosted too,
        // easing in over the same tail the header's eases out over.
        let composer_top = viewport.composer_top;
        let bottom_band = match (composer_top, FIELD_BOTTOM.get()) {
            (Some(top), Some(end)) if end > top => FfiBand {
                shown: 1,
                rect: [
                    f64::from(x),
                    f64::from(top - 24.0),
                    f64::from(width),
                    f64::from(end - top + 24.0),
                ],
                ease: 24.0,
                veil: [0; 4],
            },
            _ => FfiBand {
                shown: 0,
                rect: [0.0; 4],
                ease: 0.0,
                veil: [0; 4],
            },
        };
        let band = match BAND.with_borrow_mut(Option::take) {
            Some(super::Band { rect, ease, veil }) => FfiBand {
                shown: 1,
                rect: rect4(rect),
                ease: f64::from(ease),
                veil,
            },
            None => FfiBand {
                shown: 0,
                rect: [0.0; 4],
                ease: 0.0,
                veil: [0; 4],
            },
        };
        let hint_data = HINT.with_borrow_mut(Option::take);
        let hint = match &hint_data {
            Some(data) => FfiHint {
                shown: 1,
                row: rect4(data.row),
                close: rect4(data.close),
                keys: rect4(data.keys),
                text: FfiStr::of(&data.text),
                color: data.color,
            },
            None => FfiHint {
                shown: 0,
                row: [0.0; 4],
                close: [0.0; 4],
                keys: [0.0; 4],
                text: FfiStr::EMPTY,
                color: [0; 4],
            },
        };
        // Out under the header above and the composer below.
        let under = UNDER.get().max(0.0);
        let bottom = FIELD_BOTTOM
            .get()
            .map_or(0.0, |end| (end - (y + height)).max(0.0));
        let (audio_key, progress, playing) = media::playback(app);
        let save_all = crate::i18n::gettext(app.locale, "Save all…");
        let download_all = crate::i18n::gettext(app.locale, "Download all");
        let selection = app
            .selection
            .as_ref()
            .filter(|(chat, _)| Some(chat) == app.open_chat.as_ref());
        let selected: Vec<u64> = selection.map_or_else(Vec::new, |(_, ids)| {
            let ids: HashSet<_> = ids.iter().collect();
            sent.iter()
                .filter(|row| ids.contains(&row.id))
                .map(|row| row.key)
                .collect()
        });
        let cutouts = viewport.cutouts;
        let modal = viewport.modal;
        let status = plan
            .as_ref()
            .and_then(|plan| app.conversations.get(&plan.chat))
            .filter(|conversation| conversation.messages.is_empty())
            .map(|conversation| crate::i18n::gettext(app.locale, empty_status(conversation)));
        let drop_title = (available && app.dropping)
            .then(|| crate::i18n::gettext(app.locale, "Add attachments"));
        let drop_chat = drop_title
            .as_ref()
            .and_then(|_| app.current_chat())
            .map(|chat| app.chat_title(chat));
        let newest = crate::i18n::gettext(app.locale, "Newest message");
        let frame = FfiFrame {
            newest: FfiStr::of(&newest),
            unread: app.current_chat().map_or(0, |chat| chat.unread),
            tail: u8::from(STATE.with_borrow(|s| s.held.is_none_or(|held| held.tail))),
            list_label: FfiStr::of(&requests.list_label),
            status: status.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
            drop_title: drop_title.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
            drop_chat: drop_chat.as_deref().map_or(FfiStr::EMPTY, FfiStr::of),
            x: f64::from(x),
            y: f64::from(y - under),
            w: f64::from(width),
            h: f64::from(height + under + bottom),
            inset_top: f64::from(under),
            inset_bottom: f64::from(bottom),
            ppp: f64::from(viewport.pixels_per_point),
            hidden: u8::from(!available),
            chip,
            band,
            bottom_band,
            hint,
            mode,
            items: items.as_ptr(),
            item_count: items.len(),
            reuse_start: reuse.start,
            reuse_count: if mode == 1 { reuse.len() } else { 0 },
            scroll_bottom: u8::from(requests.bottom),
            scroll_key: requests.key,
            page: requests.page,
            background: palette.chat.to_srgba_unmultiplied(),
            bubble_in: palette.bubble_in.to_srgba_unmultiplied(),
            bubble_out: palette.bubble_out.to_srgba_unmultiplied(),
            text: palette.text.to_srgba_unmultiplied(),
            dim: palette.secondary.to_srgba_unmultiplied(),
            pill: palette.surface.to_srgba_unmultiplied(),
            pill_text: palette.secondary.to_srgba_unmultiplied(),
            link: palette.link.to_srgba_unmultiplied(),
            mention: palette.accent.to_srgba_unmultiplied(),
            audio_key,
            progress,
            speed: app.voice_speed_in(app.open_chat.as_deref()),
            playing,
            movie: crate::macos::movie::frame(app),
            save_all: FfiStr::of(&save_all),
            download_all: FfiStr::of(&download_all),
            motion_key: app
                .motion_playing
                .as_ref()
                .filter(|(chat, _)| app.open_chat.as_ref() == Some(chat))
                .map_or(0, |(_, id)| history_rows::key_of(id)),
            selected: selected.as_ptr(),
            selected_count: selected.len(),
            cutouts: cutouts.as_ptr().cast(),
            cutout_count: cutouts.len(),
            selecting: u8::from(selection.is_some()),
            same_chat: u8::from(same_chat),
            auto_download: u8::from(app.account().settings.auto_download),
            blocked: u8::from(blocked(app, viewport.popup) || modal),
            shade: if modal {
                palette.shadow.to_srgba_unmultiplied()
            } else {
                [0; 4]
            },
            highlight: requests.highlight,
            cursor: requests.cursor,
            elapsed: app
                .video
                .message()
                .and_then(|id| app.video.status(id))
                .map_or(0, |s| s.position.as_secs() as u32),
        };
        let mut state = FfiState::default();
        // SAFETY: the pointers name locals that outlive the call, and the view
        // is the live window's content view.
        unsafe { fs_history(view, &raw const frame, &raw mut state, notify, inter) };
        if state.video_visible != 0
            && let Some(id) = app.video.message()
        {
            app.video.saw(id);
            // Loading precedes the first playback clock tick. The demo has
            // no backend wake and an idle cursor must still start the movie.
            if app.video.is_active() && app.video.inline_pixels().is_none() {
                wake(Duration::from_millis(40));
            }
        }
        STATE.with_borrow_mut(|held| {
            held.top = (state.top_key != 0).then_some(state.top_key);
            held.bottom = (state.bottom_key != 0).then_some(state.bottom_key);
        });
        if let Some(plan) = plan
            && state.exists != 0
        {
            let held = STATE.with_borrow(|s| s.held);
            if let Some(held) = held {
                let first = plan
                    .slots
                    .first()
                    .is_some_and(|slot| slot.key == held.first);
                let top = state.offset + f64::from(under) * f64::from(viewport.zoom);
                let fits = state.max_offset - state.offset <= 1.0 && top <= 1.0;
                let end = held.tail && state.at_bottom != 0;
                if app.scroll_anchor.is_none()
                    && !app.scroll_to_bottom_forced
                    && app.scroll_page.is_none()
                {
                    app.at_bottom = end;
                    app.scroll_to_bottom = end;
                }
                // A local edge is only the start of the chat in its first window.
                // A short chat may stay at the top while the phone is offline
                // or in cooldown. Never drive a repaint loop in that state.
                let moved = mode != 0 || requests.page != 0 || requests.key != 0;
                if first && (ask_older || (moved && top < 80.0)) {
                    let explicit = !fits && !end && (ask_older || requests.page < 0);
                    if let Some(conversation) = app.conversations.get(&plan.chat)
                        && should_load_older(conversation, explicit)
                    {
                        app.actions.push(crate::model::Action::LoadOlder {
                            chat: plan.chat,
                            explicit,
                        });
                        wake(Duration::ZERO);
                    }
                }
            }
        }
        let pending = app.actions.len();
        pop_menu(app, view);
        if app.actions.len() > pending {
            wake(Duration::ZERO);
        }
    }

    fn should_load_older(conversation: &crate::app::Conversation, explicit: bool) -> bool {
        if !conversation.complete {
            return !conversation.loading_older;
        }
        !conversation.phone_exhausted
            && (!conversation.fetching_phone || (explicit && !conversation.phone_explicit))
    }

    /// Hides the view without touching what it holds.
    fn hide(view: *mut c_void) {
        // SAFETY: a null frame only hides the view.
        let mut state = FfiState::default();
        unsafe { fs_history(view, std::ptr::null(), &raw mut state, notify, false) };
    }

    fn empty_status(conversation: &crate::app::Conversation) -> &'static str {
        if conversation.fetching_phone {
            "Loading messages from your phone…"
        } else if !conversation.complete || conversation.loading_older {
            "Loading chat history…"
        } else {
            "No messages here yet"
        }
    }

    /// Index the chat before layout. Dragging blocks input but keeps its rows
    /// visible. Full-window presentations take the transcript off screen.
    pub fn decide(app: &App, wake: impl Fn(Duration)) {
        COVERING.set(false);
        PLAN.with_borrow_mut(|plan| *plan = None);
        if objc2::MainThreadMarker::new().is_none()
            || app.accounts.get(app.active).is_none()
            || !app.chat_view()
            || app.app_lock.is_locked()
            || app.call_screen_up()
            || app.media_overlay_up()
            || (cfg!(test) && !crate::macos::composer::hosted())
        {
            return;
        }
        let Some(chat) = app.current_chat() else {
            return;
        };
        let Some(conversation) = app.conversations.get(&chat.id) else {
            return;
        };
        let divider = app
            .unread_divider
            .as_ref()
            .filter(|divider| divider.chat == chat.id)
            .and_then(|divider| {
                crate::ui::conversation::unread_divider_message(
                    &conversation.messages,
                    divider.count,
                )
                .map(|message| (message.id.as_str(), divider.count))
            });
        let stars = app.stars.get(&chat.id);
        let (key, expiry) = fingerprint(
            (&app.core.id, &chat.id, app.me_name.as_deref()),
            &conversation.messages,
            stars,
            divider,
            chat.is_group(),
            app.locale,
        );
        if let Some(delay) = expiry {
            wake(delay);
        }
        // Split albums into selectable messages only when entering selection.
        let key = choices::fingerprint(
            key ^ u64::from(app.selection.is_some()),
            app,
            chat.can_send(),
        );
        let slots = CACHE.with_borrow_mut(|cache| {
            if cache.revision != Some(key) {
                cache.slots = if conversation.messages.is_empty() {
                    Some(Rc::default())
                } else {
                    history_rows::index(
                        &conversation.messages,
                        app.locale,
                        divider.map(|(id, _)| id),
                    )
                    .map(Rc::new)
                };
                cache.revision = Some(key);
            }
            cache.slots.clone()
        });
        let Some(slots) = slots else {
            return;
        };
        COVERING.set(true);
        PLAN.with_borrow_mut(|plan| {
            *plan = Some(Plan {
                account: app.core.id.clone(),
                chat: chat.id.clone(),
                revision: key,
                slots,
                divider: divider.map(|(id, count)| (id.to_owned(), count)),
            });
        });
    }

    fn hash_mentions(refs: &[crate::model::MentionRef], hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        refs.len().hash(hasher);
        for mention in refs {
            mention.id.hash(hasher);
            mention.user.hash(hasher);
        }
    }

    /// A cheap hash of everything the rows show, so they are rebuilt only when it changes.
    fn fingerprint(
        chat: (&AccountId, &str, Option<&str>),
        messages: &[crate::model::Message],
        stars: Option<&HashSet<String>>,
        divider: Option<(&str, u32)>,
        group: bool,
        locale: crate::i18n::Locale,
    ) -> (u64, Option<std::time::Duration>) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        chat.hash(&mut hasher);
        crate::util::today().hash(&mut hasher);
        let now = crate::util::now();
        let mut expiry = None;
        messages.len().hash(&mut hasher);
        for message in messages {
            message.id.hash(&mut hasher);
            message.timestamp.hash(&mut hasher);
            (message.status as u8).hash(&mut hasher);
            message.edited.hash(&mut hasher);
            message.sender.hash(&mut hasher);
            message.sender_name.hash(&mut hasher);
            message.from_me.hash(&mut hasher);
            message.forwarded.hash(&mut hasher);
            message.thumbnail.is_some().hash(&mut hasher);
            history_rows::media_revision(message).hash(&mut hasher);
            hash_mentions(&message.mentions, &mut hasher);
            message.reactions.len().hash(&mut hasher);
            for reaction in &message.reactions {
                (&reaction.emoji, &reaction.sender, reaction.from_me).hash(&mut hasher);
            }
            message.quoted.is_some().hash(&mut hasher);
            if let Some(quote) = &message.quoted {
                quote.sender.hash(&mut hasher);
                quote.sender_name.hash(&mut hasher);
                quote.summary.hash(&mut hasher);
                (&quote.chat, &quote.id).hash(&mut hasher);
                hash_mentions(&quote.mentions, &mut hasher);
                quote.labelled.hash(&mut hasher);
            }
            std::mem::discriminant(&message.content).hash(&mut hasher);
            match &message.content {
                crate::model::Content::Text { text, preview } => {
                    text.hash(&mut hasher);
                    preview.is_some().hash(&mut hasher);
                }
                crate::model::Content::Poll { .. } | crate::model::Content::Interactive { .. } => {
                    history_rows::interaction_revision(message).hash(&mut hasher)
                }
                content if history_rows::shared_card(content) => {
                    history_rows::interaction_revision(message).hash(&mut hasher);
                    if matches!(content, crate::model::Content::LiveLocation { .. }) {
                        let over = content.live_location_over(message.timestamp, now);
                        over.hash(&mut hasher);
                        if !over {
                            // Wake once at the earliest expiration. Avoid a second
                            // traversal of the chat and never poll for position changes.
                            let end = message
                                .timestamp
                                .saturating_add(crate::model::LIVE_LOCATION_LIMIT + 1);
                            let delay = std::time::Duration::from_secs(
                                end.saturating_sub(now).max(1) as u64,
                            );
                            expiry = Some(expiry.map_or(delay, |current| delay.min(current)));
                        }
                    }
                }
                crate::model::Content::DisappearingTimer { seconds } => seconds.hash(&mut hasher),
                crate::model::Content::Call {
                    video,
                    status,
                    duration,
                    group,
                    participants,
                } => (video, *status as u8, duration, group, participants).hash(&mut hasher),
                _ => {}
            }
            stars
                .is_some_and(|stars| stars.contains(&message.id))
                .hash(&mut hasher);
        }
        divider.hash(&mut hasher);
        group.hash(&mut hasher);
        (locale as u8).hash(&mut hasher);
        (hasher.finish(), expiry)
    }

    /// Converts native control events into application actions.
    fn drain_events(app: &mut App) {
        use crate::model::{Action, Dialog};
        let Some(chat) = app.open_chat.clone() else {
            EVENTS.with_borrow_mut(Vec::clear);
            return;
        };
        if app.accounts.get(app.active).is_none()
            || !STATE.with_borrow(|state| {
                state.account.as_ref() == Some(&app.core.id) && state.chat == chat
            })
            || app.app_lock.is_locked()
        {
            EVENTS.with_borrow_mut(Vec::clear);
            EDGES.set((None, None));
            return;
        }
        let id_of = |key: i64| -> Option<String> {
            STATE.with_borrow(|state| {
                state
                    .sent
                    .iter()
                    .find(|row| row.key == key as u64 && !row.id.is_empty())
                    .map(|row| row.id.clone())
            })
        };
        let mut sweep_anchor = None;
        let mut activated = HashSet::new();
        for (kind, value) in EVENTS.with_borrow_mut(std::mem::take) {
            if app.selection.is_some() && !matches!(kind, 2..=5 | 11..=14 | 29..=35 | 42) {
                continue;
            }
            match kind {
                ..=-1 => {
                    let sent = STATE.with_borrow(|s| s.sent.clone());
                    if let Some(row) = sent
                        .iter()
                        .find(|r| r.key == value as u64 && !r.slides.is_empty())
                        && let Some(action) = carousel::action(app, row, kind)
                    {
                        app.actions.push(action);
                    }
                }
                42 if app.recording.is_none() && app.dialog.is_none() && app.picker.is_none() => {
                    use crate::ui::list_nav::Direction;
                    if value == 0 {
                        app.actions.push(Action::FocusMessages);
                    } else if app.messages_focused
                        && let Some(direction) = Direction::from_native(value)
                    {
                        let step = direction.resolve(|| page_rows(app, &chat).unwrap_or(8));
                        app.actions.push(Action::MessageCursor(step));
                    }
                }
                36..=41 | 5000.. => {
                    let sent = STATE.with_borrow(|state| state.sent.clone());
                    if let Some(row) = sent
                        .iter()
                        .find(|r| r.key == value as u64 && r.kind == Kind::Message)
                        && let Some(action) = choices::action(app, &chat, row, kind)
                        && activated.insert((value, kind == 36))
                    {
                        app.actions.push(action);
                    }
                }
                28..=30 | 32..=33 => {
                    let Some(id) = id_of(value) else { continue };
                    if !app
                        .conversations
                        .get(&chat)
                        .and_then(|c| c.message(&id))
                        .is_some_and(|m| crate::app::can_select(&m.content))
                    {
                        continue;
                    }
                    let selecting = app.selection.as_ref().is_some_and(|(c, _)| c == &chat);
                    let action = match kind {
                        28 if !selecting => Action::SelectMessage(id),
                        29 if selecting => Action::ToggleSelected(id),
                        30 if selecting => Action::SelectRange(id),
                        32 if selecting => {
                            sweep_anchor = Some(id);
                            continue;
                        }
                        33 if selecting => {
                            let Some(anchor) = sweep_anchor.take() else {
                                continue;
                            };
                            Action::SweepMessages { anchor, to: id }
                        }
                        _ => continue,
                    };
                    app.actions.push(action);
                }
                31 if app.selection.is_some() => app.actions.push(Action::CancelSelection),
                34 if app.selection.is_some() => app.actions.push(Action::EndSweep),
                35 => {
                    let Some((active, ids)) = &app.selection else {
                        continue;
                    };
                    if active != &chat || ids.is_empty() {
                        continue;
                    }
                    let Some(c) = app.conversations.get(&chat) else {
                        continue;
                    };
                    let revoke = crate::ui::conversation::selection_can_revoke(
                        &c.messages,
                        ids,
                        crate::util::now(),
                    );
                    let entries = [("Delete for everyone", true), ("Delete for me", false)]
                        .into_iter()
                        .map(|(label, for_everyone)| {
                            (
                                crate::i18n::gettext(app.locale, label).into_owned(),
                                (revoke || !for_everyone).then(|| {
                                    Action::ShowDialog(Dialog::ConfirmDeleteSelection {
                                        chat: chat.clone(),
                                        messages: ids.clone(),
                                        for_everyone,
                                    })
                                }),
                            )
                        })
                        .collect();
                    MENU.with_borrow_mut(|menu| *menu = Some(entries));
                }
                // Stop following when the reader scrolls away from the end.
                11 => app.scroll_to_bottom = false,
                13 => EDGES.set((Some(value as u64), EDGES.get().1)),
                14 => EDGES.set((EDGES.get().0, Some(value as u64))),
                20 | 21 => {
                    let sent = STATE.with_borrow(|s| s.sent.clone());
                    if let Some(row) = sent.iter().find(|row| row.key == value as u64)
                        && let Some(message) = app
                            .conversations
                            .get(&chat)
                            .and_then(|c| c.message(&row.id))
                        && row.revision == history_rows::interaction_revision(message)
                    {
                        if kind == 20
                            && let Some(quote) = &message.quoted
                        {
                            app.actions
                                .push(crate::ui::conversation::quote_jump_action(quote));
                        } else if kind == 21 && !message.reactions.is_empty() {
                            let entries = reaction_menu(app, message);
                            MENU.with_borrow_mut(|menu| *menu = Some(entries));
                        }
                    }
                }
                22 | 23 => {
                    let sent = STATE.with_borrow(|s| s.sent.clone());
                    media::album_action(app, &chat, &sent, value as u64, kind);
                }
                17..=19 | 24..=27 | 1000..=2000 | 3000..=4000 => {
                    let sent = STATE.with_borrow(|s| s.sent.clone());
                    if app.current_chat().is_some()
                        && let Some(row) = sent.iter().find(|r| r.key == value as u64)
                    {
                        media::handle(app, &chat, row, kind);
                    }
                }
                15 | 16 => {
                    let sent = STATE.with_borrow(|state| state.sent.clone());
                    if let Some((row, span)) = clicked_span(&sent, value as u64)
                        && (row.slides.is_empty()
                            || app
                                .conversations
                                .get(&chat)
                                .and_then(|c| c.message(&row.id))
                                .is_some_and(|m| {
                                    row.revision == history_rows::interaction_revision(m)
                                }))
                        && let Some(url) = &span.link
                    {
                        if kind == 16 {
                            if let Some(mut entries) = message_menu(app, &chat, &row.id) {
                                if let Some(copy) = crate::ui::conversation::copyable_link(url) {
                                    entries.insert(
                                        0,
                                        (
                                            crate::i18n::gettext(app.locale, "Copy link")
                                                .into_owned(),
                                            Some(Action::CopyText(copy.to_owned())),
                                        ),
                                    );
                                }
                                MENU.with_borrow_mut(|menu| *menu = Some(entries));
                            }
                        } else if let Some(phone) = url.strip_prefix("tel:") {
                            MENU.with_borrow_mut(|menu| {
                                *menu = Some(phone_menu(app.locale, phone, &span.text))
                            });
                        } else {
                            app.actions.push(Action::OpenUrl(url.clone()));
                        }
                    }
                }
                4 => app.actions.push(Action::SetShortcutHints(false)),
                44 => app.actions.push(Action::ScrollToBottom),
                5 => app.actions.push(Action::ShowDialog(Dialog::Shortcuts)),
                // Reaction, reply and forward: the hover controls' actions.
                // A right click: the message's menu, popped after the frame.
                9 => {
                    if let Some(id) = id_of(value)
                        && let Some(entries) = message_menu(app, &chat, &id)
                    {
                        MENU.with_borrow_mut(|menu| *menu = Some(entries));
                    }
                }
                6..=8 | 10 => {
                    let Some(id) = id_of(value) else { continue };
                    let Some(message) = app.conversations.get(&chat).and_then(|c| c.message(&id))
                    else {
                        continue;
                    };
                    if matches!(message.content, crate::model::Content::Call { .. })
                        || (kind == 8 && !crate::app::can_select(&message.content))
                    {
                        continue;
                    }
                    app.actions.push(match kind {
                        6 => {
                            crate::ui::conversation::open_reaction_picker_action(&chat, &id, false)
                        }
                        8 => crate::ui::conversation::forward_action(&chat, &id),
                        _ => Action::Reply(id),
                    });
                }
                _ => {}
            }
        }
    }

    fn clicked_span(rows: &[Row], token: u64) -> Option<(&Row, &crate::markup::Span)> {
        if token == 0 {
            return None;
        }
        rows.iter().find_map(|row| {
            row.spans
                .iter()
                .chain(row.slides.iter().flat_map(|s| s.spans.iter()))
                .find(|span| link_token(row.key, span) == token)
                .map(|span| (row, span))
        })
    }

    fn phone_menu(locale: crate::i18n::Locale, phone: &str, label: &str) -> MenuEntries {
        use crate::{i18n::gettext, model::Action};
        vec![
            (
                gettext(locale, "Message").into_owned(),
                Some(Action::NewContact {
                    phone: phone.to_owned(),
                    first: String::new(),
                    last: String::new(),
                    to_phone: None,
                }),
            ),
            (
                gettext(locale, "Copy number").into_owned(),
                Some(Action::CopyText(label.to_owned())),
            ),
        ]
    }

    fn reaction_menu(app: &App, message: &crate::model::Message) -> MenuEntries {
        use crate::ui::conversation::{own_reaction, reaction_choice, reaction_groups};
        let mine = own_reaction(message);
        let can_send = app
            .chat(&message.chat)
            .is_some_and(crate::model::Chat::can_send);
        let react = |emoji: &str| {
            can_send.then(|| crate::model::Action::React {
                chat: message.chat.clone(),
                message: message.id.clone(),
                emoji: reaction_choice(mine, emoji),
            })
        };
        let mut entries = Vec::new();
        let mut people = Vec::new();
        let you = crate::i18n::gettext(app.locale, "You");
        for (emoji, group) in reaction_groups(message) {
            let title = if mine == Some(emoji) {
                format!(
                    "{emoji}  {}",
                    crate::i18n::gettext(app.locale, "Remove your reaction")
                )
            } else {
                format!("{emoji}  {}", group.len())
            };
            entries.push((title, react(emoji)));
            for reaction in group {
                let name = if reaction.from_me {
                    you.to_string()
                } else {
                    app.display_name_or(&reaction.sender, None)
                };
                let remove = if reaction.from_me { react(emoji) } else { None };
                people.push((format!("{emoji}  {name}"), remove));
            }
        }
        entries.push((String::new(), None));
        entries.extend(people);
        entries
    }

    /// In the native message menu an empty label is a separator,
    /// and an entry without an action is shown unavailable.
    fn message_menu(app: &App, chat: &str, id: &str) -> Option<MenuEntries> {
        use crate::i18n::gettext;
        use crate::model::{Action, Content, Delivery};
        let message = app
            .conversations
            .get(chat)?
            .messages
            .iter()
            .find(|message| message.id == id)?;
        let locale = app.locale;
        let label = |text: &'static str| gettext(locale, text).into_owned();
        if let Content::Call { group, .. } = message.content {
            if !crate::ui::conversation::can_call_back(app.chat(chat)?.kind, group) {
                return Some(vec![(label("Group calls happen on the phone"), None)]);
            }
            return Some(vec![
                (label("Voice call"), Some(Action::StartCall(chat.into()))),
                (
                    label("Video call"),
                    Some(Action::StartVideoCall(chat.into())),
                ),
            ]);
        }
        let starred = app.stars.get(chat).is_some_and(|ids| ids.contains(id));
        let pinned = app.pins.get(chat).is_some_and(|ids| ids.contains(id));
        let revoked = matches!(message.content, Content::Revoked);
        let mut entries = Vec::new();
        if crate::ui::conversation::can_reply(&message.content) {
            entries.push((label("Reply"), Some(Action::Reply(id.to_owned()))));
            if let Some(sender) = message.private_reply_recipient()
                && app.chat(sender).is_none_or(|target| {
                    !target.read_only && (!target.locked || app.locked_folder_open())
                })
            {
                entries.push((
                    label("Reply privately"),
                    Some(Action::ReplyPrivately {
                        chat: chat.to_owned(),
                        message: id.to_owned(),
                    }),
                ));
            }
        }
        // A picture without a caption has its own Copy image below.
        if let Some(copy @ Action::CopyText(_)) =
            crate::ui::conversation::copy_key_action(message, &|id| app.mention_name(id))
        {
            entries.push((label("Copy text"), Some(copy)));
        }
        media::menu(&mut entries, message, chat, locale);
        if !revoked {
            entries.push((
                label(if starred { "Unstar" } else { "Star" }),
                Some(Action::SetStar {
                    chat: chat.to_owned(),
                    message: id.to_owned(),
                    starred: !starred,
                }),
            ));
            entries.push((
                label(if pinned {
                    "Unpin message"
                } else {
                    "Pin message"
                }),
                Some(Action::SetMessagePinned {
                    chat: chat.to_owned(),
                    message: id.to_owned(),
                    pinned: !pinned,
                }),
            ));
            if crate::app::can_select(&message.content) {
                entries.push((
                    label("Forward"),
                    Some(crate::ui::conversation::forward_action(chat, id)),
                ));
                entries.push((label("Select"), Some(Action::SelectMessage(id.to_owned()))));
            }
        }
        if app.can_edit(message) {
            entries.push((label("Edit"), Some(Action::Edit(id.to_owned()))));
        }
        if message.from_me
            && !revoked
            && !matches!(
                message.status,
                Delivery::None | Delivery::Pending | Delivery::Failed
            )
        {
            entries.push((
                label("Message info"),
                Some(Action::ShowDialog(crate::model::Dialog::MessageInfo {
                    chat: chat.to_owned(),
                    message: id.to_owned(),
                })),
            ));
        }
        entries.push((String::new(), None));
        if app.can_revoke(message) {
            entries.push((
                label("Delete for everyone"),
                Some(Action::ShowDialog(
                    crate::model::Dialog::ConfirmDeleteMessage {
                        chat: chat.to_owned(),
                        message: id.to_owned(),
                        for_everyone: true,
                    },
                )),
            ));
        }
        entries.push((
            label("Delete for me"),
            Some(Action::ShowDialog(
                crate::model::Dialog::ConfirmDeleteMessage {
                    chat: chat.to_owned(),
                    message: id.to_owned(),
                    for_everyone: false,
                },
            )),
        ));
        Some(entries)
    }

    /// Pops the menu a right click asked for and applies its choice. Runs after the frame.
    fn pop_menu(app: &mut App, view: *mut c_void) {
        let Some(entries) = MENU.with_borrow_mut(Option::take) else {
            return;
        };
        if let Some(index) = choose_menu(view, &entries)
            && let Some((_, Some(action))) = entries.into_iter().nth(index)
        {
            app.actions.push(action);
        }
    }

    fn choose_menu(_view: *mut c_void, entries: &MenuEntries) -> Option<usize> {
        let items = entries
            .iter()
            .map(|(title, action)| crate::swift_bridge::HistoryMenuItem {
                title: title.clone(),
                enabled: action.is_some(),
            })
            .collect::<Vec<_>>();
        let probe = cfg!(feature = "demo")
            && std::env::var_os("FS_WHATS_NATIVE_HISTORY_TEST").as_deref()
                == Some(std::ffi::OsStr::new("menu"));
        if probe {
            eprintln!("history: Swift menu: {} entries", items.len());
        }
        crate::swift_bridge::history_menu_host()
            .choose(items, probe)
            .map(|index| index as usize)
    }

    #[test]
    fn private_reply_menu_opens_the_sender_with_the_group_quote_without_sending() {
        use crate::model::Action;
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("private-reply-menu"));
        let group = app.open_chat.clone().unwrap();
        let title = crate::i18n::gettext(app.locale, "Reply privately");
        let message = "group-photo";
        let sender = app.conversations[&group]
            .message(message)
            .unwrap()
            .sender
            .clone();
        let mut menu = message_menu(&app, &group, message).unwrap();
        assert!(matches!(menu[0].1, Some(Action::Reply(_))));
        assert_eq!(menu[1].0, title);
        assert!(
            matches!(&menu[1].1, Some(Action::ReplyPrivately { chat, message: id })
            if chat == &group && id == message)
        );
        assert!(
            message_menu(&app, &group, "group-reply")
                .unwrap()
                .iter()
                .any(|(name, _)| name == &title)
        );
        app.backend.record_demo_commands();
        app.actions.push(menu.remove(1).1.unwrap());
        app.apply_actions(&crate::app::NativeHost::default());
        assert_eq!(app.open_chat.as_deref(), Some(sender.as_str()));
        let quote = app.reply_to.as_ref().unwrap();
        assert_eq!(quote.chat.as_deref(), Some(group.as_str()));
        assert_eq!(quote.id, message);
        assert!(app.focus_composer);
        assert!(!app.backend.take_demo_commands().iter().any(|cmd| matches!(
            cmd,
            crate::backend::Command::SendText { .. } | crate::backend::Command::SendFiles { .. }
        )));
        app.chats
            .iter_mut()
            .find(|c| c.id == sender)
            .unwrap()
            .locked = true;
        assert!(
            message_menu(&app, &group, message)
                .unwrap()
                .iter()
                .all(|(name, _)| name != &title)
        );
    }

    #[test]
    fn our_own_message_menu_edits_and_shows_info_only_while_it_can() {
        use crate::model::{Action, Content, Delivery, Dialog};
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        let chat = "15550100001@s.whatsapp.net".to_owned();
        app.chats
            .push(crate::model::Chat::new(chat.clone(), "Ana".into()));
        app.conversations.entry(chat.clone()).or_default();
        let mut message = crate::model::Message {
            id: "mine".into(),
            chat: chat.clone(),
            sender: chat.clone(),
            sender_name: None,
            from_me: true,
            timestamp: 0,
            content: Content::text(""),
            status: Delivery::Read,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        message.id = "mine".into();
        message.from_me = true;
        message.status = Delivery::Read;
        message.content = Content::text("On my way");
        message.timestamp = crate::util::now();
        let titles = |app: &mut crate::app::App, message: &crate::model::Message| {
            let all = &mut app.conversations.get_mut(&chat).unwrap().messages;
            all.retain(|m| m.id != "mine");
            all.push(message.clone());
            message_menu(app, &chat, "mine").unwrap()
        };
        let has = |menu: &MenuEntries, title: &str| menu.iter().any(|(t, _)| t == title);
        let menu = titles(&mut app, &message);
        assert!(
            menu.iter()
                .any(|(t, a)| t == "Edit" && matches!(a, Some(Action::Edit(id)) if id == "mine"))
        );
        assert!(menu.iter().any(|(_, a)| matches!(a,
            Some(Action::ShowDialog(Dialog::MessageInfo { message, .. })) if message == "mine")));
        assert!(has(&menu, "Delete for everyone"));
        message.timestamp -= crate::app::EDIT_WINDOW.as_secs() as i64 + 5;
        let menu = titles(&mut app, &message);
        assert!(!has(&menu, "Edit") && has(&menu, "Delete for everyone"));
        message.timestamp -= crate::app::REVOKE_WINDOW.as_secs() as i64;
        message.status = Delivery::Pending;
        let menu = titles(&mut app, &message);
        assert!(!has(&menu, "Delete for everyone") && !has(&menu, "Message info"));
        message.from_me = false;
        message.timestamp = crate::util::now();
        let menu = titles(&mut app, &message);
        assert!(!has(&menu, "Edit") && !has(&menu, "Message info"));
    }

    #[test]
    fn swift_replies_routes_and_call_menus_are_bound_to_the_current_message() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-replies"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 5..end).unwrap();
        assert_ne!(rows[0].flags & 4, 0);
        let quote = rows[1].quote.as_ref().unwrap();
        assert!(quote.direct && !quote.mine);
        assert!(quote.spans[0].bold);
        assert!(quote.spans.iter().any(|span| span.text.contains("7:30")));
        assert_eq!(rows[3].quote.as_ref().unwrap().name, "You");
        assert_ne!(rows[3].flags & 8, 0);
        assert_ne!(rows[4].flags & 32, 0);
        for id in ["voice-log", "video-log"] {
            let menu = message_menu(&app, &chat, id).unwrap();
            assert_eq!(menu.len(), 2);
            assert!(matches!(&menu[0].1, Some(Action::StartCall(id)) if id == &chat));
            assert!(matches!(&menu[1].1, Some(Action::StartVideoCall(id)) if id == &chat));
        }
        STATE.with_borrow_mut(|s| {
            s.account = Some(app.core.id.clone());
            s.chat.clone_from(&chat);
            s.sent = Rc::new(rows);
        });
        let click = |app: &mut App, kind, id: &str| {
            EVENTS.with_borrow_mut(|events| events.push((kind, history_rows::key_of(id) as i64)));
            drain_events(app);
        };
        app.actions.clear();
        for kind in [6, 7, 8, 10] {
            click(&mut app, kind, "video-log");
        }
        assert!(app.actions.is_empty());
        click(&mut app, 20, "answer");
        assert!(matches!(app.actions.pop(),Some(Action::ScrollTo(id)) if id=="route"));
        click(&mut app, 21, "confirmed");
        let menu = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(matches!(&menu[0].1, Some(Action::React { emoji, .. }) if emoji.is_empty()));
        click(&mut app, 21, "answer");
        let menu = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(matches!(&menu[0].1, Some(Action::React { emoji, .. }) if emoji=="❤️"));
        app.chat_mut(&chat).unwrap().read_only = true;
        click(&mut app, 21, "confirmed");
        let menu = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(menu.iter().all(|(_, action)| action.is_none()));
        app.chat_mut(&chat).unwrap().read_only = false;
        let answer = app
            .conversations
            .get_mut(&chat)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == "answer")
            .unwrap();
        answer.quoted.as_mut().unwrap().chat = Some("another".into());
        click(&mut app, 20, "answer");
        click(&mut app, 21, "answer");
        assert!(app.actions.is_empty() && MENU.with_borrow(Option::is_none));
        let rows = plan.rows(&app, end - 5..end).unwrap();
        assert!(
            !rows[1]
                .quote
                .as_ref()
                .unwrap()
                .spans
                .iter()
                .any(|s| s.text.contains("7:30"))
        );
        STATE.with_borrow_mut(|s| s.sent = Rc::new(rows));
        click(&mut app, 20, "answer");
        assert!(
            matches!(app.actions.pop(),Some(Action::OpenMessage {chat,message}) if chat=="another" && message=="route")
        );
        STATE.with_borrow_mut(|s| s.account = None);
        click(&mut app, 20, "answer");
        assert!(app.actions.is_empty());
        close();
    }

    #[test]
    fn swift_choices_validate_the_visible_ballot_and_card() {
        use crate::model::{Action, Content, Dialog};
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        let show = |app: &mut App, page: &str| {
            crate::demo::apply_flags(app, Some(page));
            let chat = app.open_chat.clone().unwrap();
            let slots = history_rows::index(&app.conversations[&chat].messages, app.locale, None)
                .expect("native chat");
            let end = slots.len();
            let plan = Plan {
                account: app.core.id.clone(),
                chat: chat.clone(),
                revision: 1,
                slots: Rc::new(slots),
                divider: None,
            };
            let rows = plan.rows(app, 0..end).unwrap();
            STATE.with_borrow_mut(|s| {
                s.account = Some(app.core.id.clone());
                s.chat.clone_from(&chat);
                s.sent = Rc::new(rows);
            });
            app.actions.clear();
            chat
        };
        let click = |app: &mut App, id: &str, code| {
            EVENTS.with_borrow_mut(|e| e.push((code, history_rows::key_of(id) as i64)));
            drain_events(app);
            app.actions.pop()
        };
        let chat = show(&mut app, "live,shared-contact");
        STATE.with_borrow(|s| {
            let find = |id: &str| s.sent.iter().find(|r| r.id == id).unwrap();
            assert!(find("ada-live-now").media.is_some());
            assert!(find("ada-location-now").media.is_none());
            assert_eq!(find("ada-live-now").choices[1].kind, 17);
            assert_eq!(find("ada-view-once").choices[0].kind, 14);
            assert!(find("ada-view-once").media.is_none());
            assert!(
                find("ada-view-once")
                    .choices
                    .iter()
                    .all(|row| row.code == 0)
            );
            assert_eq!(find("shared-contact").choices[0].label, "Jordan Rivera");
        });
        assert!(
            matches!(click(&mut app,"shared-contact",38),Some(Action::StartChat{id,name,..}) if id=="15550002222@s.whatsapp.net" && name=="Jordan Rivera")
        );
        assert!(
            matches!(click(&mut app,"shared-contact",39),Some(Action::NewContact{phone,..}) if phone=="+15550002222")
        );
        assert!(
            matches!(click(&mut app,"ada-live-now",40),Some(Action::OpenUrl(url)) if url==crate::geo::map_url(crate::geo::Spot{latitude:51.5226,longitude:-0.1571}))
        );
        assert!(click(&mut app, "ada-view-once", 40).is_none());
        assert!(click(&mut app, "shared-contact", 40).is_none());
        let messages = &mut app.conversations.get_mut(&chat).unwrap().messages;
        for m in messages {
            match &mut m.content {
                Content::Contact { vcard, .. } => vcard.push(' '),
                Content::LiveLocation { latitude, .. } => *latitude = 0.0,
                _ => {}
            }
        }
        assert!(click(&mut app, "shared-contact", 38).is_none());
        assert!(click(&mut app, "ada-live-now", 40).is_none());
        let chat = show(&mut app, "poll-voted");
        let vote = |app: &mut App, code| click(app, "poll-demo", code);
        assert!(matches!(vote(&mut app,5001),Some(Action::VotePoll{choices,..}) if choices==[1]));
        assert!(
            matches!(vote(&mut app,5000),Some(Action::VotePoll{choices,..}) if choices.is_empty())
        );
        assert!(matches!(
            vote(&mut app, 37),
            Some(Action::ShowDialog(Dialog::PollResults { .. }))
        ));
        assert!(vote(&mut app, 36).is_none());
        assert!(vote(&mut app, 5003).is_none());
        assert!(vote(&mut app, 8).is_none());
        app.poll_voting.insert((chat.clone(), "poll-demo".into()));
        assert!(vote(&mut app, 5001).is_none());
        app.poll_voting.clear();
        let Content::Poll { options, .. } =
            &mut app.conversations.get_mut(&chat).unwrap().messages[0].content
        else {
            unreachable!()
        };
        options.swap(0, 1);
        assert!(vote(&mut app, 5001).is_none());
        show(&mut app, "interactive-media");
        assert!(STATE.with_borrow(|s| {
            s.sent
                .iter()
                .any(|r| r.id == "interactive-card" && r.media.is_some() && r.choices.len() == 3)
        }));
        let chat = show(&mut app, "interactive-actions");
        let act = |app: &mut App, code| click(app, "interactive-card", code);
        assert!(matches!(
            act(&mut app, 5000),
            Some(Action::ReplyInteractive {
                button: 0,
                choice: None,
                ..
            })
        ));
        assert!(matches!(
            act(&mut app, 5001),
            Some(Action::ShowDialog(Dialog::InteractiveList {
                button: 1,
                ..
            }))
        ));
        assert!(act(&mut app, 5003).is_none());
        assert!(act(&mut app, 37).is_none());
        app.chat_mut(&chat).unwrap().read_only = true;
        assert!(act(&mut app, 5000).is_none());
        app.chat_mut(&chat).unwrap().read_only = false;
        app.link = crate::backend::LinkStatus::Connecting;
        assert!(act(&mut app, 5001).is_none());
        assert!(matches!(act(&mut app,5002),Some(Action::CopyText(code)) if code=="CEDAR20"));
        let Content::Interactive { card: Some(c), .. } =
            &mut app.conversations.get_mut(&chat).unwrap().messages[0].content
        else {
            unreachable!()
        };
        c.buttons.swap(0, 2);
        assert!(act(&mut app, 5002).is_none());
        close();
    }

    #[test]
    fn swift_carousel_keeps_images_and_local_actions_on_their_own_card() {
        use crate::model::{Action, Content, MediaState};
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("carousel"));
        let chat = app.open_chat.clone().unwrap();
        let render = |app: &App| {
            let slots = history_rows::index(&app.conversations[&chat].messages, app.locale, None)
                .expect("native carousel");
            let len = slots.len();
            let plan = Plan {
                account: app.core.id.clone(),
                chat: chat.clone(),
                revision: 1,
                slots: Rc::new(slots),
                divider: None,
            };
            plan.rows(app, 0..len)
                .unwrap()
                .into_iter()
                .find(|row| !row.slides.is_empty())
                .unwrap()
        };
        let row = render(&app);
        assert_eq!(row.slides.len(), 3);
        let click = |app: &App, code| carousel::action(app, &row, code);
        for (i, expected) in ["DRAW20", "PHOTO15", "STUDIO10"].iter().enumerate() {
            let slide = &row.slides[i];
            assert!(
                matches!(click(&app,slide.buttons[0].code),Some(Action::CopyText(code)) if code==*expected)
            );
            assert!(matches!(
                click(&app, slide.buttons[1].code),
                Some(Action::OpenUrl(_))
            ));
            assert!(click(&app, slide.buttons[2].code).is_none());
            assert!(
                matches!(click(&app,slide.picture),Some(Action::PreviewImage{card:Some(index),..}) if index==i)
            );
            assert!(click(&app, slide.picture - 1).is_none());
        }
        assert!(click(&app, i32::MIN).is_none());
        STATE.with_borrow_mut(|s| {
            s.account = Some(app.core.id.clone());
            s.chat.clone_from(&chat);
            s.sent = Rc::new(vec![row.clone()]);
        });
        app.actions.clear();
        EVENTS
            .with_borrow_mut(|events| events.push((row.slides[1].buttons[0].code, row.key as i64)));
        drain_events(&mut app);
        assert!(matches!(app.actions.pop(), Some(Action::CopyText(s)) if s=="PHOTO15"));
        let pending = |app: &mut App, state| {
            let Content::Interactive { card: Some(c), .. } =
                &mut app.conversations.get_mut(&chat).unwrap().messages[0].content
            else {
                unreachable!()
            };
            let image = c.carousel[1].image.as_mut().unwrap();
            image.path = None;
            image.state = state;
        };
        pending(&mut app, MediaState::Idle);
        assert!(click(&app, row.slides[1].picture).is_none());
        let remote = render(&app);
        let code = remote.slides[1].picture;
        app.settings.auto_download = true; // Legacy default disagrees with this account.
        app.account_mut().settings.auto_download = false;
        assert!(carousel::action(&app, &remote, code - 1).is_none());
        assert!(matches!(
            carousel::action(&app, &remote, code),
            Some(Action::Download {
                manual: true,
                card: Some(1),
                ..
            })
        ));
        app.settings.auto_download = false;
        app.account_mut().settings.auto_download = true;
        assert!(matches!(
            carousel::action(&app, &remote, code - 1),
            Some(Action::Download {
                manual: false,
                card: Some(1),
                ..
            })
        ));
        pending(&mut app, MediaState::Downloading);
        assert!(carousel::action(&app, &render(&app), code).is_none());
        pending(&mut app, MediaState::Failed("fixture".into()));
        let failed = render(&app);
        assert!(carousel::action(&app, &failed, code - 1).is_none());
        assert!(matches!(
            carousel::action(&app, &failed, code),
            Some(Action::Download {
                manual: true,
                card: Some(1),
                ..
            })
        ));
        let Content::Interactive { card: Some(c), .. } =
            &mut app.conversations.get_mut(&chat).unwrap().messages[0].content
        else {
            unreachable!()
        };
        c.carousel.swap(0, 2);
        c.image = c.carousel[1].image.clone();
        c.buttons = c.carousel[0].buttons.clone();
        let mixed = render(&app);
        assert!(mixed.media.is_some());
        assert!(!mixed.choices.is_empty());
        assert_eq!(mixed.slides.len(), 3);
        assert!(mixed.choices.iter().all(|b| b.code >= 0));
        assert!(carousel::action(&app, &failed, failed.slides[0].buttons[0].code).is_none());
        close();
    }

    #[test]
    fn swift_selection_validates_rows_and_current_chat() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-replies"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 5..end).unwrap();
        STATE.with_borrow_mut(|s| {
            s.account = Some(app.core.id.clone());
            s.chat.clone_from(&chat);
            s.sent = Rc::new(rows);
        });
        let click = |app: &mut App, kind, id: &str| {
            EVENTS.with_borrow_mut(|events| events.push((kind, history_rows::key_of(id) as i64)));
            drain_events(app);
        };
        app.actions.clear();
        click(&mut app, 28, "absent");
        click(&mut app, 28, "voice-log");
        click(&mut app, 29, "answer");
        assert!(app.actions.is_empty());
        click(&mut app, 28, "route");
        assert!(matches!(app.actions.pop(), Some(Action::SelectMessage(id)) if id=="route"));
        app.selection = Some((chat, vec!["route".into()]));
        click(&mut app, 35, "");
        let menu = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(matches!(
            &menu[1].1,
            Some(Action::ShowDialog(
                crate::model::Dialog::ConfirmDeleteSelection {
                    for_everyone: false,
                    ..
                }
            ))
        ));
        EVENTS.with_borrow_mut(|events| events.push((32, history_rows::key_of("route") as i64)));
        click(&mut app, 33, "confirmed");
        assert!(
            matches!(app.actions.pop(), Some(Action::SweepMessages{anchor,to}) if anchor=="route" && to=="confirmed")
        );
        click(&mut app, 34, "");
        assert!(matches!(app.actions.pop(), Some(Action::EndSweep)));
        click(&mut app, 29, "answer");
        click(&mut app, 30, "confirmed");
        click(&mut app, 31, "");
        assert!(
            matches!(app.actions.as_slice(), [Action::ToggleSelected(a),Action::SelectRange(b),Action::CancelSelection] if a=="answer" && b=="confirmed")
        );
        app.actions.clear();
        STATE.with_borrow_mut(|s| s.chat.clear());
        click(&mut app, 29, "answer");
        assert!(app.actions.is_empty());
        close();
    }

    #[test]
    fn swift_clips_keep_distinct_controls_and_reject_changed_files() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-clips"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 3..end).unwrap();
        assert!(rows.iter().all(|row| row.media.is_some()));
        app.actions.clear();
        for (i, kind) in [(0, 27), (1, 27), (2, 17), (2, 24), (2, 27)] {
            media::handle(&mut app, &chat, &rows[i], kind);
        }
        assert!(matches!(app.actions.as_slice(),[
            Action::ToggleMotion{message:m,..}, Action::SeekVoice{message:a,fraction:0.,..},
            Action::PlayVideo{message:v,..}
        ] if m=="clip-photo" && a=="clip-audio" && v=="clip-note"));
        app.actions.clear();
        let msgs = &mut app.conversations.get_mut(&chat).unwrap().messages;
        let pos = msgs.len() - 3;
        let crate::model::Content::Image {
            motion: Some(motion),
            ..
        } = &mut msgs[pos].content
        else {
            panic!()
        };
        motion.path = None;
        media::handle(&mut app, &chat, &rows[0], 27);
        assert!(app.actions.is_empty());
        close();
    }

    #[test]
    fn motion_album_routes_each_member_and_rejects_stale_downloads() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-motion"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 6..end).unwrap();
        assert_eq!(rows[1].album_len, 4);
        assert_eq!(
            history_rows::diff(&rows[4..], &rows),
            history_rows::Change::Reset
        );
        assert_eq!(
            history_rows::diff(&rows[5..], &rows),
            history_rows::Change::Prepend(5)
        );
        app.actions.clear();
        media::handle(&mut app, &chat, &rows[0], 17);
        assert!(matches!(
            app.actions.pop(),
            Some(Action::PreviewFile { .. })
        ));
        media::handle(&mut app, &chat, &rows[5], 17);
        assert!(matches!(app.actions.pop(), Some(Action::PreviewSticker(_))));
        for row in &rows[1..5] {
            media::handle(&mut app, &chat, row, 17);
            assert!(
                matches!(app.actions.pop(),Some(Action::PreviewImage{message,..}) if message == row.id)
            );
        }
        media::album_action(&mut app, &chat, &rows, rows[1].key, 22);
        assert!(matches!(app.actions.pop(),Some(Action::SaveAttachments{files}) if files.len()==4));
        let messages = &mut app.conversations.get_mut(&chat).unwrap().messages;
        let tile = messages.iter_mut().find(|m| m.id == "second").unwrap();
        tile.content.media_mut().unwrap().path = None;
        media::album_action(&mut app, &chat, &rows, rows[1].key, 22);
        media::album_action(&mut app, &chat, &rows, rows[1].key, 23);
        assert!(app.actions.is_empty());
        let rows = plan.rows(&app, end - 6..end).unwrap();
        media::album_action(&mut app, &chat, &rows, rows[1].key, 23);
        assert!(
            matches!(app.actions.pop(),Some(Action::Download{message,manual:true,..}) if message=="second")
        );
        assert!(app.actions.is_empty());
        close();
    }

    #[test]
    fn attachment_actions_are_scoped_to_the_visible_revision() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-media"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 12..end).unwrap();
        let ids: Vec<_> = rows
            .iter()
            .filter(|r| r.media.is_some())
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "media-first",
                "media-video",
                "media-link",
                "media-photo",
                "media-file",
                "media-audio"
            ]
        );
        STATE.with_borrow_mut(|s| {
            s.account = Some(app.core.id.clone());
            s.chat.clone_from(&chat);
            s.sent = Rc::new(rows);
        });
        app.actions.clear();
        let click = |app: &mut App, kind, id: &str| {
            EVENTS.with_borrow_mut(|events| events.push((kind, history_rows::key_of(id) as i64)));
            drain_events(app);
            app.actions.pop()
        };
        assert!(
            matches!(click(&mut app,17,"media-photo"),Some(Action::PreviewImage{message,..}) if message=="media-photo")
        );
        assert!(matches!(
            click(&mut app, 17, "media-video"),
            Some(Action::PlayVideo { .. })
        ));
        assert!(matches!(
            click(&mut app, 17, "media-file"),
            Some(Action::PreviewFile { .. })
        ));
        assert!(
            matches!(click(&mut app,17,"media-link"),Some(Action::OpenUrl(url)) if url=="https://example.org/mission")
        );
        assert!(matches!(
            click(&mut app, 17, "media-audio"),
            Some(Action::PlayVoice { .. })
        ));
        assert!(
            matches!(click(&mut app,1500,"media-audio"),Some(Action::SeekVoice{fraction,..}) if fraction==0.5)
        );
        let menu = message_menu(&app, &chat, "media-photo").unwrap();
        assert!(
            menu.iter()
                .any(|(title, entry)| title == "Copy image"
                    && matches!(entry, Some(Action::CopyAttachment { message, .. }) if message == "media-photo"))
        );
        for (id, title) in [("media-video", "Copy video"), ("media-file", "Copy file")] {
            let menu = message_menu(&app, &chat, id).unwrap();
            assert!(menu.iter().any(|(entry, _)| entry == title), "{id}");
            assert!(menu.iter().all(|(entry, action)| entry != "Copy text"
                || matches!(action, Some(Action::CopyText(_)))));
        }
        assert!(
            menu.iter()
                .any(|(_, entry)| matches!(entry, Some(Action::SaveAttachmentAs { .. })))
        );
        assert!(
            menu.iter()
                .any(|(_, entry)| matches!(entry, Some(Action::ShowFileInFolder { .. })))
        );
        assert!(click(&mut app, 18, "media-file").is_none());
        // An uncached photo must wait for a click when the account opts out.
        let photo = app
            .conversations
            .get_mut(&chat)
            .unwrap()
            .message_mut("media-photo")
            .unwrap()
            .content
            .media_mut()
            .unwrap();
        photo.path = None;
        photo.state = crate::model::MediaState::Idle;
        STATE.with_borrow_mut(|s| s.sent = Rc::new(plan.rows(&app, end - 12..end).unwrap()));
        app.settings.auto_download = true;
        app.account_mut().settings.auto_download = false;
        assert!(click(&mut app, 18, "media-photo").is_none());
        assert!(matches!(
            click(&mut app, 17, "media-photo"),
            Some(Action::Download { manual: true, message, .. }) if message == "media-photo"
        ));

        let refresh = |app: &mut App, size| {
            let msg = app
                .conversations
                .get_mut(&chat)
                .unwrap()
                .messages
                .last_mut()
                .unwrap();
            let media = msg.content.media_mut().unwrap();
            media.path = None;
            media.size = size;
            assert!(click(app, 17, "media-audio").is_none());
            STATE.with_borrow_mut(|s| s.sent = Rc::new(plan.rows(app, end - 1..end).unwrap()));
        };
        refresh(&mut app, u64::MAX);
        app.account_mut().settings.auto_download = true;
        assert!(click(&mut app, 18, "media-audio").is_none());
        refresh(&mut app, 32);
        app.account_mut().settings.auto_download = false;
        assert!(click(&mut app, 18, "media-audio").is_none());
        assert!(matches!(
            click(&mut app, 17, "media-audio"),
            Some(Action::Download { manual: true, .. })
        ));
        app.settings.auto_download = false;
        app.account_mut().settings.auto_download = true;
        assert!(matches!(
            click(&mut app, 18, "media-audio"),
            Some(Action::Download { manual: false, .. })
        ));
        STATE.with_borrow_mut(|s| s.account = None);
        assert!(click(&mut app, 17, "media-audio").is_none());
        close();
    }

    #[test]
    fn rich_history_resolves_names_and_dispatches_only_current_links() {
        use crate::model::Action;
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-rich"));
        let chat = app.open_chat.clone().unwrap();
        let slots =
            history_rows::index(&app.conversations[&chat].messages, app.locale, None).unwrap();
        let end = slots.len();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        let rows = plan.rows(&app, end - 12..end).unwrap();
        let last = rows.last().unwrap();
        assert!(last.spans.iter().any(|s| s.mention && s.text == "@Jonas"));
        assert!(
            last.spans
                .iter()
                .any(|s| s.bold && s.text == "Nos vemos mañana")
        );
        assert!(
            rows.iter()
                .flat_map(|r| &r.spans)
                .any(|s| s.mono && s.text == "RUTA-42")
        );
        let tokens: Vec<_> = rows
            .iter()
            .flat_map(runs)
            .map(|r| r.link)
            .filter(|k| *k != 0)
            .collect();
        assert_eq!(tokens.len(), 4);
        assert_ne!(tokens[0], tokens[1]);
        assert!(clicked_span(&rows, 0).is_none());
        assert!(clicked_span(&rows[..1], tokens[0]).is_none());
        STATE.with_borrow_mut(|state| {
            state.account = Some(app.core.id.clone());
            state.chat.clone_from(&chat);
            state.sent = Rc::new(rows);
        });
        let click = |app: &mut App, kind, token: u64| {
            EVENTS.with_borrow_mut(|events| events.push((kind, token as i64)));
            drain_events(app);
        };
        click(&mut app, 15, tokens[1]);
        assert!(
            matches!(app.actions.pop(),Some(Action::OpenUrl(url)) if url=="https://example.org/mapa")
        );
        click(&mut app, 16, tokens[2]);
        let email = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(matches!(&email[0].1,Some(Action::CopyText(s)) if s=="rutas@example.org"));
        click(&mut app, 15, tokens[3]);
        let phone = MENU.with_borrow_mut(Option::take).unwrap();
        assert!(matches!(&phone[0].1,Some(Action::NewContact{phone,..}) if phone=="+12025550142"));
        assert!(matches!(&phone[1].1,Some(Action::CopyText(s)) if s=="+1 202 555 0142"));
        STATE.with_borrow_mut(|state| state.account = None);
        let count = app.actions.len();
        click(&mut app, 15, tokens[0]);
        assert_eq!(app.actions.len(), count);
        close();
    }

    #[test]
    fn native_transcript_reserves_space_and_reveals_the_keyboard_cursor() {
        close();
        let root = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("history-date"));
        let render = crate::ui::conversation::transcript_fixture(&mut app);
        let chat = app.open_chat.clone().unwrap();
        let slots = history_rows::index(
            &app.conversations[&chat].messages,
            app.locale,
            Some("history-date-30"),
        )
        .unwrap();
        let plan = Plan {
            account: app.core.id.clone(),
            chat: chat.clone(),
            revision: 1,
            slots: Rc::new(slots),
            divider: None,
        };
        PLAN.with_borrow_mut(|p| *p = Some(plan));
        app.unread_divider = Some(crate::app::UnreadDivider {
            chat: chat.clone(),
            count: 30,
            placed: false,
        });
        COVERING.set(true);
        render(&mut app, false);
        let rect = crate::ui::conversation::visible().unwrap();
        assert!(rect[2] > 500. && rect[3] > 500.);
        assert_eq!(
            REQUESTS.with_borrow_mut(std::mem::take).key,
            history_rows::key_of("history-date-45")
        );
        assert!(app.scroll_anchor.is_none());
        assert!(app.unread_divider.as_ref().unwrap().placed);
        app.scroll_page = Some(crate::model::Scroll::PageUp);
        render(&mut app, false);
        let request = REQUESTS.with_borrow_mut(std::mem::take);
        assert_eq!((request.key, request.page), (0, -1));
        assert!(app.scroll_page.is_none());
        app.conversations.get_mut(&chat).unwrap().loading_older = true;
        app.scroll_anchor = Some("pending".into());
        render(&mut app, false);
        assert_eq!(app.scroll_anchor.as_deref(), Some("pending"));
        assert_eq!(REQUESTS.with_borrow_mut(std::mem::take).key, 0);
        app.conversations.get_mut(&chat).unwrap().loading_older = false;
        render(&mut app, false);
        assert!(app.scroll_anchor.is_none());
        {
            REQUESTS.with_borrow_mut(std::mem::take);
            app.focus_messages = true;
            app.focus_composer = false;
            app.message_cursor
                .insert(chat.clone(), "history-date-30".into());
            render(&mut app, true);
            let focus = REQUESTS.with_borrow_mut(std::mem::take);
            assert!(app.messages_focused && !app.focus_messages);
            assert_eq!(focus.cursor, history_rows::key_of("history-date-30"));
            assert!(focus.is_cursor_jump());
            render(&mut app, false);
            let idle = REQUESTS.with_borrow_mut(std::mem::take);
            assert_eq!((idle.cursor, idle.key), (focus.cursor, 0));
            STATE.with_borrow_mut(|state| {
                state.chat.clone_from(&chat);
                state.account = Some(app.core.id.clone());
                let rows = PLAN.with_borrow(|plan| {
                    let plan = plan.as_ref().unwrap();
                    plan.rows(&app, 0..plan.slots.len()).unwrap()
                });
                state.top = Some(history_rows::key_of("history-date-29"));
                state.bottom = Some(history_rows::key_of("history-date-31"));
                state.sent = Rc::new(rows);
            });
            // Day separator and unread marker do not consume a step.
            assert_eq!(page_rows(&app, &chat), Some(3));
            assert_eq!(page_rows(&app, "other"), None);
            EVENTS.with_borrow_mut(|events| events.push((42, 1)));
            drain_events(&mut app);
            render(&mut app, false);
            app.apply_actions(&crate::app::NativeHost::default());
            render(&mut app, false);
            let moved = REQUESTS.with_borrow_mut(std::mem::take);
            assert!(moved.is_cursor_jump());
            assert_eq!(moved.cursor, history_rows::key_of("history-date-29"));
        }
        close();
    }

    #[test]
    fn empty_history_distinguishes_initial_load_phone_and_completion() {
        let mut chat = crate::app::Conversation::default();
        assert_eq!(empty_status(&chat), "Loading chat history…");
        chat.complete = true;
        chat.fetching_phone = true;
        assert_eq!(empty_status(&chat), "Loading messages from your phone…");
        chat.fetching_phone = false;
        assert_eq!(empty_status(&chat), "No messages here yet");
    }

    #[test]
    fn older_history_requests_respect_pending_pages_and_phone_exhaustion() {
        let mut conversation = crate::app::Conversation::default();
        assert!(should_load_older(&conversation, false));
        conversation.loading_older = true;
        assert!(!should_load_older(&conversation, true));
        conversation.loading_older = false;
        conversation.complete = true;
        assert!(should_load_older(&conversation, false));
        conversation.fetching_phone = true;
        assert!(!should_load_older(&conversation, false));
        assert!(should_load_older(&conversation, true));
        conversation.phone_explicit = true;
        assert!(!should_load_older(&conversation, true));
        conversation.fetching_phone = false;
        conversation.phone_exhausted = true;
        assert!(!should_load_older(&conversation, true));
    }

    #[test]
    fn cache_detects_edits_of_equal_length_and_keeps_accounts_separate() {
        use crate::macos::history_rows::tests::text;
        let key = |account: &str, body: &str| {
            fingerprint(
                (&AccountId(account.to_owned()), "chat", None),
                &[text("1", false, 100, body)],
                None,
                None,
                false,
                crate::i18n::Locale::English,
            )
        };
        assert_ne!(key("a", "hello"), key("a", "world"));
        assert_ne!(key("a", "hello"), key("b", "hello"));
        assert_ne!(key("a", "hello"), key("a", "*hey*"));
    }

    /// Releases the view before the window goes.
    pub fn close() {
        COVERING.set(false);
        CACHE.with_borrow_mut(|cache| *cache = IndexCache::default());
        PLAN.with_borrow_mut(Option::take);
        MENU.with_borrow_mut(Option::take);
        EVENTS.with_borrow_mut(Vec::clear);
        EDGES.set((None, None));
        REQUESTS.with_borrow_mut(std::mem::take);
        let host = STATE.with_borrow_mut(std::mem::take);
        if host.host != 0 && objc2::MainThreadMarker::new().is_some() {
            // SAFETY: the view lives as long as the window being closed.
            unsafe { fs_history_remove(host.host as *mut c_void) };
        }
    }
}

pub use native::{band, chip, close, covering, decide, hint, reserve, sync};
pub use native::{keyboard_cursor, list_label, page_rows};

/// Geometry and occlusion after layout. Rectangles are x/y/width/height in
/// logical points. The native transcript owns indexing, scroll and rendering.
pub struct Viewport {
    pub visible: Option<[f32; 4]>,
    pub composer_top: Option<f32>,
    pub pixels_per_point: f32,
    pub zoom: f32,
    pub popup: bool,
    pub modal: bool,
    pub cutouts: Vec<[f64; 4]>,
}

pub struct Band {
    pub rect: [f32; 4],
    pub ease: f32,
    pub veil: [u8; 4],
}

/// What the native title chip shows, with straight-alpha sRGB colours.
pub struct Chip {
    pub glass: [f32; 4],
    pub avatar: [f32; 4],
    pub title: String,
    pub subtitle: String,
    pub picture: Option<String>,
    pub initials: String,
    pub fill: [u8; 4],
    pub text: [u8; 4],
    pub sub: [u8; 4],
    pub radius: f32,
    pub two_lines: bool,
    pub badge: bool,
    pub dots: Vec<[u8; 4]>,
}

/// The hint row under the composer: Rust reserves space and the history draws it.
pub struct Hint {
    pub row: [f32; 4],
    pub close: [f32; 4],
    pub keys: [f32; 4],
    pub text: String,
    pub color: [u8; 4],
}

#[cfg(test)]
mod tests {
    use super::synthetic;

    #[test]
    fn the_synthetic_chat_is_deterministic_ordered_and_mixed() {
        let now = 1_800_000_000;
        let all: Vec<_> = (0..synthetic::TOTAL)
            .map(|index| synthetic::message(index, now))
            .collect();
        assert_eq!(
            all,
            (0..synthetic::TOTAL)
                .map(|i| synthetic::message(i, now))
                .collect::<Vec<_>>()
        );
        assert!(all.windows(2).all(|pair| pair[0].1 < pair[1].1));
        assert!(all.iter().all(|row| row.1 <= now));
        assert!(all.iter().any(|row| row.0) && all.iter().any(|row| !row.0));
        let lengths: std::collections::BTreeSet<_> =
            all.iter().map(|row| row.2.len() / 40).collect();
        assert!(lengths.len() > 5, "message heights must vary");
    }
}
