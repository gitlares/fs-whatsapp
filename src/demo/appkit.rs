//! Read-only, offline adapter. AppKit requests only visible rows. The Rust
//! model owns all history and the projection retains only stable row indices.
use crate::{app::App, model::ChatFilter, util};
use std::{ffi::c_void, path::Path};

#[repr(C)]
struct Utf8 {
    data: *const u8,
    len: usize,
}

impl From<&str> for Utf8 {
    fn from(s: &str) -> Self {
        Self {
            data: s.as_ptr(),
            len: s.len(),
        }
    }
}

type Fetch = unsafe extern "C" fn(*const c_void, usize, isize, *mut c_void) -> bool;

unsafe extern "C" {
    fn fs_browser_thumbnail(row: *mut c_void, bytes: *const u8, len: usize);
    fn fs_browser_run(
        model: *const c_void,
        fetch: Fetch,
        count: usize,
        selected: usize,
        width: f64,
        height: f64,
        shot: Utf8,
        delay: u64,
        tile: *const u8,
        len: usize,
    ) -> bool;
    fn fs_browser_fill(
        row: *mut c_void,
        title: Utf8,
        preview: Utf8,
        time: Utf8,
        photo: Utf8,
        messages: usize,
        unread: u32,
        flags: u32,
    );
}

struct Browser<'a> {
    app: &'a App,
    indices: Vec<usize>,
}

const PINNED: u32 = 1;
const UNREAD: u32 = 2;
const FAVORITE: u32 = 4;
const GROUP: u32 = 8;
const OUTGOING: u32 = 16;
const MUTED: u32 = 32;
const PRIVATE: u32 = 64;
const STARTS_RUN: u32 = 128;

// SAFETY: only called synchronously on the main thread by fs_browser_run.
// Its arguments borrow the model and an Objective-C row for this call.
unsafe extern "C" fn fetch(
    model: *const c_void,
    index: usize,
    message: isize,
    row: *mut c_void,
) -> bool {
    // SAFETY: the native loop cannot outlive run's stack frame.
    let browser = unsafe { &*model.cast::<Browser<'_>>() };
    let Some(&index) = browser.indices.get(index) else {
        return false;
    };
    let app = browser.app;
    let chat = &app.chats[index];
    let messages = app
        .conversations
        .get(&chat.id)
        .map_or(&[][..], |c| c.messages.as_slice());
    // A locally typed demo message follows the same day and clock rules.
    if message == -2 {
        let now = util::now();
        let time = util::clock(now);
        let starts = messages.last().is_none_or(|last| {
            !last.from_me || util::day_key(last.timestamp) != util::day_key(now)
        });
        // SAFETY: the row copies the timestamp during this callback.
        unsafe {
            fs_browser_fill(
                row,
                "".into(),
                "".into(),
                time.as_str().into(),
                "".into(),
                0,
                0,
                OUTGOING | if starts { STARTS_RUN } else { 0 },
            )
        };
        return true;
    }
    if let Ok(i) = usize::try_from(message) {
        let Some(m) = messages.get(i) else {
            return false;
        };
        let mut text =
            crate::markup::plain(&m.content.full_summary_in(app.locale), &app.mention_list(m));
        let mut photo = "";
        if let crate::model::Content::Image { media, caption, .. } = &m.content {
            photo = media.path.as_deref().and_then(Path::to_str).unwrap_or("");
            let thumbnail = match m.id.as_str() {
                "ada-photo" => Some(super::stock::ENGINE.bytes),
                "group-photo" => Some(super::stock::VENUE.bytes),
                _ => m.thumbnail.as_deref(),
            };
            if let Some(bytes) = thumbnail {
                // SAFETY: AppKit copies the fixture bytes during this call.
                unsafe { fs_browser_thumbnail(row, bytes.as_ptr(), bytes.len()) };
            }
            if !photo.is_empty() || thumbnail.is_some() {
                text = caption.clone().unwrap_or_default();
            }
        }
        let time = util::clock(m.timestamp);
        let mut flags = if m.from_me { OUTGOING } else { 0 };
        if i == 0 || crate::ui::conversation::last_of_run(messages, i - 1) {
            flags |= STARTS_RUN;
        }
        // SAFETY: fs_browser_fill copies the UTF-8 slices before returning.
        unsafe {
            fs_browser_fill(
                row,
                "".into(),
                text.as_str().into(),
                time.as_str().into(),
                photo.into(),
                0,
                0,
                flags,
            )
        };
        return true;
    }
    let mut flags = 0;
    if chat.pinned {
        flags |= PINNED
    }
    if ChatFilter::Unread.matches(chat) {
        flags |= UNREAD
    }
    if ChatFilter::Favorites.matches(chat) {
        flags |= FAVORITE
    }
    if ChatFilter::Private.matches(chat) {
        flags |= PRIVATE
    }
    if chat.is_group() {
        flags |= GROUP
    }
    if chat.muted(util::now()) {
        flags |= MUTED
    }
    let title = app.chat_title(chat);
    let preview = app
        .draft_preview(&chat.id)
        .or_else(|| chat.last.as_ref().map(|last| last.summary.clone()))
        .unwrap_or_default();
    let stamp = util::chat_stamp(app.locale, chat.last_activity);
    let photo = app
        .avatars
        .get(&chat.id)
        .and_then(Option::as_deref)
        .and_then(Path::to_str)
        .unwrap_or("");
    // SAFETY: the receiving row copies each string synchronously.
    unsafe {
        fs_browser_fill(
            row,
            title.as_str().into(),
            preview.as_str().into(),
            stamp.as_str().into(),
            photo.into(),
            messages.len(),
            chat.unread,
            flags,
        )
    };
    true
}

pub fn run(app: &App, size: [f32; 2], shot: Option<&Path>, delay: u64) -> std::io::Result<()> {
    if !app.backend.is_offline() || !size.iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err(std::io::Error::other(
            "Expected offline fixtures and a valid window size",
        ));
    }
    let browser = Browser {
        app,
        indices: app.visible_chat_indices(),
    };
    let selected = browser
        .indices
        .iter()
        .position(|&i| Some(&app.chats[i].id) == app.open_chat.as_ref())
        .unwrap_or(usize::MAX);
    let path = match shot {
        Some(path) => path
            .to_str()
            .ok_or_else(|| std::io::Error::other("Invalid capture path"))?,
        None => "",
    };
    // SAFETY: this synchronous main-thread loop detaches all callbacks on
    // exit. No borrowed row strings or Rust pointers escape the loop.
    let tile = include_bytes!("../../assets/wallpaper.png");
    let ok = unsafe {
        fs_browser_run(
            std::ptr::from_ref(&browser).cast(),
            fetch,
            browser.indices.len(),
            selected,
            size[0].into(),
            size[1].into(),
            path.into(),
            delay,
            tile.as_ptr(),
            tile.len(),
        )
    };
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::other(
            "AppKit demo could not open or capture its window",
        ))
    }
}
