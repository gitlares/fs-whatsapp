//! Native inspector pages. Rust resolves account-scoped actions and search
//! results, AppKit owns all scrolling, keyboard focus and presentation.

pub(crate) mod native;
pub(crate) mod notes;
mod pages;

use crate::app::{App, InfoFocus};
use crate::i18n::gettext;
use crate::model::{Action, ChatMedia, Content, Dialog, InfoView, MediaTab};
use serde_json::json;

const MEMBERS_SHOWN: usize = 10;
/// The groups in common the overview lists before View all shows the rest.
const COMMON_GROUPS_SHOWN: usize = 5;
/// The lines of a group's description shown before Read more.
const DESCRIPTION_LINES: usize = 6;

fn media_title(app: &App) -> String {
    crate::i18n::gettext(app.locale, "Media, links and docs").into_owned()
}

pub fn show(app: &mut App, rect: [f32; 4]) {
    if !app.info_visible()
        || app.dialog.is_some()
        || app.media_overlay_up()
        || app.reaction_target.is_some()
        || app.call_screen_up()
        || app.app_lock.is_locked()
        || app.dropping
    {
        native::discard();
        return;
    }
    let Some(info) = &app.info else { return };
    let chat = info.chat.clone();
    let mut view = info.view;
    let shown = Shown::of(app, &chat);
    if match view {
        InfoView::Media(_) | InfoView::Notes => !app.info_media_allowed(),
        InfoView::Permissions => !shown.can_manage,
        InfoView::Members => !shown.group || shown.left || shown.members == 0,
        InfoView::Overview => false,
    } {
        view = InfoView::Overview;
        app.actions.push(Action::ShowInfo(view));
        native::discard();
    }
    let owner = (app.account().id.to_string(), chat.clone(), view);
    native::apply(app, &owner);
    let overlay = app.inspector.kind == 0;
    let mut built = match view {
        InfoView::Overview => native::build(app, &shown),
        InfoView::Notes => notes::build(&app.notes, app.locale),
        InfoView::Media(tab) => pages::media(app, &chat, tab, overlay),
        InfoView::Permissions => pages::permissions(app, &chat),
        InfoView::Members => pages::members(app, &chat),
    };
    let title = match view {
        InfoView::Overview
            if app
                .chat(&chat)
                .is_some_and(|row| app.is_community_announcements(row)) =>
        {
            gettext(app.locale, "Community info")
        }
        InfoView::Overview if shown.group => gettext(app.locale, "Group info"),
        InfoView::Overview if shown.channel => gettext(app.locale, "Channel info"),
        InfoView::Overview => gettext(app.locale, "Contact info"),
        InfoView::Notes => gettext(app.locale, "Private notes"),
        InfoView::Media(_) => media_title(app).into(),
        InfoView::Permissions => gettext(app.locale, "Group permissions"),
        InfoView::Members => gettext(app.locale, "Members"),
    };
    let close = matches!(view, InfoView::Overview | InfoView::Notes);
    let back = !close || overlay;
    built.page["key"] = json!(format!(
        "{}:{}:{view:?}:{}",
        owner.0, chat, built.page["key"]
    ));
    built.page["owner"] = json!(format!("{}:{chat}", owner.0));
    built.page["panel"] = json!(app.palette.panel.to_srgba_unmultiplied());
    built.page["title"] = json!(title);
    built.page["header"] = json!({"id":"back", "title":title, "symbol":if back {"chevron.left"} else {"xmark"},
        "label":if back {gettext(app.locale,"Back")} else {gettext(app.locale,"Close")}});
    if let Some(focus) = app.info_focus.take() {
        built.page["focus"] = json!(match focus {
            InfoFocus::Back => "back".to_owned(),
            InfoFocus::MediaRow => "media".to_owned(),
            InfoFocus::MembersRow => "members-more".to_owned(),
            InfoFocus::CommonGroup(index) => format!("group:{index}"),
        });
    }
    built.replies.insert(
        "back".into(),
        native::Reply::Actions(vec![if close {
            Action::CloseInfo
        } else {
            Action::ShowInfo(InfoView::Overview)
        }]),
    );
    native::submit(built, owner, rect, overlay);
}

struct Shown {
    id: String,
    /// The name the chat list shows.
    name: String,
    /// The group's subject as the phone named it, for the rename editor.
    subject: String,
    subject_known: bool,
    has_chat: bool,
    group: bool,
    channel: bool,
    phone: Option<String>,
    members: usize,
    can_leave: bool,
    can_edit_info: bool,
    can_add: bool,
    can_share_link: bool,
    can_manage: bool,
    muted_until: Option<i64>,
    muted: bool,
    pinned: bool,
    archived: bool,
    /// A chat we have left. It stays readable but takes no new settings.
    left: bool,
    /// A group's description, when it has one.
    description: Option<String>,
    /// The disappearing-message timer line, when the timer is known.
    timer: Option<String>,
    timer_seconds: Option<u32>,
}

impl Shown {
    fn of(app: &App, id: &str) -> Self {
        // Group members may not have an existing chat.
        let fallback;
        let (chat, has_chat) = match app.chat(id) {
            Some(chat) => (chat, true),
            None => {
                fallback = crate::model::Chat::new(id.to_owned(), app.display_name(id));
                (&fallback, false)
            }
        };
        let ours = app.our_ids();
        Self {
            id: chat.id.clone(),
            name: app.chat_title(chat),
            subject: chat.name.clone(),
            subject_known: chat.group_subject_known,
            has_chat,
            group: chat.is_group(),
            channel: chat.is_channel(),
            phone: chat.phone().map(str::to_owned),
            members: chat.participants.len(),
            can_leave: chat.can_leave(&ours),
            can_edit_info: chat.can_edit_info(),
            can_add: chat.can_add_members(),
            can_share_link: chat.can_share_invite_link(),
            can_manage: chat.can_manage_group(),
            muted_until: chat.muted_until,
            muted: chat.muted(crate::util::now()),
            pinned: chat.pinned,
            archived: chat.archived,
            left: chat.left,
            description: chat
                .group_description
                .clone()
                .filter(|text| chat.is_group() && !text.trim().is_empty()),
            timer: crate::util::disappearing_line(app.locale, chat.ephemeral_expiration),
            timer_seconds: chat.ephemeral_expiration,
        }
    }
}

fn view_photo(picture: &std::path::Path) -> Action {
    Action::PreviewImage {
        path: picture.to_path_buf(),
        chat: String::new(),
        message: String::new(),
        card: None,
    }
}

fn action_buttons(
    app: &App,
    shown: &Shown,
    mine: bool,
    editable: bool,
) -> Vec<(&'static str, String, Vec<Action>)> {
    let locale = app.locale;
    let id = shown.id.as_str();
    let mut buttons: Vec<(&'static str, String, Vec<Action>)> = Vec::new();
    if !shown.group && !mine {
        buttons.push((
            "message",
            crate::i18n::gettext(locale, "Message").into_owned(),
            vec![
                Action::StartChat {
                    id: id.to_owned(),
                    name: shown.name.clone(),
                    // The panel is not a dialog: whatever dialog is up stays.
                    dismiss_dialog: false,
                },
                Action::CloseInfo,
            ],
        ));
    }
    if editable {
        let known = app
            .contacts
            .get(id)
            .and_then(|contact| contact.full_name.as_deref())
            .is_some_and(|full| !full.is_empty());
        buttons.push((
            "person",
            if known {
                crate::i18n::gettext(locale, "Rename")
            } else {
                crate::i18n::gettext(locale, "Add to contacts")
            }
            .into_owned(),
            vec![Action::EditContact {
                id: id.to_owned(),
                name: shown.name.trim_start_matches('~').to_owned(),
            }],
        ));
    }
    if let Some(phone) = &shown.phone {
        buttons.push((
            "doc.on.doc",
            crate::i18n::gettext(locale, "Copy number").into_owned(),
            vec![Action::CopyText(format!("+{phone}"))],
        ));
        buttons.push((
            "square.and.arrow.up",
            crate::i18n::gettext(locale, "Share contact").into_owned(),
            vec![Action::ShowDialog(Dialog::ShareContact(id.to_owned()))],
        ));
    }
    if shown.has_chat {
        buttons.push(if shown.muted {
            (
                "bell",
                crate::i18n::gettext(locale, "Unmute").into_owned(),
                vec![Action::SetMuted(id.to_owned(), None)],
            )
        } else {
            (
                "bell.slash",
                crate::i18n::gettext(locale, "Mute").into_owned(),
                vec![Action::SetMuted(id.to_owned(), Some(0))],
            )
        });
        buttons.push((
            if shown.pinned { "pin.slash" } else { "pin" },
            if shown.pinned {
                crate::i18n::gettext(locale, "Unpin")
            } else {
                crate::i18n::gettext(locale, "Pin")
            }
            .into_owned(),
            vec![Action::SetPinned(id.to_owned(), !shown.pinned)],
        ));
        buttons.push((
            "archivebox",
            if shown.archived {
                crate::i18n::gettext(locale, "Unarchive")
            } else {
                crate::i18n::gettext(locale, "Archive")
            }
            .into_owned(),
            vec![
                Action::SetArchived(id.to_owned(), !shown.archived),
                Action::CloseInfo,
            ],
        ));
    }
    buttons
}

fn take_members(app: &mut App, id: &str) -> Vec<(String, String)> {
    if app.info_members.as_ref().is_none_or(|(chat, _)| chat != id) {
        let list = app
            .chat(id)
            .map(|chat| app.participant_list(chat))
            .unwrap_or_default();
        app.info_members = Some((id.to_owned(), list));
    }
    app.info_members
        .take()
        .map(|(_, members)| members)
        .unwrap_or_default()
}

struct MemberRoles {
    roles: crate::group_admin::Roles,
    ours: Vec<String>,
}

impl MemberRoles {
    fn of(app: &App, chat: &str) -> Self {
        Self {
            roles: app
                .chat(chat)
                .map(crate::group_admin::Roles::of)
                .unwrap_or_default(),
            ours: app.our_ids().into_iter().map(str::to_owned).collect(),
        }
    }
}

fn member_matches(id: &str, name: &str, needle: &str, digits: &str) -> bool {
    crate::util::search_matches(&crate::util::search_key(name), needle)
        || (!digits.is_empty()
            && crate::model::phone_of(id).is_some_and(|phone| phone.contains(digits)))
}

fn groups_in_common(app: &App, person: &str) -> Vec<(String, String)> {
    let ours = app.our_ids();
    let mut groups: Vec<(String, String)> = app
        .chats
        .iter()
        .filter(|chat| chat.is_group() && !chat.left && !chat.locked)
        // A member list without us is a group we are out of, however we got
        // out of it.
        .filter(|chat| {
            let has = |id: &str| chat.participants.iter().any(|member| member == id);
            has(person) && ours.iter().copied().any(has)
        })
        .map(|chat| (chat.id.clone(), app.chat_title(chat)))
        .collect();
    groups.sort_by_key(|(_, name)| name.to_lowercase());
    groups
}

#[derive(Default)]
pub(crate) struct MediaSearch {
    pub(crate) query: String,
    cached: Option<String>,
    offset: usize,
    page_tab: Option<MediaTab>,
    media: Vec<usize>,
    docs: Vec<usize>,
    links: Vec<usize>,
}

impl MediaSearch {
    pub(crate) fn invalidate(&mut self) {
        self.cached = None;
        self.offset = 0;
    }

    fn indices(&self, tab: MediaTab) -> &[usize] {
        match tab {
            MediaTab::Media => &self.media,
            MediaTab::Docs => &self.docs,
            MediaTab::Links => &self.links,
        }
    }

    fn update(&mut self, listing: &ChatMedia) -> bool {
        if self.cached.as_ref() == Some(&self.query) {
            return false;
        }
        self.cached = Some(self.query.clone());
        self.offset = 0;
        let key = crate::util::search_key(self.query.trim());
        for (items, indices) in [
            (&listing.media, &mut self.media),
            (&listing.docs, &mut self.docs),
        ] {
            indices.clear();
            for (i, row) in items.iter().enumerate() {
                let (kind, media, caption, file) = match &row.content {
                    Content::Image { media, caption, .. } => {
                        ("imagen foto photo image", media, caption, None)
                    }
                    Content::Video { media, caption, .. } => ("video clip", media, caption, None),
                    Content::Document {
                        media,
                        caption,
                        file_name,
                        ..
                    } => (
                        "documento document archivo file",
                        media,
                        caption,
                        Some(file_name.as_str()),
                    ),
                    _ => continue,
                };
                let name = file
                    .or_else(|| media.path.as_ref()?.file_name()?.to_str())
                    .unwrap_or_default();
                if key.is_empty()
                    || shared_match(
                        &key,
                        kind,
                        &media.mime,
                        name,
                        caption.as_deref().unwrap_or_default(),
                    )
                {
                    indices.push(i);
                }
            }
        }
        self.links.clear();
        for (i, link) in listing.links.iter().enumerate() {
            if key.is_empty()
                || shared_match(
                    &key,
                    "link enlace url",
                    "",
                    link.title.as_deref().unwrap_or_default(),
                    &link.url,
                )
            {
                self.links.push(i);
            }
        }
        true
    }
}

fn shared_match(key: &str, kind: &str, mime: &str, name: &str, text: &str) -> bool {
    use crate::util::search_key;
    let name = search_key(name);
    let text = search_key(text);
    let mime = mime.to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let is_ext = |v: &str| {
        ext == v
            || mime
                .split_once('/')
                .is_some_and(|(_, sub)| sub == v || (sub == "jpeg" && v == "jpg"))
    };
    key.split_whitespace().all(|word| {
        let typed = |v: &str| kind.split_whitespace().any(|k| k == v) || mime == v || is_ext(v);
        match word.split_once(':') {
            Some(("nombre" | "name", v)) => name.contains(v),
            Some(("tipo" | "kind" | "type", v)) => typed(v),
            Some(("ext", v)) => is_ext(v.trim_start_matches('.')),
            _ => {
                name.contains(word)
                    || text.contains(word)
                    || kind.contains(word)
                    || mime.contains(word)
                    || is_ext(word)
            }
        }
    })
}

#[test]
fn shared_search_by_name_type_and_caption() {
    let matches = |key| {
        shared_match(
            key,
            "documento document",
            "application/pdf",
            "Líneas.pdf",
            "Presupuesto",
        )
    };
    assert!(matches("tipo:pdf nombre:lineas presu"));
    assert!(!matches("tipo:video"));
    assert!(shared_match("ext:jpg", "imagen foto", "image/jpeg", "", ""));
    assert!(shared_match(
        "kind:link example",
        "link enlace",
        "",
        "",
        "https://example.org"
    ));
}

pub fn tab_label(app: &App, tab: MediaTab) -> String {
    match tab {
        MediaTab::Media => crate::i18n::pgettext(app.locale, "info tab", "Media"),
        MediaTab::Docs => crate::i18n::pgettext(app.locale, "info tab", "Docs"),
        MediaTab::Links => crate::i18n::pgettext(app.locale, "info tab", "Links"),
    }
    .into_owned()
}

/// The host an address opens, without a leading `www.`. It is parsed, not
/// sliced, so userinfo such as `bank.example@` cannot pose as the site.
pub fn domain(url: &str) -> String {
    let parsed = reqwest::Url::parse(url)
        .or_else(|_| reqwest::Url::parse(&format!("https://{url}")))
        .ok();
    match parsed.as_ref().and_then(reqwest::Url::host_str) {
        Some(host) => host.trim_start_matches("www.").to_owned(),
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {

    /// The picture opens the viewer on its own, not a chat's album (#640).
    #[test]
    fn a_profile_picture_opens_alone_in_the_viewer() {
        let path = std::path::Path::new("/fixture/1_s_whatsapp_net-full.jpg");
        assert!(crate::image_preview::can_view(path));
        let crate::model::Action::PreviewImage {
            path: shown,
            chat,
            message,
            card,
        } = super::view_photo(path)
        else {
            panic!("the viewer");
        };
        assert_eq!(shown, path);
        assert!(chat.is_empty() && message.is_empty() && card.is_none());
    }

    use super::domain;

    #[test]
    fn a_links_site_drops_the_scheme_the_www_and_the_path() {
        assert_eq!(domain("https://spotifast.rocks/"), "spotifast.rocks");
        assert_eq!(
            domain("https://www.rust-lang.org/learn?x=1"),
            "rust-lang.org"
        );
        assert_eq!(domain("engine.rocks#top"), "engine.rocks");
    }

    #[test]
    fn a_links_site_is_the_host_the_browser_opens_not_its_userinfo() {
        assert_eq!(
            domain("https://bank.example@attacker.example/path"),
            "attacker.example"
        );
        assert_eq!(
            domain("https://user:pass@www.attacker.example:8080/"),
            "attacker.example"
        );
    }

    #[test]
    fn groups_in_common_are_the_groups_we_still_share_by_name() {
        use crate::model::Chat;
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = crate::app::App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let me = "15550001111@s.whatsapp.net";
        app.me = Some(me.to_owned());
        let ada = "1@s.whatsapp.net";
        let group = |id: &str, name: &str, members: &[&str]| {
            let mut chat = Chat::new(id.into(), name.into());
            chat.group_subject_known = true;
            chat.participants = members.iter().map(|member| (*member).to_owned()).collect();
            chat
        };
        let mut left = group("3@g.us", "Left", &[ada, me]);
        left.left = true;
        let mut locked = group("4@g.us", "Locked", &[ada, me]);
        locked.locked = true;
        app.chats = vec![
            group("1@g.us", "Zeta", &[ada, "2@s.whatsapp.net", me]),
            group("2@g.us", "alpha", &[ada, me]),
            group("5@g.us", "Without Ada", &["2@s.whatsapp.net", me]),
            // A member list without us: Ada is still in it, we are not.
            group("6@g.us", "Removed", &[ada]),
            left,
            locked,
            Chat::new(ada.into(), "Ada".into()),
        ];
        let names: Vec<String> = super::groups_in_common(&app, ada)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(names, ["alpha", "Zeta"]);
        assert!(super::groups_in_common(&app, "9@s.whatsapp.net").is_empty());
    }
}
