//! Window-local overlay order and keyboard / screen-reader focus.
//! The host supplies opaque targets. Switching layers keeps the first
//! opener, but each layer gets a fresh chance to claim focus.

use crate::app::App;
use crate::model::{AccountId, ChatId, Dialog, Page};

/// The shortcut router and the visual input barrier must agree, including
/// the frame in which a cropper opens over a preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Media {
    Camera,
    Editor,
    Viewer,
    Sticker,
}

pub(super) fn media(app: &App) -> Option<Media> {
    if app.camera.is_some() {
        Some(Media::Camera)
    } else if app.picture_edit.is_some() {
        Some(Media::Editor)
    } else if app.image_preview.is_some() {
        Some(Media::Viewer)
    } else {
        app.sticker_view.as_ref().map(|_| Media::Sticker)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Media(Media),
    Dialog,
    Reactions,
    Picker,
}

fn top(app: &App) -> Option<Layer> {
    if let Some(owner) = media(app) {
        Some(Layer::Media(owner))
    } else if app.dialog.is_some() {
        Some(Layer::Dialog)
    } else if app.reaction_target.is_some() {
        Some(Layer::Reactions)
    } else {
        app.picker.map(|_| Layer::Picker)
    }
}

/// An open overlay remembers the original destination across nested layers.
/// Account identity matters even when two accounts have the same chat ID.
#[derive(Clone)]
struct Opened<T> {
    layer: Layer,
    dialog: Option<Dialog>,
    followed: bool,
    entered: bool,
    opener: Option<T>,
    account: Option<AccountId>,
    chat: Option<ChatId>,
    page: Page,
}

#[derive(Clone)]
pub(crate) struct State<T> {
    opened: Option<Opened<T>>,
    returned: Option<T>,
    #[cfg(test)]
    menu: Option<(T, Option<T>)>,
}

/// Determine an entry target in one pass, without retaining a widget list.
/// A preferred control (Keep this crop) beats the first eligible control.
/// An explicit focus choice inside the overlay beats both.
pub(crate) struct Entry<T> {
    drawn: bool,
    visible: bool,
    inside: bool,
    first: Option<T>,
}

impl<T> Default for State<T> {
    fn default() -> Self {
        Self {
            opened: None,
            returned: None,
            #[cfg(test)]
            menu: None,
        }
    }
}

impl<T> State<T> {
    pub(super) fn is_empty(&self) -> bool {
        #[cfg(test)]
        if self.menu.is_some() {
            return false;
        }
        self.opened.is_none() && self.returned.is_none()
    }
}

impl<T> Default for Entry<T> {
    fn default() -> Self {
        Self {
            drawn: false,
            visible: false,
            inside: false,
            first: None,
        }
    }
}

impl<T> Entry<T> {
    pub(super) fn observe(
        &mut self,
        id: T,
        visible: bool,
        enabled: bool,
        focused: bool,
        preferred: bool,
    ) {
        self.drawn = true;
        if visible {
            self.visible = true;
            self.inside |= focused;
            if enabled && (preferred || self.first.is_none()) {
                self.first = Some(id);
            }
        }
    }
}

pub(crate) trait Host: super::focus::Host {
    fn take_overlay(&self) -> State<Self::Target>;
    fn store_overlay(&self, state: State<Self::Target>);
    fn follows_input(&self) -> bool;
    fn present(&self, target: Self::Target) -> bool;
    fn entry(&self, layer: Layer, focused: Option<Self::Target>) -> Entry<Self::Target>;
    fn reveal_overlay(&self);
}

/// Pointer clicks do not move the reader through the overlay's controls.
/// Accessibility activation without a physical click does.
pub(crate) fn followed(ctx: &impl Host) -> bool {
    ctx.follows_input()
}

#[cfg(test)]
pub(super) fn hand_back<H: Host>(ctx: &H, list: H::Target, item: Option<H::Target>) {
    ctx.apply_target(Some(list));
    let mut state = ctx.take_overlay();
    state.menu = Some((list, item));
    ctx.store_overlay(state);
}

/// Reconcile after actions while the opener is still in the window.
pub(crate) fn settle(app: &mut App, ctx: &impl Host) {
    let mut state = ctx.take_overlay();
    #[cfg(test)]
    let menu = state.menu.take();
    let now = top(app);
    let dialog = app.dialog.as_ref().filter(|_| now == Some(Layer::Dialog));
    let account = app.accounts.get(app.active).map(|a| &a.core.id);
    if state
        .opened
        .as_ref()
        .is_some_and(|o| o.account.as_ref() != account)
    {
        state.opened = None;
        state.returned = None;
    }
    if state.opened.as_ref().map(|o| (o.layer, o.dialog.as_ref()))
        == now.map(|layer| (layer, dialog))
    {
        ctx.store_overlay(state);
        return;
    }
    if let Some(layer) = now {
        // A cropper can open several frames after a file was selected.
        let follows = if layer == Layer::Media(Media::Editor) {
            app.picture_edit_followed
                .take()
                .unwrap_or_else(|| followed(ctx))
        } else {
            followed(ctx)
        };
        let opened = state.opened.get_or_insert_with(|| {
            let opener = ctx.focused_target();
            #[cfg(test)]
            if let Some((list, Some(item))) = menu
                && opener == Some(list)
                && ctx.present(item)
            {
                ctx.apply_target(Some(item));
            }
            Opened {
                layer,
                dialog: None,
                followed: follows,
                entered: false,
                opener,
                account: account.cloned(),
                chat: app.open_chat.clone(),
                page: app.page.clone(),
            }
        });
        opened.layer = layer;
        opened.dialog = dialog.cloned();
        opened.followed = follows;
        opened.entered = false;
        state.returned = None;
    } else if let Some(before) = state.opened.take()
        && before.followed
        && followed(ctx)
        // Pickers take the reader back to the edited field or message themselves.
        && !matches!(before.layer, Layer::Reactions | Layer::Picker)
        && before.chat == app.open_chat
        && before.page == app.page
        && let Some(opener) = before.opener
        && ctx.present(opener)
    {
        app.focus_composer = false;
        ctx.apply_target(Some(opener));
        state.returned = Some(opener);
    }
    ctx.store_overlay(state);
}

/// Restore an opener lost under the previous modal layer once. Otherwise
/// enter a newly visible layer, or re-enter after a lock or removed control.
pub(super) fn finish(ctx: &impl Host) {
    let mut state = ctx.take_overlay();
    if let Some(opener) = state.returned.take() {
        if ctx.focused_target().is_none() && ctx.present(opener) {
            ctx.apply_target(Some(opener));
        }
    } else if let Some(opened) = &mut state.opened
        && opened.followed
    {
        let focused = ctx.focused_target().filter(|id| ctx.present(*id));
        if !opened.entered || focused.is_none() {
            let entry = ctx.entry(opened.layer, focused);
            if entry.visible {
                if !entry.inside
                    && let Some(first) = entry.first
                {
                    ctx.apply_target(Some(first));
                }
                opened.entered = true;
            } else if entry.drawn {
                ctx.reveal_overlay();
            }
        }
    }
    ctx.store_overlay(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_each_layer_reveals_the_previous_keyboard_owner() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.picker = Some(crate::model::PickerTab::Stickers);
        app.reaction_target = Some(("chat".into(), "message".into()));
        app.dialog = Some(Dialog::Shortcuts);
        app.image_preview = Some(crate::image_preview::PreviewState::new(
            None,
            "chat".into(),
            "message".into(),
        ));
        assert_eq!(top(&app), Some(Layer::Media(Media::Viewer)));
        app.image_preview = None;
        assert_eq!(top(&app), Some(Layer::Dialog));
        app.dialog = None;
        assert_eq!(top(&app), Some(Layer::Reactions));
        app.reaction_target = None;
        assert_eq!(top(&app), Some(Layer::Picker));
        app.picker = None;
        assert_eq!(top(&app), None);
    }

    #[test]
    fn preferred_entry_wins_without_stealing_focus_from_inside() {
        let mut entry = Entry::default();
        entry.observe(1, false, true, false, true);
        assert!(entry.drawn && !entry.visible);
        entry.observe(2, true, false, false, true);
        entry.observe(3, true, true, false, false);
        entry.observe(4, true, true, false, true);
        entry.observe(5, true, true, true, false);
        assert_eq!(entry.first, Some(4));
        assert!(entry.inside);
    }
}
