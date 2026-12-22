//! The inspector slides over narrow conversations and occupies the third
//! workspace column when it fits. Layout stays at the final width throughout.

use super::{info, pane};
use crate::{
    app::App,
    macos::{
        WindowHost, chat_search,
        split::{Inspector, InspectorKind},
    },
    model::{AccountId, Action, ChatId},
};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

#[derive(PartialEq)]
struct Owner {
    account: AccountId,
    chat: ChatId,
    info: Option<ChatId>,
}

fn owner(app: &App) -> Option<Owner> {
    if app.accounts.get(app.active).is_none()
        || app.app_lock.is_locked()
        || (!app.info_visible() && !app.chat_search_visible())
    {
        return None;
    }
    Some(Owner {
        account: app.account().id.clone(),
        chat: app.open_chat.clone()?,
        info: app.info.as_ref().map(|i| i.chat.clone()),
    })
}

struct Transition {
    owner: Owner,
    value: f32,
    closing: bool,
    last: Instant,
}

thread_local! {
    static SLIDE: RefCell<Option<Transition>> = const { RefCell::new(None) };
}

fn motion(app: &App) -> bool {
    app.window_attached
        && objc2::MainThreadMarker::new().is_some()
        && !objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

fn advance(value: f32, closing: bool, elapsed: Duration) -> (f32, f32) {
    let delta = elapsed.as_secs_f32() / 0.16;
    let t = if closing {
        value - delta
    } else {
        value + delta
    }
    .clamp(0., 1.);
    let eased = t * t * (3. - 2. * t);
    (t, eased)
}

fn progress(app: &App, subject: Owner) -> f32 {
    let enabled = motion(app);
    SLIDE.with_borrow_mut(|slot| {
        let now = Instant::now();
        if slot.as_ref().is_some_and(|slide| slide.owner != subject) {
            *slot = None;
        }
        let slide = slot.get_or_insert_with(|| Transition {
            owner: subject,
            value: 0.,
            closing: false,
            last: now - Duration::from_millis(8),
        });
        let elapsed = if enabled {
            now.duration_since(slide.last)
        } else {
            Duration::from_secs(1)
        };
        let (value, eased) = advance(slide.value, slide.closing, elapsed);
        slide.value = value;
        slide.last = now;
        if value > 0. && value < 1. {
            app.process_waker().wake_after(Duration::from_millis(16));
        }
        eased
    })
}

/// Defer a solitary, explicit dismissal. Account and lock transitions never
/// keep the former panel or its contents alive for the sake of animation.
pub fn finish(app: &mut App) {
    SLIDE.with_borrow_mut(|slot| {
        let Some(slide) = slot.as_mut() else { return };
        if owner(app).as_ref() != Some(&slide.owner) {
            *slot = None;
            return;
        }
        let close = if slide.owner.info.is_some() {
            Action::CloseInfo
        } else {
            Action::CloseChatSearch
        };
        if slide.closing {
            // A second dismissal during the slide must not bypass the final frame.
            app.actions.retain(|a| *a != close);
            if app.actions.iter().any(|a| {
                matches!(
                    a,
                    Action::OpenInfo(_) | Action::ShowInfo(_) | Action::OpenChatSearch
                )
            }) {
                slide.closing = false;
                slide.last = Instant::now();
                crate::macos::wake_process();
            } else if slide.value <= 0. {
                if !app.actions.contains(&close) {
                    app.actions.push(close);
                }
                *slot = None;
                crate::macos::wake_process();
            }
        } else if app.actions.as_slice() == [close] && motion(app) {
            app.actions.pop();
            slide.closing = true;
            slide.last = Instant::now();
            crate::macos::wake_process();
        }
    });
}

fn layout(
    rect: [f32; 4],
    kind: InspectorKind,
    wanted: f32,
    progress: f32,
) -> (Inspector, [f32; 4], [f32; 4]) {
    let (min, chat_min) = match kind {
        InspectorKind::Info => (260., 280.),
        InspectorKind::Search => (300., 360.),
    };
    let [x, y, w, h] = rect;
    let overlay = w < min + chat_min;
    let max = (w - chat_min).clamp(min, 520.);
    let width = if overlay {
        match kind {
            InspectorKind::Info => w,
            InspectorKind::Search => wanted.clamp(min, 520.).min(w),
        }
    } else {
        wanted.clamp(min, max)
    };
    let visible = width * progress;
    let spec = if overlay {
        Inspector::default()
    } else {
        Inspector {
            kind: kind as i32,
            width: visible,
            min: if progress < 1. { 0. } else { min },
            max,
        }
    };
    (
        spec,
        [x, y, w - spec.width, h],
        [x + w - visible, y, width, h],
    )
}

pub fn show(app: &mut App, rect: [f32; 4]) -> [f32; 4] {
    let Some(subject) = owner(app) else {
        SLIDE.take();
        info::native::discard();
        chat_search::close();
        return rect;
    };
    let is_info = subject.info.is_some();
    let (kind, width) = if is_info {
        (InspectorKind::Info, app.settings.info_pane_width)
    } else {
        (InspectorKind::Search, app.settings.search_pane_width)
    };
    let (spec, remaining, panel) = layout(rect, kind, width, progress(app, subject));
    app.inspector = spec;
    if is_info {
        chat_search::close();
        info::show(app, panel);
    } else {
        info::native::discard();
        let (query, mut keys) = chat_search::take(app);
        if let Some(query) = query
            && query != app.chat_search
        {
            app.actions.push(Action::ChatSearch(query));
            // Never open a result from the previous query on Return.
            keys = [false; 3];
        }
        pane::prepare(app, panel, panel, spec.kind == 0, keys);
    }
    remaining
}

pub fn sync(app: &mut App, host: WindowHost<'_>, ppp: f32, popup: bool) {
    pane::sync(app, ppp, popup, host);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn easing_reverses_in_place_and_keeps_layout_width() {
        let step = Duration::from_millis(16);
        let (one, a) = advance(1., true, step);
        let (two, b) = advance(one, true, step);
        let (_, reverse) = advance(two, false, step);
        assert!(1. - a < a - b);
        assert!((a - reverse).abs() < 0.001);
        let (spec, chat, panel) = layout([330., 0., 980., 720.], InspectorKind::Search, 360., b);
        assert_eq!(panel[2], 360.);
        assert_eq!(spec.min, 0.);
        assert!((chat[2] + spec.width - 980.).abs() < 0.001);
        assert!((chat[0] + chat[2] - panel[0]).abs() < 0.001);
    }
    #[test]
    fn narrow_panels_never_cover_the_sidebar() {
        let region = [350., 0., 400., 700.];
        for kind in [InspectorKind::Info, InspectorKind::Search] {
            let (spec, chat, panel) = layout(region, kind, 520., 1.);
            assert_eq!(spec.kind, 0);
            assert_eq!(chat, region);
            assert_eq!(panel, region);
        }
    }
}
