//! Keep display-sized AVFoundation buffers available for AppKit.
//! Downscaled clips and headless windows use the Accelerate conversion path.
use super::{Duration, FRAME, Output, Path, Picture, RgbaImage, fitted};
use std::{ffi::c_void, os::unix::ffi::OsStrExt, ptr::NonNull};

unsafe extern "C" {
    fn fs_video_open(path: *const u8, length: usize, track: i32, start: i64) -> *mut c_void;
    fn fs_video_next(reader: *mut c_void, pixels: *mut *mut c_void, time: *mut i64) -> i32;
    fn fs_video_close(reader: *mut c_void);
    fn fs_video_convert(pixels: *mut c_void, rgba: *mut u8, w: usize, h: usize) -> bool;
    fn CVPixelBufferGetWidth(pixels: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(pixels: *mut c_void) -> usize;
    fn CVPixelBufferRelease(pixels: *mut c_void);
}

struct Reader(NonNull<c_void>);
impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: open transfers one retain to this owner on this thread.
        unsafe { fs_video_close(self.0.as_ptr()) }
    }
}

pub(super) struct Surface(NonNull<c_void>);
// SAFETY: the reader transfers an immutable decoded CVPixelBuffer. Its retain
// prevents pool reuse and CoreVideo allows reads and release on any thread.
unsafe impl Send for Surface {}
// SAFETY: consumers only read. CPU access uses a read-only CoreVideo lock.
unsafe impl Sync for Surface {}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: exactly one retain from fs_video_next.
        unsafe { CVPixelBufferRelease(self.0.as_ptr()) }
    }
}

impl Surface {
    pub(super) fn borrowed_pixel_buffer(&self) -> *const c_void {
        self.0.as_ptr()
    }

    pub(super) fn size(&self) -> [usize; 2] {
        let p = self.0.as_ptr();
        // SAFETY: the buffer stays retained by self.
        unsafe { [CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p)] }
    }

    pub(super) fn image(&self, [w, h]: [usize; 2]) -> Option<RgbaImage> {
        let mut image = RgbaImage::filled([w, h], [0, 0, 0, 255]);
        // SAFETY: [u8; 4] is packed RGBA, the destination has w*h pixels
        // and the converter does not retain it.
        unsafe {
            fs_video_convert(
                self.0.as_ptr(),
                image.pixels_mut().as_mut_ptr().cast(),
                w,
                h,
            )
        }
        .then_some(image)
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
        let mut pixels = std::ptr::null_mut();
        let mut time = 0;
        // SAFETY: both out-pointers are valid, and the reader is thread local.
        let status = unsafe { fs_video_next(reader.0.as_ptr(), &mut pixels, &mut time) };
        match status {
            0 if output.last.is_some() => return Some(()),
            1 => {
                let surface = Surface(NonNull::new(pixels)?);
                let frame = if surface.size() == size {
                    Picture::Native(surface)
                } else {
                    Picture::Cpu(surface.image(size)?)
                };
                let at = Duration::from_nanos(time.try_into().ok()?);
                if !output.deliver(at, || Some(frame)) {
                    return Some(());
                }
            }
            _ => return None,
        }
    }
}
