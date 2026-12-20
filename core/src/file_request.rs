//! The host presents file pickers. Workers only receive paths chosen by the user.
use crate::i18n::Locale;
use std::path::PathBuf;
use std::sync::OnceLock;

pub enum FileRequest {
    Attachments,
    NotificationSound,
    Downloads,
    Wallpaper,
    ProfilePhoto,
    GroupPhoto,
    StatusPhoto,
    SaveAttachment(String),
    SaveAlbum,
    Sticker,
    StickerPack,
    ExportChat { include_media: bool },
}

type Host = fn(Locale, FileRequest) -> Vec<PathBuf>;
static HOST: OnceLock<Host> = OnceLock::new();

/// Register the process-wide native picker before starting any account.
pub fn install(host: Host) {
    HOST.set(host).expect("file picker already registered");
}

impl FileRequest {
    pub(crate) fn paths(self, locale: Locale) -> Vec<PathBuf> {
        HOST.get().map_or_else(Vec::new, |host| host(locale, self))
    }
    pub(crate) fn path(self, locale: Locale) -> Option<PathBuf> {
        self.paths(locale).into_iter().next()
    }
}
