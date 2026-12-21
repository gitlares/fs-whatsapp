//! Deliberate Tab navigation for the main chat view. Message text and chat rows
//! remain pointer/accessibility targets; phone links join the primary cycle, and
//! the message list as a whole is one stop.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stop {
    Composer,
    ViewOnce,
    Send,
    Attach,
    Emoji,
    /// Headless reference controls and the scripted review target.
    #[cfg(any(test, feature = "demo"))]
    ReviewFile(usize),
    #[cfg(test)]
    ReviewRemove(usize),
    #[cfg(test)]
    ReviewAdd,
    #[cfg(test)]
    ReviewPreview,
    #[cfg(test)]
    ReviewMarkup,
    #[cfg(test)]
    ReviewEdit,
    #[cfg(test)]
    ReviewClose,
    #[cfg(test)]
    PhoneLink(u32),
    ChatNotes,
    ChatMedia,
    /// The chat header's Search, then the search pane's controls in reading
    /// order. The arrows walk its results from the field.
    ChatSearch,
    ChatSearchClose,
    ChatSearchDate,
    ChatSearchField,
    ChatSearchDay,
    /// The info panel's close or back button, then its buttons and tabs
    /// in reading order. Its members, pictures, documents and links are
    /// pointer and accessibility targets, like chat rows.
    InfoClose,
    InfoControl(u8),
    /// The open chat's message list: one stop, the arrows walk its messages.
    Messages,
    /// The rail on the left, top to bottom, then the list header's Back
    /// and buttons.
    Chats,
    Calls,
    Updates,
    Communities,
    AllUnread,
    Starred,
    Archived,
    Locked,
    Settings,
    Profile,
    Back,
    NewChat,
    Search,
    /// The first chip, All, on the chat list and on the Calls page.
    All,
    /// The Calls page's Missed chip.
    Missed,
    Unread,
    Private,
    Favorites,
    Groups,
    Channels,
    /// One chip in the label row, by its position among the labels.
    Label(u8),
    ManageLabels,
    /// The main chat list, when AppKit's table draws it: the arrows walk the
    /// chats, Enter and typing go to the message field.
    ChatList,
    /// Interactive controls inside the Communities list and overview pane.
    CommunityBack,
    CommunityList(u16),
    CommunityOverview(u16),
}

#[derive(Clone, Copy, Debug)]
struct Move {
    from: Option<Stop>,
    steps: i32,
}

/// Each host retains this order per window. Targets may be native control
/// identifiers or the legacy window's focus IDs, never view references.
#[derive(Clone)]
pub(crate) struct Order<T> {
    frame: Option<u64>,
    controls: Vec<(Stop, T)>,
    movement: Option<Move>,
    #[cfg(any(test, feature = "demo"))]
    buttons: std::collections::HashMap<String, T>,
}

impl<T> Default for Order<T> {
    fn default() -> Self {
        Self {
            frame: None,
            controls: Vec::new(),
            movement: None,
            #[cfg(any(test, feature = "demo"))]
            buttons: Default::default(),
        }
    }
}

impl<T: Copy + Eq> Order<T> {
    /// A control may be laid out twice. Keep the most recent target in
    /// reading order, regardless of the order in which views registered.
    pub(crate) fn register(&mut self, stop: Stop, target: T) {
        match self.index(stop) {
            Ok(i) => self.controls[i].1 = target,
            Err(i) => self.controls.insert(i, (stop, target)),
        }
    }

    fn index(&self, stop: Stop) -> Result<usize, usize> {
        self.controls.binary_search_by_key(&stop, |entry| entry.0)
    }

    /// Resolve against the previous layout before registering this pass.
    /// A repeated layout must start at the original stop, even if the host
    /// already moved focus in response to the first pass.
    fn begin(&mut self, frame: u64, focused: Option<T>, steps: i32) -> Option<T> {
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.movement = (steps != 0).then(|| Move {
                from: self
                    .controls
                    .iter()
                    .find(|entry| Some(entry.1) == focused)
                    .map(|entry| entry.0),
                steps,
            });
        }
        let target = self.target();
        self.controls.clear();
        target
    }

    /// A removed source leaves a gap. Its successor is the first forward
    /// step, its predecessor the first reverse step.
    fn target(&self) -> Option<T> {
        let Move { from, steps } = self.movement?;
        let len = self.controls.len();
        if len == 0 {
            return None;
        }
        let start = match from.map(|stop| self.index(stop)) {
            Some(Ok(i)) => i as i64,
            Some(Err(i)) => i as i64 - i64::from(steps > 0),
            None if steps > 0 => -1,
            None => len as i64,
        };
        let index = (start + i64::from(steps)).rem_euclid(len as i64);
        Some(self.controls[index as usize].1)
    }
}

/// The host consumes unmodified or Shift-Tab, owns actual keyboard focus
/// and keeps popup navigation separate from the chat cycle.
pub(crate) trait Host {
    type Target: Copy + Eq;
    fn with_order<R>(&self, apply: impl FnOnce(&mut Order<Self::Target>) -> R) -> R;
    fn focus_frame(&self) -> u64;
    fn focused_target(&self) -> Option<Self::Target>;
    fn take_tab_steps(&self) -> Option<i32>;
    fn apply_target(&self, target: Option<Self::Target>);
    fn popup_open(&self) -> bool;
}

pub trait TabStop: Sized {
    fn tab_stop(self, stop: Stop) -> Self;
    #[cfg(test)]
    fn next_phone_index(&self) -> u32;
}

#[cfg(test)]
pub(crate) fn phone_link<R: TabStop>(response: R) -> R {
    let index = response.next_phone_index();
    response.tab_stop(Stop::PhoneLink(index))
}

#[cfg(test)]
impl<T> Order<T> {
    pub(crate) fn next_phone_index(&self) -> u32 {
        self.controls
            .iter()
            .rev()
            .find_map(|entry| match entry.0 {
                Stop::PhoneLink(index) => Some(index.saturating_add(1)),
                _ => None,
            })
            .unwrap_or(0)
    }
}

pub(crate) fn control<H: Host>(ctx: &H, stop: Stop) -> Option<H::Target> {
    ctx.with_order(|order| order.index(stop).ok().map(|i| order.controls[i].1))
}

#[cfg(any(test, feature = "demo"))]
pub(crate) fn name_button<H: Host>(ctx: &H, tooltip: &str, id: H::Target) {
    if !tooltip.is_empty() {
        ctx.with_order(|order| {
            order.buttons.insert(tooltip.to_owned(), id);
        });
    }
}

#[cfg(any(test, feature = "demo"))]
pub(crate) fn named_button<H: Host>(ctx: &H, tooltip: &str) -> Option<H::Target> {
    ctx.with_order(|order| order.buttons.get(tooltip).copied())
}

pub(crate) fn begin(ctx: &impl Host, active: bool) {
    let steps = if active { ctx.take_tab_steps() } else { None };
    let frame = ctx.focus_frame();
    let focused = ctx.focused_target();
    let target = ctx.with_order(|order| order.begin(frame, focused, steps.unwrap_or(0)));
    if active && (steps.is_some() || target.is_some()) {
        ctx.apply_target(target);
    }
}

pub(crate) fn finish(ctx: &impl Host, active: bool) {
    if active
        && !ctx.popup_open()
        && let Some(target) = ctx.with_order(|order| order.target())
    {
        ctx.apply_target(Some(target));
    }
}

#[cfg(test)]
pub(crate) fn stops<H: Host>(ctx: &H) -> Vec<(Stop, H::Target)> {
    ctx.with_order(|order| order.controls.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_wraps_and_skips_missing_controls_in_both_directions() {
        let mut order = Order::default();
        order.register(Stop::Search, 2);
        order.register(Stop::Composer, 0);
        order.register(Stop::Send, 3);
        order.register(Stop::Send, 1);
        assert_eq!(order.controls.len(), 3);
        for (from, steps, expected) in [
            (Some(Stop::Composer), 1, 1),
            (Some(Stop::Search), 1, 0),
            (Some(Stop::Composer), -1, 2),
            (Some(Stop::Attach), 1, 2),
            (Some(Stop::Attach), -1, 1),
            (Some(Stop::Channels), 1, 0),
            (None, 1, 0),
            (None, -1, 2),
            (Some(Stop::Composer), 5, 2),
            (Some(Stop::Composer), -5, 1),
        ] {
            order.movement = Some(Move { from, steps });
            assert_eq!(order.target(), Some(expected));
        }
        order.controls.clear();
        assert_eq!(order.target(), None);
    }

    #[test]
    fn removed_source_and_replayed_pass_use_the_original_position() {
        let mut order = Order::default();
        order.register(Stop::Composer, 10);
        order.register(Stop::Send, 11);
        order.register(Stop::Attach, 12);
        assert_eq!(order.begin(1, Some(11), 1), Some(12));
        order.register(Stop::Composer, 10);
        order.register(Stop::Attach, 13);
        assert_eq!(order.target(), Some(13));
        assert_eq!(order.begin(1, Some(13), 1), Some(13));
        order.register(Stop::Composer, 10);
        assert_eq!(order.target(), Some(10));
        assert_eq!(order.begin(2, Some(10), 0), None);
    }
}
