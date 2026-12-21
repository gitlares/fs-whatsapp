//! Borrow the current decoder frame for either native presentation surface.
//! Both consumers finish reading the pointers before returning to Rust.
use super::history_rows;
use crate::app::App;

#[repr(C)]
#[derive(Default)]
pub(super) struct Movie {
    key: u64,
    serial: u64,
    surface: *const std::ffi::c_void,
    rgba: *const u8,
    width: u32,
    height: u32,
    progress: f32,
    speed: f32,
    playing: u8,
    muted: u8,
}

// Borrowed for this frame only. The Rust session owns the pixel buffer.
pub(super) fn frame(app: &App) -> Movie {
    use crate::video::InlinePixels;
    let Some(id) = app.video.message() else {
        return Movie::default();
    };
    let Some(status) = app.video.status(id) else {
        return Movie::default();
    };
    let mut movie = Movie {
        key: history_rows::key_of(id),
        progress: status.fraction(),
        speed: app.video.speed(),
        playing: u8::from(app.video.is_active()),
        muted: u8::from(app.video.muted()),
        ..Movie::default()
    };
    if let Some((serial, pixels)) = app.video.inline_pixels() {
        movie.serial = serial;
        match pixels {
            InlinePixels::Surface(p) => movie.surface = p,
            InlinePixels::Image { size, rgba } => {
                movie.rgba = rgba.as_ptr();
                movie.width = size[0] as u32;
                movie.height = size[1] as u32;
            }
        }
    }
    movie
}

/// A null rectangle detaches the status layer on the first frame outside Updates.
pub(crate) fn status_video(app: &App, host: super::WindowHost<'_>, rect: Option<[f32; 4]>) {
    unsafe extern "C" {
        fn fs_status_movie(view: *mut std::ffi::c_void, movie: *const Movie, rect: *const f32);
    }
    let Some(view) = host.view() else { return };
    let image = rect.map(|_| frame(app));
    // SAFETY: the AppKit host and current frame remain valid during this call.
    // Swift retains its pixel buffer or copies the software raster synchronously.
    unsafe {
        fs_status_movie(
            view,
            image.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
            rect.as_ref().map_or(std::ptr::null(), |r| r.as_ptr()),
        )
    }
}
