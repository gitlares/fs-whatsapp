use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(value: &str) -> Option<Vec<u8>> {
    value
        .len()
        .is_multiple_of(2)
        .then(|| {
            (0..value.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&value[at..at + 2], 16).ok())
                .collect()
        })
        .flatten()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    Dark,
    Light,
    #[default]
    System,
    /// macOS's greys, light or dark as the system is, with bubbles shaped as
    /// Messages draws them.
    Messages,
}

impl ThemeChoice {
    /// The choices Settings offers, on every platform. Messages shows the
    /// desktop through its window where the platform can, and is opaque in
    /// its own colours elsewhere (see the host’s `backdrop` module).
    pub const ALL: &[ThemeChoice] = &[Self::System, Self::Light, Self::Dark, Self::Messages];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "Follow system",
            Self::Messages => "Messages",
        }
    }

    /// The choice's name in the interface's language. "Messages" is the
    /// theme's own name, and stays.
    pub fn said(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Dark => crate::i18n::gettext(locale, "Dark"),
            Self::Light => crate::i18n::gettext(locale, "Light"),
            Self::System => crate::i18n::gettext(locale, "Follow system"),
            Self::Messages => "Messages".into(),
        }
    }
}

/// The typeface the interface is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontChoice {
    /// The platform's own interface font.
    #[default]
    System,
    /// The bundled Inter, the same on every machine.
    Inter,
}

impl FontChoice {
    pub const ALL: [FontChoice; 2] = [Self::System, Self::Inter];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Inter => "Inter",
        }
    }
}

/// Background colours offered by WhatsApp's wallpaper picker, after the
/// active theme's own chat colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperColor {
    /// The active palette's `chat` colour, so a custom theme sets the wallpaper.
    #[default]
    Theme,
    Beige,
    Cruise,
    Scandal,
    MonteCarlo,
    HawkesBlue,
    Downy,
    Seagull,
    Quartz,
    VeryLightGrey,
    Orinoco,
    Tusk,
    CapeHoney,
    Caramel,
    RoseBud,
    Bittersweet,
    RadicalRed,
    MandarinOrange,
    Flamingo,
    Buccaneer,
    BreakerBay,
    Pelorous,
    ToryBlue,
    Fiord,
    Cinder,
    Tolopea,
    Solitude,
    Canary,
    WillowBrook,
    Black,
    Nordic,
    CardinGreen,
    Tangaroa,
    Tiber,
    BlackRussian,
    Nero,
    Marshland,
    Maire,
    BlackMagic,
    CocoaBrown,
    WoodBark,
    SealBrown,
    SealBrownDarker,
    SealBrownLight,
    Cyprus,
    BlueWhale,
    BlackPearl,
    DarkTolopea,
    Woodsmoke,
    MaireTwo,
}

impl WallpaperColor {
    pub const LIGHT: [Self; 29] = [
        Self::Theme,
        Self::Beige,
        Self::Cruise,
        Self::Scandal,
        Self::MonteCarlo,
        Self::HawkesBlue,
        Self::Downy,
        Self::Seagull,
        Self::Quartz,
        Self::VeryLightGrey,
        Self::Orinoco,
        Self::Tusk,
        Self::CapeHoney,
        Self::Caramel,
        Self::RoseBud,
        Self::Bittersweet,
        Self::RadicalRed,
        Self::MandarinOrange,
        Self::Flamingo,
        Self::Buccaneer,
        Self::BreakerBay,
        Self::Pelorous,
        Self::ToryBlue,
        Self::Fiord,
        Self::Cinder,
        Self::Tolopea,
        Self::Solitude,
        Self::Canary,
        Self::WillowBrook,
    ];

    pub const DARK: [Self; 22] = [
        Self::Theme,
        Self::Black,
        Self::Nordic,
        Self::CardinGreen,
        Self::Tangaroa,
        Self::Tiber,
        Self::BlackRussian,
        Self::Nero,
        Self::Marshland,
        Self::Maire,
        Self::BlackMagic,
        Self::CocoaBrown,
        Self::WoodBark,
        Self::SealBrown,
        Self::SealBrownDarker,
        Self::SealBrownLight,
        Self::Cyprus,
        Self::BlueWhale,
        Self::BlackPearl,
        Self::DarkTolopea,
        Self::Woodsmoke,
        Self::MaireTwo,
    ];

    pub fn choices(dark: bool) -> &'static [Self] {
        if dark { &Self::DARK } else { &Self::LIGHT }
    }

    /// The colour's English name. The interface translates [`Self::Theme`]'s.
    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Beige => "Beige",
            Self::Cruise => "Cruise",
            Self::Scandal => "Scandal",
            Self::MonteCarlo => "Monte Carlo",
            Self::HawkesBlue => "Hawkes Blue",
            Self::Downy => "Downy",
            Self::Seagull => "Seagull",
            Self::Quartz => "Quartz",
            Self::VeryLightGrey => "Very light grey",
            Self::Orinoco => "Orinoco",
            Self::Tusk => "Tusk",
            Self::CapeHoney => "Cape honey",
            Self::Caramel => "Caramel",
            Self::RoseBud => "Rose bud",
            Self::Bittersweet => "Bittersweet",
            Self::RadicalRed => "Radical red",
            Self::MandarinOrange => "Mandarin Orange",
            Self::Flamingo => "Flamingo",
            Self::Buccaneer => "Buccaneer",
            Self::BreakerBay => "Breaker Bay",
            Self::Pelorous => "Pelorous",
            Self::ToryBlue => "Tory Blue",
            Self::Fiord => "Fiord",
            Self::Cinder => "Cinder",
            Self::Tolopea => "Tolopea",
            Self::Solitude => "Solitude",
            Self::Canary => "Canary",
            Self::WillowBrook => "Willow Brook",
            Self::Black => "Black",
            Self::Nordic => "Nordic",
            Self::CardinGreen => "Cardin Green",
            Self::Tangaroa => "Tangaroa",
            Self::Tiber => "Tiber",
            Self::BlackRussian => "Black Russian",
            Self::Nero => "Nero",
            Self::Marshland => "Marshland",
            Self::Maire => "Maire",
            Self::BlackMagic => "Black Magic",
            Self::CocoaBrown => "Cocoa Brown",
            Self::WoodBark => "Wood Bark",
            Self::SealBrown => "Seal Brown",
            Self::SealBrownDarker => "Seal Brown Darker",
            Self::SealBrownLight => "Seal Brown Light",
            Self::Cyprus => "Cyprus",
            Self::BlueWhale => "Blue Whale",
            Self::BlackPearl => "Black Pearl",
            Self::DarkTolopea => "Tolopea",
            Self::Woodsmoke => "Woodsmoke",
            Self::MaireTwo => "Maire 2",
        }
    }

    /// A fixed colour's value; `None` for [`Self::Theme`], which follows the
    /// palette.
    pub fn rgb(self) -> Option<[u8; 3]> {
        Some(match self {
            Self::Theme => return None,
            Self::Beige => [245, 241, 235],
            Self::Cruise => [187, 228, 229],
            Self::Scandal => [174, 216, 199],
            Self::MonteCarlo => [122, 203, 165],
            Self::HawkesBlue => [203, 218, 236],
            Self::Downy => [102, 210, 213],
            Self::Seagull => [99, 189, 207],
            Self::Quartz => [214, 208, 240],
            Self::VeryLightGrey => [206, 206, 206],
            Self::Orinoco => [209, 218, 190],
            Self::Tusk => [230, 225, 177],
            Self::CapeHoney => [254, 239, 169],
            Self::Caramel => [254, 210, 151],
            Self::RoseBud => [253, 154, 155],
            Self::Bittersweet => [253, 103, 105],
            Self::RadicalRed => [251, 70, 104],
            Self::MandarinOrange => [146, 32, 64],
            Self::Flamingo => [220, 110, 79],
            Self::Buccaneer => [100, 77, 82],
            Self::BreakerBay => [81, 126, 126],
            Self::Pelorous => [49, 144, 187],
            Self::ToryBlue => [53, 85, 138],
            Self::Fiord => [85, 98, 111],
            Self::Cinder => [29, 35, 38],
            Self::Tolopea => [48, 30, 52],
            Self::Solitude => [236, 240, 241],
            Self::Canary => [255, 254, 162],
            Self::WillowBrook => [231, 232, 210],
            Self::Black => [22, 23, 23],
            Self::Nordic => [15, 36, 36],
            Self::CardinGreen => [18, 38, 31],
            Self::Tangaroa => [17, 30, 39],
            Self::Tiber => [14, 33, 37],
            Self::BlackRussian => [31, 29, 37],
            Self::Nero => [33, 33, 33],
            Self::Marshland => [31, 33, 28],
            Self::Maire => [35, 35, 27],
            Self::BlackMagic => [38, 36, 25],
            Self::CocoaBrown => [38, 31, 23],
            Self::WoodBark => [38, 23, 23],
            Self::SealBrown => [38, 15, 16],
            Self::SealBrownDarker => [25, 5, 11],
            Self::SealBrownLight => [33, 16, 12],
            Self::Cyprus => [10, 29, 37],
            Self::BlueWhale => [13, 21, 35],
            Self::BlackPearl => [13, 15, 17],
            Self::DarkTolopea => [17, 11, 18],
            Self::Woodsmoke => [30, 31, 31],
            Self::MaireTwo => [35, 35, 31],
        })
    }
}

/// How long FS Whats may go without input before the app lock locks it:
/// WhatsApp Web's three choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoLock {
    OneMinute,
    #[default]
    FifteenMinutes,
    OneHour,
}

impl AutoLock {
    pub const ALL: [AutoLock; 3] = [Self::OneMinute, Self::FifteenMinutes, Self::OneHour];

    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(match self {
            Self::OneMinute => 60,
            Self::FifteenMinutes => 15 * 60,
            Self::OneHour => 60 * 60,
        })
    }

    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::OneMinute => crate::i18n::gettext(locale, "After 1 minute"),
            Self::FifteenMinutes => crate::i18n::gettext(locale, "After 15 minutes"),
            Self::OneHour => crate::i18n::gettext(locale, "After 1 hour"),
        }
    }
}

/// Which chats show one notification, then stay quiet for ten minutes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLimit {
    #[default]
    Off,
    Direct,
    Group,
    Both,
}

impl NotificationLimit {
    pub const ALL: [NotificationLimit; 4] = [Self::Off, Self::Direct, Self::Group, Self::Both];

    /// Whether a chat of this kind is limited.
    pub fn applies(self, is_group: bool) -> bool {
        match self {
            Self::Off => false,
            Self::Direct => !is_group,
            Self::Group => is_group,
            Self::Both => true,
        }
    }

    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Off => crate::i18n::gettext(locale, "Off"),
            Self::Direct => crate::i18n::gettext(locale, "Direct messages"),
            Self::Group => crate::i18n::gettext(locale, "Groups"),
            Self::Both => crate::i18n::gettext(locale, "Direct messages and groups"),
        }
    }
}

/// The sound a new-message notification makes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationSound {
    /// Pidgin's message sound, the default for new messages.
    #[default]
    #[serde(alias = "chime")]
    Receive,
    /// Pidgin's alert sound, the default for mentions and replies to us.
    #[serde(alias = "ripple")]
    Alert,
    /// Whatever the operating system plays for notifications.
    System,
    /// No sound.
    None,
    /// An audio file FS Whats plays itself.
    Custom(std::path::PathBuf),
}

/// The devices picked in Settings, each by the system's own id for it
/// (fastframe-audio's `DeviceId`, or the camera's id), with the name the
/// machine gave it when it was picked or last seen.
///
/// `None` is the system default for sound, and the first camera the machine
/// reports for video, since a camera has no system default. A device that is
/// unplugged keeps its id here, so it is used again once it comes back; until
/// then the default stands in for it, and its saved name says which it was.
/// Matching is by id only: the name is for showing. A file from before names
/// were saved has none until the device is seen again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_name: Option<String>,
}

impl DevicePreferences {
    /// The choice for one kind of device.
    pub fn get(&self, kind: crate::calls::DeviceKind) -> Option<&str> {
        match kind {
            crate::calls::DeviceKind::Microphone => self.microphone.as_deref(),
            crate::calls::DeviceKind::Speaker => self.speaker.as_deref(),
            crate::calls::DeviceKind::Camera => self.camera.as_deref(),
        }
    }

    /// The saved name of the device picked for one kind, if one was saved.
    pub fn name(&self, kind: crate::calls::DeviceKind) -> Option<&str> {
        match kind {
            crate::calls::DeviceKind::Microphone => self.microphone_name.as_deref(),
            crate::calls::DeviceKind::Speaker => self.speaker_name.as_deref(),
            crate::calls::DeviceKind::Camera => self.camera_name.as_deref(),
        }
    }

    fn slot(
        &mut self,
        kind: crate::calls::DeviceKind,
    ) -> (&mut Option<String>, &mut Option<String>) {
        match kind {
            crate::calls::DeviceKind::Microphone => {
                (&mut self.microphone, &mut self.microphone_name)
            }
            crate::calls::DeviceKind::Speaker => (&mut self.speaker, &mut self.speaker_name),
            crate::calls::DeviceKind::Camera => (&mut self.camera, &mut self.camera_name),
        }
    }

    /// Picks a device for one kind, with the name it is listed under; an
    /// empty id is the default, which keeps no name.
    pub fn set(
        &mut self,
        kind: crate::calls::DeviceKind,
        id: Option<String>,
        name: Option<String>,
    ) {
        let id = id.filter(|id| !id.is_empty());
        let name = id.as_ref().and(name.filter(|name| !name.trim().is_empty()));
        let (slot, saved) = self.slot(kind);
        *slot = id;
        *saved = name;
    }

    /// Takes each picked device's name from the machine's list where it is
    /// listed, so a device renamed, or picked before names were saved, shows
    /// its current name once it is seen. Whether anything changed.
    pub fn refresh_names(&mut self, list: &crate::calls::DeviceList) -> bool {
        use crate::calls::DeviceKind;
        let mut changed = false;
        for kind in [
            DeviceKind::Microphone,
            DeviceKind::Speaker,
            DeviceKind::Camera,
        ] {
            let (id, saved) = self.slot(kind);
            let Some(id) = id.as_deref() else {
                continue;
            };
            let Some(label) = list.label(kind, id) else {
                continue;
            };
            if saved.as_deref() != Some(label) {
                *saved = Some(label.to_owned());
                changed = true;
            }
        }
        changed
    }

    /// Names a device a call could not find by its saved name rather than its
    /// id, when it is the one picked here: the machine no longer lists it, so
    /// the id is all the call has.
    pub fn name_lost(&self, lost: &mut [crate::calls::LostDevice]) {
        for device in lost {
            if self.get(device.kind) == Some(device.name.as_str())
                && let Some(name) = self.name(device.kind)
            {
                device.name = name.to_owned();
            }
        }
    }
}

/// Preferences that belong to one WhatsApp account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountSettings {
    pub send_read_receipts: bool,
    pub send_typing: bool,
    #[serde(alias = "auto_download_images")]
    pub auto_download: bool,
    pub last_chat: Option<String>,
    pub notifications: bool,
    /// Which chats notify once, then stay quiet for ten minutes.
    pub limit_notifications: NotificationLimit,
    pub save_contacts_to_phone: bool,
    /// This account's copy of the chosen chat wallpaper image.
    pub wallpaper_image: Option<std::path::PathBuf>,
    /// Whether this account's phone is asked for older history in the
    /// background. Off by default: it asks the phone for history nobody
    /// scrolled to, so an account that has never turned it on does not.
    pub history_prefetch: bool,
    /// The chip or label the chat list last showed, as
    /// [`crate::model::ListFilter::key`] writes it; `None` shows every chat.
    pub list_filter: Option<String>,
    /// The chip the Calls page last showed, as
    /// [`crate::model::CallFilter::key`] writes it; `None` shows every call.
    pub call_filter: Option<String>,
}

impl Default for AccountSettings {
    fn default() -> Self {
        Self {
            send_read_receipts: true,
            send_typing: true,
            auto_download: true,
            last_chat: None,
            notifications: true,
            limit_notifications: NotificationLimit::Off,
            save_contacts_to_phone: true,
            wallpaper_image: None,
            history_prefetch: false,
            list_filter: None,
            call_filter: None,
        }
    }
}

impl AccountSettings {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(contents) => serde_json::from_str(&contents).unwrap_or_else(|error| {
                log::warn!("account settings are unreadable, using the defaults: {error}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Replaces the file whole, waiting for the disk: only before the
    /// window's thread is running (the first account's migration).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        fastframe_file::write(path, contents)
    }

    /// Hands the file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        files.write(path, contents, fastframe_file::Access::Default);
        Ok(())
    }
}

/// Which accounts exist on this computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountRoster {
    pub next_id: u32,
    pub active: String,
    pub order: Vec<String>,
}

impl Default for AccountRoster {
    fn default() -> Self {
        Self {
            next_id: 2,
            active: "1".into(),
            order: vec!["1".into()],
        }
    }
}

impl AccountRoster {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let mut roster = match std::fs::read_to_string(path) {
            Ok(contents) => serde_json::from_str(&contents).map_err(std::io::Error::other)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error),
        };
        roster.sanitize();
        Ok(roster)
    }

    /// Drops ids that cannot be folder names, so a hand-edited file cannot
    /// point state or a later delete at an arbitrary path. Keeps the first
    /// spelling of a repeated id so two workers never share one archive.
    pub fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.order
            .retain(|id| crate::model::AccountId::is_safe(id) && seen.insert(id.clone()));
        if !self.order.iter().any(|id| id == &self.active) {
            self.active = self.order.first().cloned().unwrap_or_else(|| "1".into());
        }
        let highest = self
            .order
            .iter()
            .filter_map(|id| id.parse::<u32>().ok())
            .max()
            .unwrap_or(1);
        self.next_id = self.next_id.max(highest + 1).max(2);
    }

    /// Hands the file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        let contents = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        files.write(path, contents, fastframe_file::Access::Default);
        Ok(())
    }

    pub fn allocate(&mut self) -> crate::model::AccountId {
        let id = crate::model::AccountId(self.next_id.to_string());
        self.next_id += 1;
        self.order.push(id.0.clone());
        self.active = id.0.clone();
        id
    }
}

/// Verifying the locked-chat code costs about 20 ms, paid once per distinct
/// typed string. ponytail: fixed cost, revisit if it lags the search field.
const CHAT_LOCK_ROUNDS: std::num::NonZeroU32 = std::num::NonZeroU32::new(200_000).unwrap();

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    default,
    bound(deserialize = "ThemeCache: serde::de::DeserializeOwned")
)]
pub struct Settings<ThemeCache> {
    /// [`SETTINGS_VERSION`] when written; missing, and so 0, in older files.
    #[serde(default)]
    pub version: u32,
    pub theme: ThemeChoice,
    /// Whether a `"system"` theme is really Messages. The file says
    /// `"system"` for Messages, which releases before it read as Follow
    /// system instead of rejecting the whole file; this marks the rest.
    #[serde(skip_serializing)]
    pub messages_theme: bool,
    /// The interface's typeface.
    pub font: FontChoice,
    /// Interface language. `None` follows the operating system's locale.
    pub interface_language: Option<crate::i18n::Locale>,
    /// Filename of the selected local JSON palette.
    pub custom_theme: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_cache",
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_theme_cache: Option<ThemeCache>,
    /// Interface zoom factor.
    pub zoom: f32,
    pub sidebar_width: f32,
    /// Width of the search pane beside the open chat.
    pub search_pane_width: f32,
    /// Width of the info panel beside the open chat.
    pub info_pane_width: f32,
    /// Whether Enter sends. Off, Enter adds a line and Ctrl+Enter (Cmd+Enter
    /// on macOS) sends.
    pub enter_sends: bool,
    /// Send read receipts, subject to the account privacy setting.
    pub send_read_receipts: bool,
    /// Send typing state while composing.
    pub send_typing: bool,
    /// Download attachments when they enter view instead of on click.
    #[serde(alias = "auto_download_images")]
    pub auto_download: bool,
    /// Show the default doodle wallpaper behind conversations.
    pub show_wallpaper: bool,
    /// Colour selected in the wallpaper picker.
    pub wallpaper_color: WallpaperColor,
    /// Colour selected for the dark wallpaper picker.
    pub dark_wallpaper_color: WallpaperColor,
    /// FS Whats's own copy of the chosen wallpaper image, drawn in place of the
    /// colour and doodles in light and dark mode alike.
    pub wallpaper_image: Option<std::path::PathBuf>,
    /// Last open chat, restored at startup.
    pub last_chat: Option<String>,
    /// The hint bar under the composer, hidden with its × and shown again
    /// from the Keyboard shortcuts dialog.
    pub show_shortcut_hints: bool,
    /// Recently used emoji, newest first.
    pub recent_emoji: Vec<String>,
    /// Emoji reaction usage on this device, most-used first (recent breaks ties).
    pub reaction_emoji: Vec<(String, u32)>,
    /// User GIPHY API key. Empty uses the optional built-in key.
    pub giphy_key: String,
    /// Keep the app linked in the tray when the window closes. On macOS,
    /// where a closed FS Whats always stays in the Dock, whether it has a
    /// menu-bar item.
    pub keep_running_in_background: bool,
    /// Desktop notifications while away from the chat.
    pub notifications: bool,
    /// Notifications name the chat and sender and show the message. Off,
    /// every one says only "New message", as behind the app lock.
    pub notification_content: bool,
    /// Sound for new messages, in one-to-one chats and groups alike.
    pub message_sound: NotificationSound,
    /// Sound for group messages that mention us or reply to one of ours, as
    /// Pidgin alerts when someone says your name in a chat.
    pub mention_sound: NotificationSound,
    /// Play the message sound for ordinary group messages. Mentions and
    /// replies to us sound either way.
    pub group_sounds: bool,
    /// Folder for new downloads. `None` keeps them in the cache. Files
    /// already downloaded stay where they are when this changes.
    pub download_folder: Option<std::path::PathBuf>,
    /// Archived chats stay archived when a message arrives or is sent, as
    /// with the phone's "Keep chats archived". Off, a new message brings the
    /// chat back to the list.
    pub keep_chats_archived: bool,
    /// Proxy for WhatsApp, media, and updates, such as
    /// `socks5h://127.0.0.1:9050`. Empty follows `ALL_PROXY` / `HTTPS_PROXY`.
    pub proxy: String,
    /// Ask GitHub once a day whether a newer release exists.
    pub check_for_updates: bool,
    /// Download verified updates in the background; restarting remains explicit.
    pub download_updates_automatically: bool,
    /// Voice and audio playback speed multiplier.
    pub voice_speed: f32,
    /// The last choice of the new-contact dialog's "Save to phone" box, which
    /// starts the next one and applies when a contact is renamed.
    pub save_contacts_to_phone: bool,
    /// Legacy plaintext code, accepted once and rewritten as a verifier.
    #[serde(skip_serializing)]
    pub chat_lock_code: Option<String>,
    /// Salted PBKDF2 verifier for the local locked-chats code, `salt$hash`.
    pub chat_lock_code_hash: Option<String>,
    /// The one-time locked-chat code hint has been opened.
    pub chat_lock_hint_dismissed: bool,
    /// Salted, slow verifier of the app lock password
    /// (`app_lock::verifier`); `None` leaves the app lock off.
    pub app_lock_hash: Option<String>,
    /// How long FS Whats may go unused before the app lock locks it.
    pub app_lock_after: AutoLock,
    /// Last window width in logical pixels (points at zoom 1), remembered
    /// across restarts; see the host window geometry. `None`
    /// uses the default size.
    pub window_width: Option<f32>,
    /// Last window height in logical pixels. See [`Self::window_width`].
    pub window_height: Option<f32>,
    /// Last window position in logical pixels, as
    /// `ViewportBuilder::with_position` takes it. `None` lets the window
    /// manager place the window, which is also the case on Wayland where the
    /// position is not known.
    pub window_x: Option<f32>,
    /// Last window vertical position. See [`Self::window_x`].
    pub window_y: Option<f32>,
    /// Whether the window was maximized when it last closed.
    pub window_maximized: bool,
    /// The microphone, speaker and camera picked in Settings, for recording,
    /// playback and calls alike.
    pub devices: DevicePreferences,
}

/// Older or malformed palette data must not invalidate the account preferences.
fn optional_cache<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    input: D,
) -> Result<Option<T>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(input)?;
    Ok(raw.and_then(|value| serde_json::from_value(value).ok()))
}

impl<ThemeCache> Default for Settings<ThemeCache> {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: ThemeChoice::System,
            messages_theme: false,
            font: FontChoice::System,
            interface_language: None,
            custom_theme: None,
            custom_theme_cache: None,
            zoom: 1.0,
            sidebar_width: 300.0,
            search_pane_width: 380.0,
            info_pane_width: 380.0,
            enter_sends: true,
            send_read_receipts: true,
            send_typing: true,
            auto_download: true,
            show_wallpaper: true,
            wallpaper_color: WallpaperColor::Theme,
            dark_wallpaper_color: WallpaperColor::Theme,
            wallpaper_image: None,
            last_chat: None,
            show_shortcut_hints: true,
            recent_emoji: Vec::new(),
            reaction_emoji: Vec::new(),
            giphy_key: String::new(),
            keep_running_in_background: true,
            notifications: true,
            notification_content: true,
            message_sound: NotificationSound::Receive,
            mention_sound: NotificationSound::Alert,
            group_sounds: true,
            download_folder: None,
            keep_chats_archived: true,
            proxy: String::new(),
            check_for_updates: true,
            download_updates_automatically: false,
            save_contacts_to_phone: true,
            voice_speed: 1.0,
            chat_lock_code: None,
            chat_lock_code_hash: None,
            chat_lock_hint_dismissed: false,
            app_lock_hash: None,
            app_lock_after: AutoLock::default(),
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_maximized: false,
            devices: DevicePreferences::default(),
        }
    }
}

/// The settings file's format. Files without a version predate it and are
/// migrated once by [`Settings::load`]:
///
/// 1. The wallpaper colours that were the defaults (Beige, and Black in dark
///    mode) become [`WallpaperColor::Theme`], the new default.
pub const SETTINGS_VERSION: u32 = 1;

/// Optional build-time GIPHY key from `FS_WHATS_GIPHY_KEY`.
/// The previous name remains accepted for existing build setups.
pub const BUILT_IN_GIPHY_KEY: Option<&str> = match option_env!("FS_WHATS_GIPHY_KEY") {
    Some(key) if !key.is_empty() => Some(key),
    _ => option_env!("FASTSAPP_GIPHY_KEY"),
};

impl<ThemeCache: Serialize + serde::de::DeserializeOwned> Settings<ThemeCache> {
    pub fn wallpaper_color_for(&self, dark: bool) -> WallpaperColor {
        if dark {
            self.dark_wallpaper_color
        } else {
            self.wallpaper_color
        }
    }

    /// Returns the user key, built-in key, or `None`.
    pub fn effective_giphy_key(&self) -> Option<String> {
        let own = self.giphy_key.trim();
        if !own.is_empty() {
            return Some(own.to_owned());
        }
        BUILT_IN_GIPHY_KEY
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
    }

    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(contents) => match serde_json::from_str::<Self>(&contents) {
                Ok(mut settings) => {
                    settings.migrate();
                    if let Some(code) = settings.chat_lock_code.take() {
                        settings.set_chat_lock_code(Some(&code));
                        if let Err(error) = settings.save(path) {
                            log::warn!("could not replace the legacy locked-chat code: {error}");
                        }
                    }
                    settings
                }
                Err(_error) => {
                    log::warn!("settings file is unreadable, using defaults");
                    Self::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self {
                theme: ThemeChoice::Messages,
                ..Self::default()
            },
            Err(error) => {
                log::warn!("could not read settings: {error}");
                Self::default()
            }
        }
    }

    /// Replaces the settings file whole, never leaving it half written.
    /// Waits for the disk, so never on the thread that draws the window:
    /// there, [`Self::save_to`].
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        fastframe_file::write(path, self.contents()?)
    }

    /// Hands the settings file to `files`, which replaces it off this thread.
    pub fn save_to(&self, files: &fastframe_file::Writer, path: &Path) -> std::io::Result<()> {
        files.write(path, self.contents()?, fastframe_file::Access::Default);
        Ok(())
    }

    fn contents(&self) -> std::io::Result<String> {
        serde_json::to_string_pretty(&self.to_file()?).map_err(std::io::Error::other)
    }

    /// The settings as the file stores them: Messages is written as Follow
    /// system plus a mark, so older releases still read the file.
    fn to_file(&self) -> std::io::Result<serde_json::Value> {
        let mut value = serde_json::to_value(self).map_err(std::io::Error::other)?;
        if self.theme == ThemeChoice::Messages
            && let Some(fields) = value.as_object_mut()
        {
            fields.insert("theme".into(), serde_json::to_value(ThemeChoice::System)?);
            fields.insert("messages_theme".into(), true.into());
        }
        Ok(value)
    }

    /// Brings a file written before [`SETTINGS_VERSION`] up to date. Each
    /// step runs once: the next save records the version, so a colour chosen
    /// again afterwards is kept.
    fn migrate(&mut self) {
        if std::mem::take(&mut self.messages_theme) && self.theme == ThemeChoice::System {
            self.theme = ThemeChoice::Messages;
        }
        if self.version < 1 {
            // Old files store every field, so a default colour cannot be told
            // from a chosen one; the old defaults move to the new one.
            if self.wallpaper_color == WallpaperColor::Beige {
                self.wallpaper_color = WallpaperColor::Theme;
            }
            if self.dark_wallpaper_color == WallpaperColor::Black {
                self.dark_wallpaper_color = WallpaperColor::Theme;
            }
        }
        self.version = self.version.max(SETTINGS_VERSION);
    }

    pub fn set_chat_lock_code(&mut self, code: Option<&str>) {
        self.chat_lock_code = None;
        self.chat_lock_code_hash = code
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .map(Self::chat_lock_verifier);
    }

    /// Checking is deliberately slow, so callers memoize the answer.
    pub fn verifies_chat_lock_code(&self, code: &str) -> bool {
        let Some((salt, expected)) = self
            .chat_lock_code_hash
            .as_deref()
            .and_then(|stored| stored.split_once('$'))
        else {
            return false;
        };
        let (Some(salt), Some(expected)) = (unhex(salt), unhex(expected)) else {
            return false;
        };
        ring::pbkdf2::verify(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            CHAT_LOCK_ROUNDS,
            &salt,
            code.trim().as_bytes(),
            &expected,
        )
        .is_ok()
    }

    /// `salt$hash`, both hex. Codes are short enough to be guessed offline,
    /// so the stored form is salted and slow rather than a bare digest.
    fn chat_lock_verifier(code: &str) -> String {
        let salt: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
            .expect("the system random generator is unavailable")
            .expose();
        let mut hash = [0u8; 32];
        ring::pbkdf2::derive(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            CHAT_LOCK_ROUNDS,
            &salt,
            code.as_bytes(),
            &mut hash,
        );
        format!("{}${}", hex(&salt), hex(&hash))
    }
}

pub fn account_from_legacy<ThemeCache>(settings: &Settings<ThemeCache>) -> AccountSettings {
    AccountSettings {
        send_read_receipts: settings.send_read_receipts,
        send_typing: settings.send_typing,
        auto_download: settings.auto_download,
        last_chat: settings.last_chat.clone(),
        notifications: settings.notifications,
        limit_notifications: NotificationLimit::Off,
        save_contacts_to_phone: settings.save_contacts_to_phone,
        wallpaper_image: settings.wallpaper_image.clone(),
        history_prefetch: false,
        list_filter: None,
        call_filter: None,
    }
}
