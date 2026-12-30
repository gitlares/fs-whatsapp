//! FS Whats internals exposed for diagnostics and tests.

pub mod a11y;
pub mod account;
pub mod animation;
pub mod announcer;
pub mod app;
pub mod app_lock;
pub use fs_whats_core::archive;
pub use fs_whats_core::audio;
pub mod autostart;
pub mod backdrop;
pub use fs_whats_core::backend;
pub mod bidi;
pub use fs_whats_core::blocking;

pub use fs_whats_core::call_audio;
pub use fs_whats_core::call_diag;
pub mod call_tones;
pub use fs_whats_core::calls;
pub use fs_whats_core::camera;
#[cfg(any(test, feature = "demo"))]
pub mod demo;
pub mod diagnostics;
pub use fs_whats_core::domain;
pub mod emoji;
pub mod geo;
pub use fs_whats_core::group_admin;
pub use fs_whats_core::i18n;

pub mod image_preview;
pub use fs_whats_core::lottie;
pub mod macos;
mod mcp;
pub use mcp::stdio::run as mcp_stdio;
pub use mcp::upload::supply as mcp_upload;
pub mod swift_bridge;
// UniFFI wants its scaffolding at the crate root.
uniffi::setup_scaffolding!();
pub mod markup;
pub use fs_whats_core::mentions;
pub use fs_whats_core::model;
pub mod motion;
pub mod nav;
pub use fs_whats_core::new_group;
pub mod notify;
pub use fs_whats_core::opener;
pub use fs_whats_core::outgoing;
pub use fs_whats_core::paths;
pub use fs_whats_core::privacy;
pub use fs_whats_core::proxy;
pub mod qr;
pub use fs_whats_core::safety;
pub mod settings;
mod shared_card;
pub mod single_instance;
pub use fs_whats_core::sticker_meta;
pub mod sticker_search;
pub mod target;
pub mod theme;
pub use fs_whats_core::timestretch;

pub use fs_whats_core::transport;
mod transcript;
pub mod ui;
pub mod util;
pub mod video;
pub use fs_whats_core::video_rate;
pub use fs_whats_core::voice;
pub mod wallpaper;
