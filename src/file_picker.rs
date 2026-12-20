//! Native dialogs run on the worker's blocking thread, outside the protocol runtime.
use fs_whats_core::{
    file_request::FileRequest,
    i18n::{Locale, gettext},
};
use std::path::{Path, PathBuf};

pub fn present(locale: Locale, request: FileRequest) -> Vec<PathBuf> {
    let path = match request {
        FileRequest::SaveAttachment(name) => {
            let mut dialog = rfd::FileDialog::new()
                .set_title(gettext(locale, "Save attachment"))
                .set_file_name(name);
            if let Some(downloads) = directories::UserDirs::new()
                .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
            {
                dialog = dialog.set_directory(downloads);
            }
            // Cancelling the dialog saves nothing and says nothing.
            dialog.save_file()
        }
        FileRequest::SaveAlbum => {
            let mut dialog = rfd::FileDialog::new().set_title(gettext(locale, "Save album"));
            if let Some(downloads) = directories::UserDirs::new()
                .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
            {
                dialog = dialog.set_directory(downloads);
            }
            dialog.pick_folder()
        }
        FileRequest::Attachments => {
            return rfd::FileDialog::new()
                .set_title(gettext(locale, "Send to WhatsApp"))
                .pick_files()
                .unwrap_or_default();
        }
        FileRequest::NotificationSound => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a notification sound"))
            .add_filter(gettext(locale, "Audio"), &["wav", "mp3", "ogg", "oga"])
            .pick_file(),
        FileRequest::Downloads => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a folder for downloads"))
            .pick_folder(),
        FileRequest::Wallpaper => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a wallpaper image"))
            .add_filter(
                gettext(locale, "Images"),
                &["jpg", "jpeg", "png", "webp", "gif"],
            )
            .pick_file(),
        FileRequest::ProfilePhoto => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a profile picture"))
            .add_filter(
                gettext(locale, "Images"),
                &["jpg", "jpeg", "png", "webp", "gif"],
            )
            .pick_file(),
        FileRequest::GroupPhoto => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a group photo"))
            .add_filter(
                gettext(locale, "Images"),
                &["jpg", "jpeg", "png", "webp", "gif"],
            )
            .pick_file(),
        FileRequest::Sticker => rfd::FileDialog::new()
            .set_title(gettext(locale, "Make a sticker"))
            .add_filter(
                gettext(locale, "Pictures"),
                &["png", "jpg", "jpeg", "webp", "gif"],
            )
            .pick_file(),
        FileRequest::StickerPack => rfd::FileDialog::new()
            .set_title(gettext(locale, "Add a sticker pack"))
            .add_filter(gettext(locale, "Sticker packs"), &["wastickers", "zip"])
            .pick_file(),
        FileRequest::StatusPhoto => rfd::FileDialog::new()
            .set_title(gettext(locale, "Choose a picture for your status"))
            .add_filter(
                gettext(locale, "Images"),
                &["jpg", "jpeg", "png", "webp", "gif"],
            )
            .pick_file(),
        FileRequest::ExportChat { include_media } => {
            let extension = if include_media { "zip" } else { "txt" };
            rfd::FileDialog::new()
                .set_title(gettext(locale, "Export chat"))
                .set_file_name(format!("Chat export.{extension}"))
                .add_filter(
                    if include_media {
                        gettext(locale, "Chat with attachments")
                    } else {
                        gettext(locale, "Text file")
                    },
                    &[extension],
                )
                .save_file()
        }
    };
    path.into_iter().collect()
}
