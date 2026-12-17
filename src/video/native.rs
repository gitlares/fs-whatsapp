//! AVFoundation supplies BGRA frames on the decoder thread. Accelerate writes
//! directly into the RGBA image consumed by the existing Metal renderer.
use super::{ColorImage, Duration, FRAME, Output, Path, fitted};
use std::{ffi::c_void, os::unix::ffi::OsStrExt, ptr::NonNull};

unsafe extern "C" {
    fn fs_video_open(path: *const u8, length: usize, track: i32, start: i64) -> *mut c_void;
    fn fs_video_next(
        reader: *mut c_void,
        pixels: *mut u8,
        w: usize,
        h: usize,
        time: *mut i64,
    ) -> i32;
    fn fs_video_close(reader: *mut c_void);
}

struct Reader(NonNull<c_void>);

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: open transfers one retain to this owner, on this thread.
        unsafe { fs_video_close(self.0.as_ptr()) }
    }
}

/// None requests software decoding. Resume after the last delivered timestamp
/// if a damaged stream failed partway through.
pub(super) fn play(path: &Path, track: &mp4::Mp4Track, output: &mut Output<'_>) -> Option<()> {
    let (w, h) = fitted(track.width().into(), track.height().into(), output.side);
    if output.turns != 0 || w == 0 || h == 0 {
        return None;
    }
    let start = output
        .from
        .saturating_sub(FRAME)
        .as_nanos()
        .try_into()
        .ok()?;
    let id = track.track_id().try_into().ok()?;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: Foundation copies the path before returning.
    let reader = Reader(NonNull::new(unsafe {
        fs_video_open(bytes.as_ptr(), bytes.len(), id, start)
    })?);
    let size = [w as usize, h as usize];
    loop {
        let mut pixels = vec![egui::Color32::BLACK; size[0] * size[1]];
        let mut time = 0;
        // SAFETY: Color32 is four packed RGBA bytes. The writer uses exactly
        // width * height pixels and does not retain either output pointer.
        let status = unsafe {
            fs_video_next(
                reader.0.as_ptr(),
                pixels.as_mut_ptr().cast(),
                size[0],
                size[1],
                &mut time,
            )
        };
        match status {
            0 if output.last.is_some() => return Some(()),
            1 => {
                let at = Duration::from_nanos(time.try_into().ok()?);
                if !output.deliver(at, || Some(ColorImage::new(size, pixels))) {
                    return Some(());
                }
            }
            _ => return None,
        }
    }
}
