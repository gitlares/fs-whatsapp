//! Renderer-independent residency for decoded images. A frame is a monotonic
//! number supplied by the owner. The registry owns neither pixels nor textures.
//! It returns the keys to release so each backend can free its own resources.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Decoded pixels kept resident, in bytes. Anything the current frame drew is
/// always kept, so this only bounds what has scrolled away. A count would
/// hold a hundred small thumbnails and a hundred full photos alike.
pub(crate) const BUDGET: usize = 2 * 1024 * 1024;
/// One off-screen photo should not displace a whole strip of thumbnails.
const LARGE: usize = 1024 * 1024;

/// What an image counts against [`BUDGET`] until its decoder reports its size
/// ([`Registry::sized`]): one still loading, or one decoded by another loader
/// (GIF, WebP, SVG). Four such images fill the budget.
pub(crate) const UNSIZED: usize = 512 * 1024;

struct Entry {
    /// Frame the image was last drawn on.
    frame: u64,
    /// The backend has received the encoded bytes for this residency.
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

/// One per renderer. A decoder can keep a cheap handle without retaining
/// the renderer, and discarded keys leave this lock before any UI call.
#[derive(Clone, Default)]
pub struct Registry(Arc<Mutex<HashMap<String, Entry>>>);

impl Registry {
    fn entries(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Mark this URI as drawn, returning whether the backend needs its bytes.
    pub fn include(&self, uri: &str, frame: u64) -> bool {
        let mut entries = self.entries();
        if let Some(entry) = entries.get_mut(uri) {
            entry.frame = frame;
            return !std::mem::replace(&mut entry.registered, true);
        }
        entries.insert(uri.to_owned(), Entry::new(frame, true));
        true
    }

    /// A file drawn without a byte registration still counts against the budget.
    pub fn touch(&self, uri: &str, frame: u64) {
        let mut entries = self.entries();
        if let Some(entry) = entries.get_mut(uri) {
            entry.frame = frame;
        } else {
            entries.insert(uri.to_owned(), Entry::new(frame, false));
        }
    }

    /// A late decode must never restore an evicted image.
    pub fn sized(&self, uri: &str, bytes: usize) {
        if let Some(entry) = self.entries().get_mut(uri) {
            entry.bytes = Some(bytes);
        }
    }

    /// Remove a file and return any additional keys derived from it. The
    /// predicate compares names only, without querying the backend.
    pub fn forget(&self, uri: &str, variant: impl Fn(&str) -> bool) -> Vec<String> {
        let mut entries = self.entries();
        entries.remove(uri);
        entries
            .extract_if(|key, _| variant(key))
            .map(|(key, _)| key)
            .collect()
    }

    /// Visible and idle estimated pixel bytes, independent of the texture store.
    pub fn usage(&self, frame: u64) -> (usize, usize) {
        let (mut visible, mut idle) = (0, 0);
        for entry in self.entries().values() {
            if entry.frame == frame {
                visible += entry.cost();
            } else {
                idle += entry.cost();
            }
        }
        (visible, idle)
    }

    /// Pass zero on memory pressure. The current frame always stays resident.
    pub fn trim(&self, frame: u64, budget: usize) -> Vec<String> {
        evict(&mut self.entries(), frame, budget)
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.entries().len()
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

    #[test]
    fn a_large_photo_leaves_immediately_but_a_thumbnail_stays_warm() {
        let cache = Registry::default();
        let thumb = 64 * 64 * 4;
        for (key, size) in [("photo", LARGE), ("thumb", thumb)] {
            cache.touch(key, 0);
            cache.sized(key, size);
        }
        assert!(cache.trim(0, BUDGET).is_empty());
        assert_eq!(cache.usage(1), (0, LARGE + thumb));
        assert_eq!(cache.trim(1, BUDGET), ["photo"]);
        assert_eq!(cache.usage(1), (0, thumb));
    }

    #[test]
    fn pressure_keeps_visible_images_and_releases_old_ones() {
        let cache = Registry::default();
        cache.touch("old", 0);
        let worker = cache.clone();
        cache.touch("visible", 1);
        assert_eq!(cache.trim(1, 0), ["old"]);
        worker.sized("old", LARGE);
        assert_eq!(cache.usage(1), (UNSIZED, 0));
        assert!(cache.include("old", 1));
    }

    #[test]
    fn images_the_current_frame_drew_are_never_released() {
        let cache = Registry::default();
        let total = BUDGET / UNSIZED + 40;
        for index in 0..total {
            cache.include(&index.to_string(), 0);
        }
        assert!(cache.trim(0, BUDGET).is_empty());
        assert_eq!(cache.count(), total);
    }

    #[test]
    fn images_that_scroll_away_are_released() {
        let cache = Registry::default();
        for index in 0..BUDGET / UNSIZED + 40 {
            cache.touch(&index.to_string(), 0);
        }
        assert_eq!(cache.trim(1, BUDGET).len(), 40);
        assert_eq!(cache.usage(1), (0, BUDGET));
    }

    #[test]
    fn a_released_image_is_registered_again_when_it_comes_back() {
        let cache = Registry::default();
        cache.touch("photo", 0);
        assert!(cache.include("photo", 1));
        assert!(!cache.include("photo", 2));
        cache.touch("thumb", 3);
        assert_eq!(cache.trim(4, UNSIZED), ["photo"]);
        assert!(cache.include("photo", 4));
    }

    #[test]
    fn the_budget_counts_bytes_not_images() {
        let cache = Registry::default();
        let small = 64 * 64 * 4;
        for n in 0..12 {
            let key = n.to_string();
            cache.touch(&key, 0);
            cache.sized(&key, small);
        }
        cache.touch("new", 1);
        cache.sized("new", small * 2);
        assert!(cache.trim(2, 14 * small).is_empty());
        assert_eq!(cache.trim(2, 12 * small).len(), 2);
        assert_eq!(cache.usage(1), (2 * small, 10 * small));
    }
}
