//! Releases egui's per-URI image caches for images that leave the screen.
//!
//! egui caches the bytes, the decoded pixels, and the GPU texture of every URI
//! it has loaded. It only ever evicts the textures of `.svg` files, so left
//! alone a session that scrolls through photos holds every one of them for
//! good. Each draw site registers its URI here, and [`sweep`] forgets the ones
//! above the large-image threshold once off screen. Smaller images are
//! evicted oldest first when the decoded pixel budget is exceeded.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Decoded pixels kept resident, in bytes. Anything the current frame drew is
/// always kept, so this only bounds what has scrolled away. A count would
/// hold a hundred small thumbnails and a hundred full photos alike.
const BUDGET: usize = 2 * 1024 * 1024;
/// One off-screen photo should not displace a whole strip of thumbnails.
const LARGE: usize = 1024 * 1024;

/// What an image counts against [`BUDGET`] until its decoder reports its size
/// ([`sized`]): one still loading, or one decoded by egui_extras' own loaders
/// (GIF, WebP, SVG). Four such images fill the budget.
const UNSIZED: usize = 512 * 1024;

struct Entry {
    /// Frame the image was last drawn on.
    frame: u64,
    /// Whether its bytes are registered with egui's byte loader. egui drops
    /// them once the texture is uploaded, so this is what says a later draw
    /// has to register them again.
    registered: bool,
    /// Bytes of decoded pixels, once known.
    bytes: Option<usize>,
}

impl Entry {
    fn new(frame: u64, registered: bool) -> Self {
        Self {
            frame,
            registered,
            bytes: None,
        }
    }

    fn cost(&self) -> usize {
        self.bytes.unwrap_or(UNSIZED)
    }
}

#[derive(Clone, Default)]
struct Registry(Arc<Mutex<HashMap<String, Entry>>>);

fn registry(ctx: &egui::Context) -> Registry {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Registry>(egui::Id::unique("image-cache"))
            .clone()
    })
}

/// Registers `bytes` under `uri`, and marks the image as drawn this frame.
///
/// Re-registers them after [`sweep`] has forgotten the image, or after egui
/// has dropped them once the texture was uploaded.
pub fn include(ctx: &egui::Context, uri: &str, bytes: &[u8]) {
    let frame = ctx.cumulative_frame_nr();
    let registry = registry(ctx);
    let mut entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
    let fresh = match entries.get_mut(uri) {
        Some(entry) => {
            entry.frame = frame;
            !std::mem::replace(&mut entry.registered, true)
        }
        None => {
            entries.insert(uri.to_owned(), Entry::new(frame, true));
            true
        }
    };
    drop(entries);
    if fresh {
        ctx.include_bytes(uri.to_owned(), bytes.to_vec());
    }
}

/// Marks an image URI as drawn this frame.
pub fn touch(ctx: &egui::Context, uri: &str) {
    let frame = ctx.cumulative_frame_nr();
    let registry = registry(ctx);
    let mut entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
    match entries.get_mut(uri) {
        Some(entry) => entry.frame = frame,
        None => {
            entries.insert(uri.to_owned(), Entry::new(frame, false));
        }
    }
}

/// Records how many bytes of pixels the image under `uri` decoded to, so
/// [`sweep`] can weigh it. The decoder calls this off the UI thread; an image
/// forgotten while it decoded stays forgotten.
pub fn sized(ctx: &egui::Context, uri: &str, bytes: usize) {
    let registry = registry(ctx);
    let mut entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(entry) = entries.get_mut(uri) {
        entry.bytes = Some(bytes);
    }
}

/// Forgets one image now rather than once it falls out of the resident
/// window: the info panel frees its thumbnails when it closes. A later draw
/// registers the bytes again. Forgetting a file forgets the copies of it
/// decoded at a smaller size too ([`crate::bounded_image::scaled_uri`]), so a
/// file replaced under the same name is read afresh everywhere.
pub fn forget(ctx: &egui::Context, uri: &str) {
    let scaled: Vec<String> = {
        let registry = registry(ctx);
        let mut entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
        entries.remove(uri);
        let scaled: Vec<String> = entries
            .keys()
            .filter(|key| crate::bounded_image::file_of(key) == uri && key.as_str() != uri)
            .cloned()
            .collect();
        for key in &scaled {
            entries.remove(key);
        }
        scaled
    };
    ctx.forget_image(uri);
    for key in scaled {
        ctx.forget_image(&key);
    }
}

/// Forgets the images that have not been drawn for the longest, until the
/// rest fit in the decoded pixel budget.
///
/// Images the current frame drew are never forgotten, so a frame that shows
/// more than the budget holds does not reload them on the next one.
pub fn sweep(ctx: &egui::Context) {
    trim(ctx, BUDGET);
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
    let frame = ctx.cumulative_frame_nr();
    let (mut visible, mut idle) = (0usize, 0usize);
    {
        let registry = registry(ctx);
        let entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
        for entry in entries.values() {
            if entry.frame == frame {
                visible += entry.cost();
            } else {
                idle += entry.cost();
            }
        }
    }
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

/// Under memory pressure keep only the images being displayed.
pub(crate) fn trim(ctx: &egui::Context, budget: usize) {
    let frame = ctx.cumulative_frame_nr();
    let stale: Vec<String> = {
        let registry = registry(ctx);
        let mut entries = registry.0.lock().unwrap_or_else(|p| p.into_inner());
        evict(&mut entries, frame, budget)
    };
    for uri in stale {
        ctx.forget_image(&uri);
    }
}

/// Choose displaced entries without a graphics context. Release the registry lock
/// before asking the renderer to discard their textures.
fn evict(entries: &mut HashMap<String, Entry>, frame: u64, budget: usize) -> Vec<String> {
    let mut held = 0;
    let mut stale = Vec::new();
    for (uri, _) in entries.extract_if(|_, entry| {
        if entry.frame < frame && entry.cost() >= LARGE {
            true
        } else {
            held += entry.cost();
            false
        }
    }) {
        stale.push(uri);
    }
    if held > budget {
        let mut idle: Vec<_> = entries
            .iter()
            .filter(|(_, entry)| entry.frame < frame)
            .map(|(uri, entry)| (entry.frame, uri.clone(), entry.cost()))
            .collect();
        idle.sort_unstable();
        for (_, uri, cost) in idle {
            if held <= budget {
                break;
            }
            held -= cost;
            entries.remove(&uri);
            stale.push(uri);
        }
    }
    stale
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        ctx
    }

    /// Advances the frame counter the way a repaint would.
    fn frame(ctx: &egui::Context) {
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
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
            "fs_whats::image_cache::tests::ReadyLoader"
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
    fn a_large_photo_leaves_immediately_but_a_thumbnail_stays_warm() {
        let ctx = context();
        for (index, size) in [(0, LARGE), (1, 64 * 64 * 4)] {
            include(&ctx, &uri(index), b"fixture");
            sized(&ctx, &uri(index), size);
        }
        sweep(&ctx);
        assert!(registered(&ctx, &uri(0)));
        frame(&ctx);
        sweep(&ctx);
        assert!(!registered(&ctx, &uri(0)));
        assert!(registered(&ctx, &uri(1)));
    }

    #[test]
    fn pressure_keeps_visible_images_and_releases_old_ones() {
        let ctx = context();
        include(&ctx, &uri(0), b"old");
        frame(&ctx);
        include(&ctx, &uri(1), b"visible");
        trim(&ctx, 0);
        assert!(!registered(&ctx, &uri(0)));
        assert!(registered(&ctx, &uri(1)));
        include(&ctx, &uri(0), b"restored");
        assert!(registered(&ctx, &uri(0)));
    }

    #[test]
    fn images_the_current_frame_drew_are_never_released() {
        let ctx = context();
        let total = UNSIZED_RESIDENT + 40;
        for index in 0..total {
            include(&ctx, &uri(index), b"image bytes");
        }
        // A frame that shows more images than the window holds must not drop
        // the ones it is showing right now.
        sweep(&ctx);
        for index in 0..total {
            assert!(registered(&ctx, &uri(index)), "{} was released", uri(index));
        }
    }

    #[test]
    fn images_that_scroll_away_are_released() {
        let ctx = context();
        let total = UNSIZED_RESIDENT + 40;
        for index in 0..total {
            include(&ctx, &uri(index), b"image bytes");
        }
        frame(&ctx);
        sweep(&ctx);
        let kept = (0..total)
            .filter(|index| registered(&ctx, &uri(*index)))
            .count();
        assert_eq!(
            kept, UNSIZED_RESIDENT,
            "the window should hold exactly its budget"
        );
    }

    #[test]
    fn a_released_image_is_registered_again_when_it_comes_back() {
        let ctx = context();
        for index in 0..UNSIZED_RESIDENT + 40 {
            include(&ctx, &uri(index), b"image bytes");
        }
        frame(&ctx);
        sweep(&ctx);
        // The oldest URI lost its bytes. Drawing it again must put them back,
        // because egui has no other way to resolve a `bytes://` image.
        include(&ctx, &uri(0), b"image bytes");
        assert!(registered(&ctx, &uri(0)));
    }

    /// Images are weighed by their pixels: three times as many small ones
    /// as the budget would hold unweighed all stay, and the one full-budget
    /// photo drawn before them is what goes.
    #[test]
    fn the_budget_counts_bytes_not_images() {
        let ctx = context();
        let photo = uri(9_000);
        include(&ctx, &photo, b"photo bytes");
        sized(&ctx, &photo, BUDGET);
        frame(&ctx);
        let thumbnails = UNSIZED_RESIDENT * 3;
        for index in 0..thumbnails {
            include(&ctx, &uri(index), b"image bytes");
            sized(&ctx, &uri(index), 64 * 64 * 4);
        }
        frame(&ctx);
        sweep(&ctx);
        assert!(!registered(&ctx, &photo), "the big photo off screen goes");
        let kept = (0..thumbnails)
            .filter(|index| registered(&ctx, &uri(*index)))
            .count();
        assert_eq!(kept, thumbnails, "small images all fit the budget");
    }

    #[test]
    fn offscreen_texture_budget_after_scrolling() {
        let ctx = context();
        ctx.add_image_loader(Arc::new(ReadyLoader));
        let bytes = egui::ColorImage::example().as_raw().len();
        for index in 0..160 {
            let name = uri(index);
            include(&ctx, &name, b"fixture");
            sized(&ctx, &name, bytes);
            draw(&ctx, &[name]).textures_delta.clear();
        }
        draw(&ctx, &[]).textures_delta.clear();
        let retained = registry(&ctx).0.lock().unwrap().len();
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
