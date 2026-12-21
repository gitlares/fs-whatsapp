//! AppKit returns one bounded edited copy. No original is staged on cancel.
use crate::app::{App, AttachmentId, Pending};
use crate::backend::Waker;
use crate::model::{AccountId, ChatId};
use std::ffi::{CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::mpsc;

type Reply = (mpsc::Sender<Option<Pending>>, Waker);

unsafe extern "C" {
    fn fs_start_markup(
        path: *const c_char,
        pixels: *const u8,
        width: usize,
        height: usize,
        token: *mut c_void,
        finish: extern "C" fn(*mut c_void, *const u8, usize, usize),
    ) -> bool;
    fn fs_cancel_markup();
}

extern "C" fn finished(token: *mut c_void, pixels: *const u8, width: usize, height: usize) {
    // SAFETY: the sheet returns the one Box passed to it, exactly once.
    let (sender, waker) = unsafe { *Box::from_raw(token.cast::<Reply>()) };
    let picture =
        if pixels.is_null() || !(1..=1600).contains(&width) || !(1..=1600).contains(&height) {
            None
        } else {
            // SAFETY: flatten creates a tightly packed RGBA bitmap valid for this callback.
            let mut rgba =
                unsafe { std::slice::from_raw_parts(pixels, width * height * 4) }.to_vec();
            for pixel in rgba.as_chunks_mut::<4>().0 {
                let a = u16::from(pixel[3]);
                if a > 0 && a < 255 {
                    for c in &mut pixel[..3] {
                        *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            Some(Pending::Picture {
                width,
                height,
                rgba: rgba.into(),
                texture: None,
            })
        };
    let _ = sender.send(picture);
    waker.wake();
}

pub(crate) struct Session {
    owner: (AccountId, ChatId),
    pub target: Option<AttachmentId>,
    source: Option<PathBuf>,
    result: mpsc::Receiver<Option<Pending>>,
}

impl Session {
    pub fn start(app: &App, waker: &Waker, target: Option<AttachmentId>) -> Option<Self> {
        let owner = app.camera_target()?;
        let mut raw = None;
        let path = if let Some(id) = target {
            let staged = &app.pending[app.staged_at(id)?];
            match &staged.item {
                Pending::Document(_) => return None,
                Pending::File(path) => Some(path.as_path()),
                Pending::Picture {
                    width,
                    height,
                    rgba,
                    ..
                } => {
                    if (*width > 1600 || *height > 1600)
                        && let Some(preview) = &staged.preview
                    {
                        raw = Some((
                            preview.resolution(),
                            std::borrow::Cow::Owned(
                                preview
                                    .pixels()
                                    .iter()
                                    .flat_map(|p| p.to_srgba_unmultiplied())
                                    .collect::<Vec<_>>(),
                            ),
                        ));
                    } else {
                        raw = Some((
                            [*width, *height],
                            std::borrow::Cow::Borrowed(rgba.as_slice()),
                        ));
                    }
                    None
                }
            }
        } else {
            let viewer = app.image_preview.as_ref()?;
            if viewer.chat() != owner.1
                || viewer.shows_video(&app.viewer_media)
                || app.pending_view_once
            {
                return None;
            }
            Some(viewer.path()?)
        };
        let file = path
            .map(|p| CString::new(p.as_os_str().as_bytes()))
            .transpose()
            .ok()?;
        let (ptr, w, h) = if let Some(([w, h], bytes)) = &raw {
            if !(1..=1600).contains(w) || !(1..=1600).contains(h) || bytes.len() != w * h * 4 {
                return None;
            }
            (bytes.as_ptr(), *w, *h)
        } else {
            (std::ptr::null(), 0, 0)
        };
        let (tx, result) = mpsc::channel();
        let token = Box::into_raw(Box::new((tx, waker.clone())));
        // SAFETY: native code copies the URL or bounded pixels before returning.
        // It owns the reply only if it presented a sheet.
        if !unsafe {
            fs_start_markup(
                file.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                ptr,
                w,
                h,
                token.cast(),
                finished,
            )
        } {
            // SAFETY: no callback on failure.
            unsafe {
                drop(Box::from_raw(token));
            }
            return None;
        }
        Some(Self {
            owner,
            target,
            source: path.map(ToOwned::to_owned),
            result,
        })
    }

    pub fn current(&self, app: &App) -> bool {
        !app.window_hidden
            && !app.app_lock.is_locked()
            && app.chat_view()
            && app.account().id == self.owner.0
            && app.open_chat.as_ref() == Some(&self.owner.1)
            && match self.target {
                Some(id) => app.staged_at(id).is_some(),
                None => app.image_preview.as_ref().is_some_and(|v| {
                    v.chat() == self.owner.1
                        && v.path() == self.source.as_deref()
                        && !app.pending_view_once
                }),
            }
    }

    pub fn poll(&self) -> Option<Option<Pending>> {
        self.result.try_recv().ok()
    }

    pub fn cancel(&self) {
        // SAFETY: only the current sheet is dismissed on the main thread.
        unsafe {
            fs_cancel_markup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_returns_one_straight_alpha_copy_or_nothing_on_cancel() {
        let waker = Waker::default();
        let (sender, receiver) = mpsc::channel::<Option<Pending>>();
        let token = Box::into_raw(Box::new((sender, waker.clone())));
        let source = [100_u8, 50, 0, 128];
        finished(token.cast(), source.as_ptr(), 1, 1);
        let Some(Pending::Picture { rgba, .. }) = receiver.recv().unwrap() else {
            panic!()
        };
        assert_eq!(rgba.as_slice(), &[199, 100, 0, 128]);
        assert_eq!(source, [100, 50, 0, 128]);
        let (sender, receiver) = mpsc::channel::<Option<Pending>>();
        let token = Box::into_raw(Box::new((sender, waker)));
        finished(token.cast(), std::ptr::null(), 0, 0);
        assert!(receiver.recv().unwrap().is_none());
    }

    #[test]
    fn markup_never_follows_a_draft_to_another_chat_or_attachment() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.page = crate::model::Page::Chats;
        app.open_chat = Some("chat-a".into());
        let target = app.stage(Pending::File("photo.png".into()));
        let session = Session {
            owner: app.camera_target().unwrap(),
            target: Some(target),
            source: None,
            result: mpsc::channel().1,
        };
        assert!(session.current(&app));
        app.open_chat = Some("chat-b".into());
        assert!(!session.current(&app));
        app.open_chat = Some("chat-a".into());
        app.pending.clear();
        app.stage(Pending::File("photo.png".into()));
        assert!(!session.current(&app));
    }
}
