//! Offline sample data for screenshots, recorded tours, and headless UI tests.

pub mod stock;
pub mod tour;

use crate::app::{App, Conversation, Presence};
use crate::backend::LinkStatus;
use crate::calls::{CallPhase, CallUpdate};
use crate::model::CallDirection;
use crate::model::{
    Chat, ChatMedia, Contact, Content, Delivery, Dialog, InfoPanel, InfoView, LinkPreview, Media,
    MediaTab, MentionRef, Message, Page, Quoted, Reaction,
};
use crate::settings::ThemeChoice;

const ME: &str = "15550001111@s.whatsapp.net";
/// Family, the sample group we run.
const FAMILY: &str = "120363098765432109@g.us";
/// A member of every sample group.
const JONAS: &str = "491701111111@s.whatsapp.net";
/// A contact in no group, offered by Add members.
const DOROTHY: &str = "12025550137@s.whatsapp.net";
/// A made-up invite link for the sample group.
const DEMO_INVITE_LINK: &str = "https://chat.whatsapp.com/DemoFamilyInvite2026";

struct Sample {
    id: &'static str,
    name: &'static str,
    minutes_ago: i64,
    unread: u32,
    pinned: bool,
    muted: bool,
    archived: bool,
    locked: bool,
    lines: &'static [(bool, &'static str)],
}

/// A small JPEG attachment preview: one of the stock pictures, by `seed`.
pub fn sample_thumbnail(seed: u32) -> Vec<u8> {
    stock::thumbnail_for(seed)
}

/// A small street-map picture standing in for a location's map preview.
fn sample_map() -> Vec<u8> {
    let (width, height) = (208u32, 120u32);
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let river = (y - (60 + (x - 104) * (x - 104) / 180)).abs() < 5;
        let park = (130..185).contains(&x) && (12..44).contains(&y);
        let road = (x - 70).abs() < 3 || (y - 88).abs() < 3 || (x + y - 190).abs() < 3;
        let street = x % 34 == 0 || y % 26 == 0;
        image::Rgb(if road {
            [250, 214, 120]
        } else if river {
            [158, 196, 230]
        } else if park {
            [190, 222, 170]
        } else if street {
            [255, 255, 255]
        } else {
            [236, 232, 222]
        })
    });
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85);
    let _ = encoder.encode_image(&image);
    bytes
}

const SAMPLES: &[Sample] = &[
    Sample {
        id: "393331234567@s.whatsapp.net",
        name: "Ada Lovelace",
        minutes_ago: 3,
        unread: 2,
        pinned: true,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (false, "Did the analytical engine build finish?"),
            (true, "Yes! It compiles on stable now, no nightly needed."),
            (
                false,
                "That is wonderful news. Send me the branch when you can.",
            ),
            (
                false,
                "Also: https://en.wikipedia.org/wiki/Analytical_engine for the bedtime reading 😄",
            ),
        ],
    },
    Sample {
        id: "120363012345678901@g.us",
        name: "Rust Berlin",
        minutes_ago: 25,
        unread: 14,
        pinned: false,
        muted: true,
        archived: false,
        locked: false,
        lines: &[
            (false, "Anyone at the meetup tonight?"),
            (true, "I'll be there around 19:00"),
            (false, "Same. Bringing the Mac demo"),
            (false, "Save me a seat 🙏"),
        ],
    },
    Sample {
        id: "441632960123@s.whatsapp.net",
        name: "Grace Hopper",
        minutes_ago: 90,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (true, "Found the bug. It was a moth."),
            (false, "Literally?"),
            (true, "Literally. Taped it into the logbook."),
        ],
    },
    Sample {
        id: "4915112345678@s.whatsapp.net",
        name: "Katherine Johnson",
        minutes_ago: 60 * 26,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (false, "Talk is cheap. Show me the code."),
            (true, "Pushed 😌"),
        ],
    },
    Sample {
        id: "120363098765432109@g.us",
        name: "Family",
        minutes_ago: 60 * 50,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (false, "Dinner on Sunday at 13:00?"),
            (true, "We'll be there"),
            (false, "Bring the good bread 🥖"),
        ],
    },
    Sample {
        id: "14155550199@s.whatsapp.net",
        name: "Margaret Hamilton",
        minutes_ago: 60 * 24 * 4,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (false, "The landing software held up."),
            (true, "Never doubted it."),
        ],
    },
    Sample {
        id: "120363011122233344@g.us",
        name: "Section 8 Berlin",
        minutes_ago: 60 * 5,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[
            (
                false,
                "*ARTIST CARE Timetable*\n\n20:00 – 21:00 @491701111111 (no pronouns)\n21:00 – 23:00 Melissa (she/they)\n23:00 – 07:00 @491703333333 (she/her)",
            ),
            (
                false,
                "We'd really appreciate if you could take 3 minutes to check out our *vision & values*. It helps set the tone for a smooth and healthy collaboration 💜\nsection8berlin.com\n\nIn the next days we will drop some more information🔥\n* Guestlist\n* Dresscode\n* Coatcheck",
            ),
        ],
    },
    Sample {
        id: "972501234567@s.whatsapp.net",
        name: "Yael",
        minutes_ago: 60 * 3,
        unread: 1,
        pinned: false,
        muted: false,
        archived: false,
        locked: true,
        lines: &[(false, "הכלב הגדול קפץ"), (true, "OK הכלב end")],
    },
    Sample {
        id: "33612345678@s.whatsapp.net",
        name: "Dentist",
        minutes_ago: 60 * 24 * 12,
        unread: 0,
        pinned: false,
        muted: false,
        archived: true,
        locked: false,
        lines: &[(false, "Reminder: your appointment is on Tuesday at 9:30.")],
    },
    Sample {
        id: "120363055566677788@newsletter",
        name: "Rust Weekly",
        minutes_ago: 60 * 8,
        unread: 0,
        pinned: false,
        muted: false,
        archived: false,
        locked: false,
        lines: &[(false, "A new client build is out.")],
    },
];

/// Builds synthetic attachment metadata for media-state and album regression tests.
fn media(mime: &str, size: u64, width: Option<u32>, height: Option<u32>) -> Media {
    Media {
        mime: mime.to_owned(),
        size,
        width,
        height,
        album: None,
        path: None,
        state: Default::default(),
    }
}

/// Generates a speech-like demo waveform.
fn demo_waveform() -> Vec<u8> {
    (0..crate::voice::BARS)
        .map(|index| {
            let t = index as f32 * 0.55;
            (18.0 + 70.0 * (t.sin() * (t * 0.37).cos()).abs()) as u8
        })
        .collect()
}

/// Synthetic mixed-direction lines for the `rtl-self` page, one message each.
///
/// They cover neutrals, numbers, brackets, embedded Latin, a repeated-letter
/// word pair, bold, a link, emoji inside Hebrew and Arabic paragraphs,
/// Arabic lam ligatures in a line long enough to wrap, and Hebrew sentences,
/// one of them with Latin and numbers in it, that wrap too.
pub const RTL_SELF_CHAT: [&str; 4] = [
    "בדיקת RTL בלבד\nסער + מירון = ❤️\nשלום ❤️ עולם\nשלום (test 123) עולם!\nשלום 12:34, מחיר 50₪.\nHello שלום עולם world ❤️\nمرحبا بالعالم ❤️ (123)\nשלום 👨‍👩‍👧‍👦 עולם",
    "שלום!\nשלום 123\nHello שלום עולם end\nאב גד בא\nשלום (עולם)\nשלום *עולם* !\nשלום https://example.com עולם",
    "إلى السطر التالي\nالله أكبر، لا بأس 🌙\nهذا نص عربي طويل يختبر ترتيب الأسطر عندما تلتف الكلمات داخل فقاعة رسالة ضيقة إلى السطر التالي",
    "הכלב הגדול קפץ מעל החתול והמשיך לרוץ לאורך כל הרחוב עד שהגיע אל הגינה השקטה שליד הבית, ושם נשכב לנוח בצל העץ\nקבענו ב-18:30 ליד ה-Central Park, אל תשכח להביא את ה-laptop ואת המטען כי הפגישה תהיה ארוכה",
];

/// Arabic with descenders, a final yeh, and marks above and below its
/// letters, typed into the fields on the `arabic-fields` page.
const ARABIC_DRAFT: &str = "ضِيقٌ جُيُوبُ غُيُومٍ";

/// Numbers inside right-to-left text on the `rtl` page: Arabic-Indic and
/// European digits, a time, and a phone number, each reading left to right.
const RTL_NUMBERS: &str = "لدي ٤٥ رسالة، الساعة ١٢:٣٠\nعندي 45 رسالة\nاتصل على +00 (00) 00000-0000";

fn message(chat: &str, id: &str, from_me: bool, timestamp: i64, content: Content) -> Message {
    Message {
        id: id.to_owned(),
        chat: chat.to_owned(),
        sender: if from_me {
            ME.to_owned()
        } else {
            chat.to_owned()
        },
        sender_name: None,
        from_me,
        timestamp,
        content,
        status: if from_me {
            Delivery::Read
        } else {
            Delivery::None
        },
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        history_order: None,
        edited: false,
        mentions: Vec::new(),
        forwarded: false,
        thumbnail: None,
    }
}

/// Writes sample attachments and generated profile pictures to disk.
fn plant_avatars(app: &mut App) {
    let dir = app.dirs.avatar_cache_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut everyone: Vec<String> = sample_ids().iter().map(|id| (*id).to_owned()).collect();
    everyone.push(ME.to_owned());
    everyone.extend(app.contacts.keys().cloned());
    for chat in &app.chats {
        everyone.extend(chat.participants.iter().cloned());
    }
    for id in everyone {
        let kind = if id.ends_with("@g.us") {
            "group"
        } else {
            "person"
        };
        let name = format!("demo-{kind}-{}.jpg", crate::util::hue(&id) as u32);
        if let Some(picture) = stock::avatar(&id) {
            app.adopt_avatar(&id, stock::save(&dir, &name, picture));
            continue;
        }
        let path = dir.join(name);
        if !path.exists() {
            let picture = painted_avatar(&id);
            if picture.save(&path).is_err() {
                continue;
            }
        }
        app.adopt_avatar(&id, path);
    }
}

/// Generates one 128-pixel id-colored profile picture, for the chats
/// without a stock one.
fn painted_avatar(id: &str) -> image::RgbImage {
    let hue = crate::util::hue(id);
    let motif = (crate::util::hue(&format!("motif-{id}")) as u32) % 4;
    let side = 128u32;
    image::RgbImage::from_fn(side, side, |px, py| {
        let x = px as f32 / side as f32;
        let y = py as f32 / side as f32;
        match motif {
            0 => {
                // Landscape.
                let sky = tint(hue, 0.35, 0.92 - y * 0.25);
                let sun = ((x - 0.68) * (x - 0.68) + (y - 0.30) * (y - 0.30)).sqrt() < 0.13;
                let near = y > 0.62 + (x - 0.30).abs() * 0.9;
                let far = y > 0.55 + (x - 0.75).abs() * 1.1;
                if near {
                    tint(hue, 0.45, 0.35)
                } else if far {
                    tint(hue, 0.40, 0.5)
                } else if sun {
                    tint(hue + 40.0, 0.55, 0.95)
                } else {
                    sky
                }
            }
            1 => {
                // Portrait silhouette.
                let head = ((x - 0.5) * (x - 0.5) + (y - 0.40) * (y - 0.40)).sqrt() < 0.17;
                let shoulders = {
                    let dx = (x - 0.5) / 0.34;
                    let dy = (y - 1.02) / 0.42;
                    dx * dx + dy * dy < 1.0
                };
                if head || shoulders {
                    tint(hue, 0.40, 0.38)
                } else {
                    tint(hue, 0.30, 0.88 - y * 0.15)
                }
            }
            2 => {
                // Overlapping circles.
                let a = ((x - 0.35) * (x - 0.35) + (y - 0.38) * (y - 0.38)).sqrt() < 0.26;
                let b = ((x - 0.66) * (x - 0.66) + (y - 0.62) * (y - 0.62)).sqrt() < 0.30;
                match (a, b) {
                    (true, true) => tint(hue + 60.0, 0.55, 0.55),
                    (true, false) => tint(hue + 30.0, 0.50, 0.70),
                    (false, true) => tint(hue - 20.0, 0.50, 0.62),
                    _ => tint(hue, 0.28, 0.90),
                }
            }
            _ => {
                // Leaf silhouette.
                let leaf = {
                    let dx = (x - 0.5) / 0.24;
                    let dy = (y - 0.48) / 0.36;
                    let lean = dx + dy * 0.5;
                    lean * lean + dy * dy < 1.0
                };
                let stem = (x - 0.52).abs() < 0.02 && y > 0.45 && y < 0.92;
                if leaf || stem {
                    tint(hue + 90.0, 0.45, 0.45)
                } else {
                    tint(hue, 0.25, 0.90 - y * 0.10)
                }
            }
        }
    })
}

/// Converts HSV to pixel color.
fn tint(hue: f32, saturation: f32, value: f32) -> image::Rgb<u8> {
    let hue = hue.rem_euclid(360.0) / 60.0;
    let chroma = value * saturation;
    let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let base = value - chroma;
    image::Rgb([
        ((r + base) * 255.0) as u8,
        ((g + base) * 255.0) as u8,
        ((b + base) * 255.0) as u8,
    ])
}

fn sample_files(app: &App) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = app.dirs.media_cache_dir();
    let photo = stock::save_photo(&dir, stock::SPACEWALK);
    let sticker = stock::save(&dir, "demo-sticker.webp", stock::ANIMATED_STICKER);
    (photo, sticker)
}

/// Loads the sample account and opens its first chat.
pub fn populate(app: &mut App) {
    app.backend.set_offline(true);
    // With no backend to answer them, the interface's commands are answered
    // here instead.
    app.backend.record_demo_commands();
    // Demo mode has no backend to handle downloads.
    app.account_mut().settings.auto_download = false;
    app.link = LinkStatus::Connected;
    app.blocklist.ids = Some(Default::default());
    app.me = Some(ME.to_owned());
    app.me_name = Some("Carmine".to_owned());
    app.chats.clear();
    app.conversations.clear();
    let now = crate::util::now();
    let group_members = [
        ("491701111111@s.whatsapp.net", "Jonas"),
        ("491702222222@s.whatsapp.net", "Mira"),
        ("491703333333@s.whatsapp.net", "Tom"),
    ];
    for (id, name) in group_members {
        app.contacts.insert(
            id.to_owned(),
            Contact {
                id: id.to_owned(),
                full_name: Some(name.to_owned()),
                first_name: None,
                push_name: None,
                saved: false,
            },
        );
    }
    // Include a contact without a chat for search results.
    app.contacts.insert(
        "12025550137@s.whatsapp.net".to_owned(),
        Contact {
            id: "12025550137@s.whatsapp.net".to_owned(),
            full_name: Some("Dorothy Vaughan".to_owned()),
            first_name: None,
            push_name: None,
            saved: false,
        },
    );
    for sample in SAMPLES {
        let mut chat = Chat::new(sample.id.to_owned(), sample.name.to_owned());
        chat.last_activity = now - sample.minutes_ago * 60;
        chat.unread = sample.unread;
        // Two favorites, in the phone's order rather than by recency.
        chat.favorite = matches!(sample.name, "Ada Lovelace" | "Margaret Hamilton");
        chat.favorite_position = u32::from(sample.name == "Ada Lovelace");
        // One chat carries the empty dot, so the sample shows both marks.
        chat.marked_unread = sample.name == "Grace Hopper";
        chat.pinned = sample.pinned;
        chat.pinned_at = if sample.pinned {
            (now - sample.minutes_ago * 60) * 1000
        } else {
            0
        };
        chat.muted_until = sample.muted.then_some(0);
        chat.archived = sample.archived;
        chat.locked = sample.locked;
        // Someone in Rust Berlin mentioned us among its unread messages.
        if sample.name == "Rust Berlin" {
            chat.unread_mention = Some(format!("{}-2", sample.id));
        }
        let mut conversation = Conversation {
            complete: true,
            requested: true,
            // Demo mode has no phone connection.
            phone_exhausted: true,
            ..Default::default()
        };
        let count = sample.lines.len() as i64;
        for (index, (from_me, text)) in sample.lines.iter().enumerate() {
            let timestamp = chat.last_activity - (count - index as i64 - 1) * 60 * 7;
            let mut row = message(
                sample.id,
                &format!("{}-{index}", sample.id),
                *from_me,
                timestamp,
                Content::text(*text),
            );
            if chat.is_group() && !from_me {
                let (sender, name) = group_members[index % group_members.len()];
                row.sender = sender.to_owned();
                row.sender_name = Some(name.to_owned());
                row.mentions = group_members
                    .iter()
                    .map(|(id, _)| MentionRef {
                        user: id.split('@').next().unwrap_or_default().to_owned(),
                        id: (*id).to_owned(),
                    })
                    .collect();
            }
            conversation.messages.push(row);
        }
        if chat.is_group() {
            chat.participants = group_members
                .iter()
                .map(|(id, _)| (*id).to_owned())
                .chain(std::iter::once(ME.to_owned()))
                .collect();
            chat.read_only = sample.name == "Section 8 Berlin";
            // Rust Berlin lets every member edit its info, Family is locked
            // but we are an admin, and Section 8 Berlin is locked for us.
            chat.info_locked = Some(sample.name != "Rust Berlin");
            chat.admin = sample.name == "Family";
            // Family is ours to run, with Mira as a second admin; Rust Berlin
            // lets its members add people and share its link; Section 8
            // Berlin is Tom's announcement group.
            chat.group_settings = Some(match sample.name {
                "Family" => crate::model::GroupSettings {
                    approval: true,
                    admins: vec![ME.to_owned(), group_members[1].0.to_owned()],
                    super_admins: vec![ME.to_owned()],
                    ..Default::default()
                },
                "Rust Berlin" => crate::model::GroupSettings {
                    members_add: true,
                    members_share_link: true,
                    admins: vec![group_members[0].0.to_owned()],
                    super_admins: vec![group_members[0].0.to_owned()],
                    ..Default::default()
                },
                _ => crate::model::GroupSettings {
                    announce: true,
                    admins: vec![group_members[2].0.to_owned()],
                    super_admins: vec![group_members[2].0.to_owned()],
                    ..Default::default()
                },
            });
            chat.group_description = Some(if sample.name == "Rust Berlin" {
                "Rust meetups in Berlin 🦀\nShare projects, ask questions, and help each other learn.\nNext meetup: Thursday at 19:00.".to_owned()
            } else {
                String::new()
            });
        }
        chat.last = conversation
            .messages
            .last()
            .map(|last| crate::model::LastMessage {
                labelled: last.content.labelled(),
                from_me: last.from_me,
                sender: last.sender.clone(),
                sender_name: last.sender_name.clone(),
                summary: last.summary(),
                full: last.content.full_summary(),
                status: last.status,
            });
        app.conversations.insert(sample.id.to_owned(), conversation);
        app.chats.push(chat);
    }

    plant_avatars(app);
    // Cover every supported bubble type in the first chat.
    let (photo, sticker) = sample_files(app);
    let ada = SAMPLES[0].id;
    let base = app.chats[0].last_activity;
    let older = base - 60 * 60 * 30;
    // Put representative messages at the end for screenshots.
    let latest = vec![
        {
            let mut row = message(
                ada,
                "ada-photo",
                false,
                base + 30,
                Content::Image {
                    motion: None,
                    caption: Some("The difference engine, finally assembled".into()),
                    media: media(
                        "image/jpeg",
                        1_843_201,
                        Some(stock::ENGINE.width),
                        Some(stock::ENGINE.height),
                    ),
                },
            );
            row.thumbnail = Some(stock::thumbnail(stock::ENGINE));
            row.reactions.push(Reaction {
                sender: ME.into(),
                from_me: true,
                emoji: "❤️".into(),
            });
            row.reactions.push(Reaction {
                sender: ada.into(),
                from_me: false,
                emoji: "😂".into(),
            });
            row
        },
        message(
            ada,
            "ada-doc",
            true,
            base + 60,
            Content::Document {
                media: media("application/pdf", 482_113, None, None),
                file_name: "Notes on the Engine.pdf".into(),
                caption: None,
                pages: Some(12),
            },
        ),
        {
            let mut row = message(
                ada,
                "ada-voice",
                false,
                base + 90,
                Content::Audio {
                    media: media("audio/ogg; codecs=opus", 71_002, None, None),
                    seconds: Some(42),
                    voice_note: true,
                    waveform: demo_waveform(),
                },
            );
            // The reply below says it was heard.
            row.status = Delivery::Played;
            row
        },
        message(
            ada,
            "you-voice",
            true,
            base + 95,
            Content::Audio {
                media: media("audio/ogg; codecs=opus", 24_113, None, None),
                seconds: Some(11),
                voice_note: true,
                waveform: demo_waveform(),
            },
        ),
        {
            let mut row = message(
                ada,
                "ada-reply",
                true,
                base + 120,
                Content::text("Listened, agreed on *all three* points."),
            );
            row.quoted = Some(Quoted {
                labelled: None,
                chat: None,
                id: "ada-voice".into(),
                sender: ada.into(),
                sender_name: Some("Ada Lovelace".into()),
                summary: "Voice message (0:42)".into(),
                mentions: Vec::new(),
            });
            row.edited = true;
            row.status = Delivery::Delivered;
            row
        },
        {
            let mut row = message(
                ada,
                "ada-link",
                true,
                base + 150,
                Content::Text {
                    text: "btw I made my own Spotify app from scratch! https://spotifast.rocks/".into(),
                    preview: Some(LinkPreview {
                        url: "https://spotifast.rocks/".into(),
                        title: Some("spotifast.rocks".into()),
                        description: Some("Spotify, native and fast. A lightweight Spotify client written in Rust.".into()),
                    }),
                },
            );
            row.thumbnail = Some(stock::thumbnail(stock::SPOTIFAST));
            row
        },
    ];
    let extra = vec![
        {
            let mut row = message(
                ada,
                "ada-video",
                true,
                older + 60,
                Content::Video {
                    caption: None,
                    media: media("video/mp4", 820_000, Some(1280), Some(720)),
                    seconds: Some(5),
                    gif: false,
                    note: false,
                },
            );
            row.thumbnail = Some(stock::thumbnail(stock::LAUNCH));
            row
        },
        message(
            ada,
            "ada-format",
            false,
            older + 60 * 16,
            Content::text(
                "_Reading list_ for the weekend:\n* ~Babbage's memoirs~ done\n* `sketch.rs` from the repo\n> and the essay you sent 🙏\nMail me at ada@analytical.engine or see engine.rocks",
            ),
        ),
        message(
            ada,
            "ada-emoji",
            true,
            older + 60 * 17,
            Content::text("😂🎉"),
        ),
        {
            let mut row = message(
                ada,
                "ada-tall",
                false,
                older + 60 * 18,
                Content::Image {
                    motion: None,
                    caption: None,
                    media: media(
                        "image/jpeg",
                        stock::SPACEWALK.bytes.len() as u64,
                        Some(stock::SPACEWALK.width),
                        Some(stock::SPACEWALK.height),
                    ),
                },
            );
            row.forwarded = true;
            if let Content::Image { media, .. } = &mut row.content {
                media.path = Some(photo.clone());
            }
            row
        },
        {
            let mut row = message(
                ada,
                "ada-sticker",
                true,
                older + 60 * 19,
                Content::Sticker {
                    media: media(
                        "image/webp",
                        stock::ANIMATED_STICKER.len() as u64,
                        Some(256),
                        Some(256),
                    ),
                    animated: true,
                    audio: None,
                },
            );
            if let Content::Sticker { media, .. } = &mut row.content {
                media.path = Some(sticker.clone());
            }
            row
        },
        {
            let mut row = message(
                ada,
                "ada-audio-sticker",
                false,
                older + 60 * 19 + 30,
                Content::Sticker {
                    media: media(
                        "image/webp",
                        stock::ANIMATED_STICKER.len() as u64,
                        Some(256),
                        Some(256),
                    ),
                    animated: false,
                    audio: Some(Default::default()),
                },
            );
            if let Content::Sticker { media, .. } = &mut row.content {
                media.path = Some(sticker.clone());
            }
            row
        },
        message(
            ada,
            "ada-location",
            false,
            older + 60 * 20,
            Content::Location {
                latitude: 51.5237,
                longitude: -0.1585,
                name: Some("Ada's place".into()),
                address: Some("12 St James's Square, London".into()),
            },
        ),
        {
            let mut row = message(
                ada,
                "ada-live",
                false,
                older + 60 * 21,
                Content::LiveLocation {
                    latitude: 51.5074,
                    longitude: -0.1278,
                    accuracy_m: Some(24),
                    speed_mps: Some(1.4),
                    heading_deg: Some(90),
                    sequence: 1,
                    ended: false,
                    updated: 0,
                    newer_on_phone: false,
                },
            );
            row.thumbnail = Some(sample_map());
            row
        },
        // A photo sent to be viewed once, which opens only on the phone.
        message(
            ada,
            "ada-view-once",
            false,
            older + 60 * 22,
            Content::PhoneOnly {
                view_once: true,
                live_location: false,
                once: Some(crate::model::OnceMedia::Photo),
            },
        ),
        message(ada, "ada-deleted", false, older + 60 * 25, Content::Revoked),
    ];
    let conversation = app.conversations.get_mut(ada).expect("sample chat");
    conversation.messages.splice(0..0, extra);
    conversation.messages.extend(latest);

    // Cover a group image, mentioned reply, and poll.
    let group = SAMPLES[1].id;
    let group_base = app.chats[1].last_activity;
    let (jonas, mira, tom) = (group_members[0], group_members[1], group_members[2]);
    let group_extra = vec![
        {
            let mut row = message(
                group,
                "group-photo",
                false,
                group_base + 60,
                Content::Image {
                    motion: None,
                    caption: Some("Tonight's venue, doors at 18:30".into()),
                    media: media(
                        "image/jpeg",
                        1_204_551,
                        Some(stock::VENUE.width),
                        Some(stock::VENUE.height),
                    ),
                },
            );
            row.sender = tom.0.to_owned();
            row.sender_name = Some(tom.1.to_owned());
            row.thumbnail = Some(stock::thumbnail(stock::VENUE));
            row.reactions.push(Reaction {
                sender: jonas.0.into(),
                from_me: false,
                emoji: "🔥".into(),
            });
            row.reactions.push(Reaction {
                sender: mira.0.into(),
                from_me: false,
                emoji: "🏆".into(),
            });
            row.reactions.push(Reaction {
                sender: ME.into(),
                from_me: true,
                emoji: "🔥".into(),
            });
            row
        },
        {
            let mut row = message(
                group,
                "group-reply",
                false,
                group_base + 120,
                Content::text(format!(
                    "@{} will do, front row",
                    jonas.0.split('@').next().unwrap_or_default()
                )),
            );
            row.sender = mira.0.to_owned();
            row.sender_name = Some(mira.1.to_owned());
            row.quoted = Some(Quoted {
                labelled: None,
                chat: None,
                id: format!("{group}-3"),
                sender: jonas.0.into(),
                sender_name: Some(jonas.1.into()),
                summary: "Save me a seat 🙏".into(),
                mentions: Vec::new(),
            });
            row.mentions = vec![MentionRef {
                user: jonas.0.split('@').next().unwrap_or_default().to_owned(),
                id: jonas.0.to_owned(),
            }];
            row
        },
        {
            let mut row = message(
                group,
                "group-everyone",
                true,
                group_base + 165,
                Content::text("Heading over @all"),
            );
            row.mentions = vec![crate::mentions::everyone_ref()];
            row
        },
        message(
            group,
            "group-poll",
            true,
            group_base + 180,
            Content::Poll {
                question: "Pizza after the talks?".into(),
                state: crate::model::PollState {
                    selectable: 1,
                    counts: vec![3, 2, 0],
                    selected: vec![0],
                    voters: 5,
                    can_vote: true,
                    history_complete: true,
                    ..Default::default()
                },
                options: vec!["Yes".into(), "Only if it's Neapolitan".into(), "No".into()],
            },
        ),
    ];
    app.conversations
        .get_mut(group)
        .expect("sample group")
        .messages
        .extend(group_extra);

    // Sync chat-row previews with each conversation's last message.
    // chats and conversations live on Account; Deref would treat a joint
    // borrow as one exclusive lock, so the previews are collected first.
    let previews: Vec<(crate::model::ChatId, i64, crate::model::LastMessage)> = app
        .chats
        .iter()
        .filter_map(|chat| {
            app.conversations
                .get(&chat.id)
                .and_then(|conversation| conversation.messages.last())
                .map(|last| {
                    (
                        chat.id.clone(),
                        last.timestamp,
                        crate::model::LastMessage {
                            labelled: last.content.labelled(),
                            from_me: last.from_me,
                            sender: last.sender.clone(),
                            sender_name: last.sender_name.clone(),
                            summary: last.summary(),
                            full: last.content.full_summary(),
                            status: last.status,
                        },
                    )
                })
        })
        .collect();
    for (id, activity, last) in previews {
        if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == id) {
            chat.last_activity = activity;
            chat.last = Some(last);
        }
    }
    app.typing.insert(
        SAMPLES[1].id.to_owned(),
        vec![(
            group_members[1].0.to_owned(),
            crate::model::ChatActivity::Typing,
            std::time::Instant::now(),
        )],
    );
    app.presence.insert(
        ada.to_owned(),
        Presence {
            online: true,
            last_seen: None,
        },
    );
    app.open_chat = Some(ada.to_owned());
    // Mark the open chat as read.
    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == ada) {
        chat.unread = 0;
    }
    // The privacy rows read like a linked account, so the sample shows them
    // filled instead of disabled.
    app.account_privacy = crate::privacy::Snapshot::demo();
    // The storage rows read like a cache in use, not an empty one.
    app.storage_stats = Some(crate::model::StorageStats {
        images: 12,
        image_bytes: 8_388_608,
        videos: 3,
        video_bytes: 25_165_824,
        stickers: 18,
        sticker_bytes: 2_097_152,
        other: 4,
        other_bytes: 524_288,
    });
    app.scroll_to_bottom = true;
    app.focus_composer = false;
}

/// Names of documents Ada sends that share their long start, as a
/// supplier's price lists do; the last is too long even for two lines.
pub(crate) const LONG_DOCUMENT_NAMES: [&str; 3] = [
    "Winter 2027 price list, World of Toys catalogue (A).pdf",
    "Winter 2027 price list, World of Toys catalogue (B).pdf",
    "Winter 2027 price list, World of Toys catalogue, wholesale terms, delivery calendar and the full list of discontinued items (C).pdf",
];

/// Ada sends documents whose long names share their start.
fn long_document_names_sample(app: &mut App) {
    let id = SAMPLES[0].id;
    let Some(conversation) = app.conversations.get_mut(id) else {
        return;
    };
    let Some(last) = conversation.messages.last().cloned() else {
        return;
    };
    for (index, name) in LONG_DOCUMENT_NAMES.iter().enumerate() {
        let mut row = last.clone();
        row.id = format!("ada-price-list-{index}");
        row.from_me = false;
        row.sender = id.into();
        row.quoted = None;
        row.reactions.clear();
        row.mentions.clear();
        row.thumbnail = None;
        row.edited = false;
        row.forwarded = false;
        row.timestamp += 60 * (index as i64 + 1);
        row.content = crate::model::Content::Document {
            media: media("application/pdf", 123_400 + index as u64 * 400, None, None),
            file_name: (*name).into(),
            caption: None,
            pages: None,
        };
        conversation.messages.push(row);
    }
    let Some(last) = conversation.messages.last().cloned() else {
        return;
    };
    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == id) {
        chat.last_activity = last.timestamp;
        chat.last = Some(crate::model::LastMessage {
            labelled: last.content.labelled(),
            from_me: last.from_me,
            sender: last.sender.clone(),
            sender_name: last.sender_name.clone(),
            summary: last.summary(),
            full: last.content.full_summary(),
            status: last.status,
        });
    }
    app.scroll_to_bottom = true;
}

/// A WhatsApp sticker pack shared by Ada, and with `open`, its stickers in
/// the dialog that adds it.
fn shared_pack_sample(app: &mut App, open: bool) {
    let id = SAMPLES[0].id;
    let Some(conversation) = app.conversations.get_mut(id) else {
        return;
    };
    let Some(mut row) = conversation.messages.last().cloned() else {
        return;
    };
    row.id = "ada-pack".into();
    row.from_me = false;
    row.sender = id.into();
    row.quoted = None;
    row.reactions.clear();
    row.content = crate::model::Content::StickerPack {
        name: "Ducks".into(),
        publisher: "Ada Lovelace".into(),
        count: 6,
        caption: None,
    };
    conversation.messages.push(row);
    app.scroll_to_bottom = true;
    if open {
        sticker_sample(app, crate::model::StickerShelf::Recent, "");
        app.picker = None;
        let ducks = app.sticker_packs.first().cloned();
        app.sticker_preview = ducks.map(|pack| (pack, "Ada Lovelace".to_owned()));
        app.dialog = Some(Dialog::StickerPack);
    }
}

/// Opens the sticker tab on `shelf` with stock and emoji stickers tagged the
/// way WhatsApp tags them, a Signal-style pack, and a pack made here.
fn sticker_sample(app: &mut App, shelf: crate::model::StickerShelf, search: &str) {
    let dir = app.dirs.media_cache_dir().join("demo-stickers");
    let _ = std::fs::create_dir_all(&dir);
    let make = |character: char| -> Option<std::path::PathBuf> {
        let path = dir.join(format!("{:x}.webp", character as u32));
        if let Some(sticker) = stock::sticker(character) {
            // A captioned stock sticker, tagged with its emoji as WhatsApp's are.
            let info = crate::sticker_meta::StickerInfo {
                emojis: vec![character.to_string()],
                ..Default::default()
            };
            let tagged = crate::sticker_meta::write(sticker, &info)?;
            return Some(stock::save(
                &dir,
                &format!("{:x}.webp", character as u32),
                &tagged,
            ));
        }
        if !path.exists() {
            let emoji = tour::media::emoji_image(character, 150).ok()?;
            let mut tile = image::RgbaImage::new(192, 192);
            image::imageops::overlay(&mut tile, &emoji, 21, 21);
            let mut webp = Vec::new();
            image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
                .encode(&tile, 192, 192, image::ExtendedColorType::Rgba8)
                .ok()?;
            let info = crate::sticker_meta::StickerInfo {
                emojis: vec![character.to_string()],
                ..Default::default()
            };
            std::fs::write(&path, crate::sticker_meta::write(&webp, &info)?).ok()?;
        }
        Some(path)
    };
    let set = |characters: &str| -> Vec<std::path::PathBuf> {
        characters.chars().filter_map(&make).collect()
    };
    app.picker = Some(crate::model::PickerTab::Stickers);
    app.stickers = set("🤣🐸🚀🙅🥱🐶🦉🎉🔥");
    app.stickers_saved = set("❤😍🤣🐱");
    app.stickers_received = set("🐶🌮🎈🦄");
    let ducks = set("🦆🐤🐣🐥🦢🪿");
    let local = set("☕🌅🌻");
    app.sticker_packs = vec![
        crate::model::StickerPack {
            name: "Ducks".to_owned(),
            dir: app.dirs.media_cache_dir().join("Ducks"),
            stickers: ducks,
            local: false,
        },
        crate::model::StickerPack {
            name: "Bom dia".to_owned(),
            dir: app.dirs.media_cache_dir().join("Bom dia"),
            stickers: local,
            local: true,
        },
    ];
    app.sticker_emojis = app
        .stickers
        .iter()
        .chain(&app.stickers_saved)
        .chain(&app.stickers_received)
        .chain(app.sticker_packs.iter().flat_map(|pack| &pack.stickers))
        .filter_map(|path| {
            let emojis = crate::sticker_meta::emojis(&std::fs::read(path).ok()?);
            Some((path.clone(), emojis))
        })
        .collect();
    app.stickers_pending = false;
    app.sticker_shelf = shelf;
    app.sticker_search = search.to_owned();
}

/// Opens the sample group with an own reply quoting another member, beside
/// the member's reply quoting a third.
fn quote_sample(app: &mut App) {
    let group = SAMPLES[1].id;
    app.open_chat = Some(group.to_owned());
    let Some(conversation) = app.conversations.get_mut(group) else {
        return;
    };
    let quoted = conversation
        .messages
        .iter()
        .position(|row| row.id == "group-reply");
    if let Some(index) = quoted {
        let original = &conversation.messages[index];
        let (sender, sender_name) = (original.sender.clone(), original.sender_name.clone());
        // The quoted reply mentions Jonas, so the quote names him too.
        let (summary, mentions) = (original.summary(), original.mentions.clone());
        let mut reply = message(
            group,
            "quote-own",
            true,
            original.timestamp + 30,
            Content::text("See you there!"),
        );
        reply.quoted = Some(Quoted {
            labelled: None,
            chat: None,
            id: "group-reply".into(),
            sender,
            sender_name,
            summary,
            mentions,
        });
        conversation.messages.insert(index + 1, reply);
    }
}

/// Incoming and outgoing replies with text, a sticker, a GIF and a round video.
fn media_reply_sample(app: &mut App, only_kind: Option<&str>) {
    let chat = SAMPLES[0].id;
    let now = crate::util::now();
    let (_, sticker) = sample_files(app);
    let quoted = Quoted {
        labelled: None,
        chat: None,
        id: "reply-original".into(),
        sender: chat.into(),
        sender_name: Some("Ada Lovelace".into()),
        summary: "See you at the launch!".into(),
        mentions: Vec::new(),
    };
    let mut rows = vec![message(
        chat,
        &quoted.id,
        false,
        now - 300,
        Content::text(&quoted.summary),
    )];
    for (kind, content) in [
        ("text", Content::text("Looking forward to it!")),
        (
            "sticker",
            Content::Sticker {
                media: Media {
                    path: Some(sticker),
                    ..media(
                        "image/webp",
                        stock::ANIMATED_STICKER.len() as u64,
                        Some(256),
                        Some(256),
                    )
                },
                animated: true,
                audio: None,
            },
        ),
        (
            "gif",
            Content::Video {
                caption: None,
                media: media("video/mp4", 820_000, Some(320), Some(180)),
                seconds: Some(5),
                gif: true,
                note: false,
            },
        ),
        (
            "round-video",
            Content::Video {
                caption: None,
                media: media("video/mp4", 820_000, Some(256), Some(256)),
                seconds: Some(5),
                gif: false,
                note: true,
            },
        ),
    ] {
        if only_kind.is_some_and(|selected| selected != kind && kind != "text") {
            continue;
        }
        for own in [false, true] {
            let id = format!("reply-{kind}-{own}");
            let mut row = message(chat, &id, own, now - 60, content.clone());
            row.quoted = Some(quoted.clone());
            if matches!(row.content, Content::Video { .. }) {
                row.thumbnail = Some(stock::thumbnail(stock::LAUNCH));
            }
            rows.push(row);
        }
    }
    if let Some(chat) = app.chats.iter_mut().find(|entry| entry.id == chat) {
        let last = rows.last().unwrap();
        chat.last_activity = last.timestamp;
        chat.last = Some(crate::model::LastMessage {
            labelled: last.content.labelled(),
            from_me: last.from_me,
            sender: last.sender.clone(),
            sender_name: last.sender_name.clone(),
            summary: last.summary(),
            full: last.content.full_summary(),
            status: last.status,
        });
    }
    app.conversations.get_mut(chat).unwrap().messages = rows;
    app.open_chat = Some(chat.into());
    app.typing.clear();
    app.scroll_to_bottom = true;
}

/// A chat with Meta AI: a question and a rich reply, drawn as the text the
/// worker makes of it (#253).
fn meta_ai_sample(app: &mut App) {
    let id = "15550100000@s.whatsapp.net";
    let now = crate::util::now();
    let question = message(
        id,
        "meta-ai-question",
        true,
        now - 60,
        Content::text("How do I reverse a string in Rust?"),
    );
    let mut reply = message(
        id,
        "meta-ai-reply",
        false,
        now,
        Content::text(
            "Collect its characters in reverse order:\n\n```\nlet reversed: String = text.chars().rev().collect();\n```\n\nMethod | Handles\nchars().rev() | Unicode scalar values\ngraphemes(true).rev() | Combined emoji and accents",
        ),
    );
    reply.quoted = Some(Quoted {
        labelled: None,
        chat: None,
        id: "meta-ai-question".into(),
        sender: ME.into(),
        sender_name: None,
        summary: "How do I reverse a string in Rust?".into(),
        mentions: Vec::new(),
    });
    let mut chat = Chat::new(id.into(), "Meta AI".into());
    chat.last_activity = now;
    chat.last = Some(crate::model::LastMessage {
        labelled: reply.content.labelled(),
        from_me: false,
        sender: reply.sender.clone(),
        sender_name: None,
        summary: reply.summary(),
        full: reply.content.full_summary(),
        status: reply.status,
    });
    app.chats.insert(0, chat);
    app.conversations.entry(id.into()).or_default().messages = vec![question, reply];
    app.open_chat = Some(id.into());
}

/// A Recent shelf of animated stickers, more frames than the animation cache
/// holds at once, for the picker's paused tiles (#165).
fn animated_sticker_sample(app: &mut App) {
    sticker_sample(app, crate::model::StickerShelf::Recent, "");
    let dir = app.dirs.media_cache_dir().join("demo-stickers");
    let make = |character: char| -> Option<std::path::PathBuf> {
        let path = dir.join(format!("{:x}-bounce.webp", character as u32));
        if !path.exists() {
            let emoji = tour::media::emoji_image(character, 132).ok()?;
            let mut encoder = webp_animation::Encoder::new((192, 192)).ok()?;
            let frames = 30;
            for index in 0..frames {
                let phase = index as f32 / frames as f32 * std::f32::consts::TAU;
                let lift = (phase.sin().abs() * 28.0) as i64;
                let mut tile = image::RgbaImage::new(192, 192);
                image::imageops::overlay(&mut tile, &emoji, 30, 44 - lift);
                encoder.add_frame(&tile, index * 50).ok()?;
            }
            let webp = encoder.finalize(frames * 50).ok()?;
            std::fs::write(&path, &*webp).ok()?;
        }
        Some(path)
    };
    let animated: Vec<_> = "😂🐸🎉👋😎🚀🥳🙏🔥❤😍🤣🐱🦆🐤🐣🐥🦢☕🌅🌻💃🕺🎈🎂"
        .chars()
        .filter_map(make)
        .collect();
    app.stickers = animated.into_iter().chain(app.stickers.clone()).collect();
}

/// Applies the UI state selected by `--demo-page`.
fn interactive_sample(app: &mut App, with_image: bool) {
    use crate::model::{InteractiveButton, InteractiveCard};
    let id = SAMPLES[0].id;
    let now = crate::util::now();
    let body = if with_image {
        "A little more room for your day. 🌤️\n\nExplore the new *Cedar Mobile* plans, with more data for the things you enjoy."
    } else {
        "Hi! Our *creative workshop* starts tonight at 19:00. 🎨\n\nWe saved a few free places for this session. Choose an option below to find out more."
    };
    let labels = if with_image {
        ["View plans", "Maybe later", "Stop messages"]
    } else {
        ["Tell me more", "Send the invitation", "Stop messages"]
    };
    let mut picture = with_image.then(|| media("image/jpeg", 48_000, Some(900), Some(1200)));
    if let Some(picture) = &mut picture {
        picture.path = Some(sample_files(app).0);
    }
    let text = std::iter::once(body.to_owned())
        .chain(labels.iter().map(|label| format!("• {label}")))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut messages = vec![message(
        id,
        "interactive-card",
        false,
        now - 180,
        Content::Interactive {
            text,
            card: Some(Box::new(InteractiveCard {
                body: body.into(),
                buttons: labels
                    .iter()
                    .map(|label| InteractiveButton {
                        label: (*label).into(),
                        url: None,
                        action: crate::model::InteractiveAction::Reply,
                    })
                    .collect(),
                image: picture,
                needs_phone: false,
                ..Default::default()
            })),
        },
    )];
    let mut reply = message(
        id,
        "interactive-reply",
        true,
        now - 120,
        Content::Interactive {
            text: labels[0].into(),
            card: None,
        },
    );
    reply.quoted = Some(Quoted {
        labelled: None,
        chat: None,
        id: "interactive-card".into(),
        sender: id.into(),
        sender_name: Some("Cedar Studio".into()),
        summary: body.lines().next().unwrap().into(),
        mentions: Vec::new(),
    });
    messages.push(reply);
    messages.push(message(
        id,
        "interactive-link",
        false,
        now - 60,
        Content::Interactive {
            text: "Here are all the details.\n\n• Visit our website".into(),
            card: Some(Box::new(InteractiveCard {
                body: "Here are all the details.".into(),
                buttons: vec![InteractiveButton {
                    label: "Visit our website".into(),
                    url: Some("https://example.com/".into()),
                    action: crate::model::InteractiveAction::Unavailable,
                }],
                ..Default::default()
            })),
        },
    ));
    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == id) {
        chat.name = "Cedar Studio".into();
        let last = messages.last().unwrap();
        chat.last_activity = last.timestamp;
        chat.last = Some(crate::model::LastMessage {
            labelled: last.content.labelled(),
            from_me: last.from_me,
            sender: last.sender.clone(),
            sender_name: None,
            summary: last.summary(),
            full: last.content.full_summary(),
            status: last.status,
        });
    }
    app.conversations.get_mut(id).unwrap().messages = messages;
    app.open_chat = Some(id.into());
    app.typing.clear();
    app.scroll_to_bottom = true;
}

/// `count` archived chats with an unread message each, besides the sample's
/// own archived chat.
fn archived_unread_sample(app: &mut App, count: u32) {
    for index in 1..=count {
        let mut chat = crate::model::Chat::new(
            format!("archived-sample-{index}@g.us"),
            format!("Archived group {index}"),
        );
        chat.archived = true;
        chat.unread = 1;
        chat.last_activity = 1;
        app.chats.push(chat);
    }
}

/// The first chat with only its last two messages: a conversation shorter
/// than the view, which sits at its bottom.
fn short_chat_sample(app: &mut App) {
    let id = SAMPLES[0].id;
    let conversation = app.conversations.get_mut(id).unwrap();
    let keep = conversation.messages.len().saturating_sub(2);
    conversation.messages.drain(..keep);
    conversation.complete = true;
    app.open_chat = Some(id.into());
    app.typing.clear();
    app.scroll_to_bottom = true;
}

fn interactive_actions_sample(app: &mut App) {
    use crate::model::{InteractiveAction, InteractiveButton, InteractiveCard, InteractiveOption};
    interactive_sample(app, false);
    let source = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages[0];
    let body =
        "Your *creative workshop* is ready. 🎨\n\nChoose a session or copy your invitation code.";
    let buttons = vec![
        InteractiveButton {
            label: "Tell me more".into(),
            url: None,
            action: InteractiveAction::Reply,
        },
        InteractiveButton {
            label: "Choose a session".into(),
            url: None,
            action: InteractiveAction::Select(vec![
                InteractiveOption {
                    section: "Available sessions".into(),
                    title: "Morning ☀️".into(),
                    description: "Tuesday at 10:00. Bring your sketchbook.".into(),
                },
                InteractiveOption {
                    section: "Available sessions".into(),
                    title: "Evening 🎨".into(),
                    description: "Tuesday at 19:00. Materials included.".into(),
                },
            ]),
        },
        InteractiveButton {
            label: "Copy invitation code".into(),
            url: None,
            action: InteractiveAction::Copy("CEDAR20".into()),
        },
        InteractiveButton {
            label: "Open registration form".into(),
            url: None,
            action: InteractiveAction::Unavailable,
        },
    ];
    source.content = Content::Interactive {
        text: std::iter::once(body.to_owned())
            .chain(buttons.iter().map(|b| format!("• {}", b.label)))
            .collect::<Vec<_>>()
            .join("\n\n"),
        card: Some(Box::new(InteractiveCard {
            body: body.into(),
            buttons,
            ..Default::default()
        })),
    };
    if let Some(quote) = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages[1].quoted {
        quote.summary = body.lines().next().unwrap().into();
    }
}

fn interactive_list_sample(app: &mut App) {
    interactive_actions_sample(app);
    let row = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages[0];
    let Content::Interactive {
        text,
        card: Some(card),
    } = &mut row.content
    else {
        return;
    };
    card.body = "Creative workshops\n\nFind a session that works for you.".into();
    card.buttons = vec![crate::model::InteractiveButton {
        label: "Browse sessions".into(),
        url: None,
        action: crate::model::InteractiveAction::Select(
            [
                (
                    "Drawing",
                    "Sketchbook morning ☀️",
                    "An easy start, materials included",
                ),
                (
                    "Drawing",
                    "Evening illustration",
                    "Bring your favourite ideas",
                ),
                (
                    "Photography",
                    "A walk in the city",
                    "Discover new ways to see familiar places",
                ),
                (
                    "Photography",
                    "Studio portraits",
                    "Light, composition and a little practice",
                ),
            ]
            .into_iter()
            .map(
                |(section, title, description)| crate::model::InteractiveOption {
                    section: section.into(),
                    title: title.into(),
                    description: description.into(),
                },
            )
            .collect(),
        ),
    }];
    *text = card.body.clone();
    app.conversations
        .get_mut(SAMPLES[0].id)
        .unwrap()
        .messages
        .truncate(1);
}

fn carousel_sample(app: &mut App, count: usize) {
    interactive_sample(app, true);
    let path = sample_files(app).0;
    let cards = [
        (
            "Sketchbook set 🎨",
            "Make room for your next idea.",
            "DRAW20",
        ),
        (
            "Photo workshop 📷",
            "Find a new perspective this weekend.",
            "PHOTO15",
        ),
        ("Evening studio", "Create something together.", "STUDIO10"),
    ]
    .into_iter()
    .take(count)
    .map(|(title, body, code)| {
        let mut picture = media("image/jpeg", 48_000, Some(900), Some(1200));
        picture.path = Some(path.clone());
        crate::model::InteractiveCard {
            body: format!("*{title}*\n{body}"),
            image: Some(picture),
            buttons: vec![
                crate::model::InteractiveButton {
                    label: "Copy code".into(),
                    url: None,
                    action: crate::model::InteractiveAction::Copy(code.into()),
                },
                crate::model::InteractiveButton {
                    label: "View details".into(),
                    url: Some("https://example.com/workshops".into()),
                    action: crate::model::InteractiveAction::Unavailable,
                },
                crate::model::InteractiveButton {
                    label: "Call the studio".into(),
                    url: None,
                    action: crate::model::InteractiveAction::Unavailable,
                },
            ],
            ..Default::default()
        }
    })
    .collect();
    let c = app.conversations.get_mut(SAMPLES[0].id).unwrap();
    c.messages.truncate(1);
    c.messages[0].content = Content::Interactive {
        text: "Explore our creative sessions".into(),
        card: Some(Box::new(crate::model::InteractiveCard {
            body: "Explore our creative sessions".into(),
            carousel: cards,
            ..Default::default()
        })),
    };
}

fn poll_sample(app: &mut App, voted: bool, results: bool) {
    interactive_sample(app, false);
    let now = crate::util::now();
    let c = app.conversations.get_mut(SAMPLES[0].id).unwrap();
    c.messages.truncate(1);
    c.messages[0].id = "poll-demo".into();
    c.messages[0].content = Content::Poll {
        question: "When would you like to join the workshop?".into(),
        options: vec![
            "Morning (08:00–12:00)".into(),
            "Afternoon (13:00–17:00)".into(),
            "Evening (18:00–22:00)".into(),
        ],
        state: crate::model::PollState {
            selectable: 1,
            can_vote: true,
            history_complete: true,
            voters: if voted { 3 } else { 0 },
            counts: if voted { vec![2, 1, 0] } else { vec![0; 3] },
            selected: if voted { vec![0] } else { vec![] },
            votes: if voted {
                vec![
                    crate::model::PollVoter {
                        id: ME.into(),
                        name: "You".into(),
                        from_me: true,
                        timestamp: now - 20,
                        choices: vec![0],
                    },
                    crate::model::PollVoter {
                        id: SAMPLES[2].id.into(),
                        name: "Grace Hopper".into(),
                        from_me: false,
                        timestamp: now - 90,
                        choices: vec![0],
                    },
                    crate::model::PollVoter {
                        id: SAMPLES[4].id.into(),
                        name: "Katherine Johnson".into(),
                        from_me: false,
                        timestamp: now - 120,
                        choices: vec![1],
                    },
                ]
            } else {
                vec![]
            },
            ..Default::default()
        },
    };
    if results {
        app.dialog = Some(Dialog::PollResults {
            chat: SAMPLES[0].id.into(),
            message: "poll-demo".into(),
        });
    }
}

/// A bigger group's audience for one of our messages: some members read it,
/// some only have it, and the rest have not received it yet.
fn sample_recipients(now: i64) -> Vec<crate::model::Recipient> {
    let recipient = |id: &str, delivered: Option<i64>, read: Option<i64>| crate::model::Recipient {
        id: id.into(),
        expected: true,
        delivered_at: delivered.map(|minutes| now - minutes * 60),
        read_at: read.map(|minutes| now - minutes * 60),
        played_at: None,
    };
    vec![
        recipient("491701111111@s.whatsapp.net", Some(24), Some(3)),
        recipient("491702222222@s.whatsapp.net", Some(24), Some(11)),
        recipient(SAMPLES[2].id, Some(23), Some(19)),
        recipient("491703333333@s.whatsapp.net", Some(22), None),
        recipient(SAMPLES[4].id, Some(9), None),
        recipient("12025550137@s.whatsapp.net", Some(20), None),
        recipient("491704444444@s.whatsapp.net", None, None),
        recipient("491705555555@s.whatsapp.net", None, None),
        recipient("491706666666@s.whatsapp.net", None, None),
    ]
}

/// "Message info" for our message in a bigger group: some members read it,
/// some only have it, and the rest have not received it yet. Without a saved
/// audience, the dialog explains that earlier receipts are unknown.
fn message_info_sample(app: &mut App, recorded: bool) {
    let chat = SAMPLES[1].id;
    let now = crate::util::now();
    app.open_chat = Some(chat.into());
    app.typing.clear();
    let c = app.conversations.get_mut(chat).unwrap();
    let message = c
        .messages
        .iter_mut()
        .rev()
        .find(|m| m.from_me && matches!(m.content, Content::Text { .. }))
        .unwrap();
    message.status = crate::model::Delivery::Delivered;
    let id = message.id.clone();
    app.message_receipts = Some(crate::model::MessageReceipts {
        chat: chat.into(),
        message: id.clone(),
        recipients: if recorded {
            sample_recipients(now)
        } else {
            Vec::new()
        },
    });
    app.receipts_watch = Some((chat.into(), id.clone()));
    app.dialog = Some(Dialog::MessageInfo {
        chat: chat.into(),
        message: id,
    });
}

/// The Updates page's sample: our own post, a person with one post seen
/// and one new, a new picture, a picture that could not be downloaded, a
/// new video, and a person whose only post was seen.
fn statuses_sample(app: &mut App) {
    use crate::model::StatusUpdate;
    use crate::ui::updates::BACKGROUNDS;
    app.page = Page::Updates;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let dusk = stock::save_photo(&dir, stock::DUSK);
    let status = |id: &str, sample: usize, minutes: i64, content: Content, viewed: bool| {
        let (sender, name) = match SAMPLES.get(sample) {
            Some(sample) => (sample.id, Some(sample.name.to_owned())),
            None => (ME, None),
        };
        StatusUpdate {
            id: id.into(),
            sender: sender.into(),
            sender_name: name,
            timestamp: now - minutes * 60,
            from_me: sender == ME,
            content,
            background: Some(BACKGROUNDS[(minutes as usize) % BACKGROUNDS.len()]),
            viewed,
            download_failed: false,
        }
    };
    let picture = |path: Option<std::path::PathBuf>, caption: Option<&str>| {
        let mut media = media(
            "image/jpeg",
            stock::DUSK.bytes.len() as u64,
            Some(stock::DUSK.width),
            Some(stock::DUSK.height),
        );
        media.path = path;
        Content::Image {
            caption: caption.map(Into::into),
            media,
            motion: None,
        }
    };
    let mut failed = status("status-katherine", 3, 95, picture(None, None), false);
    failed.download_failed = true;
    let clip = stock::save(&dir, "demo-video.mp4", stock::VIDEO);
    let mut clip_media = media("video/mp4", stock::VIDEO.len() as u64, Some(640), Some(360));
    clip_media.path = Some(clip);
    let video = Content::Video {
        caption: Some("Liftoff, seen from the causeway".into()),
        media: clip_media,
        seconds: Some(stock::CLIP_SECONDS),
        gif: false,
        note: false,
    };
    app.statuses = vec![
        status(
            "status-mine",
            usize::MAX,
            240,
            Content::text("Slides from tonight's meetup are up"),
            true,
        ),
        status(
            "status-ada-1",
            0,
            180,
            Content::text("Notes on the Analytical Engine, part one"),
            true,
        ),
        status(
            "status-ada-2",
            0,
            25,
            Content::text("The engine might compose elaborate pieces of music"),
            false,
        ),
        status(
            "status-grace",
            2,
            12,
            picture(Some(dusk), Some("Sunset over the harbour")),
            false,
        ),
        failed,
        status("status-yael", 7, 40, video, false),
        status("status-margaret", 5, 600, Content::text("Launch day"), true),
    ];
    app.statuses_loaded = true;
}

/// An Arabic text status and an Arabic caption under a picture, for the
/// `updates-rtl` page: both read right to left (#1409).
const RTL_STATUS: &str = "صباح الخير من الميناء";
const RTL_STATUS_CAPTION: &str = "غروب الشمس فوق البحر";

/// Katherine's posts on the `updates-rtl` page: an Arabic text status, then
/// a picture with an Arabic caption.
fn rtl_statuses_sample(app: &mut App) {
    use crate::model::StatusUpdate;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut media = media(
        "image/jpeg",
        stock::DUSK.bytes.len() as u64,
        Some(stock::DUSK.width),
        Some(stock::DUSK.height),
    );
    media.path = Some(stock::save_photo(&dir, stock::DUSK));
    let post = |id: &str, minutes: i64, content: Content| StatusUpdate {
        id: id.into(),
        sender: SAMPLES[3].id.into(),
        sender_name: Some(SAMPLES[3].name.to_owned()),
        timestamp: now - minutes * 60,
        from_me: false,
        content,
        background: Some(crate::ui::updates::BACKGROUNDS[2]),
        viewed: false,
        download_failed: false,
    };
    app.statuses.retain(|status| status.sender != SAMPLES[3].id);
    app.statuses
        .push(post("status-rtl-text", 8, Content::text(RTL_STATUS)));
    app.statuses.push(post(
        "status-rtl-caption",
        6,
        Content::Image {
            caption: Some(RTL_STATUS_CAPTION.into()),
            media,
            motion: None,
        },
    ));
    app.status_viewer = Some(SAMPLES[3].id.to_owned());
    app.status_index = 0;
}

/// Pictures with and without captions, forwarded or not, from both sides,
/// so the forwarded label and the time over a picture can be checked.
fn photos_sample(app: &mut App) {
    let id = SAMPLES[0].id;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Light towards the top; the time sits over the dark of its lower corner.
    let wide = stock::save_photo(&dir, stock::DUSK);
    let photo = |caption: Option<&str>| {
        let mut media = media(
            "image/jpeg",
            stock::DUSK.bytes.len() as u64,
            Some(stock::DUSK.width),
            Some(stock::DUSK.height),
        );
        media.path = Some(wide.clone());
        Content::Image {
            motion: None,
            caption: caption.map(str::to_owned),
            media,
        }
    };
    let mut rows = vec![
        message(
            id,
            "photos-caption",
            true,
            0,
            photo(Some("The launch, from the causeway")),
        ),
        message(id, "photos-in", false, 0, photo(None)),
        message(id, "photos-out", true, 0, photo(None)),
        message(
            id,
            "photos-forwarded-in",
            false,
            0,
            Content::text("Minutes from Tuesday, as promised"),
        ),
        message(
            id,
            "photos-forwarded-out",
            true,
            0,
            Content::text("Passing this along"),
        ),
    ];
    for (index, row) in rows.iter_mut().enumerate() {
        row.timestamp = now - 600 + index as i64 * 100;
        row.forwarded = matches!(
            row.id.as_str(),
            "photos-forwarded-in" | "photos-forwarded-out" | "photos-in"
        );
    }
    app.conversations.entry(id.into()).or_default().messages = rows;
    app.open_chat = Some(id.into());
    app.scroll_to_bottom = true;
}

/// Runs of bubbles from both sides, for the Messages style's balloons and
/// their tails (`bubbles,messages` and `bubbles,messages-light`): single
/// lines, a wrapped paragraph, a message of emoji alone, a quoted reply on
/// our own green balloon, and a lone photo, which leaves the tail to the text
/// after it. Only each run's last balloon curls a tail. Every row fits
/// a 1280 by 800 window, so all four runs show at once.
fn bubbles_sample(app: &mut App) {
    let id = SAMPLES[0].id;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let wide = stock::save_photo(&dir, stock::DUSK);
    let photo = || {
        let mut media = media(
            "image/jpeg",
            stock::DUSK.bytes.len() as u64,
            Some(stock::DUSK.width),
            Some(stock::DUSK.height),
        );
        media.path = Some(wide.clone());
        Content::Image {
            motion: None,
            caption: None,
            media,
        }
    };
    let text = Content::text;
    let mut rows = vec![
        message(
            id,
            "bubbles-in-1",
            false,
            0,
            text("Are you around this afternoon?"),
        ),
        message(
            id,
            "bubbles-in-2",
            false,
            0,
            text(
                "The ferry leaves at four, so if we meet at the pier by half past three \
                 there is time for a coffee first and nobody has to run for it.",
            ),
        ),
        message(id, "bubbles-out-1", true, 0, text("Yes!")),
        message(id, "bubbles-out-2", true, 0, text("🎉🙌")),
        message(
            id,
            "bubbles-out-3",
            true,
            0,
            text("Half past three works for me"),
        ),
        message(id, "bubbles-in-3", false, 0, photo()),
        message(
            id,
            "bubbles-in-4",
            false,
            0,
            text("The view from the pier yesterday"),
        ),
        message(id, "bubbles-out-4", true, 0, text("Then coffee is on me")),
    ];
    rows[4].quoted = Some(crate::model::Quoted {
        labelled: None,
        id: "bubbles-in-2".into(),
        sender: id.into(),
        sender_name: None,
        summary: "The ferry leaves at four".into(),
        mentions: Vec::new(),
        chat: None,
    });
    for (index, row) in rows.iter_mut().enumerate() {
        row.timestamp = now - 1200 + index as i64 * 60;
    }
    let conversation = app.conversations.entry(id.into()).or_default();
    conversation.messages = rows;
    conversation.complete = true;
    app.open_chat = Some(id.into());
    app.typing.clear();
    app.scroll_to_bottom = true;
}

/// A motion photo with its clip downloaded. `playing` plays it in the bubble.
fn motion_sample(app: &mut App, playing: bool) {
    let id = SAMPLES[0].id;
    let dir = app.dirs.media_cache_dir();
    let mut media = media(
        "image/jpeg",
        stock::LAUNCH.bytes.len() as u64,
        Some(stock::LAUNCH.width),
        Some(stock::LAUNCH.height),
    );
    media.path = Some(stock::save_photo(&dir, stock::LAUNCH));
    let photo = Content::Image {
        caption: Some("Liftoff, as it happened".into()),
        media,
        motion: Some(crate::model::Motion {
            path: Some(stock::save(&dir, "demo-video.mp4", stock::VIDEO)),
            ..Default::default()
        }),
    };
    app.conversations.entry(id.into()).or_default().messages = vec![message(
        id,
        "demo-motion",
        false,
        crate::util::now() - 60,
        photo,
    )];
    app.open_chat = Some(id.into());
    app.motion_playing = playing.then(|| (id.into(), "demo-motion".into()));
}

/// Replaces the first chat with videos: a downloaded one, a round video
/// message of our own, and one still on WhatsApp's servers. `play` starts
/// one of them.
fn video_sample(app: &mut App, play: Option<&str>) {
    let id = SAMPLES[0].id;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let path = stock::save(&dir, "demo-video.mp4", stock::VIDEO);
    let round = stock::save(&dir, "demo-note.mp4", stock::NOTE);
    let clip = |note: bool, downloaded: bool| {
        let (bytes, side, file) = if note {
            (stock::NOTE, (360, 360), &round)
        } else {
            (stock::VIDEO, (640, 360), &path)
        };
        let mut media = media("video/mp4", bytes.len() as u64, Some(side.0), Some(side.1));
        if downloaded {
            media.path = Some(file.clone());
        }
        Content::Video {
            caption: None,
            media,
            seconds: Some(stock::CLIP_SECONDS),
            gif: false,
            note,
        }
    };
    let mut rows = vec![
        message(id, "demo-note-remote", false, 0, clip(true, false)),
        message(id, "demo-video", false, 0, clip(false, true)),
        message(id, "demo-note", true, 0, clip(true, true)),
    ];
    // The one that plays comes last, so it is on screen.
    if let Some(index) = play.and_then(|play| rows.iter().position(|row| row.id == play)) {
        let playing = rows.remove(index);
        rows.push(playing);
    }
    for (index, row) in rows.iter_mut().enumerate() {
        row.thumbnail = Some(stock::thumbnail(stock::LAUNCH));
        row.timestamp = now - 300 + index as i64 * 100;
    }
    app.conversations.entry(id.into()).or_default().messages = rows;
    app.open_chat = Some(id.into());
    // Screenshots stay quiet.
    app.video.silence();
    if let Some(message) = play {
        app.actions.push(crate::model::Action::PlayVideo {
            message: message.into(),
            path: if message == "demo-note" { round } else { path },
        });
    }
}

/// Replaces the first chat with a synthetic four-picture WhatsApp album.
fn media_album_sample(app: &mut App, grouped: bool) {
    let chat = SAMPLES[0].id;
    let now = crate::util::now();
    // Keep the ordinary album fixture inside today's local date, including at midnight.
    let start = crate::util::day_key(now)
        .and_then(crate::util::day_bounds)
        .map_or(now - 30, |(start, _)| start);
    let at = (now - 30).max(start);
    let rows = (0..4)
        .map(|index| {
            let mut attachment =
                media("image/jpeg", 180_000 + index * 10_000, Some(900), Some(700));
            attachment.album = grouped.then(|| "demo-album".into());
            let mut row = message(
                chat,
                &format!("album-{index}"),
                false,
                at + index as i64,
                Content::Image {
                    motion: None,
                    caption: (index == 0).then(|| "Weekend references, all in one place".into()),
                    media: attachment,
                },
            );
            row.thumbnail = Some(sample_thumbnail(index as u32 + 10));
            row
        })
        .collect();
    app.conversations.entry(chat.into()).or_default().messages = rows;
    app.open_chat = Some(chat.into());
    app.scroll_to_bottom = true;
}

/// The search pane over the sample chat with the most matches for
/// `query`, listing them newest first as the archive would.
fn chat_search_sample(app: &mut App, query: &str) {
    let matches = |conversation: &crate::app::Conversation| -> Vec<crate::model::Message> {
        conversation
            .messages
            .iter()
            .rev()
            .filter(|message| message.text_matching(query).is_some())
            .cloned()
            .collect()
    };
    let Some((chat, hits)) = app
        .conversations
        .iter()
        .map(|(chat, conversation)| (chat.clone(), matches(conversation)))
        .max_by_key(|(chat, hits)| (hits.len(), std::cmp::Reverse(chat.clone())))
    else {
        return;
    };
    app.open_chat = Some(chat);
    app.chat_search_open = true;
    app.chat_search = query.into();
    app.chat_search_hits = hits;
}

/// Opens the info panel on `chat`, listed from the sample's own messages:
/// the demo has no worker to answer for the archive.
fn info_sample(app: &mut App, chat: &str, view: InfoView) {
    let rows = app
        .conversations
        .get(chat)
        .map(|conversation| conversation.messages.clone())
        .unwrap_or_default();
    app.info = Some(InfoPanel {
        chat: chat.to_owned(),
        view,
    });
    app.set_info_media(ChatMedia::collect(
        chat.to_owned(),
        rows,
        crate::model::MEDIA_LIST_LIMIT,
    ));
}

/// The made-up members [`large_group_sample`] adds, as many as it takes to
/// give the group 114.
const LARGE_GROUP: usize = 114;

/// Fills `group` up to [`LARGE_GROUP`] members, named contacts all, and
/// gives it a description longer than the overview shows at first.
fn large_group_sample(app: &mut App, group: &str) {
    const FIRST: [&str; 12] = [
        "Anna", "Ben", "Clara", "David", "Elif", "Felix", "Greta", "Hugo", "Ines", "Jakob", "Lena",
        "Malik",
    ];
    const LAST: [&str; 10] = [
        "Albrecht", "Brandt", "Costa", "Demir", "Engel", "Fischer", "Günther", "Hoffmann",
        "Ivanova", "Jansen",
    ];
    let Some(index) = app.chats.iter().position(|chat| chat.id == group) else {
        return;
    };
    let mut extra = 0;
    while app.chats[index].participants.len() < LARGE_GROUP {
        let id = format!("49152{extra:07}@s.whatsapp.net");
        let name = format!(
            "{} {}",
            FIRST[extra % FIRST.len()],
            LAST[(extra / FIRST.len()) % LAST.len()]
        );
        app.contacts.insert(
            id.clone(),
            Contact {
                id: id.clone(),
                full_name: Some(name),
                first_name: None,
                push_name: None,
                saved: true,
            },
        );
        app.chats[index].participants.push(id);
        extra += 1;
    }
    app.chats[index].group_description = Some(
        [
            "Everything for the family in one place 🏡",
            "Birthdays, holidays and who brings what to Sunday lunch.",
            "Please keep it friendly: no forwarded chain letters.",
            "Photos from trips go in the shared album, not here.",
            "Grandma's recipes are pinned at the top of the chat.",
            "Summer trip: we leave on the first Saturday of August.",
            "Ask Mira for the holiday house's door code.",
            "Muted on weekdays? Then check in on Sundays.",
        ]
        .join("\n"),
    );
}

/// Five local labels worn by some of the sample chats.
pub fn labels_sample(app: &mut App) {
    let label = |id: &str, name: &str, color_hex: &str, created_at| crate::model::Label {
        id: id.to_owned(),
        name: name.to_owned(),
        color_hex: color_hex.to_owned(),
        created_at,
    };
    app.labels = vec![
        label("label-work", "Work", "#007aff", 1),
        label("label-family", "Family", "#34c759", 2),
        label("label-follow-up", "Follow up", "#ff9500", 3),
        label("label-friends", "Friends", "#af52de", 4),
        label("label-travel", "Travel", "#ff3b30", 5),
    ];
    let worn: [(usize, &[&str]); 6] = [
        (0, &["label-work", "label-follow-up"]),
        (
            3,
            &[
                "label-work",
                "label-family",
                "label-follow-up",
                "label-friends",
                "label-travel",
            ],
        ),
        (1, &["label-work"]),
        (2, &["label-follow-up"]),
        (4, &["label-family"]),
        (6, &["label-work"]),
    ];
    for (index, labels) in worn {
        if let Some(chat) = app
            .chats
            .iter_mut()
            .find(|chat| chat.id == SAMPLES[index].id)
        {
            chat.labels = labels.iter().map(|id| (*id).to_owned()).collect();
        }
    }
}

/// The sample community's id: no chat has it, as a community is not one.
const COMMUNITY: &str = "120363055566677788@g.us";

/// Synthetic WhatsApp Community linking two sample groups plus an unjoined subgroup.
fn communities_sample(app: &mut App) {
    let community_id = COMMUNITY.to_owned();
    let announce_id = SAMPLES[6].id.to_owned();
    let rust_id = SAMPLES[1].id.to_owned();
    let workshops_id = "120363055566677799@g.us".to_owned();

    app.communities = vec![crate::model::CommunityInfo {
        id: community_id.clone(),
        name: "Berlin Tech Community".into(),
        description: Some(
            "Meetups, study groups, and announcements for Rust and systems engineers in Berlin."
                .into(),
        ),
        participant_count: Some(84),
        subgroups: vec![
            crate::model::CommunitySubgroup {
                id: announce_id.clone(),
                name: "Announcements".into(),
                participant_count: Some(84),
                is_default_sub_group: true,
                is_general_chat: false,
                is_hidden_group: false,
            },
            crate::model::CommunitySubgroup {
                id: rust_id.clone(),
                name: "Rust Berlin".into(),
                participant_count: Some(42),
                is_default_sub_group: false,
                is_general_chat: false,
                is_hidden_group: false,
            },
            crate::model::CommunitySubgroup {
                id: workshops_id,
                name: "Weekend Workshops".into(),
                participant_count: Some(24),
                is_default_sub_group: false,
                is_general_chat: false,
                is_hidden_group: false,
            },
        ],
    }];

    for chat in &mut app.chats {
        if chat.id == announce_id {
            chat.parent_group_jid = Some(community_id.clone());
            chat.is_default_sub_group = true;
        } else if chat.id == rust_id {
            chat.parent_group_jid = Some(community_id.clone());
        }
    }
}

/// Sets the demo password ("demo-password") and locks.
fn app_lock_sample(app: &mut App) {
    app.settings.app_lock_hash = Some(crate::app_lock::verifier("demo-password"));
    app.lock_app();
}

/// A synthetic dusk gradient. Pass the decoded pixels directly, without writing a file.
fn wallpaper_image_sample(app: &mut App) {
    let (width, height) = (1600usize, 1000usize);
    let words = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let across = x as f32 / width as f32;
                let down = y as f32 / height as f32;
                let sun =
                    (1.0 - ((across - 0.7).powi(2) + (down - 0.35).powi(2)).sqrt() * 3.0).max(0.0);
                u32::from_ne_bytes([
                    (40.0 + 150.0 * down + 60.0 * sun) as u8,
                    (50.0 + 60.0 * down + 50.0 * sun) as u8,
                    (110.0 - 40.0 * down + 20.0 * sun) as u8,
                    255,
                ])
            })
        })
        .collect();
    let image = crate::model::RgbaImage {
        size: [width, height],
        words,
    };
    let path = app.dirs.wallpaper_file("png");
    app.wallpaper_image.show_now(&path, image);
    app.account_mut().settings.wallpaper_image = Some(path);
}

/// Sample stars, and the left panel that lists them. `menu` keeps one row's
/// own context menu open, so a screenshot and a layout test can see it.
fn starred_sample(app: &mut App, menu: Option<&str>) {
    let chat = SAMPLES[0].id.to_owned();
    let starred = app.conversations[&chat]
        .messages
        .iter()
        .find(|row| row.id == "ada-link")
        .cloned()
        .expect("the sample link message");
    app.stars
        .insert(chat.clone(), [starred.id.clone()].into_iter().collect());
    app.starred = vec![crate::archive::Starred {
        message: starred,
        starred_at: crate::util::now(),
    }];
    app.show_starred = true;
    app.open_list_menu = menu.map(|id| (chat, id.to_owned()));
}

/// A synthetic message that has just come in.
#[cfg(feature = "demo")]
pub(crate) fn arriving(chat: &str, text: &str) -> Message {
    let now = crate::util::now();
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("arrived-{now}-{n}");
    message(chat, &id, false, now, Content::text(text))
}
/// What a worker reports for it.
#[cfg(feature = "demo")]
pub(crate) fn arrival(message: Message) -> [crate::backend::Event; 2] {
    [
        crate::backend::Event::Messages {
            chat: message.chat.clone(),
            messages: vec![message.clone()],
            older: false,
            complete: false,
        },
        crate::backend::Event::Incoming {
            chat: message.chat.clone(),
            message: Box::new(message),
            notify: true,
        },
    ]
}

/// Configures synthetic offline demo states and appearance for tests and screenshots.
/// Audio fixtures vary voice-note and forwarding metadata independently without playback.
pub fn apply_flags(app: &mut App, page: Option<&str>) {
    let Some(page) = page else {
        return;
    };
    for part in page.split(',').map(str::trim) {
        match part {
            "agents" => {
                labels_sample(app);
                crate::mcp::open();
            }
            "history-date" => history_date_sample(app),
            "history-spike" => history_spike_sample(app),
            "history-rich" => history_rich_sample(app),
            "history-media" => history_media_sample(app),
            "history-motion" => history_motion_sample(app),
            "history-clips" => history_clips_sample(app),
            "history-search" => {
                history_clips_sample(app);
                chat_search_sample(app, "lanzamiento");
            }
            "history-replies" => history_replies_sample(app),
            "chat" | "" => {}
            "blocked" | "blocked-contacts" | "block-confirm" => {
                app.blocklist.ids = Some(if part == "block-confirm" {
                    Default::default()
                } else {
                    [SAMPLES[0].id.into(), DOROTHY.into()].into()
                });
                if part == "blocked-contacts" {
                    app.dialog = Some(Dialog::BlockedContacts);
                }
                if part == "block-confirm" {
                    app.dialog = Some(Dialog::ConfirmBlock {
                        chat: SAMPLES[0].id.into(),
                        blocked: true,
                        from_list: false,
                    });
                }
            }
            "phone-menu" => phone_menu_sample(app),
            "short-chat" => short_chat_sample(app),
            "chat-menu" => app.open_chat_menu = Some(app.chats[0].id.clone()),
            "archive-failed" => {
                let (backend, events) = crate::backend::Backend::detached();
                app.backend = backend;
                app.page = Page::Chats;
                app.show_archived = false;
                app.show_starred = false;
                let chat = SAMPLES[0].id.to_owned();
                app.open_chat = Some(chat.clone());
                app.actions
                    .push(crate::model::Action::SetArchived(chat, true));
                app.background_frame(&crate::app::NativeHost::default());
                app.backend.record_demo_commands();
                let _ = events.send(crate::backend::Event::ArchiveFailed {
                    archived: true,
                    failure: crate::backend::ArchiveFailure::Sync,
                });
            }
            "chat-header-menu" => app.open_header_menu = app.open_chat.clone(),
            "interactive-actions" => interactive_actions_sample(app),
            "interactive-list" => interactive_list_sample(app),
            "interactive-list-dialog" => {
                interactive_list_sample(app);
                app.dialog = Some(Dialog::InteractiveList {
                    chat: SAMPLES[0].id.into(),
                    message: "interactive-card".into(),
                    button: 0,
                });
            }
            "carousel" => carousel_sample(app, 3),
            "carousel-pair" => carousel_sample(app, 2),
            // A carousel card's picture in the viewer, among the chat's album.
            "carousel-viewer" => {
                carousel_sample(app, 3);
                let chat = SAMPLES[0].id.to_owned();
                let card = app.conversations[&chat].messages[0].clone();
                app.viewer_media = crate::model::MediaItem::of_message(&card);
                app.viewer_media_chat = Some(chat.clone());
                let path = app.viewer_media.get(1).and_then(|item| item.path.clone());
                app.image_preview = Some(
                    crate::image_preview::PreviewState::new(path, chat, card.id).with_card(Some(1)),
                );
            }
            "poll-empty" => poll_sample(app, false, false),
            "poll-voted" => poll_sample(app, true, false),
            "poll-results" => poll_sample(app, true, true),
            "photos" => photos_sample(app),
            "bubbles" => bubbles_sample(app),
            "drafts" => {
                // Unsent text in two chats besides the open one, whose
                // draft is in the composer.
                app.drafts
                    .insert(SAMPLES[3].id.into(), "Bring the spare HDMI adapter".into());
                app.drafts.insert(
                    SAMPLES[2].id.into(),
                    "Sounds good, see you at\nthe station".into(),
                );
                app.composer = "Still typing this one".into();
            }
            "motion" => motion_sample(app, false),
            "motion-playing" => motion_sample(app, true),
            "motion-preview" => {
                motion_sample(app, false);
                app.actions.push(crate::model::Action::PreviewImage {
                    path: app.dirs.media_cache_dir().join(stock::LAUNCH.name),
                    chat: SAMPLES[0].id.into(),
                    message: "demo-motion".into(),
                    card: None,
                });
            }
            // The motion photo's clip playing over the photo in the viewer.
            "motion-viewer" => {
                motion_sample(app, false);
                app.actions.push(crate::model::Action::ExpandVideo {
                    message: "demo-motion".into(),
                    path: app.dirs.media_cache_dir().join("demo-video.mp4"),
                });
            }
            "video" => video_sample(app, None),
            "video-playing" => video_sample(app, Some("demo-video")),
            "video-expanded" => {
                video_sample(app, None);
                app.actions.push(crate::model::Action::ExpandVideo {
                    message: "demo-video".into(),
                    path: app.dirs.media_cache_dir().join("demo-video.mp4"),
                });
            }
            "media-album" => media_album_sample(app, true),
            "media-album-replies" => {
                app.settings.theme = ThemeChoice::Dark;
                media_album_sample(app, true);
                let messages = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages;
                for message in messages {
                    message.quoted = Some(crate::model::Quoted {
                        labelled: Some(false),
                        id: "synthetic-quoted-message".into(),
                        sender: SAMPLES[0].id.into(),
                        sender_name: Some("Alex".into()),
                        summary: "A reference for the album".into(),
                        mentions: Vec::new(),
                        chat: None,
                    });
                }
            }
            "media-album-failed" => {
                media_album_sample(app, true);
                let messages = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages;
                for message in &mut *messages {
                    message.from_me = true;
                    message.status = Delivery::Sent;
                }
                messages[1].status = Delivery::Failed;
            }
            "media-album-partial" => {
                media_album_sample(app, true);
                let (saved, _) = sample_files(app);
                let messages = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages;
                messages[3].content.media_at_mut(None).unwrap().path = Some(saved);
                messages[2].quoted = Some(crate::model::Quoted {
                    labelled: None,
                    id: "synthetic-quoted-message".into(),
                    sender: SAMPLES[0].id.into(),
                    sender_name: Some("Alex".into()),
                    summary: "A reference for the album".into(),
                    mentions: Vec::new(),
                    chat: None,
                });
            }
            "media-album-oversized" => {
                media_album_sample(app, true);
                let chat = SAMPLES[0].id;
                let messages = &mut app.conversations.get_mut(chat).unwrap().messages;
                messages[1].content.media_at_mut(None).unwrap().size =
                    crate::model::ATTACHMENT_DOWNLOAD_LIMIT + 1;
                let downloads: Vec<_> = messages
                    .iter()
                    .map(|message| crate::model::Action::Download {
                        // As automatic downloads would: the page shows the
                        // limit's failure on the oversized member.
                        manual: false,
                        card: None,
                        chat: chat.into(),
                        message: message.id.clone(),
                    })
                    .collect();
                app.actions.extend(downloads);
            }
            "media-album-midnight" => {
                media_album_sample(app, true);
                let midnight = crate::util::day_key(crate::util::now())
                    .and_then(crate::util::day_bounds)
                    .unwrap()
                    .0;
                for (message, offset) in app
                    .conversations
                    .get_mut(SAMPLES[0].id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .zip([-2, -1, 1, 2])
                {
                    message.timestamp = midnight + offset;
                }
            }
            "media-album-before" => media_album_sample(app, false),
            "shared-contact" => {
                let chat = SAMPLES[0].id;
                let now = crate::util::now();
                app.conversations
                    .entry(chat.into())
                    .or_default()
                    .messages
                    .push(message(
                        chat,
                        "shared-contact",
                        false,
                        now,
                        Content::Contact {
                            display_name: "Contact from sender".into(),
                            vcard: "BEGIN:VCARD\nVERSION:3.0\nFN:Jordan Rivera\nTEL;TYPE=CELL;waid=15550002222:+1 555-000-2222\nEND:VCARD".into(),
                        },
                    ));
                app.open_chat = Some(chat.into());
            }
            "note-playing" => video_sample(app, Some("demo-note")),
            "interactive" | "interactive-media" => {
                interactive_sample(app, part == "interactive-media")
            }
            "empty" => app.open_chat = None,
            "channel" => {
                let id = "fixture@newsletter";
                let mut chat = Chat::new(id.into(), "Demo announcements".into());
                chat.last_activity = crate::util::now();
                app.chats.insert(0, chat);
                app.conversations.entry(id.into()).or_default().messages = vec![message(
                    id,
                    "channel-fixture",
                    false,
                    crate::util::now(),
                    Content::text("A synthetic announcement from a read-only channel."),
                )];
                app.open_chat = Some(id.into());
            }
            "meta-ai" => meta_ai_sample(app),
            "locked" => {
                app.chats[0].locked = true;
                app.open_chat = None;
            }
            "locked-prompt" => {
                app.chats[0].locked = true;
                app.settings.set_chat_lock_code(Some("demo-code"));
                app.dialog = Some(crate::model::Dialog::UnlockLockedChats);
                app.open_chat = None;
            }
            "locked-setup" => app.dialog = Some(crate::model::Dialog::UnlockLockedChats),
            // The app lock's screen, over the sample chats it hides.
            "app-lock" => app_lock_sample(app),
            "app-lock-wrong" => {
                app_lock_sample(app);
                // Enough wrong tries for an eight-second wait.
                for _ in 0..6 {
                    app.app_lock.unlocked(false);
                }
            }
            "app-lock-forgot" => {
                app_lock_sample(app);
                app.app_lock.forgetting = crate::app_lock::Forgetting::Confirming;
            }
            // Settings with a password set and the form to change it open.
            "app-lock-settings" => {
                app.settings.app_lock_hash = Some(crate::app_lock::verifier("demo-password"));
                app.page = Page::Settings;
                app.settings_search = "app lock".into();
                app.app_lock.form = Some(crate::app_lock::Form::new(
                    crate::app_lock::FormMode::Change,
                ));
            }
            "app-lock-setup" => {
                app.page = Page::Settings;
                app.settings_search = "app lock".into();
                let mut form = crate::app_lock::Form::new(crate::app_lock::FormMode::Set);
                form.new = "short".into();
                form.error = Some(crate::app_lock::FormError::TooShort);
                app.app_lock.form = Some(form);
            }
            "new-chat" => app.dialog = Some(crate::model::Dialog::NewChat),
            // New group: two people picked and a third being looked for,
            // then the group being named.
            "new-group" | "new-group-name" | "new-group-creating" => {
                app.dialog = Some(crate::model::Dialog::NewChat);
                // Opened from the chat list, with no chat behind the dialog.
                app.open_chat = None;
                let mut draft = crate::new_group::Draft {
                    members: vec![SAMPLES[0].id.to_owned(), SAMPLES[3].id.to_owned()],
                    ..Default::default()
                };
                if part == "new-group" {
                    app.new_chat_search = "gr".into();
                } else {
                    draft.stage = crate::new_group::Stage::Naming;
                    draft.name = "Weekend in Lisbon".into();
                    draft.creating = part == "new-group-creating";
                }
                app.new_group = Some(draft);
            }
            "unnamed-group" => {
                app.typing.clear();
                let mut ids = Vec::new();
                for (index, name) in [
                    "Andrea North",
                    "Andrea South",
                    "Andrea West",
                    "Giacomo East",
                ]
                .iter()
                .enumerate()
                {
                    let id = format!("1555000000{index}@s.whatsapp.net");
                    app.contacts.insert(
                        id.clone(),
                        Contact {
                            id: id.clone(),
                            full_name: Some((*name).to_owned()),
                            first_name: None,
                            push_name: None,
                            saved: false,
                        },
                    );
                    ids.push(id);
                }
                ids.push(ME.to_owned());
                if let Some(chat) = app.chats.iter_mut().find(|chat| chat.is_group()) {
                    chat.name = "Group".to_owned();
                    chat.group_subject_known = false;
                    chat.participants = ids;
                    app.open_chat = Some(chat.id.clone());
                }
            }
            "locked-open" => {
                app.chats[0].locked = true;
                app.settings.set_chat_lock_code(Some("demo-code"));
                app.open_chat = None;
                app.actions
                    .push(crate::model::Action::UnlockLockedFolder("demo-code".into()));
                app.actions
                    .push(crate::model::Action::OpenChat(app.chats[0].id.clone()));
            }
            "keyring" => {
                unlink(app);
                app.link = LinkStatus::Failed("The archive is encrypted but its OS keyring key is missing. Restore the original keyring; the archive has not been changed".into());
            }
            "receipts-off" => {
                app.account_receipts_off = true;
            }
            "receipts-played" => {
                let conversation = app.conversations.get_mut(SAMPLES[0].id).unwrap();
                let message = conversation
                    .messages
                    .iter_mut()
                    .find(|message| {
                        message.from_me && matches!(message.content, Content::Audio { .. })
                    })
                    .unwrap();
                message.status = crate::model::Delivery::Played;
            }
            "message-info" => message_info_sample(app, true),
            "message-info-unknown" => message_info_sample(app, false),
            "message-info-partial" => {
                message_info_sample(app, true);
                // One reader, from receipts kept before the audience was.
                if let Some(receipts) = &mut app.message_receipts {
                    receipts.recipients.truncate(1);
                    receipts.recipients[0].expected = false;
                }
            }
            "message-info-direct" => {
                let chat = SAMPLES[0].id;
                let c = app.conversations.get_mut(chat).unwrap();
                let message = c
                    .messages
                    .iter_mut()
                    .rev()
                    .find(|m| m.from_me && matches!(m.content, Content::Text { .. }))
                    .unwrap();
                message.status = crate::model::Delivery::Read;
                message.delivered_at = Some(message.timestamp + 4);
                message.read_at = Some(message.timestamp + 3 * 60);
                app.dialog = Some(Dialog::MessageInfo {
                    chat: chat.into(),
                    message: message.id.clone(),
                });
            }
            "disappearing" => {
                let chat = app
                    .chats
                    .iter_mut()
                    .find(|chat| chat.id == SAMPLES[1].id)
                    .unwrap();
                chat.ephemeral_expiration = Some(86_400);
                app.open_chat = Some(chat.id.clone());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "disappearing-direct" => {
                // A one-to-one chat with its own duration, so the timer shows
                // in the contact details as well as the group's.
                let chat = app
                    .chats
                    .iter_mut()
                    .find(|chat| chat.id == SAMPLES[0].id)
                    .unwrap();
                chat.ephemeral_expiration = Some(604_800);
                app.open_chat = Some(chat.id.clone());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "disappearing-off" => {
                // A chat whose timer the phone turned off: the details say so
                // rather than staying quiet about it.
                let chat = app
                    .chats
                    .iter_mut()
                    .find(|chat| chat.id == SAMPLES[2].id)
                    .unwrap();
                chat.ephemeral_expiration = Some(0);
                app.open_chat = Some(chat.id.clone());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "disappearing-notice" => {
                // A chat showing the in-conversation notice a timer change
                // leaves, as the phone files it: a centred system row.
                let chat = SAMPLES[0].id.to_owned();
                let now = crate::util::now();
                if let Some(conversation) = app.conversations.get_mut(&chat) {
                    conversation.messages.push(message(
                        &chat,
                        "fs-whats-timer-demo",
                        false,
                        now - 30,
                        Content::DisappearingTimer { seconds: 604_800 },
                    ));
                }
                app.open_chat = Some(chat);
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "disappearing-notice-group" => {
                // The same notice in a group: the chip names the member who
                // changed the timer, not the group.
                let chat = SAMPLES[1].id.to_owned();
                let now = crate::util::now();
                if let Some(conversation) = app.conversations.get_mut(&chat) {
                    // Messages by the same member on either side of a system
                    // notice must still start separate sender/bubble runs.
                    for (id, timestamp, content) in [
                        (
                            "timer-before",
                            now - 31,
                            Content::text("Let's keep new messages for a day."),
                        ),
                        (
                            "fs-whats-timer-demo-group",
                            now - 30,
                            Content::DisappearingTimer { seconds: 86_400 },
                        ),
                        (
                            "timer-after",
                            now - 29,
                            Content::text("The timer is set. See you tonight!"),
                        ),
                    ] {
                        let mut row = message(&chat, id, false, timestamp, content);
                        row.sender = "491702222222@s.whatsapp.net".to_owned();
                        row.sender_name = Some("Mira".to_owned());
                        conversation.messages.push(row);
                    }
                }
                app.open_chat = Some(chat);
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            // Arabic, whose marks and descenders reach beyond a Latin line,
            // in the chat search and the composer (#328).
            "arabic-fields" => {
                app.search = ARABIC_DRAFT.into();
                app.composer = ARABIC_DRAFT.into();
            }
            "arabic-reply" => {
                let chat = SAMPLES[0].id;
                let now = crate::util::now();
                let original = message(
                    chat,
                    "arabic-original",
                    false,
                    now - 120,
                    Content::text("مساء الخير"),
                );
                let mut messages = vec![original];
                for (id, own) in [("arabic-incoming", false), ("arabic-outgoing", true)] {
                    let mut reply =
                        message(chat, id, own, now - 60, Content::text("Reply preview test"));
                    reply.quoted = Some(Quoted {
                        labelled: None,
                        chat: None,
                        id: "arabic-original".into(),
                        sender: chat.into(),
                        sender_name: Some("Demo contact".into()),
                        summary: "مساء الخير".into(),
                        mentions: Vec::new(),
                    });
                    messages.push(reply);
                }
                app.conversations.get_mut(chat).unwrap().messages = messages;
                app.open_chat = Some(chat.into());
                app.reply_to = Some("arabic-original".into());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "rtl" => {
                let id = SAMPLES[1].id;
                let now = crate::util::now();
                let messages = vec![
                    message(
                        id,
                        "rtl-hebrew",
                        false,
                        now - 120,
                        Content::text("הכלב הגדול קפץ 🐕"),
                    ),
                    message(
                        id,
                        "rtl-arabic",
                        false,
                        now - 60,
                        Content::text("مرحبا بالعالم الجميل 🌍"),
                    ),
                    {
                        let mut reply =
                            message(id, "rtl-reply", true, now, Content::text("שלום עולם"));
                        reply.quoted = Some(Quoted {
                            labelled: None,
                            chat: None,
                            id: "rtl-hebrew".into(),
                            sender: SAMPLES[0].id.into(),
                            sender_name: Some("שלום עולם".into()),
                            summary: "הכלב הגדול קפץ 🐕".into(),
                            mentions: Vec::new(),
                        });
                        reply
                    },
                    // Numbers keep their left-to-right order inside
                    // right-to-left text, and alone (#184).
                    message(id, "rtl-numbers", false, now, Content::text(RTL_NUMBERS)),
                    message(id, "rtl-digits", true, now, Content::text("٤٥")),
                    {
                        let text = Content::text("עולה 3.14 ש״ח");
                        let mut reply = message(id, "rtl-digits-reply", false, now, text);
                        reply.quoted = Some(Quoted {
                            labelled: None,
                            chat: None,
                            id: "rtl-digits".into(),
                            sender: ME.into(),
                            sender_name: None,
                            summary: "٤٥".into(),
                            mentions: Vec::new(),
                        });
                        reply
                    },
                ];
                if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == id) {
                    chat.name = "שלום יזמות ונדל\"ן".into();
                    if let Some(last) = &mut chat.last {
                        last.summary = "٤٥".into();
                        last.full = "٤٥".into();
                    }
                }
                app.conversations.get_mut(id).expect("demo group").messages = messages;
                app.composer = "١٢:٣٠".into();
                app.open_chat = Some(id.into());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "rtl-self" => {
                let now = crate::util::now();
                let count = RTL_SELF_CHAT.len() as i64;
                let messages: Vec<Message> = RTL_SELF_CHAT
                    .iter()
                    .enumerate()
                    .map(|(index, text)| {
                        let timestamp = now - (count - index as i64) * 60 * 5;
                        let id = format!("rtl-self-{index}");
                        message(ME, &id, true, timestamp, Content::text(*text))
                    })
                    .collect();
                let mut chat = Chat::new(ME.into(), "You".into());
                chat.last_activity = now;
                chat.last = messages.last().map(|last| crate::model::LastMessage {
                    labelled: last.content.labelled(),
                    from_me: true,
                    sender: last.sender.clone(),
                    sender_name: None,
                    summary: last.summary(),
                    full: last.content.full_summary(),
                    status: last.status,
                });
                app.chats.insert(0, chat);
                app.conversations.insert(
                    ME.into(),
                    Conversation {
                        messages,
                        complete: true,
                        requested: true,
                        phone_exhausted: true,
                        ..Default::default()
                    },
                );
                app.open_chat = Some(ME.into());
                // A draft that wraps and ends in Latin, where the caret has
                // to stay beside the last letter typed.
                app.composer =
                    "נדבר מחר ב-10:00 על ה-release החדש, אני אשלח לך את ה-link לפגישה ברגע שנסיים את ה-code review"
                        .into();
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "settings" => app.page = Page::Settings,
            // Settings' Audio and video section, with a microphone picked
            // and a camera that is not plugged in now.
            "settings-devices" => {
                app.page = Page::Settings;
                app.settings_search = "Audio and video".to_owned();
                app.call_devices = sample_devices();
                app.settings.devices.microphone = Some("studio-mic".into());
                app.settings.devices.camera = Some("usb-webcam".into());
                app.settings.devices.camera_name = Some("USB Webcam".into());
            }
            choice if choice.starts_with("settings-search=") => {
                app.page = Page::Settings;
                app.settings_search = choice["settings-search=".len()..].to_owned();
            }
            "wallpaper" => app.page = Page::Wallpaper,
            // The call surface itself: the incoming call waiting to be answered, and a call that
            // has been up for a few minutes.
            "call" => call_sample(app, true, false),
            // A call link from a message asks before joining, voice or video.
            "call-link-confirm" | "call-link-confirm-video" => {
                app.dialog = Some(Dialog::ConfirmJoinCallLink {
                    token: "AbCdEf1234567890".to_owned(),
                    video: part == "call-link-confirm-video",
                });
            }
            "call-active" => call_sample(app, false, false),
            // The other states of a call: dialing, muted with the device
            // pickers open and a headset gone, its farewell, and the strip a
            // call keeps while the reader is in a chat.
            "call-outgoing" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.phase = CallPhase::Ringing;
                    call.started = None;
                }
            }
            // A call whose button was just pressed: on screen at once, before
            // its offer has gone out.
            "call-connecting" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.phase = CallPhase::Placing;
                    call.started = None;
                }
            }
            // A call that could not be placed, saying so before it goes.
            "call-failed" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.phase = CallPhase::Failed;
                    call.started = None;
                    call.outcome = Some(crate::calls::CallOutcome::Failed);
                }
            }
            "call-devices" => {
                call_sample(app, false, false);
                app.call_devices = sample_devices();
                app.open_call_device_menu = Some(crate::calls::DeviceKind::Speaker);
                if let Some(call) = app.call.as_mut() {
                    call.muted = true;
                    call.speaker = Some("desk-speakers".into());
                    call.lost_devices = vec![crate::calls::LostDevice {
                        kind: crate::calls::DeviceKind::Microphone,
                        name: "Wireless Headset".into(),
                    }];
                }
            }
            // The arrows on the microphone and camera controls, with their
            // menus open.
            "call-mic-menu" | "call-camera-menu" => {
                call_sample(app, false, false);
                app.call_devices = sample_devices();
                if let Some(call) = app.call.as_mut() {
                    call.microphone = Some("studio-mic".into());
                }
                app.open_call_device_menu = Some(if part == "call-mic-menu" {
                    crate::calls::DeviceKind::Microphone
                } else {
                    crate::calls::DeviceKind::Camera
                });
            }
            // Devices to pick from, with no menu held open: the arrows' own menus.
            "call-device-list" => {
                call_sample(app, false, false);
                app.call_devices = sample_devices();
                if let Some(call) = app.call.as_mut() {
                    call.microphone = Some("studio-mic".into());
                }
            }
            // The speaker silenced here, its button lit.
            "call-speaker-off" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.speaker_muted = true;
                }
            }
            "call-ended" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.phase = CallPhase::Ended;
                    call.outcome = Some(crate::calls::CallOutcome::Answered);
                }
            }
            // A group's call: ringing with who started it and who is on it, and
            // up with a tile for each member, one of them only asked to it.
            "call-group" => group_call_sample(app, true, false),
            "call-group-active" => group_call_sample(app, false, false),
            // A group's video call: three members' cameras on, Tom's off, and
            // ours in the corner.
            "call-group-video" => group_call_sample(app, false, true),
            // A call we started in the group: nobody has joined yet, so
            // everyone on it reads Invited while it rings.
            "call-group-calling" => {
                group_call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.direction = crate::model::CallDirection::Outgoing;
                    call.phase = CallPhase::Dialing;
                    call.started = None;
                    if let Some(group) = call.group.as_mut() {
                        group.caller = None;
                        for person in &mut group.participants {
                            person.joined = false;
                        }
                    }
                }
            }
            // While group calls are off (`calls::GROUP_CALLS_ENABLED`), a group
            // call to us does not take the screen: the window says who is
            // calling the group and to answer on the phone.
            "call-group-on-phone" => {
                group_call_sample(app, true, false);
                if let Some(update) = app.call.take() {
                    app.call_account = None;
                    app.handle_phone_only_call(update);
                }
            }
            // The same call with our microphone muted: our own tile says so.
            "call-group-muted" => {
                group_call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.muted = true;
                }
            }
            // A call link from a message, while the call service lets us in.
            "call-link" => {
                call_sample(app, false, false);
                if let Some(call) = app.call.as_mut() {
                    call.chat = String::new();
                    call.phase = CallPhase::Connecting;
                    call.started = None;
                    call.group = Some(crate::calls::GroupCall {
                        link: true,
                        ..crate::calls::GroupCall::default()
                    });
                }
            }
            "call-strip" => {
                call_sample(app, false, false);
                app.call_surface_hidden = true;
            }
            "call-entries" => {
                // Calls among the open chat's messages, as WhatsApp files them.
                let open = app.open_chat.clone().unwrap_or_default();
                let entries: Vec<Message> = call_entries(crate::util::now())
                    .into_iter()
                    .filter(|entry| entry.chat == open)
                    .collect();
                if let Some(conversation) = app.conversations.get_mut(&open) {
                    conversation.messages.extend(entries);
                    conversation
                        .messages
                        .sort_by_key(|message| message.timestamp);
                }
                app.scroll_to_bottom = true;
            }
            // Every kind of call entry in a group: answered with a length,
            // unanswered, missed and declined, voice and video, ours and
            // members' (whose names head their bubbles).
            "call-bubbles" => call_bubbles_sample(app),
            // The Calls tab: with no chat open, its start pane; with the
            // chat that was open, that chat beside the history; with a row
            // picked, that row's chat at the call.
            // The Missed chip picked, and with no missed call to show.
            "calls" | "calls-chat" | "calls-info" | "new-call" | "calls-missed"
            | "calls-missed-none" | "calls-link" => {
                app.page = Page::Calls;
                if part != "calls-chat" {
                    app.open_chat = None;
                }
                let mut log = call_entries(crate::util::now());
                if part == "calls-link" {
                    // A video call joined through a link half an hour ago,
                    // which no chat holds.
                    log.push(message(
                        crate::model::CALL_LINK_CHAT,
                        &format!("{}link-1", crate::model::CALL_ENTRY_PREFIX),
                        true,
                        crate::util::now() - 30,
                        Content::Call {
                            video: true,
                            status: crate::model::CallStatus::Answered,
                            duration: 1_260,
                            group: true,
                            participants: Some(5),
                        },
                    ));
                }
                if part.starts_with("calls-missed") {
                    app.call_filter = crate::model::CallFilter::Missed;
                }
                if part == "calls-missed-none" {
                    log.retain(|message| {
                        !crate::ui::calls::Entry::of(message).is_some_and(|entry| entry.missed())
                    });
                }
                log.sort_by_key(|message| std::cmp::Reverse(message.timestamp));
                if part == "calls-info" {
                    // The newest row, Ada's two missed calls, picked: her
                    // chat opens at the call, filed among its messages.
                    let (chat, id) = (log[0].chat.clone(), log[0].id.clone());
                    if let Some(conversation) = app.conversations.get_mut(&chat) {
                        conversation
                            .messages
                            .extend(log.iter().filter(|entry| entry.chat == chat).cloned());
                        conversation
                            .messages
                            .sort_by_key(|message| message.timestamp);
                    }
                    app.actions
                        .push(crate::model::Action::PickCall { chat, message: id });
                }
                app.new_call = part == "new-call";
                app.call_log = log;
                app.call_log_loaded = true;
            }
            // The Updates page: the list of posters, the viewer on a text
            // post, a picture, a picture that failed to download and a video,
            // and the composer for a new status.
            "updates" | "updates-viewer" | "updates-picture" | "updates-retry"
            | "updates-video" | "updates-composer" | "updates-rtl" => {
                statuses_sample(app);
                match part {
                    "updates-viewer" => {
                        app.status_viewer = Some(SAMPLES[0].id.to_owned());
                        app.status_index = 1;
                    }
                    "updates-picture" => app.status_viewer = Some(SAMPLES[2].id.to_owned()),
                    "updates-retry" => app.status_viewer = Some(SAMPLES[3].id.to_owned()),
                    "updates-rtl" => rtl_statuses_sample(app),
                    "updates-video" => {
                        app.status_viewer = Some(SAMPLES[7].id.to_owned());
                        // Screenshots and layout tests stay quiet.
                        app.video.silence();
                    }
                    "updates-composer" => {
                        app.status_composing = true;
                        app.status_text = "Off to the launch, back on Monday 🚀".into();
                        app.status_background = crate::ui::updates::BACKGROUNDS[1];
                    }
                    _ => {}
                }
            }
            "call-video" => call_sample(app, false, true),
            "call-video-incoming" => call_sample(app, true, true),
            "call-video-off" => {
                call_sample(app, false, true);
                if let Some(call) = app.call.as_mut() {
                    call.remote_video = false;
                    call.camera_on = false;
                }
                app.call_remote_frame = None;
                app.call_local_frame = None;
            }
            "wallpaper-image" => wallpaper_image_sample(app),
            choice if choice.starts_with("theme=") => {
                let themes: Vec<_> = crate::theme::presets().collect();
                if let Some(theme) = themes
                    .iter()
                    .find(|theme| Some(theme.filename.as_str()) == choice.strip_prefix("theme="))
                {
                    app.settings.custom_theme = Some(theme.filename.clone());
                    app.settings.custom_theme_cache = Some(theme.clone());
                }
                app.custom_themes = crate::theme::Catalog::preview(themes, false);
            }
            "themes" => {
                use crate::theme::{Catalog, CustomTheme};
                let mut palette = crate::theme::Palette::dark();
                palette.accent = crate::theme::Color32::from_rgb(137, 180, 250);
                palette.bubble_out = crate::theme::Color32::from_rgb(41, 57, 84);
                let theme = CustomTheme {
                    filename: "Moonlight 🌙.json".into(),
                    palette,
                };
                let mut themes: Vec<_> = crate::theme::presets().collect();
                themes.push(theme.clone());
                app.custom_themes = Catalog::preview(themes, false);
                app.settings.custom_theme = Some(theme.filename.clone());
                app.settings.custom_theme_cache = Some(theme);
                app.page = Page::Settings;
            }
            "poll" => {
                app.open_chat = Some(SAMPLES[1].id.into());
                app.scroll_to_bottom = true;
                app.typing.clear();
            }
            "poll-create" => {
                app.dialog = app.open_chat.clone().map(Dialog::CreatePoll);
                app.poll_draft = crate::model::PollDraft {
                    question: "Pizza after the talks? 🍕".into(),
                    options: vec!["Yes".into(), "Only if it’s Neapolitan".into(), "No".into()],
                    multiple: false,
                };
            }
            // The location dialog, with a spot pasted in.
            "location" => {
                app.dialog = app.open_chat.clone().map(Dialog::SendLocation);
                app.location_draft = "-23.5505, -46.6333".into();
            }
            // The contact sheets: people for this chat, and chats for a person.
            "schedule" | "scheduled" => {
                use crate::model::{Scheduled, ScheduledState};
                let chat = app.open_chat.clone().unwrap_or_default();
                let now = crate::util::now();
                let row = |id, text: &str, due, state| Scheduled {
                    id: Some(id),
                    chat: chat.clone(),
                    text: text.into(),
                    mentions: Vec::new(),
                    due,
                    state,
                    message: None,
                };
                app.schedules.items = vec![
                    row(1, "Happy birthday! 🎂", now + 7200, ScheduledState::Waiting),
                    row(
                        2,
                        "Remember the notes",
                        now + 90_000,
                        ScheduledState::Waiting,
                    ),
                    row(
                        3,
                        "The meeting starts in ten minutes",
                        now - 3600,
                        ScheduledState::Sent(Some(Delivery::Read)),
                    ),
                    row(4, "Good morning", now - 40_000, ScheduledState::Missed),
                ];
                if part == "schedule" {
                    crate::ui::scheduled::open(app, &chat, Some(1));
                    app.dialog = Some(Dialog::Schedule { chat, id: Some(1) });
                } else {
                    app.page = Page::Scheduled;
                }
            }
            "send-contact" => {
                app.dialog = app.open_chat.clone().map(Dialog::SendContacts);
                app.share_picked = app.contacts.keys().take(1).cloned().collect();
            }
            "share-contact" => app.dialog = app.open_chat.clone().map(Dialog::ShareContact),
            "shortcuts" => app.dialog = Some(Dialog::Shortcuts),
            "about" => app.dialog = Some(Dialog::About),
            "failed" => {
                // The newest outgoing message in the open chat failed to send.
                if let Some(message) = app
                    .open_chat
                    .clone()
                    .and_then(|chat| app.conversations.get_mut(&chat))
                    .and_then(|conversation| {
                        conversation
                            .messages
                            .iter_mut()
                            .rev()
                            .find(|message| message.from_me)
                    })
                {
                    message.status = crate::model::Delivery::Failed;
                }
            }
            "info-notes" => {
                if let Some(chat) = app.open_chat.clone() {
                    let row = app
                        .conversations
                        .get(&chat)
                        .and_then(|c| c.message("ada-photo"));
                    if let Some(row) = row {
                        let mut note = crate::model::Note::from_message(row, "Ada Lovelace".into());
                        note.text = "Include this photo in the presentation".into();
                        let db = crate::archive::Archive::in_memory().unwrap();
                        db.notes(&chat, crate::model::NoteOp::Save(note)).unwrap();
                        app.demo_archive = Some(Box::new(db));
                    }
                    app.actions.push(crate::model::Action::OpenNotes {
                        chat,
                        message: None,
                    });
                }
            }
            "info" | "info-media" | "info-docs" | "info-links" => {
                let view = match part {
                    "info-media" => InfoView::Media(MediaTab::Media),
                    "info-docs" => InfoView::Media(MediaTab::Docs),
                    "info-links" => InfoView::Media(MediaTab::Links),
                    _ => InfoView::Overview,
                };
                if let Some(chat) = app.open_chat.clone() {
                    info_sample(app, &chat, view);
                }
            }
            "group-admin"
            | "group-admin-menu"
            | "group-permissions"
            | "group-add-members"
            | "group-reset-link"
            | "group-remove-member" => {
                // Family, which we run: its invite link, its permissions, a
                // member's menu, and the dialogs its actions open.
                let group = FAMILY;
                app.open_chat = Some(group.to_owned());
                let view = if part == "group-permissions" {
                    InfoView::Permissions
                } else {
                    InfoView::Overview
                };
                info_sample(app, group, view);
                app.info_invite = Some((
                    group.to_owned(),
                    crate::group_admin::LinkState::Known(
                        crate::group_admin::InviteLink::new(DEMO_INVITE_LINK.to_owned())
                            .expect("a WhatsApp link"),
                    ),
                ));
                match part {
                    "group-admin-menu" => app.open_member_menu = Some(JONAS.to_owned()),
                    "group-add-members" => {
                        let existing = app
                            .chat(group)
                            .map(|chat| chat.participants.clone())
                            .unwrap_or_default();
                        let mut draft = crate::new_group::Draft::adding(group.to_owned(), existing);
                        draft.toggle(DOROTHY);
                        app.new_group = Some(draft);
                        app.dialog = Some(Dialog::AddGroupMembers(group.to_owned()));
                    }
                    "group-reset-link" => {
                        app.dialog = Some(Dialog::ConfirmResetInviteLink(group.to_owned()))
                    }
                    "group-remove-member" => {
                        app.dialog = Some(Dialog::ConfirmRemoveMember {
                            chat: group.to_owned(),
                            member: JONAS.to_owned(),
                        })
                    }
                    _ => {}
                }
            }
            "group-info-large" | "group-members" => {
                // Family grown to 114 members, with a long description: the
                // overview's first members and View all, or every member.
                large_group_sample(app, FAMILY);
                app.open_chat = Some(FAMILY.to_owned());
                let view = if part == "group-members" {
                    InfoView::Members
                } else {
                    InfoView::Overview
                };
                info_sample(app, FAMILY, view);
            }
            "group-info"
            | "group-info-rename"
            | "group-info-locked"
            | "group-info-saving"
            | "disappearing-readonly-group" => {
                // A group whose name and photo we may change, the same with its
                // name being typed or its change on the way, and one locked for us.
                let group = if matches!(part, "group-info-locked" | "disappearing-readonly-group") {
                    "120363011122233344@g.us"
                } else {
                    SAMPLES[1].id
                };
                if part == "disappearing-readonly-group"
                    && let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == group)
                {
                    chat.ephemeral_expiration = Some(86_400);
                }
                app.open_chat = Some(group.to_owned());
                info_sample(app, group, InfoView::Overview);
                if part == "group-info-rename" {
                    app.group_name_edit = Some("Rust Berlin 🦀".to_owned());
                }
                if part == "group-info-saving" {
                    app.group_saving.insert(group.to_owned());
                }
            }
            "disappearing-timer-menu" | "disappearing-timer-menu-direct" => {
                // The timer row's menu held open for a screenshot, on a group
                // and on a one-to-one chat whose timers are known.
                let chat = if part == "disappearing-timer-menu" {
                    SAMPLES[1].id
                } else {
                    SAMPLES[0].id
                };
                let seconds = if part == "disappearing-timer-menu" {
                    86_400
                } else {
                    604_800
                };
                if let Some(row) = app.chats.iter_mut().find(|row| row.id == chat) {
                    row.ephemeral_expiration = Some(seconds);
                }
                app.open_chat = Some(chat.to_owned());
                info_sample(app, chat, InfoView::Overview);
                app.typing.clear();
                app.scroll_to_bottom = true;
                app.open_timer_menu = Some(chat.to_owned());
            }
            "disappearing-saving" | "disappearing-saving-group" => {
                // A direct change awaiting its ack, or a group change awaiting
                // its answer: both keep the timer row disabled with feedback.
                let chat = if part == "disappearing-saving-group" {
                    SAMPLES[1].id
                } else {
                    SAMPLES[0].id
                };
                if let Some(row) = app.chats.iter_mut().find(|row| row.id == chat) {
                    row.ephemeral_expiration = Some(604_800);
                }
                app.open_chat = Some(chat.to_owned());
                info_sample(app, chat, InfoView::Overview);
                app.typing.clear();
                app.scroll_to_bottom = true;
                app.timer_saving.insert(chat.to_owned());
            }
            "forward" | "forward-selected" | "forward-review" | "forward-full" | "forward-once" => {
                app.dialog = app.open_chat.clone().map(|chat| Dialog::Forward {
                    chat,
                    messages: vec!["ada-format".to_owned()],
                });
                app.forward_limit = crate::model::FORWARD_LIMIT;
                match part {
                    "forward-selected" | "forward-review" => {
                        app.forward_recipients =
                            vec![SAMPLES[0].id.to_owned(), SAMPLES[1].id.to_owned()];
                        app.forward_reviewing = part == "forward-review";
                    }
                    // As many recipients as WhatsApp allows, with the note
                    // saying so.
                    "forward-full" => {
                        let writable: Vec<_> = app
                            .chats
                            .iter()
                            .filter(|chat| crate::ui::dialogs::forwardable(chat))
                            .map(|chat| chat.id.clone())
                            .collect();
                        app.forward_recipients = writable
                            .into_iter()
                            .take(crate::model::FORWARD_LIMIT)
                            .collect();
                    }
                    // A message forwarded many times, which goes to one chat.
                    "forward-once" => {
                        app.forward_limit = 1;
                        app.forward_recipients = vec![SAMPLES[0].id.to_owned()];
                    }
                    _ => {}
                }
            }
            "unlink" => app.dialog = Some(Dialog::ConfirmUnlink),
            "clear-media" => {
                app.dialog = Some(Dialog::ConfirmClearMediaCache(app.account().id.clone()));
            }
            "leave-group" => {
                let group = SAMPLES[1].id.to_owned();
                app.open_chat = Some(group.clone());
                app.dialog = Some(Dialog::ConfirmLeaveGroup(group));
            }
            "left-group" => {
                // The chat after the phone confirmed the leave.
                let group = SAMPLES[1].id.to_owned();
                let ours: Vec<String> = app.our_ids().into_iter().map(str::to_owned).collect();
                if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == group) {
                    chat.left = true;
                    chat.read_only = true;
                    chat.participants.retain(|id| !ours.contains(id));
                }
                app.open_chat = Some(group);
            }
            "leave-channel" => {
                let channel = SAMPLES
                    .iter()
                    .find(|sample| sample.id.ends_with("@newsletter"))
                    .expect("channel sample")
                    .id
                    .to_owned();
                app.open_chat = Some(channel.clone());
                app.dialog = Some(Dialog::ConfirmLeaveGroup(channel));
            }
            "toasts" => {
                app.toast("History loaded");
                app.toast_error(
                    "Could not open the attachment: No application knows how to open \"Notes on the Engine.pdf\" (error -10814)",
                );
            }
            "delete-chat" => {
                app.dialog = app.open_chat.clone().map(Dialog::ConfirmDeleteChat);
            }
            "export-chat" | "export-chat-progress" => {
                app.dialog = app.open_chat.clone().map(|chat| Dialog::ExportChat {
                    chat,
                    include_media: true,
                });
                if part == "export-chat-progress" {
                    app.chat_export = Some((
                        1,
                        crate::archive::chat_export::Counts {
                            messages: 128,
                            files: 12,
                            missing: 2,
                        },
                    ));
                }
            }
            "clear-chat" => {
                app.dialog = app.open_chat.clone().map(Dialog::ConfirmClearChat);
            }
            "select" => {
                if let Some(chat) = app.open_chat.clone() {
                    let ids: Vec<String> = app
                        .conversations
                        .get(&chat)
                        .map(|conversation| {
                            conversation
                                .messages
                                .iter()
                                .rev()
                                .take(3)
                                .step_by(2)
                                .map(|message| message.id.clone())
                                .rev()
                                .collect()
                        })
                        .unwrap_or_default();
                    app.selection = Some((chat, ids));
                }
            }
            "media-replies" => media_reply_sample(app, None),
            "sticker-replies" => media_reply_sample(app, Some("sticker")),
            "quotes" => {
                quote_sample(app);
                app.scroll_to_bottom = false;
                app.at_bottom = false;
                app.scroll_anchor = Some("quote-own".into());
            }
            "quote-jump" => {
                // A clicked quote has scrolled back to the message it quotes,
                // which flashes.
                quote_sample(app);
                let group = SAMPLES[1].id;
                let target = format!("{group}-3");
                app.scroll_to_bottom = false;
                app.at_bottom = false;
                app.scroll_anchor = Some(target.clone());
                app.jump_highlight = Some(crate::app::JumpHighlight::new(group.to_owned(), target));
            }
            "unread-divider" => {
                let id = SAMPLES[1].id.to_owned();
                app.open_chat = Some(id.clone());
                app.unread_divider = Some(crate::app::UnreadDivider {
                    chat: id,
                    count: 3,
                    placed: false,
                });
                app.scroll_to_bottom = true;
            }
            "invite" => {
                app.invite = Some(crate::model::GroupInvite {
                    code: "DemoInviteCode123".into(),
                    state: crate::model::InviteState::Ready(crate::model::InviteInfo {
                        id: "120363000000000000@g.us".into(),
                        subject: "Analytical Engine Club 🛠️".into(),
                        description: Some(
                            "Notes, diagrams and bad puns about difference engines.".into(),
                        ),
                        members: 42,
                        approval: true,
                    }),
                });
                app.dialog = Some(Dialog::JoinGroup);
            }
            "delete-message" => {
                app.dialog = app
                    .open_chat
                    .clone()
                    .map(|chat| Dialog::ConfirmDeleteMessage {
                        chat,
                        message: "ada-emoji".to_owned(),
                        for_everyone: true,
                    });
            }
            "remove-pack" => {
                apply_flags(app, Some("stickers"));
                app.dialog = Some(Dialog::ConfirmRemoveStickerPack {
                    name: "Happy Frogs".to_owned(),
                    dir: std::path::PathBuf::from("Happy Frogs"),
                });
            }
            "delete-message-mine" => {
                app.dialog = app
                    .open_chat
                    .clone()
                    .map(|chat| Dialog::ConfirmDeleteMessage {
                        chat,
                        message: "ada-format".to_owned(),
                        for_everyone: false,
                    });
            }
            "select-delete" => {
                if let Some(chat) = app.open_chat.clone() {
                    app.selection =
                        Some((chat, vec!["ada-format".to_owned(), "ada-reply".to_owned()]));
                    app.open_selection_delete_menu = true;
                }
            }
            "delete-selection" => {
                if let Some(chat) = app.open_chat.clone() {
                    let messages = vec!["ada-doc".to_owned(), "ada-reply".to_owned()];
                    app.selection = Some((chat.clone(), messages.clone()));
                    app.dialog = Some(Dialog::ConfirmDeleteSelection {
                        chat,
                        messages,
                        for_everyone: false,
                    });
                }
            }
            "new-contact" => app.dialog = Some(Dialog::NewContact),
            // A formatted number with no name: the dialog offers Message.
            "new-contact-number" => {
                app.dialog = Some(Dialog::NewContact);
                app.new_contact_phone = "+1 (555) 010-4477".to_owned();
            }
            // The switcher under our avatar open with the one account.
            "account-menu" => app.account_menu = true,
            // A second number linked beside the first, with unread chats of
            // its own, and the switcher under our avatar open; with
            // `accounts-muted` that number's notifications are off.
            "accounts" | "accounts-closed" | "accounts-muted" => {
                if app.accounts.len() < 2 {
                    let id = crate::model::AccountId::parse("2").expect("demo account");
                    if let Ok((mut work, _)) = crate::account::Account::detached(
                        &app.dirs,
                        id,
                        crate::settings::AccountSettings::default(),
                    ) {
                        work.me = Some("15550002222@s.whatsapp.net".into());
                        work.me_name = Some("Carmine (Studio)".into());
                        work.link = crate::backend::LinkStatus::Connected;
                        for (id, name, unread) in [
                            ("15550003333@s.whatsapp.net", "Grace", 2),
                            ("120363000000000099@g.us", "Studio team", 5),
                        ] {
                            let mut chat = Chat::new(id.into(), name.into());
                            chat.unread = unread;
                            chat.last_activity = crate::util::now();
                            work.chats.push(chat);
                        }
                        app.accounts.push(work);
                    }
                }
                if part == "accounts-muted"
                    && let Some(work) = app.accounts.get_mut(1)
                {
                    work.settings.notifications = false;
                }
                app.account_menu = part != "accounts-closed";
            }
            // Every account's unread chats in the list column, after one of
            // the `accounts` pages has linked the second number; its chats
            // get a last message to preview.
            "all-unread" => {
                if let Some(work) = app.accounts.get_mut(1) {
                    for (chat, text, sender) in [
                        (
                            "15550003333@s.whatsapp.net",
                            "Can you send the final cut tonight?",
                            None,
                        ),
                        (
                            "120363000000000099@g.us",
                            "The client approved the new logo",
                            Some(("15550004444@s.whatsapp.net", "Linus Moreau")),
                        ),
                    ] {
                        if let Some(chat) = work.chats.iter_mut().find(|row| row.id == chat) {
                            let (sender, sender_name) = match sender {
                                Some((id, name)) => (id.to_owned(), Some(name.to_owned())),
                                None => (chat.id.clone(), None),
                            };
                            chat.last = Some(crate::model::LastMessage {
                                labelled: false,
                                from_me: false,
                                sender,
                                sender_name,
                                summary: text.to_owned(),
                                full: text.to_owned(),
                                status: crate::model::Delivery::Delivered,
                            });
                        }
                    }
                }
                app.show_all_unread = true;
            }
            // One pinned message: its line under the chat header and its mark
            // on the bubble.
            "pinned" => pin_sample(app),
            "light" => {
                app.settings.theme = ThemeChoice::Light;
            }
            "messages" => {
                app.settings.theme = ThemeChoice::Messages;
            }
            // Pin the appearance for offline visual checks on either desktop.
            "messages-light" | "messages-dark" => {
                let (filename, palette) = if part == "messages-dark" {
                    ("Messages dark.json", crate::theme::Palette::messages())
                } else {
                    (
                        "Messages light.json",
                        crate::theme::Palette::messages_light(),
                    )
                };
                app.settings.custom_theme = Some(filename.into());
                app.settings.custom_theme_cache = Some(crate::theme::CustomTheme {
                    filename: filename.into(),
                    palette,
                });
            }
            "login" => {
                unlink(app);
                app.link = LinkStatus::Unlinked {
                    qr: Some(sample_qr()),
                    pair_code: None,
                    pairing_phone: None,
                };
            }
            "pair" => {
                unlink(app);
                app.link = LinkStatus::Unlinked {
                    qr: None,
                    pair_code: Some("FWAP1234".into()),
                    pairing_phone: Some("15550001111".into()),
                };
            }
            "phone" => {
                unlink(app);
                app.link = LinkStatus::Unlinked {
                    qr: Some(sample_qr()),
                    pair_code: None,
                    pairing_phone: None,
                };
                app.dialog = Some(Dialog::PairWithPhone);
            }
            "offline" => {
                app.link = LinkStatus::Disconnected {
                    reason: "stream ended".into(),
                };
            }
            "syncing" => app.syncing = true,
            // Ada shares where she is now.
            "live" => {
                let ada = SAMPLES[0].id;
                let now = crate::util::now();
                let mut row = message(
                    ada,
                    "ada-live-now",
                    false,
                    now - 60 * 12,
                    Content::LiveLocation {
                        latitude: 51.5226,
                        longitude: -0.1571,
                        accuracy_m: Some(12),
                        speed_mps: Some(1.4),
                        heading_deg: Some(90),
                        sequence: 14,
                        ended: false,
                        updated: now - 60,
                        // The phone has posted newer positions this device
                        // cannot read, so the card says where they are.
                        newer_on_phone: true,
                    },
                );
                row.thumbnail = Some(sample_map());
                // Then a plain location of our own, without a preview.
                let pinned = message(
                    ada,
                    "ada-location-now",
                    true,
                    now - 60 * 2,
                    Content::Location {
                        latitude: 51.5226,
                        longitude: -0.1571,
                        name: None,
                        address: None,
                    },
                );
                if let Some(conversation) = app.conversations.get_mut(ada) {
                    conversation.messages.push(row);
                    conversation.messages.push(pinned);
                }
                app.open_chat = Some(ada.to_owned());
                app.scroll_to_bottom = true;
            }
            // Our phone shares a live location in our own chat, masked from
            // linked devices as WhatsApp does.
            "live-phone" => {
                let now = crate::util::now();
                let messages = vec![
                    message(
                        ME,
                        "self-note",
                        true,
                        now - 60 * 5,
                        Content::text("Parking"),
                    ),
                    message(
                        ME,
                        "self-live",
                        true,
                        now - 60 * 2,
                        Content::PhoneOnly {
                            view_once: false,
                            live_location: true,
                            once: None,
                        },
                    ),
                ];
                let mut chat = Chat::new(ME.into(), "You".into());
                chat.last_activity = now;
                chat.last = messages.last().map(|last| crate::model::LastMessage {
                    labelled: last.content.labelled(),
                    from_me: true,
                    sender: last.sender.clone(),
                    sender_name: None,
                    summary: last.summary(),
                    full: last.content.full_summary(),
                    status: last.status,
                });
                app.chats.insert(0, chat);
                app.conversations.insert(
                    ME.into(),
                    Conversation {
                        messages,
                        complete: true,
                        requested: true,
                        phone_exhausted: true,
                        ..Default::default()
                    },
                );
                app.open_chat = Some(ME.into());
                app.typing.clear();
                app.scroll_to_bottom = true;
            }
            "composer-format" => {
                app.composer = "Meet *tomorrow* at _noon_, ~Monday~ Tuesday. `Room 42` 👍🏽".into();
                app.focus_composer = true;
            }
            "typing" => {
                app.composer = (1..=9)
                    .map(|line| format!("line {line}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                app.focus_composer = true;
            }
            // The card above the composer for a link being written, loaded
            // and shown.
            "link-preview" | "link-preview-loading" => {
                const LINK: &str = "https://spotifast.rocks/";
                app.open_chat = Some(SAMPLES[0].id.to_owned());
                app.composer = format!("Have you tried {LINK} yet?");
                app.composer_preview = Some(crate::app::ComposerPreview {
                    account: app.account().id.clone(),
                    chat: SAMPLES[0].id.to_owned(),
                    url: LINK.to_owned(),
                    state: if part == "link-preview" {
                        crate::app::LinkPreviewState::Ready(crate::model::ComposedPreview {
                            preview: LinkPreview {
                                url: LINK.to_owned(),
                                title: Some("spotifast.rocks".into()),
                                description: Some(
                                    "Spotify, native and fast. A lightweight Spotify client written in Rust."
                                        .into(),
                                ),
                            },
                            thumbnail: Some(stock::thumbnail(stock::SPOTIFAST)),
                        })
                    } else {
                        crate::app::LinkPreviewState::Loading
                    },
                });
                app.focus_composer = true;
            }
            "composer-tools" => {
                app.open_chat = Some(SAMPLES[0].id.to_owned());
                app.composer_tools_open = true;
                app.focus_composer = true;
            }
            "camera" | "camera-failed" => {
                app.open_chat = Some(SAMPLES[0].id.to_owned());
                // A stock picture stands in for the camera, as in calls.
                app.camera_chat = app.camera_target();
                app.camera = Some(if part == "camera" {
                    crate::camera::Viewfinder::showing(camera_frame())
                } else {
                    crate::camera::Viewfinder::failed("no camera is connected")
                });
            }
            "mention" => {
                let group = SAMPLES[1].id;
                app.open_chat = Some(group.to_owned());
                app.composer = "@mi".to_owned();
                app.mention_start = Some(0);
                app.mention_selected = 0;
                app.focus_composer = true;
            }
            "mention-everyone" => {
                let group = SAMPLES[1].id;
                app.open_chat = Some(group.to_owned());
                app.composer = "@".to_owned();
                app.mention_start = Some(0);
                app.mention_selected = 0;
                app.focus_composer = true;
            }
            "emoji-complete" => {
                app.composer = "hello :gri".to_owned();
                app.emoji_start = Some(6);
                app.emoji_selected = 0;
                app.focus_composer = true;
            }
            // Emoji typed among words, to see how large the composer draws them.
            "composer-emoji" => {
                app.composer = "hola 😀 qué tal 🎉 todo bien".to_owned();
                app.focus_composer = true;
            }
            // The strips above the composer: a reply, an edit, and a voice
            // message WhatsApp refused.
            "reply" => {
                app.open_chat = Some(SAMPLES[0].id.to_owned());
                app.reply_to = Some("ada-photo".into());
                app.focus_composer = true;
            }
            "private-reply" | "private-reply-menu" | "private-reply-locked-source" => {
                let group = SAMPLES[1].id;
                app.open_chat = Some(group.into());
                if part == "private-reply-menu" {
                    app.open_message_menu = message_menu(app, "group-photo");
                    app.scroll_to_bottom = false;
                    app.scroll_anchor = Some("group-photo".into());
                } else if part == "private-reply-locked-source" {
                    let recipient = app.conversations[group]
                        .message("group-photo")
                        .unwrap()
                        .sender
                        .clone();
                    if !app.chats.iter().any(|chat| chat.id == recipient) {
                        app.chats.push(Chat::new(
                            recipient.clone(),
                            "Private recipient fixture".into(),
                        ));
                    }
                    app.conversations.entry(recipient.clone()).or_default();
                    app.open_chat = Some(recipient);
                    app.reply_to = Some(crate::model::ReplyTarget {
                        id: "group-photo".into(),
                        chat: Some(group.into()),
                    });
                    app.chats
                        .iter_mut()
                        .find(|chat| chat.id == group)
                        .unwrap()
                        .locked = true;
                } else {
                    app.actions.push(crate::model::Action::ReplyPrivately {
                        chat: group.into(),
                        message: "group-photo".into(),
                    });
                }
            }
            "edit" => {
                let chat = SAMPLES[0].id;
                app.open_chat = Some(chat.to_owned());
                let own =
                    app.conversations.get(chat).and_then(|conversation| {
                        conversation.messages.iter().rev().find_map(|message| {
                            match &message.content {
                                Content::Text { text, .. } if message.from_me => {
                                    Some((message.id.clone(), text.clone()))
                                }
                                _ => None,
                            }
                        })
                    });
                if let Some((id, text)) = own {
                    app.composer = text;
                    app.editing = Some(id);
                }
                app.focus_composer = true;
            }
            // Reading back through the first chat, away from its end: the
            // button back to the newest message shows.
            "scrolled" => {
                let chat = SAMPLES[0].id;
                app.open_chat = Some(chat.to_owned());
                app.scroll_to_bottom = false;
                app.at_bottom = false;
                app.scroll_anchor = app
                    .conversations
                    .get(chat)
                    .and_then(|conversation| conversation.messages.get(4))
                    .map(|message| message.id.clone());
            }
            // The group photo's reaction list open, with our own reaction
            // among the others: each emoji of its summary reacts with it.
            "reaction-list" => {
                app.open_chat = Some(SAMPLES[1].id.to_owned());
                app.scroll_to_bottom = false;
                app.at_bottom = false;
                app.scroll_anchor = Some("group-photo".into());
                let me = app.me.clone().unwrap_or_default();
                if let Some(row) = app
                    .conversations
                    .get_mut(SAMPLES[1].id)
                    .and_then(|conversation| conversation.message_mut("group-photo"))
                    && !row.reactions.iter().any(|reaction| reaction.from_me)
                {
                    row.reactions.push(Reaction {
                        sender: me,
                        from_me: true,
                        emoji: "🔥".into(),
                    });
                }
            }
            // The group photo with its reactions, and the day above it.
            "reactions" => {
                app.open_chat = Some(SAMPLES[1].id.to_owned());
                app.scroll_to_bottom = false;
                app.at_bottom = false;
                app.scroll_anchor = Some("group-photo".into());
            }
            "unsent-voice" => {
                let chat = SAMPLES[0].id;
                app.open_chat = Some(chat.to_owned());
                app.unsent_voice =
                    Some((chat.to_owned(), vec![0.0; crate::voice::RATE as usize * 6]));
            }
            // A photo of the album coming in, and a file going out.
            "transfers" => {
                media_album_sample(app, true);
                let chat = SAMPLES[0].id;
                let messages = &mut app.conversations.get_mut(chat).unwrap().messages;
                messages[1].content.media_at_mut(None).unwrap().state =
                    crate::model::MediaState::Downloading;
                app.download_progress
                    .entry(chat.into())
                    .or_default()
                    .insert("album-1".into(), 40);
                app.uploads.push(crate::model::Upload {
                    gate: crate::model::UploadGate::default(),
                    id: 1,
                    chat: chat.into(),
                    name: "Quarterly report.pdf".into(),
                    percent: 62,
                    seconds_left: Some(18),
                });
            }
            // Show two simultaneous group typers.
            "typers" => {
                let group = SAMPLES[1].id;
                app.open_chat = Some(group.to_owned());
                if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == group) {
                    chat.unread = 0;
                }
                app.typing.insert(
                    group.to_owned(),
                    vec![
                        (
                            "491702222222@s.whatsapp.net".to_owned(),
                            crate::model::ChatActivity::Typing,
                            std::time::Instant::now(),
                        ),
                        (
                            "491703333333@s.whatsapp.net".to_owned(),
                            crate::model::ChatActivity::Typing,
                            std::time::Instant::now(),
                        ),
                    ],
                );
            }
            // A contact recording a voice message instead of typing.
            "voice-presence" => {
                let chat = SAMPLES[0].id;
                app.open_chat = Some(chat.to_owned());
                app.typing.insert(
                    chat.to_owned(),
                    vec![(
                        chat.to_owned(),
                        crate::model::ChatActivity::RecordingAudio,
                        std::time::Instant::now() + std::time::Duration::from_secs(3600),
                    )],
                );
            }
            "wide" => app.settings.sidebar_width = 560.0,
            "search" => {
                app.search = "do".into();
                let mut hits = Vec::new();
                for (chat, id) in [
                    ("120363012345678901@g.us", "group-reply"),
                    ("120363012345678901@g.us", "group-photo"),
                    ("14155550199@s.whatsapp.net", "14155550199@s.whatsapp.net-1"),
                ] {
                    if let Some(message) = app
                        .conversations
                        .get(chat)
                        .and_then(|conversation| conversation.message(id))
                    {
                        hits.push(message.clone());
                    }
                }
                hits.sort_by_key(|message| std::cmp::Reverse(message.timestamp));
                app.search_hits = hits;
            }
            "audio-types" => {
                let chat = app.open_chat.clone().unwrap_or_default();
                if let Some(conversation) = app.conversations.get_mut(&chat) {
                    let source = conversation
                        .messages
                        .iter()
                        .find(|message| message.id == "ada-voice")
                        .cloned();
                    if let Some(source) = source {
                        conversation.messages = [
                            ("audio-original", true, false, 8),
                            ("audio-file", false, false, 52),
                            ("audio-forwarded", false, true, 52),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(index, (id, voice_note, forwarded, seconds))| {
                            let mut row = source.clone();
                            row.id = id.into();
                            row.timestamp += index as i64;
                            row.forwarded = forwarded;
                            if let Content::Audio {
                                seconds: duration,
                                voice_note: note,
                                ..
                            } = &mut row.content
                            {
                                *duration = Some(seconds);
                                *note = voice_note;
                            }
                            row
                        })
                        .collect();
                    }
                }
            }
            "voice" => {
                // Use a valid clip for playback tests.
                let tone: Vec<f32> = (0..crate::voice::RATE * 6)
                    .map(|i| {
                        let t = i as f32 / crate::voice::RATE as f32;
                        (t * 220.0 * std::f32::consts::TAU).sin() * 0.4 * (t * 1.3).sin().abs()
                    })
                    .collect();
                let path = app.dirs.media_cache_dir().join("demo-voice.ogg");
                if let Ok(bytes) = crate::voice::encode(&tone) {
                    let _ = std::fs::create_dir_all(path.parent().expect("a directory"));
                    let _ = std::fs::write(&path, bytes);
                }
                let waveform = crate::voice::waveform(&tone);
                let open = app.open_chat.clone().unwrap_or_default();
                for id in ["ada-voice", "you-voice"] {
                    if let Some(message) = app
                        .conversations
                        .get_mut(&open)
                        .and_then(|conversation| conversation.message_mut(id))
                        && let crate::model::Content::Audio {
                            media,
                            waveform: bars,
                            seconds,
                            ..
                        } = &mut message.content
                    {
                        media.path = Some(path.clone());
                        *bars = waveform.clone();
                        *seconds = Some(6);
                    }
                }
            }
            "recording" => app.recording = Some(crate::audio::Recorder::rehearsal()),
            // Shows the native image preview over the demo chat.
            "preview" => {
                // Three photos with a text between the second and the third,
                // the viewer open on the second over the chat's album.
                let chat = app.open_chat.clone().expect("demo chat");
                let photos = [stock::ENGINE, stock::LAUNCH, stock::SPACEWALK];
                let now = crate::util::now();
                let mut rows = photos
                    .iter()
                    .enumerate()
                    .map(|(index, photo)| {
                        let mut attachment = media(
                            "image/jpeg",
                            photo.bytes.len() as u64,
                            Some(photo.width),
                            Some(photo.height),
                        );
                        attachment.path =
                            Some(stock::save_photo(&app.dirs.media_cache_dir(), *photo));
                        let mut row = message(
                            &chat,
                            &format!("preview-{index}"),
                            false,
                            now + index as i64 * 2,
                            Content::Image {
                                motion: None,
                                caption: None,
                                media: attachment,
                            },
                        );
                        row.thumbnail = Some(stock::thumbnail(*photo));
                        row
                    })
                    .collect::<Vec<_>>();
                rows.insert(
                    2,
                    message(
                        &chat,
                        "preview-text",
                        false,
                        now + 3,
                        Content::text("One more photo below."),
                    ),
                );
                let selected = rows[1].content.media().unwrap().path.clone();
                app.viewer_media = rows
                    .iter()
                    .flat_map(crate::model::MediaItem::of_message)
                    .collect();
                app.conversations.get_mut(&chat).unwrap().messages = rows;
                app.viewer_media_chat = Some(chat.clone());
                app.image_preview = Some(crate::image_preview::PreviewState::new(
                    selected,
                    chat,
                    "preview-1".to_owned(),
                ));
            }
            // The viewer over a group's album: the header names each picture's
            // sender before the group's own name, and changes as the album
            // steps between people.
            "preview-group" => {
                let chat = SAMPLES[1].id.to_owned();
                app.open_chat = Some(chat.clone());
                let now = crate::util::now();
                let dir = app.dirs.media_cache_dir();
                let mut rows = Vec::new();
                let photos = [
                    ("491703333333@s.whatsapp.net", "Tom", stock::VENUE),
                    ("491702222222@s.whatsapp.net", "Mira", stock::ENGINE),
                ];
                for (index, (sender, name, photo)) in photos.into_iter().enumerate() {
                    let path = stock::save_photo(&dir, photo);
                    let mut attachment = media(
                        "image/jpeg",
                        photo.bytes.len() as u64,
                        Some(photo.width),
                        Some(photo.height),
                    );
                    attachment.path = Some(path);
                    let mut row = message(
                        &chat,
                        &format!("preview-group-{index}"),
                        false,
                        now + index as i64 * 2,
                        Content::Image {
                            motion: None,
                            caption: None,
                            media: attachment,
                        },
                    );
                    row.sender = sender.to_owned();
                    row.sender_name = Some(name.to_owned());
                    row.thumbnail = Some(stock::thumbnail(photo));
                    rows.push(row);
                }
                app.viewer_media = rows
                    .iter()
                    .flat_map(crate::model::MediaItem::of_message)
                    .collect();
                let path = app.viewer_media.first().and_then(|item| item.path.clone());
                app.conversations
                    .get_mut(&chat)
                    .expect("sample group")
                    .messages
                    .extend(rows);
                app.viewer_media_chat = Some(chat.clone());
                app.image_preview = Some(crate::image_preview::PreviewState::new(
                    path,
                    chat,
                    "preview-group-0".to_owned(),
                ));
            }
            "compose-emoji" => {
                app.composer = "Andiamo 😊 con due 👍🏽 e poi testo normale".to_owned();
            }
            "attachment-draft-away" | "attachment-draft-return" => {
                apply_flags(app, Some("staged"));
                app.actions
                    .push(crate::model::Action::OpenChat(SAMPLES[1].id.into()));
                if part == "attachment-draft-return" {
                    app.actions
                        .push(crate::model::Action::OpenChat(SAMPLES[0].id.into()));
                }
            }
            "forward-portuguese" => {
                apply_flags(app, Some("forward"));
                app.locale = crate::i18n::Locale::PortugueseBrazil;
            }
            "view-once" | "view-once-off" => {
                let (photo, _) = sample_files(app);
                app.stage(crate::app::Pending::File(photo));
                app.pending_view_once = part == "view-once";
                app.composer = "One moment, just for you.".into();
            }
            "staged-large" => {
                app.stage(crate::app::Pending::Picture {
                    width: 4096,
                    height: 2048,
                    rgba: std::sync::Arc::new([30, 120, 180, 255].repeat(4096 * 2048)),
                });
                app.composer = "Large synthetic pasted photo".into();
            }
            "staged" => {
                let (photo, _) = sample_files(app);
                let side = 48usize;
                let rgba: Vec<u8> = (0..side * side)
                    .flat_map(|index| {
                        let x = (index % side) as u8;
                        let y = (index / side) as u8;
                        [x * 5, 120, 255 - y * 5, 255]
                    })
                    .collect();
                app.stage(crate::app::Pending::Picture {
                    width: side,
                    height: side,
                    rgba: std::sync::Arc::new(rgba),
                });
                app.stage(crate::app::Pending::File(photo.clone()));
                // The same picture staged to go as a document shows as a file.
                app.stage(crate::app::Pending::Document(photo));
                app.stage(crate::app::Pending::File("/tmp/notes.pdf".into()));
                app.composer = "Look at these".into();
            }
            // Opens the cropper on a sample picture. The demo has no worker
            // to read a picture's size, so it is read here instead.
            "crop" => {
                let (photo, _) = sample_files(app);
                let (width, height) = image::image_dimensions(&photo).unwrap_or((4, 3));
                // The photo is named by the strip, so another page having
                // staged pictures already cannot point this at the wrong one.
                let target = app.stage(crate::app::Pending::File(photo.clone()));
                app.picture_edit = Some(crate::model::PictureEdit::new(
                    target,
                    crate::model::PictureSource::File(photo),
                    width,
                    height,
                ));
            }
            "archived" => app.show_archived = true,
            "labels" | "label-chips" | "label-menu" => labels_sample(app),
            "label-filter" => {
                labels_sample(app);
                app.label_filter = Some("label-work".into());
            }
            "labels-dialog" => {
                labels_sample(app);
                app.dialog = Some(Dialog::Labels);
            }
            // The Communities tab: the list alone, a community's overview
            // beside it, and one of its groups open beside it.
            "communities" | "communities-list" | "communities-chat" => {
                communities_sample(app);
                app.page = Page::Communities;
                app.open_chat = None;
                match part {
                    "communities" => {
                        app.selected_community = Some(COMMUNITY.into());
                    }
                    "communities-chat" => app.open_chat = Some(SAMPLES[1].id.to_owned()),
                    _ => {}
                }
            }
            // A community's group in the chat list and open, with its info
            // panel (`community-chat`) or without (`community-badges`).
            "community-chat" | "community-badges" => {
                communities_sample(app);
                app.page = Page::Chats;
                app.open_chat = Some(SAMPLES[1].id.to_owned());
                if part == "community-chat" {
                    info_sample(app, SAMPLES[1].id, InfoView::Overview);
                }
            }
            "chat-search" => chat_search_sample(app, "engine"),
            // A search typed without accents finds the words written with
            // them, and in capitals.
            "chat-search-accents" => {
                let chat = SAMPLES[0].id.to_owned();
                let now = crate::util::now();
                if let Some(conversation) = app.conversations.get_mut(&chat) {
                    for (index, (from_me, text)) in [
                        (false, "Coffee first? The Café Lumière opens at eight ☕"),
                        (true, "Their crème brûlée is worth the queue"),
                        (false, "CAFÉ ÀS OITO, then the workshop"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        conversation.messages.push(message(
                            &chat,
                            &format!("fs-whats-accents-demo-{index}"),
                            from_me,
                            now - 40 + index as i64,
                            Content::text(text),
                        ));
                    }
                }
                chat_search_sample(app, "cafe");
            }
            // Right-to-left previews with emoji.
            "chat-search-rtl" => chat_search_sample(app, "שלום"),
            // The same pane with the day filter open.
            "chat-search-day" => {
                chat_search_sample(app, "engine");
                app.chat_search_day = app
                    .chat_search_hits
                    .first()
                    .and_then(|hit| crate::util::day_key(hit.timestamp));
                if let Some(day) = app.chat_search_day {
                    app.chat_search_month = day;
                    app.chat_search_hits
                        .retain(|hit| crate::util::day_key(hit.timestamp) == Some(day));
                }
                app.chat_search_calendar = true;
            }
            "unread" => app.chat_filter = crate::model::ChatFilter::Unread,
            "private" => app.chat_filter = crate::model::ChatFilter::Private,
            "favorites" => app.chat_filter = crate::model::ChatFilter::Favorites,
            "groups" => app.chat_filter = crate::model::ChatFilter::Groups,
            "picker" => app.picker = Some(crate::model::PickerTab::Emoji),
            "stickers" => sticker_sample(app, crate::model::StickerShelf::Recent, ""),
            "sticker-favorites" => sticker_sample(app, crate::model::StickerShelf::Favorites, ""),
            "sticker-received" => sticker_sample(app, crate::model::StickerShelf::Received, ""),
            "sticker-pack" => {
                let pack =
                    crate::model::StickerShelf::Pack(app.dirs.media_cache_dir().join("Ducks"));
                sticker_sample(app, pack, "")
            }
            "sticker-search" => sticker_sample(app, crate::model::StickerShelf::Recent, "laugh"),
            "sticker-animated" => animated_sticker_sample(app),
            "sticker-add" => sticker_sample(app, crate::model::StickerShelf::Add, ""),
            // A received sticker shown large, not yet a favorite, naming the
            // pack and publisher its file carries.
            "sticker-view" => {
                sticker_sample(app, crate::model::StickerShelf::Recent, "");
                app.picker = None;
                app.sticker_view = app.stickers_received.first().and_then(|path| {
                    let info = crate::sticker_meta::StickerInfo {
                        pack_name: "Good dogs".into(),
                        publisher: "Ada Lovelace".into(),
                        emojis: vec!["🐶".into()],
                        ..Default::default()
                    };
                    let tagged = crate::sticker_meta::write(&std::fs::read(path).ok()?, &info)?;
                    let named = path.with_file_name("good-dogs.webp");
                    std::fs::write(&named, tagged).ok()?;
                    Some(crate::image_preview::StickerPreview::new(named))
                });
            }
            // An audio sticker's bubble, with the speaker in its corner.
            "sticker-sound-bubble" => {
                // The chat ends at the sticker, so it is on screen.
                if let Some(chat) = app.conversations.get_mut(SAMPLES[0].id)
                    && let Some(at) = chat
                        .messages
                        .iter()
                        .position(|row| row.id == "ada-audio-sticker")
                {
                    chat.messages.truncate(at + 1);
                }
            }
            // An audio sticker shown large, with its sound button.
            "sticker-sound" => {
                sticker_sample(app, crate::model::StickerShelf::Recent, "");
                app.picker = None;
                app.sticker_view = app.stickers_received.first().map(|path| {
                    let mut view = crate::image_preview::StickerPreview::new(path.clone());
                    view.sound = Some("ada-audio-sticker".to_owned());
                    view
                });
            }
            "sticker-maker" => {
                let (photo, _) = sample_files(app);
                let crop = crate::model::StickerCrop::centered(900, 1200).resized(620, 900, 1200);
                app.sticker_draft = Some(crate::model::StickerDraft {
                    source: photo,
                    width: 900,
                    height: 1200,
                    transparent: false,
                    crop: crop.moved(0, 130, 900, 1200),
                    keep_transparent: false,
                    emojis: "🌅 🌊".into(),
                });
                app.dialog = Some(Dialog::StickerMaker);
            }
            "sticker-pack-message" | "sticker-pack-view" => {
                shared_pack_sample(app, part == "sticker-pack-view")
            }
            "long-document-names" => long_document_names_sample(app),
            "gifs" | "gifs-more" => {
                app.gif_next_offset = (part == "gifs-more").then_some(24);
                app.picker = Some(crate::model::PickerTab::Gifs);
                app.settings.giphy_key = "demo".into();
                let (still, animated) = sample_files(app);
                app.gif_results = (0..6)
                    .map(|index| crate::model::Gif {
                        id: format!("demo{index}"),
                        still: Some(still.clone()),
                        animated: Some(animated.clone()),
                        animated_source: None,
                        mp4: String::new(),
                        width: 200,
                        height: if index % 2 == 0 { 150 } else { 200 },
                    })
                    .collect();
            }
            // Show the rejected GIPHY key state.
            "gifs-badkey" => {
                app.picker = Some(crate::model::PickerTab::Gifs);
                app.settings.giphy_key = "demo".into();
                app.gif_error = Some(crate::model::GifError {
                    message: "GIPHY rejected the API key (error 401).".into(),
                    bad_key: true,
                });
            }
            // With "voice": the menu of a playable voice message, which
            // lists every playback speed.
            "voice-menu" => app.open_message_menu = message_menu(app, "ada-voice"),
            "react-menu" => {
                app.open_message_menu = message_menu(app, "ada-link");
                if let Some(row) = app
                    .conversations
                    .get_mut(SAMPLES[0].id)
                    .and_then(|conversation| conversation.message_mut("ada-link"))
                {
                    row.delivered_at = Some(row.timestamp);
                    row.read_at = Some(row.timestamp + 60 * 60 * 7);
                }
            }
            "starred" => starred_sample(app, None),
            "star-menu" => starred_sample(app, Some("ada-link")),
            "react-picker" => {
                let chat = SAMPLES[0].id.to_owned();
                app.reaction_target = Some((chat, "ada-link".into()));
                app.reaction_beside_menu = true;
                app.scroll_to_bottom = false;
                app.scroll_anchor = Some("ada-link".into());
                app.picker_focus = true;
                app.settings.recent_emoji = vec![
                    "👍".into(),
                    "❤️".into(),
                    "😂".into(),
                    "🦀".into(),
                    "🎉".into(),
                    "🔥".into(),
                ];
                app.settings.reaction_emoji = app
                    .settings
                    .recent_emoji
                    .iter()
                    .map(|emoji| (emoji.clone(), 1))
                    .collect();
            }
            "react-picker-empty" => {
                let chat = SAMPLES[0].id.to_owned();
                app.reaction_target = Some((chat, "ada-link".into()));
                app.reaction_beside_menu = true;
                app.scroll_to_bottom = false;
                app.scroll_anchor = Some("ada-link".into());
                app.picker_focus = true;
                app.settings.recent_emoji.clear();
            }
            "react-custom" => {
                if let Some(row) = app
                    .conversations
                    .get_mut(SAMPLES[0].id)
                    .and_then(|conversation| conversation.message_mut("ada-link"))
                {
                    row.reactions.retain(|reaction| !reaction.from_me);
                    row.reactions.push(crate::model::Reaction {
                        sender: ME.into(),
                        from_me: true,
                        emoji: "🦀".into(),
                    });
                }
            }
            "react-other" => {
                let group = SAMPLES[1].id;
                app.open_chat = Some(group.to_owned());
                if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == group) {
                    chat.unread = 0;
                }
                app.scroll_to_bottom = true;
            }
            // `archived-unread-120`: that many archived chats unread, for the
            // rail's count ("99+" past 99).
            other
                if let Some(count) = other
                    .strip_prefix("archived-unread-")
                    .and_then(|count| count.parse().ok()) =>
            {
                archived_unread_sample(app, count);
            }
            other => {
                if app.chat(other).is_some() {
                    app.open_chat = Some(other.to_owned());
                    if let Some(chat) = app.chats.iter_mut().find(|chat| chat.id == other) {
                        chat.unread = 0;
                    }
                } else {
                    log::warn!("unknown demo page {other}");
                }
            }
        }
    }
}

const PHONE_MENU_SAMPLE: &str = "Call +1 (555) 010-2040 to arrange the pickup.";

fn phone_menu_sample(app: &mut App) {
    let Some(row) = app
        .conversations
        .get_mut(SAMPLES[0].id)
        .and_then(|conversation| conversation.message_mut("ada-link"))
    else {
        return;
    };
    row.content = Content::text(PHONE_MENU_SAMPLE);
    row.from_me = false;
    app.open_chat = Some(SAMPLES[0].id.into());
    app.scroll_to_bottom = true;
}

/// Three pinned messages in the first sample chat: their lines under the
/// header, their marks on the bubbles, and the notice each pin leaves in the
/// transcript. Plain text, a long line that gets cut, and emoji, so one
/// capture covers all three.
fn pin_sample(app: &mut App) {
    let chat = SAMPLES[0].id;
    let now = crate::util::now();
    // Each pin is made just after the message it names, and the list is handed
    // over newest first, the way `chat_pins` reads it. The notices then belong
    // one above each pinned message, rather than all at the end of the
    // transcript, which is what the ordering bug looked like.
    let sample = [
        (
            "ada-link",
            "btw I made my own Spotify app from scratch! https://spotifast.rocks/",
            2,
        ),
        ("ada-reply", "Listened, agreed on all three points.", 2),
        ("ada-emoji", "😂🎉", 2),
    ];
    let mut rows = Vec::new();
    for (id, text, after) in sample {
        let sent_at = app
            .conversations
            .get(chat)
            .and_then(|conversation| conversation.message(id))
            .map_or(now, |message| message.timestamp);
        app.pins.entry(chat.into()).or_default().insert(id.into());
        rows.push(crate::archive::Pinned {
            chat: chat.into(),
            id: id.into(),
            pinned_at: sent_at + after,
            expires_at: sent_at + 7 * 24 * 60 * 60,
            text: text.into(),
            from_me: true,
            sent_at,
            pinner: crate::archive::Pinner {
                by_me: true,
                sender: String::new(),
            },
        });
    }
    app.chat_pins.insert(chat.into(), rows);
}

/// A request to open `message`'s menu, in the chat that holds it.
fn message_menu(app: &App, message: &str) -> Option<(crate::model::ChatId, String)> {
    app.conversations
        .iter()
        .find(|(_, conversation)| conversation.message(message).is_some())
        .map(|(chat, _)| (chat.clone(), message.to_owned()))
}

fn unlink(app: &mut App) {
    app.chats.clear();
    app.conversations.clear();
    app.open_chat = None;
    app.me = None;
}

/// Builds synthetic history rows spanning multiple dates for the scrolling-date demo.
/// The native history benchmark: the same 5,000 synthetic
/// messages, loaded in the open chat (`macos::history::synthetic`).
fn history_spike_sample(app: &mut App) {
    use crate::macos::history::synthetic;
    let chat = SAMPLES[0].id;
    let now = crate::util::now();
    let conversation = app.conversations.entry(chat.into()).or_default();
    conversation.messages = (0..synthetic::TOTAL)
        .map(|index| {
            let (own, timestamp, text) = synthetic::message(index, now);
            message(
                chat,
                &format!("history-spike-{index}"),
                own,
                timestamp,
                Content::text(text),
            )
        })
        .collect();
    conversation.complete = true;
    app.open_chat = Some(chat.into());
    app.scroll_to_bottom = true;
}

/// Same long transcript with formatted messages at the tail, no preview requests.
fn history_rich_sample(app: &mut App) {
    history_spike_sample(app);
    let messages = &mut app.conversations.get_mut(SAMPLES[0].id).unwrap().messages;
    let examples = [
        "¿Revisamos el *itinerario* de mañana?",
        "Sí, la salida es a las ~09:00~ *10:30*.",
        "> Punto de encuentro\nNos vemos en la _entrada principal_.",
        "Llevo todo 👍\n- Agua\n- Cámara\n- Mapas",
        "El código de reserva es `RUTA-42`.",
        "Información en https://example.com/ruta y https://example.org/mapa",
        "Puedes escribir a rutas@example.org o llamar al +1 202 555 0142.",
        "¡Gracias, @491701111111! *Nos vemos mañana* 👋",
    ];
    let first = messages.len() - examples.len();
    for (i, body) in examples.into_iter().enumerate() {
        let row = &mut messages[first + i];
        row.content = Content::text(body.to_owned());
    }
    messages.last_mut().unwrap().mentions = vec![MentionRef {
        user: "491701111111".into(),
        id: "491701111111@s.whatsapp.net".into(),
    }];
}

/// A single chat covering interactions with rich content in the native list.
fn history_replies_sample(app: &mut App) {
    history_rich_sample(app);
    let chat = SAMPLES[0].id;
    let rows = &mut app.conversations.get_mut(chat).unwrap().messages;
    let now = crate::util::now();
    let mut add = |id: &str, own, content| {
        let mut row = message(chat, id, own, now, content);
        if id == "route" {
            row.forwarded = true;
        }
        if id == "answer" || id == "confirmed" {
            let mine = id == "confirmed";
            row.quoted = Some(Quoted {
                chat: None,
                id: if mine { "answer" } else { "route" }.into(),
                sender: if mine { ME } else { chat }.into(),
                sender_name: None,
                summary: if mine {
                    "Perfecto, llevo la cámara 📷"
                } else {
                    "*Ruta del mirador*"
                }
                .into(),
                labelled: Some(false),
                mentions: Vec::new(),
            });
            row.reactions.push(Reaction {
                sender: if mine { ME } else { chat }.into(),
                from_me: mine,
                emoji: if mine { "👍" } else { "❤️" }.into(),
            });
        }
        rows.push(row);
    };
    add(
        "route",
        false,
        Content::text(
            "*Ruta del mirador*

Salida a las 7:30 desde el parque.",
        ),
    );
    add(
        "answer",
        true,
        Content::text("Perfecto, llevo la cámara 📷"),
    );
    add(
        "voice-log",
        false,
        Content::Call {
            video: false,
            status: crate::model::CallStatus::Answered,
            duration: 94,
            group: false,
            participants: None,
        },
    );
    add(
        "confirmed",
        false,
        Content::text("¡Genial! Nos vemos en la entrada."),
    );
    add(
        "video-log",
        true,
        Content::Call {
            video: true,
            status: crate::model::CallStatus::Missed,
            duration: 0,
            group: false,
            participants: None,
        },
    );
}

/// Local files only. Exercise each attachment on top of the same long chat.
fn history_clips_sample(app: &mut App) {
    history_media_sample(app);
    let chat = SAMPLES[0].id;
    let dir = app.dirs.media_cache_dir();
    let (_, sticker) = sample_files(app);
    let clip = stock::save(&dir, "demo-video.mp4", stock::VIDEO);
    let now = crate::util::now();
    let rows = &mut app.conversations.get_mut(chat).unwrap().messages;
    let mut picture = media(
        "image/jpeg",
        stock::LAUNCH.bytes.len() as u64,
        Some(640),
        Some(360),
    );
    picture.path = Some(stock::save_photo(&dir, stock::LAUNCH));
    rows.push(message(
        chat,
        "clip-photo",
        false,
        now,
        Content::Image {
            media: picture,
            caption: None,
            motion: Some(crate::model::Motion {
                path: Some(clip.clone()),
                ..Default::default()
            }),
        },
    ));
    let mut decal = media(
        "image/webp",
        stock::ANIMATED_STICKER.len() as u64,
        Some(512),
        Some(512),
    );
    decal.path = Some(sticker);
    rows.push(message(
        chat,
        "clip-audio",
        true,
        now,
        Content::Sticker {
            media: decal,
            animated: true,
            audio: Some(crate::model::Motion {
                path: Some(dir.join("demo-voice.ogg")),
                ..Default::default()
            }),
        },
    ));
    let mut video = media("video/mp4", stock::VIDEO.len() as u64, Some(256), Some(256));
    video.path = Some(clip);
    let mut note = message(
        chat,
        "clip-note",
        false,
        now,
        Content::Video {
            media: video,
            gif: false,
            note: true,
            seconds: Some(stock::CLIP_SECONDS),
            caption: None,
        },
    );
    note.thumbnail = Some(stock::thumbnail(stock::LAUNCH));
    rows.push(note);
    app.scroll_to_bottom = true;
}

fn history_motion_sample(app: &mut App) {
    history_media_sample(app);
    let chat = SAMPLES[0].id;
    let dir = app.dirs.media_cache_dir();
    let (_, sticker) = sample_files(app);
    let rows = &mut app.conversations.get_mut(chat).unwrap().messages;
    let now = crate::util::now();
    let mut gif = media("video/mp4", stock::VIDEO.len() as u64, Some(640), Some(360));
    gif.path = Some(stock::save(&dir, "loop.mp4", stock::VIDEO));
    let mut clip = message(
        chat,
        "loop",
        false,
        now,
        Content::Video {
            media: gif,
            caption: None,
            seconds: Some(stock::CLIP_SECONDS),
            gif: true,
            note: false,
        },
    );
    clip.thumbnail = Some(stock::thumbnail(stock::LAUNCH));
    rows.push(clip);
    for (id, photo) in [
        ("first", stock::SPACEWALK),
        ("second", stock::DUSK),
        ("third", stock::ENGINE),
        ("fourth", stock::LAUNCH),
    ] {
        let mut image = media(
            "image/jpeg",
            photo.bytes.len() as u64,
            Some(photo.width),
            Some(photo.height),
        );
        image.path = Some(stock::save_photo(&dir, photo));
        image.album = Some("mission".into());
        rows.push(message(
            chat,
            id,
            false,
            now,
            Content::Image {
                media: image,
                motion: None,
                caption: (id == "first").then(|| "Diario de la misión 🚀".into()),
            },
        ));
    }
    let mut decal = media(
        "image/webp",
        stock::ANIMATED_STICKER.len() as u64,
        Some(512),
        Some(512),
    );
    decal.path = Some(sticker);
    rows.push(message(
        chat,
        "decal",
        true,
        now,
        Content::Sticker {
            media: decal,
            animated: true,
            audio: None,
        },
    ));
    app.scroll_to_bottom = true;
}

fn history_media_sample(app: &mut App) {
    history_rich_sample(app);
    let chat = SAMPLES[0].id;
    let dir = app.dirs.media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let now = crate::util::now();
    let rows = &mut app.conversations.get_mut(chat).unwrap().messages;
    let mut push = |id, own, content, thumb| {
        let mut row = message(chat, id, own, now, content);
        row.thumbnail = thumb;
        rows.push(row);
    };
    let photo = |picture: stock::Photo, caption: Option<&str>| {
        let mut m = media(
            "image/jpeg",
            picture.bytes.len() as u64,
            Some(picture.width),
            Some(picture.height),
        );
        m.path = Some(stock::save_photo(&dir, picture));
        Content::Image {
            media: m,
            caption: caption.map(str::to_owned),
            motion: None,
        }
    };
    push("media-first", false, photo(stock::SPACEWALK, None), None);
    let mut video = media("video/mp4", stock::VIDEO.len() as u64, Some(640), Some(360));
    video.path = Some(stock::save(&dir, "demo-video.mp4", stock::VIDEO));
    push(
        "media-video",
        true,
        Content::Video {
            media: video,
            caption: None,
            seconds: Some(stock::CLIP_SECONDS),
            gif: false,
            note: false,
        },
        Some(stock::thumbnail(stock::LAUNCH)),
    );
    let title = "La misión en imágenes";
    let url = "https://example.org/mission";
    push(
        "media-link",
        false,
        Content::Text {
            text: url.into(),
            preview: Some(LinkPreview {
                url: url.into(),
                title: Some(title.into()),
                description: Some("Fotos del lanzamiento y de la tripulación".into()),
            }),
        },
        Some(stock::thumbnail(stock::ENGINE)),
    );
    push(
        "media-photo",
        true,
        photo(stock::DUSK, Some("El *lanzamiento* al atardecer 🚀")),
        None,
    );
    let name = "Itinerario.txt";
    let bytes = b"FS Whats demo\n18:30 - Launch\n";
    let mut file = media("text/plain", bytes.len() as u64, None, None);
    file.path = Some(stock::save(&dir, name, bytes));
    push(
        "media-file",
        false,
        Content::Document {
            media: file,
            file_name: name.into(),
            caption: None,
            pages: None,
        },
        None,
    );
    let tone: Vec<f32> = (0..crate::voice::RATE * 6)
        .map(|i| {
            let t = i as f32 / crate::voice::RATE as f32;
            (t * 220.0 * std::f32::consts::TAU).sin() * 0.15 * (t * 1.3).sin().abs()
        })
        .collect();
    if let Ok(bytes) = crate::voice::encode(&tone) {
        let mut audio = media("audio/ogg; codecs=opus", bytes.len() as u64, None, None);
        audio.path = Some(stock::save(&dir, "demo-voice.ogg", &bytes));
        push(
            "media-audio",
            false,
            Content::Audio {
                media: audio,
                seconds: Some(6),
                voice_note: true,
                waveform: crate::voice::waveform(&tone),
            },
            None,
        );
    }
}

fn history_date_sample(app: &mut App) {
    let chat = SAMPLES[0].id;
    let base = crate::util::now() - 3 * 86_400;
    let conversation = app.conversations.entry(chat.into()).or_default();
    conversation.messages = (0..90)
        .map(|index| {
            message(
                chat,
                &format!("history-date-{index}"),
                index % 2 == 0,
                base + (index / 30) * 86_400 + (index % 30) * 60,
                Content::text(format!(
                    "Reference note {} for the design review",
                    index + 1
                )),
            )
        })
        .collect();
    conversation.complete = true;
    app.open_chat = Some(chat.into());
    app.scroll_to_bottom = false;
    app.scroll_anchor = Some("history-date-45".into());
}

fn sample_qr() -> String {
    "2@P0wCq0m3R7bC5w8kJgyEUvE8g4mR6qJ1u5o0dQ+K0nH1Lf6xw1GZrJH9fdQmKX3xJfN0oT2XQ5YV8W2v4u7aV1I=,\
     Q9Y8x7W6v5U4t3S2r1Q0p9O8n7M6l5K4j3I2h1G0f9E8d7C6b5A4z3Y2x1W0=,K8j7H6g5F4d3S2a1Q0w9E8r7T6y5U4i3O2p1L0k9J8h7G6f5D4s3A2z1X0c9V8=,\
     v7B6n5M4k3J2h1G0f9D8s7A6z5X4c3V2b1N0m9L8k7J6h5G4f3D2s1A0q9W8e7R6="
        .to_owned()
}

/// Names of all sample chats.
pub fn sample_ids() -> Vec<&'static str> {
    SAMPLES.iter().map(|sample| sample.id).collect()
}

/// Puts a synthetic call on screen, for the call previews and their layout test.
///
/// Demo mode has no engine, no peer, and no camera, so the surface is handed the same snapshot a
/// real call publishes, filled in by hand: an invented call id, one of the sample chats, and a
/// picture that is plainly a test pattern rather than anybody's room. `incoming` is the call
/// waiting to be accepted; otherwise the call is one that has been up for a few minutes.
/// Calls across the sample chats: answered, missed, declined and unanswered,
/// voice and video, one in a group.
fn call_entries(now: i64) -> Vec<Message> {
    use crate::model::CallStatus;
    let call = |chat: &str, id: &str, from_me: bool, minutes: i64, video, status, duration| {
        message(
            chat,
            &format!("{}{id}", crate::model::CALL_ENTRY_PREFIX),
            from_me,
            now - minutes * 60,
            Content::Call {
                video,
                status,
                duration,
                group: false,
                participants: None,
            },
        )
    };
    let mut entries = vec![
        call(
            SAMPLES[0].id,
            "ada-1",
            false,
            1,
            false,
            CallStatus::Missed,
            0,
        ),
        // Two missed calls in a row fold into one history row.
        call(
            SAMPLES[0].id,
            "ada-1b",
            false,
            3,
            false,
            CallStatus::Missed,
            0,
        ),
        call(
            SAMPLES[0].id,
            "ada-2",
            true,
            5,
            true,
            CallStatus::Answered,
            754,
        ),
        call(
            SAMPLES[0].id,
            "ada-3",
            false,
            70,
            false,
            CallStatus::Answered,
            221,
        ),
        call(
            SAMPLES[2].id,
            "grace",
            true,
            300,
            false,
            CallStatus::NoAnswer,
            0,
        ),
        call(
            SAMPLES[3].id,
            "katherine",
            false,
            1500,
            true,
            CallStatus::Declined,
            0,
        ),
        call(
            SAMPLES[5].id,
            "margaret",
            true,
            3000,
            false,
            CallStatus::Answered,
            3725,
        ),
    ];
    let mut group = call(
        SAMPLES[1].id,
        "group",
        false,
        600,
        true,
        CallStatus::Missed,
        0,
    );
    group.sender = SAMPLES[2].id.to_owned();
    if let Content::Call {
        group,
        participants,
        ..
    } = &mut group.content
    {
        *group = true;
        // Four people were on it, so the history row shows a count.
        *participants = Some(4);
    }
    entries.push(group);
    for entry in &mut entries {
        entry.status = Delivery::None;
    }
    entries
}

/// Opens Rust Berlin with a run of call entries at its end, one of each
/// kind a group's transcript files, for the `call-bubbles` page. They are
/// the newest messages, so they share one screen.
fn call_bubbles_sample(app: &mut App) {
    use crate::model::CallStatus;
    let chat = SAMPLES[1].id;
    let now = crate::util::now();
    let entries = [
        // (sender, minutes ago, video, status, seconds)
        (
            Some(("491701111111@s.whatsapp.net", "Jonas")),
            12,
            true,
            CallStatus::Answered,
            2_173,
        ),
        (None, 10, true, CallStatus::NoAnswer, 0),
        (
            Some(("491702222222@s.whatsapp.net", "Mira")),
            8,
            false,
            CallStatus::Answered,
            36,
        ),
        (None, 6, false, CallStatus::Answered, 754),
        (
            Some(("491703333333@s.whatsapp.net", "Tom")),
            4,
            false,
            CallStatus::Missed,
            0,
        ),
        (
            Some(("491701111111@s.whatsapp.net", "Jonas")),
            2,
            true,
            CallStatus::Declined,
            0,
        ),
    ];
    let Some(conversation) = app.conversations.get_mut(chat) else {
        return;
    };
    for (index, (sender, minutes, video, status, duration)) in entries.into_iter().enumerate() {
        let mut entry = message(
            chat,
            &format!("{}bubble-{index}", crate::model::CALL_ENTRY_PREFIX),
            sender.is_none(),
            now - minutes * 60,
            Content::Call {
                video,
                status,
                duration,
                group: true,
                // A chat's own call entry keeps to its title and length.
                participants: None,
            },
        );
        if let Some((id, name)) = sender {
            entry.sender = id.to_owned();
            entry.sender_name = Some(name.to_owned());
        }
        entry.status = Delivery::None;
        conversation.messages.push(entry);
    }
    conversation
        .messages
        .sort_by_key(|message| message.timestamp);
    app.open_chat = Some(chat.to_owned());
    app.scroll_to_bottom = true;
}

/// The microphones, speakers and cameras the device pickers offer in the demo.
fn sample_devices() -> crate::calls::DeviceList {
    crate::calls::DeviceList {
        microphones: vec![
            crate::calls::AudioDevice {
                id: "studio-mic".into(),
                label: "Studio Microphone".into(),
            },
            crate::calls::AudioDevice {
                id: "laptop-mic".into(),
                label: "Built-in Microphone".into(),
            },
        ],
        speakers: vec![crate::calls::AudioDevice {
            id: "desk-speakers".into(),
            label: "Desk Speakers".into(),
        }],
        cameras: vec![crate::calls::CameraDevice {
            id: "0".into(),
            label: "Integrated Camera".into(),
        }],
    }
}

pub fn call_sample(app: &mut App, incoming: bool, video: bool) {
    let chat = SAMPLES[0].id;
    app.call = Some(CallUpdate {
        generation: 1,
        chat: chat.to_owned(),
        direction: if incoming {
            CallDirection::Incoming
        } else {
            CallDirection::Outgoing
        },
        video,
        phase: if incoming {
            CallPhase::Incoming
        } else {
            CallPhase::Active
        },
        // A call already up for three minutes and forty-one seconds, so the previews show the
        // duration the way a real one counts it.
        started: (!incoming)
            .then(|| std::time::Instant::now() - std::time::Duration::from_secs(221)),
        muted: false,
        camera_on: video,
        speaker_muted: false,
        remote_video: video && !incoming,
        video_requested: false,
        outcome: None,
        peer_audio: None,
        lost_devices: Vec::new(),
        microphone: None,
        speaker: None,
        camera: None,
        group: None,
    });
    app.call_account = Some(app.account().id.clone());
    if video && !incoming {
        app.call_remote_frame = Some(std::sync::Arc::new(stock_frame(stock::SPACEWALK, 720)));
        app.call_local_frame = Some(std::sync::Arc::new(stock_frame(stock::DUSK, 320)));
    }
}

/// A call in the Rust Berlin group, started by Jonas: Mira, Tom and Ada are
/// on it, and Grace was asked and has not joined.
pub fn group_call_sample(app: &mut App, incoming: bool, video: bool) {
    call_sample(app, incoming, video);
    let roster = [
        ("491701111111@s.whatsapp.net", true),
        ("491702222222@s.whatsapp.net", true),
        ("491703333333@s.whatsapp.net", true),
        (SAMPLES[0].id, true),
        (SAMPLES[2].id, false),
    ];
    // Who sends a picture on a video call, and which stand-in it is.
    let cameras = [
        (roster[0].0, stock::VENUE),
        (roster[1].0, stock::SPACEWALK),
        (roster[3].0, stock::LAUNCH),
    ];
    let sending = |id: &str| video && cameras.iter().any(|(camera, _)| *camera == id);
    if let Some(call) = app.call.as_mut() {
        call.chat = SAMPLES[1].id.to_owned();
        call.remote_video = false;
        call.group = Some(crate::calls::GroupCall {
            link: false,
            caller: Some(roster[0].0.to_owned()),
            participants: roster
                .iter()
                .map(|(id, joined)| crate::calls::Participant {
                    id: (*id).to_owned(),
                    joined: *joined,
                    video: sending(id),
                })
                .collect(),
        });
    }
    app.call_remote_frame = None;
    if video && !incoming {
        for (id, photo) in cameras {
            app.call_member_frames
                .insert(id.to_owned(), std::sync::Arc::new(stock_frame(photo, 360)));
        }
    }
}

/// A stock picture as a video frame no taller than `height`: the demo's
/// stand-in for a camera, with no person a real call could show.
/// What the camera shows in the demo and in tests: a stock picture, never a
/// real camera.
pub fn camera_frame() -> crate::model::RgbaImage {
    stock_frame(stock::DUSK, 720)
}

fn stock_frame(photo: stock::Photo, height: u32) -> crate::model::RgbaImage {
    let picture = image::load_from_memory(photo.bytes)
        .expect("the demo pictures decode")
        .resize(height * 2, height, image::imageops::FilterType::Triangle)
        .to_rgba8();
    crate::model::RgbaImage::from_straight(
        [picture.width() as usize, picture.height() as usize],
        picture.as_raw(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppDirs;
    use crate::settings::Settings;

    thread_local! {
        /// The folders of this test's apps, removed when the test's thread
        /// ends (each test runs on a thread of its own).
        static ROOTS: std::cell::RefCell<Vec<tempfile::TempDir>> = const {
            std::cell::RefCell::new(Vec::new())
        };
    }

    pub(super) fn app() -> App {
        let root = tempfile::Builder::new()
            .prefix("fs-whats-demo-")
            .tempdir()
            .unwrap();
        let (mut app, _events) = App::headless(AppDirs::under(root.path()), Settings::default());
        ROOTS.with(|roots| roots.borrow_mut().push(root));
        populate(&mut app);
        app
    }

    #[test]
    fn the_sample_has_every_kind_of_row() {
        let app = app();
        assert!(app.chats.len() >= 5);
        assert!(app.chats.iter().any(|chat| chat.is_group()));
        assert!(app.chats.iter().any(|chat| chat.is_channel()));
        assert!(app.chats.iter().any(|chat| chat.archived));
        assert!(app.chats.iter().any(|chat| chat.pinned));
        let ada = app.conversations.get(sample_ids()[0]).expect("first chat");
        assert!(
            ada.messages
                .iter()
                .any(|m| matches!(m.content, Content::Image { .. }))
        );
        assert!(
            ada.messages
                .iter()
                .any(|m| matches!(m.content, Content::Revoked))
        );
        assert!(ada.messages.iter().any(|m| m.quoted.is_some()));
    }

    #[test]
    fn demo_assets_stay_in_the_demo_directories() {
        let mut app = app();
        let avatar = app.avatar(sample_ids()[0]).expect("sample avatar");
        assert!(avatar.starts_with(app.dirs.avatar_cache_dir()));
        assert!(avatar.is_file());
        apply_flags(&mut app, Some("voice"));
        assert!(app.dirs.media_cache_dir().join("demo-voice.ogg").is_file());
    }

    #[test]
    fn the_batch_delete_demo_uses_existing_messages() {
        let mut app = app();
        apply_flags(&mut app, Some("delete-selection"));
        let Some(Dialog::ConfirmDeleteSelection { chat, messages, .. }) = &app.dialog else {
            panic!("batch confirmation");
        };
        assert_eq!(messages.len(), 2);
        for id in messages {
            assert!(app.conversations[chat].message(id).is_some(), "{id}");
        }
    }

    #[test]
    fn account_privacy_fetch_fills_the_rows() {
        let mut app = app();
        app.account_privacy = crate::privacy::Snapshot::default();
        app.account_privacy.apply_fetch(
            vec![(
                crate::privacy::PrivacyKind::LastSeen,
                crate::privacy::PrivacyChoice::Nobody,
            )],
            false,
        );
        assert_eq!(
            app.account_privacy
                .get(crate::privacy::PrivacyKind::LastSeen),
            Some(crate::privacy::PrivacyChoice::Nobody)
        );
        assert!(app.account_privacy.loaded);
    }

    #[test]
    fn another_users_trophy_reaction_is_on_the_group_photo() {
        let mut app = app();
        apply_flags(&mut app, Some("react-other"));
        assert_eq!(app.open_chat.as_deref(), Some(sample_ids()[1]));
        let photo = app
            .conversations
            .get(sample_ids()[1])
            .and_then(|conversation| conversation.message("group-photo"))
            .expect("group photo");
        assert!(
            photo
                .reactions
                .iter()
                .any(|reaction| !reaction.from_me && reaction.emoji == "🏆"),
            "Mira's trophy should sit on the group photo"
        );
    }

    #[test]
    fn repeated_errors_neither_stack_nor_pile_up() {
        let mut app = app();
        app.toast_error("Offline");
        app.toast_error("Offline");
        assert_eq!(app.toasts.len(), 1, "a repeat replaces the earlier copy");
        for index in 0..5 {
            app.toast_error(format!("Failure {index}"));
        }
        let messages: Vec<_> = app
            .toasts
            .iter()
            .map(|toast| toast.message.as_str())
            .collect();
        assert_eq!(messages, ["Failure 2", "Failure 3", "Failure 4"]);
        for index in 0..8 {
            app.toast(format!("Information {index}"));
        }
        let errors: Vec<_> = app
            .toasts
            .iter()
            .filter(|toast| toast.kind == crate::model::ToastKind::Error)
            .map(|toast| toast.message.as_str())
            .collect();
        assert_eq!(errors, ["Failure 2", "Failure 3", "Failure 4"]);
    }

    #[test]
    fn media_reply_demos_update_the_chat_preview_and_activity() {
        for page in ["media-replies", "sticker-replies"] {
            let mut app = app();
            apply_flags(&mut app, Some(page));
            let chat = app
                .chats
                .iter()
                .find(|chat| chat.id == SAMPLES[0].id)
                .unwrap();
            let last = app.conversations[SAMPLES[0].id].messages.last().unwrap();
            let preview = chat.last.as_ref().unwrap();
            assert_eq!(chat.last_activity, last.timestamp);
            assert_eq!(preview.summary, last.summary());
            assert_eq!(preview.full, last.content.full_summary());
            assert_eq!(preview.status, last.status);
        }
    }

    #[test]
    fn a_group_call_on_the_phone_only_is_a_notice() {
        let mut app = app();
        apply_flags(&mut app, Some("call-group-on-phone"));
        assert!(app.call.is_none(), "no call screen");
        let notice = app
            .toasts
            .iter()
            .find(|toast| toast.message.contains("answer on your phone"))
            .expect("the window says so");
        let group = app.chat_title_of(SAMPLES[1].id);
        assert!(notice.message.contains(&group), "{}", notice.message);
    }

    #[test]
    fn the_call_previews_hand_the_surface_a_live_call() {
        let mut screen = app();
        call_sample(&mut screen, true, false);
        let incoming = screen.call.clone().expect("a call is on screen");
        assert_eq!(incoming.phase, CallPhase::Incoming);
        assert_eq!(incoming.direction, CallDirection::Incoming);
        assert!(incoming.phase.is_live(), "a ringing call is still a call");
        assert!(
            !incoming.video,
            "the ringing preview is the voice one, so the two do not read alike"
        );

        let mut screen = app();
        call_sample(&mut screen, false, true);
        let live = screen.call.clone().expect("a call is on screen");
        assert_eq!(live.phase, CallPhase::Active);
        assert_eq!(live.direction, CallDirection::Outgoing);
        assert!(
            live.started.is_some(),
            "the duration has something to count from"
        );
        assert!(live.remote_video && live.camera_on);
        assert!(
            screen.call_remote_frame.is_some() && screen.call_local_frame.is_some(),
            "a video preview has both pictures"
        );
        assert_eq!(
            screen.call_remote_frame.as_ref().map(|frame| frame.size),
            Some([540, 720]),
            "the peer's picture keeps the shape a portrait phone sends"
        );
    }

    #[test]
    fn a_group_call_we_started_rings_its_members() {
        let mut app = app();
        apply_flags(&mut app, Some("call-group-calling"));
        assert_eq!(app.call_name(), "Rust Berlin");
        assert_eq!(app.call_caller_name(), None);
        assert!(app.call_people().iter().all(|person| !person.joined));
    }

    // One trip through the actual native view models and offline worker.
    // No NSWindow, fake pointer event or system pasteboard is required.
    fn step(app: &mut App) {
        let host = crate::app::NativeHost::default();
        crate::ui::labels::apply_native(app);
        app.apply_actions(&host);
        if app.info.is_some() {
            crate::ui::info::show(app, [0.0, 0.0, 380.0, 720.0]);
            app.apply_actions(&host);
        }
        tour::respond(app);
        app.poll_events(&host);
    }

    #[test]
    fn private_notes_editor_saves_the_annotation_and_message_together() {
        use crate::model::{Action, NoteOp};
        let mut app = app();
        step(&mut app);
        let chat = app.open_chat.clone().unwrap();
        app.actions.push(Action::OpenNotes {
            chat: chat.clone(),
            message: Some("ada-photo".into()),
        });
        step(&mut app);
        // Drive the same per-editor action identifiers as AppKit. Headless
        // fixtures have no NSWindow or field editor to focus.
        let original = app.composer.clone();
        let page = crate::ui::info::notes::test_model(&app);
        let editor = &page["items"][0];
        assert_eq!(editor["t"], "editor");
        assert_eq!(page["items"][1]["buttons"][0]["enabled"], false);
        let input = editor["id"].as_str().unwrap();
        crate::macos::info_column::inject(&format!("{input}Review tomorrow"));
        step(&mut app);
        let page = crate::ui::info::notes::test_model(&app);
        assert_eq!(page["items"][0]["text"], "Review tomorrow");
        assert_eq!(app.composer, original);
        let save = &page["items"][1]["buttons"][0];
        assert_eq!(save["enabled"], true);
        crate::macos::info_column::inject(save["id"].as_str().unwrap());
        step(&mut app);
        step(&mut app);
        let db = app.demo_archive.as_ref().unwrap();
        let rows = db.notes(&chat, NoteOp::List("tomorrow".into(), 0)).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].snapshot.contains("difference engine"));
        assert_eq!(rows[0].text, "Review tomorrow");
    }

    #[test]
    fn swift_label_event_reaches_the_archive_and_updates_the_snapshot() {
        use crate::swift_bridge::{LabelManagerEvent, label_manager_emit};
        let mut app = app();
        labels_sample(&mut app);
        app.dialog = Some(crate::model::Dialog::Labels);
        label_manager_emit(LabelManagerEvent::Create {
            name: "  Local review  ".into(),
            hex: "007aff".into(),
        });
        step(&mut app);
        step(&mut app);
        let data = fs_whats_core::labels::snapshot(&app.core);
        let created = data
            .rows
            .iter()
            .find(|row| row.name == "Local review")
            .unwrap();
        assert_eq!(created.color_hex, "#007aff");
        assert_eq!(created.chats, 0);
        assert!(app.demo_archive.is_some());
    }

    #[test]
    fn demo_label_edits_round_trip_through_the_local_archive() {
        use fs_whats_core::labels::{self, Action as Edit, Refusal};
        let mut app = app();
        labels_sample(&mut app);
        assert!(app.demo_archive.is_none());
        let other = crate::model::AccountId("different-account".into());
        assert_eq!(
            labels::dispatch(&app.core, &other, Edit::Delete(app.labels[0].id.clone())),
            Err(Refusal::ChangedAccount)
        );
        let send = |app: &mut App, action| {
            labels::dispatch(&app.core, &app.core.id, action).unwrap();
            crate::demo::tour::respond(app);
            step(app);
        };
        send(
            &mut app,
            Edit::Create {
                name: " Review ".into(),
                color_hex: "#007aff".into(),
            },
        );
        let id = app
            .labels
            .iter()
            .find(|l| l.name == "Review")
            .unwrap()
            .id
            .clone();
        let chat = app.open_chat.clone().unwrap();
        send(
            &mut app,
            Edit::Assign {
                chat: chat.clone(),
                labels: vec![id.clone()],
            },
        );
        assert!(app.chat(&chat).unwrap().labels.contains(&id));
        let snapshot = labels::snapshot(&app.core);
        assert_eq!(
            snapshot.rows.iter().find(|row| row.id == id).unwrap().chats,
            1
        );
        send(
            &mut app,
            Edit::Update {
                id: id.clone(),
                name: "Reviewed".into(),
                color_hex: "#34c759".into(),
            },
        );
        assert!(
            app.labels
                .iter()
                .any(|l| l.id == id && l.name == "Reviewed")
        );
        send(&mut app, Edit::Delete(id.clone()));
        assert!(!app.chat(&chat).unwrap().labels.contains(&id));
        assert_eq!(app.labels.len(), 5);
    }

    #[test]
    fn in_chat_search_filters_by_day_then_closes_for_info() {
        use crate::model::Action;
        let mut app = app();
        let chat = app.open_chat.clone().unwrap();
        app.actions
            .extend([Action::OpenChatSearch, Action::ChatSearch("engine".into())]);
        step(&mut app);
        assert!(app.chat_search_open);
        assert!(!app.chat_search_hits.is_empty());
        assert!(
            app.chat_search_hits
                .iter()
                .all(|row| row.chat == chat && row.text_matching("engine").is_some())
        );
        let day = crate::util::day_key(app.chat_search_hits[0].timestamp).unwrap();
        app.actions.push(Action::SetChatSearchDay(Some(day)));
        step(&mut app);
        assert!(!app.chat_search_hits.is_empty());
        assert!(
            app.chat_search_hits
                .iter()
                .all(|row| crate::util::day_key(row.timestamp) == Some(day))
        );
        app.actions.push(Action::OpenInfo(chat.clone()));
        step(&mut app);
        assert_eq!(app.info.as_ref().unwrap().chat, chat);
        assert!(!app.chat_search_open);
        assert!(app.chat_search_hits.is_empty());
        assert_eq!(app.chat_search_day, None);
    }

    #[test]
    fn opening_notes_and_search_preserves_the_draft_without_loading_media() {
        use crate::model::Action;
        let mut app = app();
        let chat = app.open_chat.clone().unwrap();
        app.composer = "draft".into();
        app.actions.push(Action::OpenNotes {
            chat,
            message: None,
        });
        step(&mut app);
        assert_eq!(app.info.as_ref().unwrap().view, InfoView::Notes);
        assert!(app.info_media.is_none());
        app.actions.push(Action::OpenChatSearch);
        step(&mut app);
        assert!(app.info.is_none() && app.chat_search_open);
        assert_eq!(app.composer, "draft");
    }

    #[test]
    fn offline_reply_is_quoted_in_the_conversation_and_reaction_can_be_removed() {
        use crate::model::Action;
        let mut app = app();
        let chat = app.open_chat.clone().unwrap();
        app.actions.push(Action::Reply("ada-photo".into()));
        step(&mut app);
        let quoting = app.reply_to.clone();
        app.actions.push(Action::SendText {
            chat: chat.clone(),
            text: "Saw it".into(),
            quoting,
        });
        step(&mut app);
        let row = app.conversations[&chat].messages.last().unwrap();
        assert_eq!(row.quoted.as_ref().unwrap().id, "ada-photo");
        assert_eq!(row.summary(), "Saw it");
        assert!(app.reply_to.is_none());
        for emoji in ["🔥", ""] {
            app.actions.push(Action::React {
                chat: chat.clone(),
                message: "ada-photo".into(),
                emoji: emoji.into(),
            });
            step(&mut app);
            let mine = app.conversations[&chat]
                .message("ada-photo")
                .unwrap()
                .reactions
                .iter()
                .find(|r| r.from_me);
            assert_eq!(
                mine.map(|r| r.emoji.as_str()),
                (!emoji.is_empty()).then_some(emoji)
            );
        }
    }

    #[test]
    fn the_synthetic_history_keeps_unique_identifiers_and_the_last_mention() {
        let mut app = app();
        apply_flags(&mut app, Some("history-rich"));
        let rows = &app.conversations[SAMPLES[0].id].messages;
        assert_eq!(rows.len(), crate::macos::history::synthetic::TOTAL);
        assert!(
            rows.iter()
                .enumerate()
                .all(|(i, row)| row.id == format!("history-spike-{i}"))
        );
        assert!(!rows.last().unwrap().mentions.is_empty());
    }
}
