//! A size-bounded replacement for egui_extras' still-image loader.
//!
//! egui_extras' `ImageCrateLoader` decodes a raster image with no size limit:
//! it hands the bytes straight to `image::DynamicImage::from_decoder`, which
//! does not enforce even the `image` crate's own default 512 MiB allocation
//! ceiling (that ceiling is only applied by `ImageReader::decode`, a path the
//! loader never takes). A received message carries an inline `jpeg_thumbnail`
//! whose bytes the sender fully controls, and the tile draws it through this
//! loader the moment the chat opens. A few dozen bytes declaring, say, a
//! 50000x50000 image make the loader reserve gigabytes and abort the process,
//! with no action from the reader beyond opening the chat: a zero-click denial
//! of service. The downloaded full image, shown as a tile through the same
//! loader, has the same exposure.
//!
//! This loader mirrors `ImageCrateLoader` (same background decode and cache)
//! but decodes through `image::Limits`, rejecting a source that would allocate
//! past a ceiling before any pixel buffer is reserved, exactly as
//! [`crate::animation`] already does for downloaded posters. It is installed on
//! top of egui_extras' loaders. egui tries image loaders in reverse insertion
//! order, so the last one added wins: this one takes over the still-raster path
//! (JPEG, PNG, ...).
//!
//! Routing is decided by the bytes' own format, never by the URI extension or
//! the MIME, so a bomb cannot be smuggled past the limit by mislabelling it:
//! only genuine GIF and WebP content, and content the `image` crate does not
//! recognise at all (SVG), is deferred to egui_extras' own GifLoader,
//! WebPLoader and SvgLoader, which keep rendering those unchanged.
//! Those three stay as exposed to a pixel bomb of their own kind as before;
//! FS Whats draws animated GIF/WebP through [`crate::animation`] (already
//! bounded), so in practice only still JPEG/PNG reach this path.
//!
//! Decoding within a bound is not the whole of it. The GPU takes no texture
//! with a side past the limit the backend reports, and egui_glow asserts on a
//! larger one, which ends the process: a 6400x2160 screenshot picked to send
//! took FS Whats down on a GPU that takes 4096 (#1087). So nothing decoded here
//! is uploaded past that side. `BoundedImageLoader` scales its own decodes down
//! to it on the decode thread; `FittedImageLoader` sits above every loader and
//! does the same for what the others decode, GIF and WebP among them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Poll;

use egui::ColorImage;
use egui::load::{Bytes, BytesPoll, ImageLoadResult, ImageLoader, ImagePoll, LoadError, SizeHint};
use image::ImageFormat;
mod decode;
use crate::image_cache::{BUDGET, Registry};
use decode::{Bound, PHOTO, Resize, THUMBNAIL};

fn registry(ctx: &egui::Context) -> Registry {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Registry>(egui::Id::unique("image-cache"))
            .clone()
    })
}

/// Submit encoded bytes only on a new registration. Never call a renderer
/// while holding the residency lock.
pub fn include(ctx: &egui::Context, uri: &str, bytes: &[u8]) {
    if registry(ctx).include(uri, ctx.cumulative_frame_nr()) {
        ctx.include_bytes(uri.to_owned(), bytes.to_vec());
    }
}

pub fn touch(ctx: &egui::Context, uri: &str) {
    registry(ctx).touch(uri, ctx.cumulative_frame_nr());
}

/// Replacing a file invalidates both its scaled and its fitted variants.
pub fn forget(ctx: &egui::Context, uri: &str) {
    let variants = registry(ctx).forget(uri, |key| file_of(key) == uri);
    ctx.forget_image(uri);
    for key in variants {
        ctx.forget_image(&key);
    }
}

pub fn sweep(ctx: &egui::Context) {
    trim(ctx, BUDGET);
}

pub(crate) fn trim(ctx: &egui::Context, budget: usize) {
    for uri in registry(ctx).trim(ctx.cumulative_frame_nr(), budget) {
        ctx.forget_image(&uri);
    }
}

/// Local diagnostics only. Never schedule a repaint or print a URI. The
/// counters overlap on unified memory and must not be added together.
pub(crate) fn report_memory(ctx: &egui::Context, app: &crate::app::App) {
    use std::time::{Duration, Instant};
    static ENABLED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("FS_WHATS_MEMORY").is_some_and(|v| v == "1"));
    if !*ENABLED {
        return;
    }
    thread_local! {
        static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }
    let now = Instant::now();
    if LAST
        .get()
        .is_some_and(|last| now.duration_since(last) < Duration::from_secs(5))
    {
        return;
    }
    LAST.set(Some(now));
    let (visible, idle) = registry(ctx).usage(ctx.cumulative_frame_nr());
    let (count, bytes, atlas) = {
        let manager = ctx.tex_manager();
        let textures = manager.read();
        (
            textures.num_allocated(),
            textures
                .allocated()
                .map(|(_, meta)| meta.bytes_used())
                .sum::<usize>(),
            textures
                .meta(egui::TextureId::default())
                .map_or(0, |meta| meta.bytes_used()),
        )
    };
    unsafe extern "C" {
        fn fs_physical_footprint() -> u64;
    }
    // SAFETY: reads only the current task's counters, taking no pointers.
    let footprint = unsafe { fs_physical_footprint() };
    let metal = crate::video::metal_bytes(ctx).unwrap_or_default();
    let mut rows = 0;
    let mut row_bytes = 0;
    for chat in app.accounts.iter().flat_map(|a| a.conversations.values()) {
        rows += chat.messages.len();
        row_bytes += chat.messages.capacity() * size_of::<crate::model::Message>();
    }
    let markup = crate::markup::cached_bytes(ctx);
    eprintln!(
        "FS_WHATS_MEMORY footprint_bytes={footprint} metal_bytes={metal} textures={count} texture_bytes={bytes} visible_est_bytes={visible} idle_est_bytes={idle} display_frames={} atlas_bytes={atlas} message_rows={rows} row_capacity_bytes={row_bytes} markup_est_bytes={markup}",
        app.video.queued_frames()
    );
}

/// Only a texture upload needs renderer pixels. Both layouts are aligned,
/// premultiplied RGBA8, so consuming the raster reuses its allocation.
pub(crate) fn texture_image(image: crate::model::RgbaImage) -> ColorImage {
    ColorImage::new(image.size, bytemuck::allocation::cast_vec(image.words))
}

impl From<decode::Raster> for ColorImage {
    fn from(decoded: decode::Raster) -> Self {
        texture_image(decoded.image).with_source_size(egui::Vec2::from(decoded.source))
    }
}

fn decode_into(
    bytes: &[u8],
    bound: Bound,
    resize: Option<Resize>,
    side: u32,
    scratch: &mut Vec<u8>,
) -> Result<ColorImage, String> {
    decode::decode_into(bytes, bound, resize, side, scratch).map(ColorImage::from)
}

fn fit(image: &ColorImage, side: u32) -> ColorImage {
    texture_image(decode::fit(image.resolution(), image.as_raw(), side))
        .with_source_size(image.source_size())
}

fn bound_for(uri: &str) -> Bound {
    if uri.starts_with("bytes://") {
        THUMBNAIL
    } else {
        PHOTO
    }
}

/// The largest side of a texture the GPU takes, as the backend reports it
/// with each frame. This is what egui_glow asserts on.
fn texture_side(ctx: &egui::Context) -> u32 {
    let side = ctx.input(|input| input.max_texture_side);
    u32::try_from(side).unwrap_or(u32::MAX)
}

type Answer = Poll<Result<Arc<ColorImage>, String>>;

/// One request's place in the cache: what it answers, and which request it
/// is, so that a worker whose request was forgotten and asked for again in
/// the meantime stores nothing over the newer one. A file's URI stays the
/// same when the file is replaced, so that would show the old picture.
#[derive(Clone)]
struct Slot {
    request: u64,
    answer: Answer,
    // Forgetting a queued photo immediately releases its compressed bytes.
    input: Option<Bytes>,
}

type Cache = Arc<Mutex<HashMap<String, Slot>>>;

/// Image work started on threads, kept by URI until it is forgotten.
#[derive(Default)]
struct Work {
    cache: Cache,
    /// Numbers the requests, so that a worker can tell its own place.
    next_request: AtomicU64,
}

impl Work {
    /// Starts `work` on a thread of its own; the URI answers `Pending` until
    /// it is done. The thread's handle is handed back.
    fn start(
        &self,
        ctx: &egui::Context,
        uri: &str,
        name: String,
        work: impl FnOnce() -> Result<ColorImage, String> + Send + 'static,
    ) -> std::thread::JoinHandle<()> {
        let request = self.begin(ctx, uri, None);
        std::thread::Builder::new()
            .name(name)
            .spawn(move || request.finish(work()))
            .expect("failed to spawn image thread")
    }

    /// Takes a place for a new request for the URI, which answers `Pending`
    /// until the request is finished.
    fn begin(&self, ctx: &egui::Context, uri: &str, input: Option<Bytes>) -> Request {
        let request = self.next_request.fetch_add(1, Ordering::Relaxed);
        self.locked().insert(
            uri.to_owned(),
            Slot {
                request,
                answer: Poll::Pending,
                input,
            },
        );
        Request {
            residency: registry(ctx),
            ctx: ctx.clone(),
            cache: Arc::clone(&self.cache),
            uri: uri.to_owned(),
            request,
        }
    }

    /// What the URI answers now, if its work has been started.
    fn answer(&self, uri: &str) -> Option<ImageLoadResult> {
        self.locked()
            .get(uri)
            .cloned()
            .map(|slot| match slot.answer {
                Poll::Ready(Ok(image)) => Ok(ImagePoll::Ready { image }),
                Poll::Ready(Err(err)) => Err(LoadError::Loading(err)),
                Poll::Pending => Ok(ImagePoll::Pending { size: None }),
            })
    }

    fn locked(&self) -> MutexGuard<'_, HashMap<String, Slot>> {
        self.cache
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn byte_size(&self) -> usize {
        self.locked()
            .values()
            .map(|slot| match &slot.answer {
                Poll::Ready(Ok(image)) => std::mem::size_of_val(image.pixels()),
                Poll::Ready(Err(err)) => err.len(),
                Poll::Pending => slot.input.as_ref().map_or(0, |bytes| bytes.len()),
            })
            .sum()
    }

    fn has_pending(&self) -> bool {
        self.locked().values().any(|slot| slot.answer.is_pending())
    }
}

/// A request [`Work::begin`] took a place for, to be finished on whichever
/// thread does the work.
struct Request {
    residency: Registry,
    ctx: egui::Context,
    cache: Cache,
    uri: String,
    request: u64,
}

impl Request {
    fn take_input(&self) -> Option<Bytes> {
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        let slot = cache.get_mut(&self.uri)?;
        if slot.request != self.request {
            return None;
        }
        slot.input.take()
    }

    fn finish(self, result: Result<ColorImage, String>) {
        let cost = result
            .as_ref()
            .ok()
            .map(|image| std::mem::size_of_val(image.pixels()));
        {
            let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
            let Some(slot) = cache.get_mut(&self.uri) else {
                return;
            };
            if slot.request != self.request {
                return;
            }
            // Charge only this request. Keeping the slot lock until the cost
            // lands prevents an old worker from weighting a replacement. The
            // registry does not call into the renderer or acquire loader locks.
            if let Some(bytes) = cost {
                self.residency.sized(&self.uri, bytes);
            }
            slot.answer = Poll::Ready(result.map(Arc::new));
        }
        self.ctx.request_repaint();
    }
}

/// The scheme of a picture decoded at the size it is shown at
/// ([`scaled_uri`]): `fs-whats-scaled://<width>x<height>/<file URI>`.
const SCALED: &str = "fs-whats-scaled://";
const FITTED: &str = "fs-whats-fitted://";

/// Scaled boxes round up to this many pixels a side, so a window resized by a
/// few points reuses the texture it has.
const SCALE_STEP: u32 = 64;

/// The URI of the picture at `path`, decoded no larger than it takes to cover
/// `size` points at `pixels_per_point` on both sides (as a crop that fills
/// the box needs) instead of at full resolution: a phone photo is 48 MB of
/// pixels decoded whole, and a bubble shows a few hundred thousand of them.
/// The texture still reports the picture's own size, so layout is unchanged.
///
/// GIF, WebP and SVG files keep their plain URI: egui animates the first two
/// by their extension, and only egui_extras' loader draws the third.
pub fn scaled_uri(path: &std::path::Path, size: egui::Vec2, pixels_per_point: f32) -> String {
    resized_uri(path, size, pixels_per_point, SCALED)
}

/// Contain the entire photo in the viewer, without decoding the cropped-out
/// area a cover thumbnail would need. Zoom uses the original file URI.
pub fn fitted_uri(path: &std::path::Path, size: egui::Vec2, pixels_per_point: f32) -> String {
    resized_uri(path, size, pixels_per_point, FITTED)
}

fn resized_uri(
    path: &std::path::Path,
    size: egui::Vec2,
    pixels_per_point: f32,
    scheme: &str,
) -> String {
    let file = crate::util::image_uri(path);
    let keep = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["gif", "webp", "svg"]
                .iter()
                .any(|kept| extension.eq_ignore_ascii_case(kept))
        });
    if keep {
        return file;
    }
    let side = |points: f32| {
        let pixels = (points * pixels_per_point).ceil().clamp(1.0, 65_536.0) as u32;
        pixels.div_ceil(SCALE_STEP) * SCALE_STEP
    };
    format!("{scheme}{}x{}/{file}", side(size.x), side(size.y))
}

/// The file URI an image URI reads: itself, or the file of a [`scaled_uri`].
pub fn file_of(uri: &str) -> &str {
    parse_scaled(uri).map_or(uri, |(_, file)| file)
}

/// The box and the file URI of a [`scaled_uri`].
fn parse_scaled(uri: &str) -> Option<(Resize, &str)> {
    let (size, file) = uri
        .strip_prefix(SCALED)
        .or_else(|| uri.strip_prefix(FITTED))?
        .split_once('/')?;
    let (width, height) = size.split_once('x')?;
    let size = [width.parse().ok()?, height.parse().ok()?];
    Some((
        if uri.starts_with(FITTED) {
            Resize::Fit(size)
        } else {
            Resize::Cover(size)
        },
        file,
    ))
}

/// Installs egui_extras' loaders, the bounded loader on top of them, and a
/// loader on top of both that keeps what they decode inside the largest
/// texture the backend takes.
///
/// Call this in place of [`egui_extras::install_image_loaders`].
pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    if !ctx.is_loader_installed(BoundedImageLoader::ID) {
        ctx.add_image_loader(Arc::new(BoundedImageLoader::default()));
    }
    if !ctx.is_loader_installed(FittedImageLoader::ID) {
        // egui tries the loader added last first, so this one answers first
        // and sees what each of the others decodes.
        let below = ctx.loaders().image.lock().clone();
        ctx.add_image_loader(Arc::new(FittedImageLoader {
            below,
            work: Work::default(),
        }));
    }
}

#[derive(Default)]
struct BoundedImageLoader {
    work: Work,
}

impl BoundedImageLoader {
    const ID: &'static str = concat!(module_path!(), "::BoundedImageLoader");

    fn spawn_decode(
        &self,
        ctx: &egui::Context,
        uri: &str,
        bound: Bound,
        cover: Option<Resize>,
        bytes: &Bytes,
        side: u32,
    ) {
        let request = self.work.begin(ctx, uri, Some(bytes.clone()));
        decode_later(Box::new(move |scratch| {
            let Some(bytes) = request.take_input() else {
                return;
            };
            let result = decode_into(&bytes, bound, cover, side, scratch);
            request.finish(result);
        }));
    }
}

/// A decode waiting for a worker, given the worker's scratch buffer.
type Job = Box<dyn FnOnce(&mut Vec<u8>) + Send>;

/// Threads that decode pictures. A thread per picture gave each picture its
/// own short-lived buffers of full-size pixels, which glibc's heap kept once
/// freed: 200 photos scrolled past left 35 MB of free heap held. Two
/// long-lived workers decode into a buffer each that they reuse while
/// pictures keep coming, and let go once none is waiting.
const DECODERS: usize = 2;

/// Keep up to 8 MiB per worker during a burst. A full-resolution photo
/// may use more while decoding, but releases its scratch before the next job.
const SCRATCH_KEPT: usize = 8 * 1024 * 1024;

/// How long the decoders stay idle before handing freed memory back, so the
/// trim, which locks every heap, never lands among the frames of a scroll.
const QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// The decoder threads and their queue.
struct Decoders {
    queue: Mutex<std::sync::mpsc::Sender<Job>>,
    /// Pictures waiting for a decoder.
    queued: AtomicUsize,
    /// Decoders working on a picture.
    busy: AtomicUsize,
    /// Pictures ever queued, and the count when memory was last handed
    /// back: one trim per quiet period, however many decoders wait for it.
    arrivals: AtomicUsize,
    trimmed_at: AtomicUsize,
    /// Woken by each new picture, to cancel a pending trim.
    arrived: (Mutex<()>, std::sync::Condvar),
    quiet: std::time::Duration,
    /// Times the decoders handed memory back.
    trims: AtomicUsize,
}

impl Decoders {
    fn start(quiet: std::time::Duration) -> Arc<Self> {
        let (send, receive) = std::sync::mpsc::channel::<Job>();
        let receive = Arc::new(Mutex::new(receive));
        let decoders = Arc::new(Self {
            queue: Mutex::new(send),
            queued: AtomicUsize::new(0),
            busy: AtomicUsize::new(0),
            arrivals: AtomicUsize::new(0),
            trimmed_at: AtomicUsize::new(usize::MAX),
            arrived: (Mutex::new(()), std::sync::Condvar::new()),
            quiet,
            trims: AtomicUsize::new(0),
        });
        for index in 0..DECODERS {
            let receive = Arc::clone(&receive);
            // Workers hold the pool weakly, so a test's pool ends with it.
            let decoders = Arc::downgrade(&decoders);
            std::thread::Builder::new()
                .name(format!("fs_whats::bounded_image::decoder-{index}"))
                .spawn(move || {
                    let mut scratch = Vec::new();
                    loop {
                        let job = receive
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner())
                            .recv();
                        let Ok(job) = job else { return };
                        let Some(decoders) = decoders.upgrade() else {
                            return;
                        };
                        decoders.busy.fetch_add(1, Ordering::AcqRel);
                        decoders.queued.fetch_sub(1, Ordering::AcqRel);
                        job(&mut scratch);
                        // Once no picture is left for it, nothing holds a
                        // photo's pixels until the next one. (The other
                        // worker waits for a picture holding the queue's
                        // lock, so the queue itself cannot be asked.)
                        if decoders.queued.load(Ordering::Acquire) == 0
                            || scratch.capacity() > SCRATCH_KEPT
                        {
                            scratch = Vec::new();
                        }
                        if decoders.busy.fetch_sub(1, Ordering::AcqRel) == 1 {
                            decoders.trim_when_quiet();
                        }
                    }
                })
                .expect("failed to spawn a picture decoder");
        }
        decoders
    }

    /// The last busy decoder has finished: if the decoders stay idle for the
    /// quiet period, hand the pages their freed buffers left in the allocator's
    /// heaps back to the system. A picture arriving meanwhile cancels it.
    fn trim_when_quiet(&self) {
        let (lock, arrived) = &self.arrived;
        let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        let since = self.arrivals.load(Ordering::Acquire);
        if self.queued.load(Ordering::Acquire) != 0 {
            return;
        }
        let (guard, waited) = arrived
            .wait_timeout_while(guard, self.quiet, |_| {
                self.arrivals.load(Ordering::Acquire) == since
            })
            .unwrap_or_else(|poison| poison.into_inner());
        // A decoder still at work goes through here itself when it is done.
        if !waited.timed_out() || self.busy.load(Ordering::Acquire) != 0 {
            return;
        }
        let previous = self.trimmed_at.swap(since, Ordering::AcqRel);
        if previous == since {
            return;
        }
        drop(guard);
        {
            // Avoid sweeping the allocator for an isolated avatar.
            let start = if previous == usize::MAX { 0 } else { previous };
            if previous == usize::MAX || since.wrapping_sub(start) >= 8 {
                unsafe extern "C" {
                    fn malloc_zone_pressure_relief(
                        zone: *mut std::ffi::c_void,
                        goal: usize,
                    ) -> usize;
                }
                // SAFETY: malloc/malloc.h defines null as all zones and zero
                // as returning as many unused pages as possible.
                unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
            }
        }
        self.trims.fetch_add(1, Ordering::AcqRel);
    }

    fn push(&self, job: Job) {
        self.queued.fetch_add(1, Ordering::AcqRel);
        self.arrivals.fetch_add(1, Ordering::AcqRel);
        let _ = self
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .send(job);
        let (lock, arrived) = &self.arrived;
        // Taken so a decoder about to wait cannot miss the wakeup.
        drop(lock.lock().unwrap_or_else(|poison| poison.into_inner()));
        arrived.notify_all();
    }
}

fn decode_later(job: Job) {
    static DECODERS: std::sync::OnceLock<Arc<Decoders>> = std::sync::OnceLock::new();
    DECODERS.get_or_init(|| Decoders::start(QUIET)).push(job);
}

/// [`decode_into`] with a scratch buffer of its own.
#[cfg(test)]
fn decode_bounded(
    bytes: &[u8],
    bound: Bound,
    cover: Option<[u32; 2]>,
    texture_side: u32,
) -> Result<ColorImage, String> {
    decode_into(
        bytes,
        bound,
        cover.map(Resize::Cover),
        texture_side,
        &mut Vec::new(),
    )
}

/// Whether to leave these bytes to egui_extras' own loaders, decided by the
/// content's signature alone so a mislabelled extension or MIME cannot route a
/// bomb around the limit. Every raster the `image` crate recognises is bounded
/// here, except genuine GIF and WebP, which go to the animated loaders.
/// Anything it does not recognise (SVG, which only egui_extras' SVG loader
/// reads, and only under a `.svg` name) is deferred too: the unbounded
/// `ImageCrateLoader` guesses formats the same way, so it cannot decode those
/// either. Sniffing the text for `<svg` instead would let a PNG carrying that
/// text in a chunk slip past to `ImageCrateLoader`.
fn deferred(bytes: &[u8]) -> bool {
    !matches!(
        image::guess_format(bytes),
        Ok(format) if !matches!(format, ImageFormat::Gif | ImageFormat::WebP)
    )
}

impl ImageLoader for BoundedImageLoader {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(&self, ctx: &egui::Context, uri: &str, _: SizeHint) -> ImageLoadResult {
        // egui appends a frame index to animated URIs; strip it as the
        // original loader does so the base URI matches the cache.
        let uri = egui::decode_animated_image_uri(uri).map_or(uri, |(uri, _frame)| uri);

        if let Some(result) = self.work.answer(uri) {
            return result;
        }

        let (cover, file) = match parse_scaled(uri) {
            Some((cover, file)) => (Some(cover), file),
            None => (None, uri),
        };
        match ctx.try_load_bytes(file) {
            Ok(BytesPoll::Ready { bytes, .. }) => {
                // Only this loader reads a scaled URI, and the image crate
                // decodes a still frame of any format it recognises.
                if cover.is_none() && deferred(&bytes) {
                    return Err(LoadError::NotSupported);
                }
                self.spawn_decode(ctx, uri, bound_for(file), cover, &bytes, texture_side(ctx));
                if cover.is_some() {
                    // The file's bytes are read for this decode alone: the
                    // texture is made from the scaled pixels, and a full-size
                    // view reads the file again under its own URI.
                    for loader in ctx.loaders().bytes.lock().iter() {
                        loader.forget(file);
                    }
                }
                Ok(ImagePoll::Pending { size: None })
            }
            Ok(BytesPoll::Pending { size }) => Ok(ImagePoll::Pending { size }),
            Err(err) => Err(err),
        }
    }

    fn forget(&self, uri: &str) {
        self.work.locked().remove(uri);
    }

    fn forget_all(&self) {
        self.work.locked().clear();
    }

    fn byte_size(&self) -> usize {
        self.work.byte_size()
    }

    fn has_pending(&self) -> bool {
        self.work.has_pending()
    }
}

/// Sits above the loaders installed before it and scales down what any of
/// them decodes past the largest texture side the backend takes.
///
/// [`BoundedImageLoader`] fits what it decodes itself. GIF and WebP are
/// deferred to egui_extras' own loaders, which decode a frame at any size, so
/// a wide WebP picked to send would meet the same assertion; those are fitted
/// here, on a thread as well.
#[derive(Default)]
struct FittedImageLoader {
    /// The loaders installed before this one, in egui's order: the last is
    /// asked first.
    below: Vec<Arc<dyn ImageLoader + Send + Sync>>,
    work: Work,
}

impl FittedImageLoader {
    const ID: &'static str = concat!(module_path!(), "::FittedImageLoader");
}

/// Whether the GPU can take `image` as one texture.
fn exceeds(image: &ColorImage, side: u32) -> bool {
    image.width() > side as usize || image.height() > side as usize
}

impl ImageLoader for FittedImageLoader {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(&self, ctx: &egui::Context, uri: &str, size_hint: SizeHint) -> ImageLoadResult {
        if let Some(result) = self.work.answer(uri) {
            return result;
        }
        let side = texture_side(ctx);
        // As egui asks them in `Context::try_load_image`, which cannot be
        // called here: it would ask this loader again. The loader added last
        // is asked first, and one that does not support the image steps aside.
        let mut format = None;
        for loader in self.below.iter().rev() {
            let result = loader.load(ctx, uri, size_hint);
            if let Ok(ImagePoll::Ready { image }) = &result
                && exceeds(image, side)
            {
                let image = Arc::clone(image);
                self.work.start(
                    ctx,
                    uri,
                    format!("fs_whats::bounded_image::fit({uri:?})"),
                    move || Ok(fit(&image, side)),
                );
                return Ok(ImagePoll::Pending { size: None });
            }
            match result {
                Err(LoadError::NotSupported) => {}
                Err(LoadError::FormatNotSupported { detected_format }) => {
                    format = format.or(detected_format);
                }
                result => return result,
            }
        }
        Err(LoadError::NoMatchingImageLoader {
            detected_format: format,
        })
    }

    fn forget(&self, uri: &str) {
        // A frame is asked for under `uri` with its index appended.
        let frame = format!("{uri}#");
        self.work
            .locked()
            .retain(|key, _| key != uri && !key.starts_with(&frame));
    }

    fn forget_all(&self) {
        self.work.locked().clear();
    }

    fn byte_size(&self) -> usize {
        self.work.byte_size()
    }

    fn has_pending(&self) -> bool {
        self.work.has_pending()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    use crate::model::RgbaImage;
    use egui::Color32;

    #[test]
    fn premultiplying_matches_the_interface_colour_type() {
        for alpha in 0..=255u8 {
            for channel in (0..=255u8).step_by(7) {
                let rgba = [channel, 255 - channel, channel / 2 + 1, alpha];
                let expected = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], alpha);
                assert_eq!(
                    RgbaImage::premultiply(rgba),
                    expected.to_array(),
                    "{rgba:?}"
                );
            }
        }
    }

    #[test]
    fn conversion_keeps_size_and_premultiplied_pixels() {
        let image = RgbaImage {
            size: [2, 1],
            words: vec![u32::from_ne_bytes([10, 20, 30, 255]), 0],
        };
        let buffer = image.pixels().as_ptr().cast::<u8>();
        let color = texture_image(image);
        assert_eq!(
            color.as_raw().as_ptr(),
            buffer,
            "upload reuses the pixel allocation"
        );
        assert_eq!(color.resolution(), [2, 1]);
        assert_eq!(
            color.pixels(),
            [Color32::from_rgb(10, 20, 30), Color32::TRANSPARENT]
        );
    }

    /// The side a desktop GPU reports; no picture here comes near it.
    const LARGE: u32 = 16_384;

    /// The narrowest side a test can have the backend report: egui's font
    /// atlas takes no texture under 1024.
    const NARROW: usize = 1024;

    /// What a 1280x432 picture, the report's proportions, comes to on it.
    const FITTED: [usize; 2] = [1024, 346];

    fn encode_png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(width, height, image::Rgb([80, 120, 180]))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    /// A solid frame of `width`x`height`, in the pixels a GIF encoder takes.
    fn frame(width: u32, height: u32) -> Vec<u8> {
        image::RgbaImage::from_pixel(width, height, image::Rgba([80, 120, 180, 255])).into_raw()
    }

    /// The same as a still GIF.
    fn gif(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut bytes)
            .encode(
                &frame(width, height),
                width,
                height,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        bytes
    }

    /// The same as an animated WebP of one frame, the form a `.webp` file has.
    fn animated_webp(width: u32, height: u32) -> Vec<u8> {
        let mut encoder = webp_animation::Encoder::new((width, height)).unwrap();
        encoder
            .add_frame(
                &image::RgbaImage::from_raw(width, height, frame(width, height)).unwrap(),
                0,
            )
            .unwrap();
        encoder.finalize(200).unwrap().to_vec()
    }

    /// A tiny valid PNG whose IHDR is patched to declare `side`x`side` pixels,
    /// the pixel bomb an attacker sends: a few bytes that decode to gigabytes.
    fn pixel_bomb_png(side: u32) -> Vec<u8> {
        let mut bytes = encode_png(8, 8);
        bytes[16..20].copy_from_slice(&side.to_be_bytes());
        bytes[20..24].copy_from_slice(&side.to_be_bytes());
        let mut crc = u32::MAX;
        for byte in &bytes[12..29] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb8_8320);
            }
        }
        bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
        bytes
    }

    /// Drives the loader to a terminal result, as repeated frames would.
    fn resolve(loader: &BoundedImageLoader, ctx: &egui::Context, uri: &str) -> ImageLoadResult {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match loader.load(ctx, uri, SizeHint::default()) {
                Ok(ImagePoll::Pending { .. }) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                other => return other,
            }
        }
    }

    /// Lets `ctx` know the backend's largest texture side, as a frame's input
    /// does before anything is drawn.
    fn report(ctx: &egui::Context, side: usize) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                max_texture_side: Some(side),
                ..Default::default()
            },
            |_| {},
        );
        output.textures_delta.clear();
    }

    /// What the installed loaders decode `uri` to, once they are done.
    fn loaded(ctx: &egui::Context, uri: &str) -> Arc<ColorImage> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match ctx.try_load_image(uri, SizeHint::default()) {
                Ok(ImagePoll::Pending { .. }) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Ok(ImagePoll::Ready { image }) => return image,
                Ok(ImagePoll::Pending { .. }) => panic!("{uri} timed out decoding"),
                Err(err) => panic!("{uri} should decode, got error: {err}"),
            }
        }
    }

    #[test]
    fn a_received_thumbnail_declaring_huge_dimensions_is_rejected_before_allocating() {
        let bomb = pixel_bomb_png(50_000);
        // The header is a valid 50000x50000, so without a limit this allocates
        // ~10 GB. The bounded decode must refuse it instead of reserving it.
        assert_eq!(
            image::ImageReader::new(std::io::Cursor::new(&bomb))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap(),
            (50_000, 50_000),
            "a valid oversized header"
        );
        assert!(
            decode_bounded(&bomb, THUMBNAIL, None, LARGE).is_err(),
            "the pixel bomb must be rejected under the thumbnail bound"
        );
        assert!(
            decode_bounded(&bomb, PHOTO, None, LARGE).is_err(),
            "the pixel bomb must be rejected under the photo bound too"
        );
    }

    #[test]
    fn a_normal_thumbnail_still_decodes() {
        let image = decode_bounded(&encode_png(64, 48), THUMBNAIL, None, LARGE)
            .expect("a real thumbnail decodes");
        assert_eq!(image.resolution(), [64, 48]);
    }

    /// The report's 6400x2160 picture at a tenth, on a GPU that takes 4096.
    #[test]
    fn a_picture_past_the_texture_side_is_scaled_down_to_fit_it() {
        for (width, height, fitted) in [
            (640, 216, [409, 138]),
            (216, 640, [138, 409]),
            (640, 640, [409, 409]),
        ] {
            let image = decode_bounded(&encode_png(width, height), PHOTO, None, 409)
                .expect("a picture within the bound decodes");
            assert_eq!(image.resolution(), fitted, "{width}x{height}");
            assert_eq!(image.source_size(), egui::vec2(width as f32, height as f32));
        }
        // Up to the side, a picture keeps its own pixels.
        let image = decode_bounded(&encode_png(409, 138), PHOTO, None, 409).unwrap();
        assert_eq!(image.resolution(), [409, 138]);
        assert_eq!(image.source_size(), egui::vec2(409.0, 138.0));
    }

    /// A picture's transparent edge keeps its colour when the picture is
    /// scaled down on decoding: its pixels are premultiplied before they are
    /// resampled, as `fit` does.
    #[test]
    fn a_scaled_picture_keeps_the_colour_of_its_transparent_edges() {
        // Opaque red beside fully transparent blue, halved to one pixel.
        let mut picture = image::RgbaImage::new(2, 1);
        picture.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        picture.put_pixel(1, 0, image::Rgba([0, 0, 255, 0]));
        let mut png = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let image = decode_bounded(&png, PHOTO, None, 1).expect("a picture decodes");
        assert_eq!(image.resolution(), [1, 1]);
        let [pixel] = image.pixels()[..] else {
            panic!("one pixel fits a side of one");
        };
        assert!(
            (i32::from(pixel.a()) - 128).abs() <= 2,
            "half covered: {pixel:?}"
        );
        assert!(
            (i32::from(pixel.r()) - i32::from(pixel.a())).abs() <= 2
                && pixel.g() == 0
                && pixel.b() == 0,
            "as red as it is covered: {pixel:?}"
        );
    }

    /// The side the backend reports is read when a picture is decoded: one
    /// past it comes back fitted, from a thumbnail and from a file picked to
    /// send.
    #[test]
    fn the_loaders_fit_a_picture_to_the_texture_side_the_backend_reports() {
        let ctx = egui::Context::default();
        report(&ctx, NARROW);
        egui_extras::install_image_loaders(&ctx);
        let loader = BoundedImageLoader::default();

        let wide = encode_png(1280, 432);
        ctx.include_bytes("bytes://thumb-wide".to_owned(), wide.clone());
        match resolve(&loader, &ctx, "bytes://thumb-wide") {
            Ok(ImagePoll::Ready { image }) => {
                assert_eq!(image.resolution(), FITTED);
                // Smaller as a texture, not as a picture.
                assert_eq!(image.source_size(), egui::vec2(1280.0, 432.0));
            }
            Ok(ImagePoll::Pending { .. }) => panic!("the thumbnail timed out decoding"),
            Err(err) => panic!("the thumbnail should decode, got error: {err}"),
        }

        // The report's own path: a picture picked to send is previewed from
        // its file.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("猫 panorama 100% #1.png");
        std::fs::write(&path, wide).unwrap();
        match resolve(&loader, &ctx, &crate::util::image_uri(&path)) {
            Ok(ImagePoll::Ready { image }) => assert_eq!(image.resolution(), FITTED),
            Ok(ImagePoll::Pending { .. }) => panic!("the picture timed out decoding"),
            Err(err) => panic!("the picture should decode, got error: {err}"),
        }

        // A thumbnail that fits is not touched.
        ctx.include_bytes("bytes://thumb-small".to_owned(), encode_png(64, 48));
        match resolve(&loader, &ctx, "bytes://thumb-small") {
            Ok(ImagePoll::Ready { image }) => assert_eq!(image.resolution(), [64, 48]),
            Ok(ImagePoll::Pending { .. }) => panic!("the thumbnail timed out decoding"),
            Err(err) => panic!("a real thumbnail should decode, got error: {err}"),
        }
    }

    #[test]
    fn a_fitted_image_keeps_its_proportions_and_its_transparent_edge() {
        let image = ColorImage::from_rgba_unmultiplied([320, 108], &frame(320, 108));
        let fitted = fit(&image, 205);
        assert_eq!(fitted.resolution(), [205, 69]);
        assert_eq!(fitted.source_size(), image.source_size());

        // Opaque red beside clear: the one pixel over both stays red under
        // its alpha instead of darkening, as it would if the transparent
        // pixel's stored colour were averaged in.
        let striped = ColorImage::new(
            [2, 1],
            vec![
                egui::Color32::from_rgba_unmultiplied(255, 0, 0, 255),
                egui::Color32::TRANSPARENT,
            ],
        );
        let [pixel] = fit(&striped, 1).pixels()[..] else {
            panic!("one pixel fits a side of one");
        };
        assert!(
            (i32::from(pixel.a()) - 128).abs() <= 2,
            "half covered: {pixel:?}"
        );
        assert!(
            (i32::from(pixel.r()) - i32::from(pixel.a())).abs() <= 2
                && pixel.g() == 0
                && pixel.b() == 0,
            "as red as it is covered: {pixel:?}"
        );
    }

    /// Through every installed loader, as a draw would ask. GIF and WebP are
    /// deferred to egui_extras' own loaders, which decode a frame at any size,
    /// so the loader above them is what keeps those inside the texture side.
    #[test]
    fn the_installed_loaders_fit_what_egui_extras_decodes_to_the_texture_side() {
        let ctx = egui::Context::default();
        report(&ctx, NARROW);
        install(&ctx);
        let wide = gif(1280, 432);

        // Without a frame index in its name, as a received thumbnail's URI is,
        // a GIF is decoded by egui_extras' own image loader.
        ctx.include_bytes("bytes://wide-still".to_owned(), wide.clone());
        let image = loaded(&ctx, "bytes://wide-still");
        assert_eq!(image.resolution(), FITTED);
        assert_eq!(image.source_size(), egui::vec2(1280.0, 432.0));

        // A `.gif` or `.webp` name is asked for frame by frame.
        ctx.include_bytes("bytes://wide.gif".to_owned(), wide);
        assert_eq!(loaded(&ctx, "bytes://wide.gif#0").resolution(), FITTED);
        ctx.include_bytes("bytes://wide.webp".to_owned(), animated_webp(1280, 432));
        assert_eq!(loaded(&ctx, "bytes://wide.webp#0").resolution(), FITTED);

        // What fits goes on as it came.
        ctx.include_bytes("bytes://small.gif".to_owned(), gif(64, 48));
        assert_eq!(loaded(&ctx, "bytes://small.gif#0").resolution(), [64, 48]);
    }

    /// A fitted frame is kept under the name it was asked by, and goes with
    /// the image it belongs to.
    #[test]
    fn a_forgotten_image_takes_its_fitted_frames_with_it() {
        let ctx = egui::Context::default();
        report(&ctx, NARROW);
        install(&ctx);
        ctx.include_bytes("bytes://wide.gif".to_owned(), gif(1280, 432));
        assert_eq!(loaded(&ctx, "bytes://wide.gif#0").resolution(), FITTED);

        let fitted = ctx
            .loaders()
            .image
            .lock()
            .clone()
            .into_iter()
            .find(|loader| loader.id() == FittedImageLoader::ID)
            .unwrap();
        assert!(fitted.byte_size() > 0, "the fitted frame is kept");
        fitted.forget("bytes://wide.gif");
        assert_eq!(
            fitted.byte_size(),
            0,
            "forgetting the image frees its frames"
        );
    }

    #[test]
    fn forgotten_queued_photos_release_bytes_and_skip_decode() {
        let ctx = egui::Context::default();
        let loader = BoundedImageLoader::default();
        let uri = "bytes://avatar.jpg";
        let old = loader.work.begin(&ctx, uri, Some(Bytes::Static(b"old")));
        assert_eq!(loader.work.byte_size(), 3);
        ImageLoader::forget(&loader, uri);
        assert_eq!(loader.work.byte_size(), 0);
        let new = loader.work.begin(&ctx, uri, Some(Bytes::Static(b"new")));
        assert!(old.take_input().is_none());
        assert_eq!(new.take_input().unwrap().as_ref(), b"new");
        assert!(new.take_input().is_none());
    }

    /// A worker whose request was forgotten while it worked keeps nothing.
    #[test]
    fn a_result_from_a_forgotten_request_is_not_kept() {
        let ctx = egui::Context::default();
        let loader = FittedImageLoader::default();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let worker = loader.work.start(
            &ctx,
            "bytes://gone.png",
            "forgotten".to_owned(),
            move || {
                wait.recv().expect("the test lets the worker finish");
                Ok(ColorImage::new([1, 1], vec![egui::Color32::RED]))
            },
        );
        ImageLoader::forget(&loader, "bytes://gone.png");
        release.send(()).expect("the worker is waiting");
        worker.join().expect("the worker ends");
        assert!(
            loader.work.answer("bytes://gone.png").is_none(),
            "a forgotten URI answers nothing"
        );
        assert_eq!(loader.work.byte_size(), 0);
    }

    /// A worker whose request was forgotten and asked for again meanwhile
    /// stores nothing over the newer request's result: a file's URI stays the
    /// same when the file is replaced, so that would show the old picture.
    #[test]
    fn a_result_from_a_replaced_request_stores_nothing_over_the_newer_one() {
        let ctx = egui::Context::default();
        let loader = FittedImageLoader::default();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        touch(&ctx, "bytes://same.png");
        let slow = loader
            .work
            .start(&ctx, "bytes://same.png", "slow".to_owned(), move || {
                wait.recv().expect("the test lets the worker finish");
                Ok(ColorImage::new([2, 1], vec![egui::Color32::RED; 2]))
            });
        // Asked for again meanwhile, and that request is done at once.
        ImageLoader::forget(&loader, "bytes://same.png");
        loader
            .work
            .start(&ctx, "bytes://same.png", "quick".to_owned(), move || {
                Ok(ColorImage::new([1, 1], vec![egui::Color32::BLUE]))
            })
            .join()
            .expect("the quick worker ends");
        release.send(()).expect("the slow worker is waiting");
        slow.join().expect("the slow worker ends");

        assert_eq!(registry(&ctx).usage(ctx.cumulative_frame_nr()), (4, 0));
        match loader.work.answer("bytes://same.png") {
            Some(Ok(ImagePoll::Ready { image })) => assert_eq!(
                image.pixels(),
                [egui::Color32::BLUE],
                "the newer request's picture"
            ),
            _ => panic!("the URI answers the newer request"),
        }
    }

    #[test]
    fn a_mislabelled_bomb_cannot_slip_past_the_limit() {
        // Routing is by content: PNG bytes are never deferred, whatever a URI
        // extension or MIME might claim, so they cannot reach an unbounded
        // loader. Only genuine GIF/WebP/SVG are deferred.
        assert!(
            !deferred(&pixel_bomb_png(50_000)),
            "a PNG is always bounded here"
        );

        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            encoder
                .encode(&[10, 20, 30, 255], 1, 1, image::ExtendedColorType::Rgba8)
                .unwrap();
        }
        assert!(deferred(&gif), "a real GIF is deferred to the GIF loader");

        let mut webp = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        webp.extend_from_slice(&[0_u8; 16]);
        assert!(
            deferred(&webp),
            "a real WebP is deferred to the WebP loader"
        );

        assert!(
            deferred(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"),
            "an SVG is deferred to the SVG loader"
        );

        // A PNG that carries SVG-looking text near its start is still a PNG.
        let mut tagged = pixel_bomb_png(50_000);
        tagged.extend_from_slice(b"<?xml <svg");
        assert!(!deferred(&tagged), "text inside a PNG does not defer it");
    }

    /// Use only a locally generated JPEG, never a user's attachment.
    #[test]
    #[ignore = "manual ImageIO footprint probe"]
    fn thumbnail_footprint() {
        let bytes = std::fs::read(std::env::var_os("FS_WHATS_TEST_JPEG").unwrap()).unwrap();
        let mut scratch = Vec::new();
        for _ in 0..12 {
            let photo = decode_into(
                &bytes,
                PHOTO,
                Some(Resize::Cover([128, 128])),
                LARGE,
                &mut scratch,
            )
            .expect("synthetic JPEG");
            assert_eq!(photo.resolution().into_iter().min(), Some(128));
            std::hint::black_box(photo);
        }
        println!("scratch bytes {}", scratch.capacity());
        std::thread::sleep(std::time::Duration::from_millis(300));
    }

    /// A bubble's photo is decoded only as large as it is drawn: scaled to
    /// cover its box on both sides, never up, and reporting its own size.
    #[test]
    fn a_scaled_picture_decodes_to_cover_its_box() {
        let image = decode_bounded(&encode_png(4000, 3000), PHOTO, Some([448, 448]), LARGE)
            .expect("a photo decodes");
        assert_eq!(
            image.resolution(),
            [597, 448],
            "the shorter side covers the box"
        );
        assert_eq!(image.source_size(), egui::vec2(4000.0, 3000.0));

        let small = decode_bounded(&encode_png(200, 100), PHOTO, Some([448, 448]), LARGE).unwrap();
        assert_eq!(
            small.resolution(),
            [200, 100],
            "a small picture is never enlarged"
        );
    }

    /// A box can ask for more than the GPU takes, as a long panorama drawn
    /// to cover a tall bubble does: the picture still fits the texture side.
    #[test]
    fn a_scaled_picture_still_fits_the_texture_side() {
        let image = decode_bounded(&encode_png(4000, 1000), PHOTO, Some([2048, 2048]), 1024)
            .expect("a photo decodes");
        assert_eq!(image.resolution(), [1024, 256]);
        assert_eq!(image.source_size(), egui::vec2(4000.0, 1000.0));
    }

    /// Runs `count` pictures through `decoders` and waits for them.
    fn burst(decoders: &Decoders, count: usize) {
        let (done, finished) = std::sync::mpsc::channel();
        for _ in 0..count {
            let done = done.clone();
            decoders.push(Box::new(move |scratch| {
                scratch.resize(1 << 20, 0);
                let _ = done.send(());
            }));
        }
        for _ in 0..count {
            finished
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("a queued picture decodes");
        }
    }

    /// The decoders hand memory back only once they have stayed idle for the
    /// quiet period: more pictures within it put the trim off.
    #[test]
    fn the_decoders_trim_only_after_a_quiet_period() {
        use std::time::{Duration, Instant};
        let quiet = Duration::from_millis(600);
        let decoders = Decoders::start(quiet);
        let start = Instant::now();
        burst(&decoders, 4);
        std::thread::sleep(quiet / 3);
        burst(&decoders, 4);
        std::thread::sleep(quiet / 3);
        burst(&decoders, 4);
        // Each burst came within the quiet period of the one before.
        if start.elapsed() < quiet {
            assert_eq!(
                decoders.trims.load(Ordering::Acquire),
                0,
                "trimmed while pictures kept coming"
            );
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while decoders.trims.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < deadline, "never trimmed once quiet");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(quiet * 2);
        assert_eq!(
            decoders.trims.load(Ordering::Acquire),
            1,
            "one trim for the quiet period, not one per burst"
        );
    }

    #[test]
    fn imageio_subsamples_medium_jpeg_for_a_small_thumbnail() {
        let rgb = image::RgbImage::from_pixel(960, 720, image::Rgb([20, 220, 16]));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&rgb)
            .unwrap();
        let mut scratch = Vec::new();
        let image = decode_into(
            &bytes,
            PHOTO,
            Some(Resize::Fit([160, 120])),
            4096,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(image.resolution(), [160, 120]);
        assert_eq!(image.source_size(), egui::vec2(960.0, 720.0));
        assert!(image[(20, 20)].g() > 210);
        assert_eq!(scratch.capacity(), 0);
    }

    #[test]
    fn imageio_decodes_large_jpeg_without_full_size_scratch() {
        let rgb = image::RgbImage::from_fn(1600, 1200, |_, y| {
            if y < 600 {
                image::Rgb([248, 16, 10])
            } else {
                image::Rgb([10, 16, 248])
            }
        });
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&rgb)
            .unwrap();
        let mut scratch = Vec::new();
        let image = decode_into(
            &bytes,
            PHOTO,
            Some(Resize::Cover([120, 120])),
            4096,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(image.resolution(), [160, 120]);
        assert_eq!(image.source_size(), egui::vec2(1600.0, 1200.0));
        assert_eq!(scratch.capacity(), 0);
        assert!(image[(5, 5)].r() > 230 && image[(5, 110)].b() > 230);
        assert_eq!(image[(5, 5)].a(), 255);
        let preview = decode_into(
            &bytes,
            PHOTO,
            Some(Resize::Fit([640, 240])),
            4096,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(preview.resolution(), [320, 240]);
        assert_eq!(preview.source_size(), image.source_size());
        assert_eq!(scratch.capacity(), 0);
        assert!(
            decode_into(
                &bytes,
                Bound {
                    max_side: 1024,
                    ..PHOTO
                },
                Some(Resize::Cover([120, 120])),
                4096,
                &mut scratch
            )
            .is_err()
        );
    }

    #[test]
    fn scaled_pixels_match_all_eight_exif_transforms() {
        let source = image::RgbaImage::from_fn(3, 2, |x, y| {
            image::Rgba([x as u8 * 100, y as u8 * 80, 55, 150])
        });
        for exif in 1..=8 {
            let orientation = image::metadata::Orientation::from_exif(exif).unwrap();
            let mut reference = image::DynamicImage::ImageRgba8(source.clone());
            reference.apply_orientation(orientation);
            let expected = ColorImage::from_rgba_unmultiplied(
                [reference.width() as usize, reference.height() as usize],
                reference.as_bytes(),
            );
            let actual = ColorImage::from(decode::scaled(
                source.as_raw(),
                [3, 2],
                4,
                [3, 3],
                orientation,
            ));
            assert_eq!(actual, expected, "EXIF {exif}");
        }
    }

    #[test]
    fn scaling_averages_by_area_and_follows_orientation() {
        use image::metadata::Orientation;
        // 4 x 2 RGBA: a red pair, a transparent pair, then two grey columns.
        let pixels: Vec<u8> = [
            [255, 0, 0, 255],
            [0, 0, 0, 0],
            [100, 100, 100, 255],
            [200, 200, 200, 255],
        ]
        .iter()
        .cycle()
        .take(8)
        .flatten()
        .copied()
        .collect();
        let image = ColorImage::from(decode::scaled(
            &pixels,
            [4, 2],
            4,
            [2, 1],
            Orientation::NoTransforms,
        ));
        assert_eq!(image.resolution(), [2, 1]);
        assert_eq!(
            image.pixels()[0],
            egui::Color32::from_rgba_unmultiplied(255, 0, 0, 128),
            "red stays red beside transparency"
        );
        assert_eq!(image.pixels()[1], egui::Color32::from_gray(150));

        let turned = ColorImage::from(decode::scaled(
            &vec![9; 400 * 200 * 3],
            [400, 200],
            3,
            [50, 50],
            Orientation::Rotate90,
        ));
        assert_eq!(turned.source_size(), egui::vec2(200.0, 400.0));
        assert_eq!(
            turned.resolution(),
            [50, 100],
            "the shown width covers the box"
        );
    }

    #[test]
    fn fitted_view_keeps_intrinsic_size_and_uses_the_limiting_retina_axis() {
        use image::metadata::Orientation;
        let path = std::path::Path::new("/media/photo.jpg");
        let uri = fitted_uri(path, egui::vec2(512.0, 320.0), 2.0);
        assert_ne!(uri, scaled_uri(path, egui::vec2(512.0, 320.0), 2.0));
        assert_eq!(file_of(&uri), crate::util::image_uri(path));
        let (resize, _) = parse_scaled(&uri).unwrap();
        for (orientation, expected) in [
            (Orientation::NoTransforms, [1024, 512]),
            (Orientation::Rotate90, [320, 640]),
        ] {
            let bounds = resize.bounds((4000, 2000), orientation);
            let (source, pixels, _) = decode::scaled_size([4000, 2000], bounds, orientation);
            assert_eq!(pixels, expected);
            assert_eq!(source[0] * source[1], 8_000_000.0);
        }
    }

    #[test]
    fn a_scaled_uri_names_its_box_and_file() {
        let path = std::path::Path::new("/media/photo.jpg");
        let uri = scaled_uri(path, egui::vec2(330.0, 440.0), 2.0);
        assert_eq!(
            parse_scaled(&uri),
            Some((
                Resize::Cover([704, 896]),
                crate::util::image_uri(path).as_str()
            )),
            "{uri}"
        );
        assert_eq!(
            scaled_uri(path, egui::vec2(331.0, 440.0), 2.0),
            uri,
            "a few points more reuse the same texture"
        );
        for kept in ["/media/a.gif", "/media/a.WEBP", "/media/a.svg"] {
            let path = std::path::Path::new(kept);
            assert_eq!(
                scaled_uri(path, egui::vec2(100.0, 100.0), 1.0),
                crate::util::image_uri(path),
                "{kept} keeps its own loader"
            );
        }
    }

    #[test]
    fn the_loader_decodes_a_scaled_uri_small_and_drops_the_file_bytes() {
        let ctx = egui::Context::default();
        let loader = BoundedImageLoader::default();
        let path = std::path::Path::new("/media/big.png");
        let file = crate::util::image_uri(path);
        ctx.include_bytes(file.clone(), encode_png(2000, 1000));
        let uri = scaled_uri(path, egui::vec2(100.0, 100.0), 1.0);
        match resolve(&loader, &ctx, &uri) {
            Ok(ImagePoll::Ready { image }) => {
                assert_eq!(image.resolution(), [256, 128]);
                assert_eq!(image.source_size(), egui::vec2(2000.0, 1000.0));
            }
            Ok(ImagePoll::Pending { .. }) => panic!("the scaled picture timed out decoding"),
            Err(err) => panic!("the scaled picture should decode, got error: {err}"),
        }
        assert!(
            ctx.try_load_bytes(&file).is_err(),
            "the file's bytes are not kept once read"
        );
    }

    #[test]
    fn the_loader_rejects_a_bomb_and_decodes_a_real_thumbnail() {
        let ctx = egui::Context::default();
        let loader = BoundedImageLoader::default();

        let bomb_uri = "bytes://thumb-bomb";
        ctx.include_bytes(bomb_uri.to_owned(), pixel_bomb_png(50_000));
        assert!(
            matches!(resolve(&loader, &ctx, bomb_uri), Err(LoadError::Loading(_))),
            "the bomb never becomes a texture"
        );

        let ok_uri = "bytes://thumb-ok";
        ctx.include_bytes(ok_uri.to_owned(), encode_png(80, 60));
        match resolve(&loader, &ctx, ok_uri) {
            Ok(ImagePoll::Ready { image }) => assert_eq!(image.resolution(), [80, 60]),
            Ok(ImagePoll::Pending { .. }) => panic!("a real thumbnail timed out decoding"),
            Err(err) => panic!("a real thumbnail should decode, got error: {err}"),
        }
    }

    /// Through every installed loader, as a draw would ask: a bomb that would
    /// once have been deferred by its text still never reaches an unbounded one.
    #[test]
    fn the_installed_loaders_reject_a_bomb() {
        let ctx = egui::Context::default();
        install(&ctx);
        let uri = "bytes://thumb-tagged-bomb";
        let mut bomb = pixel_bomb_png(50_000);
        bomb.extend_from_slice(b"<svg");
        ctx.include_bytes(uri.to_owned(), bomb);
        let deadline = Instant::now() + Duration::from_secs(10);
        let result = loop {
            match ctx.try_load_image(uri, SizeHint::default()) {
                Ok(ImagePoll::Pending { .. }) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                other => break other,
            }
        };
        assert!(
            matches!(result, Err(LoadError::Loading(_))),
            "the bounded loader answers for the bomb"
        );
    }
}

#[cfg(test)]
mod residency_tests {
    use super::*;
    use crate::image_cache::UNSIZED;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        ctx
    }

    fn registered(ctx: &egui::Context, uri: &str) -> bool {
        ctx.try_load_bytes(uri).is_ok()
    }

    fn uri(index: usize) -> String {
        format!("bytes://test-{index:04}")
    }

    /// How many images of unknown size the budget holds.
    const UNSIZED_RESIDENT: usize = BUDGET / UNSIZED;

    /// Answers in the same frame, so a test can watch a texture being
    /// allocated without waiting on a decoding thread.
    struct ReadyLoader;

    impl egui::load::ImageLoader for ReadyLoader {
        fn id(&self) -> &str {
            "fs_whats::bounded_image::residency_tests::ReadyLoader"
        }

        fn load(
            &self,
            _ctx: &egui::Context,
            _uri: &str,
            _size_hint: egui::load::SizeHint,
        ) -> egui::load::ImageLoadResult {
            Ok(egui::load::ImagePoll::Ready {
                image: std::sync::Arc::new(egui::ColorImage::example()),
            })
        }

        fn forget(&self, _uri: &str) {}

        fn forget_all(&self) {}

        fn byte_size(&self) -> usize {
            0
        }
    }

    /// Draws `shown` and then sweeps, the way a frame of the app does.
    fn draw(ctx: &egui::Context, shown: &[String]) -> egui::FullOutput {
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for uri in shown {
                ui.add(egui::Image::from_uri(uri.clone()));
            }
            sweep(ui.ctx());
        })
    }

    fn allocated(ctx: &egui::Context) -> usize {
        let manager = ctx.tex_manager();
        manager.read().num_allocated()
    }

    #[test]
    fn a_forgotten_image_is_released_and_registers_again_when_drawn() {
        let ctx = context();
        include(&ctx, &uri(1), b"image bytes");
        assert!(registered(&ctx, &uri(1)));
        include(&ctx, &uri(1), b"new image");
        assert!(
            matches!(ctx.try_load_bytes(&uri(1)), Ok(BytesPoll::Ready { bytes, .. }) if bytes.as_ref() == b"image bytes")
        );
        forget(&ctx, &uri(1));
        assert!(
            !registered(&ctx, &uri(1)),
            "forgotten at once, not swept later"
        );
        include(&ctx, &uri(1), b"image bytes");
        assert!(registered(&ctx, &uri(1)), "a later draw registers it again");
    }

    #[test]
    fn forgetting_a_file_forgets_its_scaled_copies() {
        let ctx = context();
        let path = std::path::Path::new("/media/photo.jpg");
        let file = crate::util::image_uri(path);
        let scaled = crate::bounded_image::scaled_uri(path, egui::vec2(100.0, 100.0), 1.0);
        let other = crate::bounded_image::scaled_uri(
            std::path::Path::new("/media/other.jpg"),
            egui::vec2(100.0, 100.0),
            1.0,
        );
        include(&ctx, &scaled, b"photo");
        include(&ctx, &other, b"other");
        forget(&ctx, &file);
        assert!(
            !registered(&ctx, &scaled),
            "the scaled copy goes with its file"
        );
        assert!(registered(&ctx, &other), "another file's copy stays");
    }

    #[test]
    fn offscreen_texture_budget_after_scrolling() {
        let ctx = context();
        ctx.add_image_loader(Arc::new(ReadyLoader));
        let bytes = egui::ColorImage::example().as_raw().len();
        for index in 0..160 {
            let name = uri(index);
            include(&ctx, &name, b"fixture");
            registry(&ctx).sized(&name, bytes);
            draw(&ctx, &[name]).textures_delta.clear();
        }
        draw(&ctx, &[]).textures_delta.clear();
        let retained = registry(&ctx).count();
        println!("retained {} textures, {} bytes", retained, retained * bytes);
        assert_eq!(retained, BUDGET / bytes);
        assert_eq!(allocated(&ctx), retained + 1); // plus the font atlas
    }

    #[test]
    fn images_that_scroll_away_free_their_texture() {
        let ctx = context();
        ctx.add_image_loader(std::sync::Arc::new(ReadyLoader));
        let uris: Vec<String> = (0..UNSIZED_RESIDENT + 8).map(uri).collect();
        for uri in &uris {
            include(&ctx, uri, b"image bytes");
        }
        let mut showing = draw(&ctx, &uris);
        let shown = allocated(&ctx);
        assert!(
            shown >= uris.len(),
            "a drawn image should own a texture, saw {shown} for {} images",
            uris.len()
        );
        showing.textures_delta.clear();

        // Nothing on screen: the images past the window go, and the frame that
        // released them is the one that tells the painter to delete them.
        let mut empty = draw(&ctx, &[]);
        assert_eq!(
            empty.textures_delta.free.len(),
            8,
            "the swept textures should be freed by the painter"
        );
        assert_eq!(allocated(&ctx), shown - 8);
        empty.textures_delta.clear();
    }
}
