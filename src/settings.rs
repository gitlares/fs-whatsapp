//! The app supplies the palette type and adapts saved geometry to the window host.
pub use fs_whats_core::settings::*;
pub type Settings = fs_whats_core::settings::Settings<crate::theme::CustomTheme>;

pub trait WindowSettings {
    fn cached_palette(&self) -> Option<crate::theme::Palette>;
    fn window_geometry(&self) -> fastframe_shell::window::Geometry;
    fn set_window_geometry(&mut self, geometry: fastframe_shell::window::Geometry);
}
impl WindowSettings for Settings {
    fn cached_palette(&self) -> Option<crate::theme::Palette> {
        let theme = if self.custom_theme.is_some() {
            self.custom_theme_cache.as_ref()
        } else {
            None
        };
        theme.map(|theme| theme.palette)
    }

    /// The remembered window geometry for the next window. A size or
    /// position counts only when both of its values are there.
    fn window_geometry(&self) -> fastframe_shell::window::Geometry {
        fastframe_shell::window::Geometry {
            size: self
                .window_width
                .zip(self.window_height)
                .map(<[f32; 2]>::from),
            position: self.window_x.zip(self.window_y).map(<[f32; 2]>::from),
            maximized: self.window_maximized,
        }
    }

    /// Stores the window geometry in the settings' own fields.
    fn set_window_geometry(&mut self, geometry: fastframe_shell::window::Geometry) {
        (self.window_width, self.window_height) = geometry.size.map(|[w, h]| (w, h)).unzip();
        (self.window_x, self.window_y) = geometry.position.map(|[x, y]| (x, y)).unzip();
        self.window_maximized = geometry.maximized;
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_profiles_use_messages_and_existing_files_keep_their_theme() {
        assert_eq!(ThemeChoice::default(), ThemeChoice::System);
        assert_eq!(Settings::default().theme, ThemeChoice::System);

        let dir = tempfile::tempdir().unwrap();
        let missing_path = dir.path().join("missing-settings.json");
        assert_eq!(Settings::load(&missing_path).theme, ThemeChoice::Messages);

        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{}").unwrap();
        assert_eq!(Settings::load(&path).theme, ThemeChoice::System);
    }

    /// Each theme's name goes through gettext as its own literal, so a
    /// catalog can say it. No catalog translates these yet, and the template
    /// is regenerated on main, so this file's own gettext call proves the
    /// literal. "Messages" is the theme's own name, and stays.
    #[test]
    fn theme_names_are_asked_for_in_the_interface_language() {
        const SOURCE: &str = include_str!("../core/src/settings.rs");
        for choice in ThemeChoice::ALL {
            let shown = choice.said(crate::i18n::Locale::default());
            assert_eq!(shown, choice.label(), "{choice:?}");
            if *choice != ThemeChoice::Messages {
                assert!(
                    SOURCE.contains(&format!("gettext(locale, \"{}\")", choice.label())),
                    "{choice:?}: {:?} is not a gettext literal",
                    choice.label()
                );
            }
        }
    }

    #[test]
    fn explicitly_saved_themes_survive_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        for theme in [
            ThemeChoice::Dark,
            ThemeChoice::Light,
            ThemeChoice::System,
            ThemeChoice::Messages,
        ] {
            let settings = Settings {
                theme,
                ..Settings::default()
            };
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).theme, theme);
        }
    }

    #[test]
    fn earlier_bundled_sound_names_still_load() {
        let settings: Settings =
            serde_json::from_str(r#"{"message_sound":"chime","mention_sound":"ripple"}"#).unwrap();
        assert_eq!(settings.message_sound, NotificationSound::Receive);
        assert_eq!(settings.mention_sound, NotificationSound::Alert);
    }

    #[test]
    fn the_former_group_sound_gives_way_to_mentions_and_quiet_groups() {
        // Group sound used to play for every group message; it is dropped,
        // and groups follow the message sound until they are silenced.
        let settings: Settings =
            serde_json::from_str(r#"{"message_sound":"system","group_sound":"none"}"#).unwrap();
        assert_eq!(settings.message_sound, NotificationSound::System);
        assert_eq!(settings.mention_sound, NotificationSound::Alert);
        assert!(settings.group_sounds);
    }

    /// Settings written before the font could be chosen draw with the
    /// platform's; the choice is saved by name.
    #[test]
    fn the_font_defaults_to_the_platform_and_is_saved_by_name() {
        let older: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(older.font, FontChoice::System);
        let chosen: Settings = serde_json::from_str(r#"{"font":"inter"}"#).unwrap();
        assert_eq!(chosen.font, FontChoice::Inter);
        let saved = serde_json::to_value(&chosen).unwrap();
        assert_eq!(saved["font"], "inter");
    }

    /// The Messages theme is saved by name, and palettes cached before
    /// bubble styles existed keep WhatsApp's bubbles.
    #[test]
    fn messages_theme_round_trips_and_old_palettes_keep_whatsapp_bubbles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            theme: ThemeChoice::Messages,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        // Releases before Messages read the file, and see Follow system.
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["theme"], "system");
        assert_eq!(written["messages_theme"], true);
        assert_eq!(Settings::load(&path).theme, ThemeChoice::Messages);
        // Follow system stays Follow system, without the mark.
        let system = Settings {
            theme: ThemeChoice::System,
            ..Settings::default()
        };
        system.save(&path).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("messages_theme")
        );
        assert_eq!(Settings::load(&path).theme, ThemeChoice::System);
        // Files written by development builds before this still load.
        let parsed: Settings = serde_json::from_str(r#"{"theme":"messages"}"#).expect("parses");
        assert_eq!(parsed.theme, ThemeChoice::Messages);
        let mut cached = serde_json::to_value(crate::theme::Palette::dark()).unwrap();
        cached.as_object_mut().unwrap().remove("bubbles");
        let cached: crate::theme::Palette = serde_json::from_value(cached).unwrap();
        assert_eq!(cached.bubbles, crate::theme::BubbleStyle::WhatsApp);
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let parsed: Settings =
            serde_json::from_str(r#"{"theme":"light","future_field":1}"#).expect("parses");
        assert_eq!(parsed.theme, ThemeChoice::Light);
        assert!(parsed.enter_sends);
        assert!(parsed.check_for_updates);
        assert!(!parsed.download_updates_automatically);
        assert!(parsed.show_wallpaper);
        assert_eq!(parsed.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(parsed.window_width, None);
        assert_eq!(parsed.window_height, None);
        assert_eq!(parsed.window_x, None);
        assert_eq!(parsed.window_y, None);
        assert!(!parsed.window_maximized);
    }

    #[test]
    fn the_window_geometry_defaults_to_unset() {
        // Files written before the window was remembered open with the
        // default size.
        let settings = Settings::default();
        assert_eq!(
            settings.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
        let older: Settings = serde_json::from_str(r#"{"zoom":1.25}"#).unwrap();
        assert_eq!(
            older.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
        // Half a size or position is no size or position.
        let half = Settings {
            window_width: Some(1280.0),
            window_x: Some(100.0),
            ..Settings::default()
        };
        assert_eq!(
            half.window_geometry(),
            fastframe_shell::window::Geometry::default()
        );
    }

    /// The geometry fastframe-shell remembers lands in the settings' own
    /// fields and comes back from a saved file unchanged.
    #[test]
    fn the_window_geometry_round_trips_through_the_settings_file() {
        let geometry = fastframe_shell::window::Geometry {
            size: Some([1280.0, 800.0]),
            position: Some([100.0, 50.0]),
            maximized: true,
        };
        let mut remembered = Settings {
            zoom: 1.25,
            ..Settings::default()
        };
        remembered.set_window_geometry(geometry);
        assert_eq!(
            (
                remembered.window_width,
                remembered.window_height,
                remembered.window_x,
                remembered.window_y,
                remembered.window_maximized
            ),
            (Some(1280.0), Some(800.0), Some(100.0), Some(50.0), true)
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        remembered.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded, remembered);
        assert_eq!(loaded.window_geometry(), geometry);

        // Without a position (Wayland) none is stored.
        remembered.set_window_geometry(fastframe_shell::window::Geometry {
            position: None,
            ..geometry
        });
        assert_eq!((remembered.window_x, remembered.window_y), (None, None));
    }

    fn load_from(contents: &str) -> (Settings, serde_json::Value) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, contents).unwrap();
        let settings = Settings::load(&path);
        settings.save(&path).unwrap();
        let stored = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        (settings, stored)
    }

    #[test]
    fn removed_settings_are_ignored_and_dropped_on_save() {
        let (settings, stored) = load_from(
            r#"{"enter_sends":false,"label_chips":true,"show_sender_pictures":true,
                "names_from_contacts":false,"collapse_chat_list":false,
                "save_contacts_to_phone":false,"keep_chat_list_position":true}"#,
        );
        assert!(!settings.enter_sends, "the rest of the file still loads");
        assert!(
            !settings.save_contacts_to_phone,
            "the old switch starts the new-contact box"
        );
        for key in [
            "label_chips",
            "show_sender_pictures",
            "names_from_contacts",
            "collapse_chat_list",
            "keep_chat_list_position",
        ] {
            assert!(stored.get(key).is_none(), "{key} is dropped on save");
        }
    }

    #[test]
    fn damaged_theme_cache_does_not_discard_other_settings() {
        let settings: Settings = serde_json::from_str(r#"{"custom_theme":"mine.json","custom_theme_cache":{"damaged":true},"enter_sends":false}"#).unwrap();
        assert!(!settings.enter_sends);
        assert!(settings.custom_theme_cache.is_none());
        assert_eq!(settings.custom_theme.as_deref(), Some("mine.json"));
    }

    #[test]
    fn picked_devices_round_trip_and_older_files_keep_the_defaults() {
        use crate::calls::DeviceKind;

        let older: Settings = serde_json::from_str(r#"{"zoom": 1.0}"#).expect("parses");
        assert_eq!(older.devices, DevicePreferences::default());
        let written = serde_json::to_string(&Settings::default()).expect("writes");
        assert!(
            !written.contains("microphone"),
            "the default writes no device ids: {written}"
        );

        let mut settings = Settings::default();
        settings.devices.set(
            DeviceKind::Microphone,
            Some("alsa_input.usb-mic".into()),
            Some("USB Microphone".into()),
        );
        settings.devices.set(
            DeviceKind::Camera,
            Some("1".into()),
            Some("USB Webcam".into()),
        );
        settings.devices.set(
            DeviceKind::Speaker,
            Some(String::new()),
            Some("Desk".into()),
        );
        assert_eq!(
            settings.devices.get(DeviceKind::Microphone),
            Some("alsa_input.usb-mic")
        );
        assert_eq!(
            settings.devices.get(DeviceKind::Speaker),
            None,
            "an empty id is the default"
        );
        assert_eq!(settings.devices.name(DeviceKind::Speaker), None);
        assert_eq!(
            settings.devices.name(DeviceKind::Camera),
            Some("USB Webcam")
        );
        let read: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).expect("writes"))
                .expect("reads");
        assert_eq!(read.devices, settings.devices);
    }

    /// A file from before names were saved has ids only: it loads, with no
    /// names, and keeps the ids.
    #[test]
    fn picked_devices_from_before_names_load_with_their_ids() {
        use crate::calls::DeviceKind;

        let older: Settings = serde_json::from_str(
            r#"{"devices": {"microphone": "alsa_input.usb-mic", "camera": "1"}}"#,
        )
        .expect("parses");
        assert_eq!(
            older.devices.get(DeviceKind::Microphone),
            Some("alsa_input.usb-mic")
        );
        assert_eq!(older.devices.get(DeviceKind::Camera), Some("1"));
        assert_eq!(older.devices.name(DeviceKind::Microphone), None);
        assert_eq!(older.devices.name(DeviceKind::Camera), None);
    }

    /// A picked device the machine lists again takes the name it has now,
    /// whether it had none saved or another one; one not listed keeps its own.
    #[test]
    fn picked_devices_take_their_current_names_when_seen_again() {
        use crate::calls::{AudioDevice, CameraDevice, DeviceKind, DeviceList};

        let mut devices = DevicePreferences {
            microphone: Some("usb-mic".into()),
            speaker: Some("desk".into()),
            speaker_name: Some("Old Speakers".into()),
            camera: Some("gone".into()),
            camera_name: Some("USB Webcam".into()),
            ..DevicePreferences::default()
        };
        let list = DeviceList {
            microphones: vec![AudioDevice {
                id: "usb-mic".into(),
                label: "USB Microphone".into(),
            }],
            speakers: vec![AudioDevice {
                id: "desk".into(),
                label: "Desk Speakers".into(),
            }],
            cameras: vec![CameraDevice {
                id: "0".into(),
                label: "Integrated Camera".into(),
            }],
        };
        assert!(devices.refresh_names(&list));
        assert_eq!(devices.name(DeviceKind::Microphone), Some("USB Microphone"));
        assert_eq!(devices.name(DeviceKind::Speaker), Some("Desk Speakers"));
        assert_eq!(
            devices.name(DeviceKind::Camera),
            Some("USB Webcam"),
            "an unplugged camera keeps its saved name"
        );
        assert_eq!(devices.get(DeviceKind::Camera), Some("gone"));
        assert!(!devices.refresh_names(&list), "nothing changes twice");
    }

    /// A call names a picked device it cannot find by the saved name, not
    /// the id; a device with no saved name, or another one, is left alone.
    #[test]
    fn a_lost_picked_device_is_named_by_its_saved_name() {
        use crate::calls::{DeviceKind, LostDevice};

        let devices = DevicePreferences {
            microphone: Some("alsa_input.usb-mic".into()),
            camera: Some("cam-1".into()),
            camera_name: Some("USB Webcam".into()),
            ..DevicePreferences::default()
        };
        let mut lost = vec![
            LostDevice {
                kind: DeviceKind::Camera,
                name: "cam-1".into(),
            },
            LostDevice {
                kind: DeviceKind::Microphone,
                name: "alsa_input.usb-mic".into(),
            },
            LostDevice {
                kind: DeviceKind::Speaker,
                name: "Headset".into(),
            },
        ];
        devices.name_lost(&mut lost);
        let names: Vec<&str> = lost.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(names, ["USB Webcam", "alsa_input.usb-mic", "Headset"]);
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!("fs-whats-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = Settings {
            zoom: 1.25,
            enter_sends: false,
            voice_speed: 1.5,
            interface_language: Some(crate::i18n::Locale::German),
            message_sound: NotificationSound::None,
            mention_sound: NotificationSound::Custom("/sounds/ding.wav".into()),
            group_sounds: false,
            ..Settings::default()
        };
        settings.save(&path).expect("saves");
        assert_eq!(Settings::load(&path), settings);
        assert!(
            std::fs::read_to_string(&path)
                .expect("reads")
                .contains(r#""interface_language": "de""#),
            "the language keeps its stable serde name"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_locked_chat_verifier_is_salted_and_rejects_other_codes() {
        let mut settings = Settings::default();
        settings.set_chat_lock_code(Some(" 1234 "));
        assert!(settings.verifies_chat_lock_code("1234"));
        assert!(!settings.verifies_chat_lock_code("1235"));
        assert!(!settings.verifies_chat_lock_code(""));
        let first = settings.chat_lock_code_hash.clone();
        settings.set_chat_lock_code(Some("1234"));
        // A fresh salt every time, so the same code never stores the same value.
        assert_ne!(first, settings.chat_lock_code_hash);
        assert!(settings.verifies_chat_lock_code("1234"));
        settings.set_chat_lock_code(None);
        assert!(!settings.verifies_chat_lock_code("1234"));
    }

    #[test]
    fn legacy_locked_chat_code_is_rewritten_as_a_verifier() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"chat_lock_code":"1234"}"#).unwrap();
        let settings = Settings::load(&path);
        assert!(settings.verifies_chat_lock_code("1234"));
        // The random hex verifier may contain "1234" by chance, so check
        // fields rather than searching the file for the digits.
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(stored.get("chat_lock_code").is_none());
        let verifier = stored["chat_lock_code_hash"].as_str().unwrap();
        assert_ne!(verifier.trim(), "1234");
        assert!(verifier.contains('$'));
    }

    #[test]
    fn wallpaper_palette_contains_the_official_colours() {
        // WhatsApp's 28 light and 21 dark colours, after the theme's own.
        assert_eq!(WallpaperColor::LIGHT.len(), 29);
        assert_eq!(WallpaperColor::DARK.len(), 22);
        assert_eq!(WallpaperColor::LIGHT[0], WallpaperColor::Theme);
        assert_eq!(WallpaperColor::DARK[0], WallpaperColor::Theme);
        assert_eq!(WallpaperColor::Beige.rgb(), Some([245, 241, 235]));
        assert_eq!(WallpaperColor::Black.rgb(), Some([22, 23, 23]));
        assert_eq!(WallpaperColor::WillowBrook.label(), "Willow Brook");
    }

    /// Saves handed to the file writer write the same files `save` does,
    /// once the writer is flushed.
    #[test]
    fn saves_through_the_writer_land_after_a_flush() {
        let dir = tempfile::tempdir().unwrap();
        let files = fastframe_file::Writer::new();
        let settings = Settings {
            theme: ThemeChoice::Messages,
            check_for_updates: false,
            ..Settings::default()
        };
        let settings_path = dir.path().join("settings.json");
        settings.save_to(&files, &settings_path).unwrap();
        let account = AccountSettings {
            history_prefetch: true,
            ..AccountSettings::default()
        };
        let account_path = dir.path().join("accounts").join("2").join("settings.json");
        account.save_to(&files, &account_path).unwrap();
        let mut roster = AccountRoster::default();
        roster.allocate();
        let roster_path = dir.path().join("accounts.json");
        roster.save_to(&files, &roster_path).unwrap();

        assert!(files.flush(std::time::Duration::from_secs(10)));
        assert_eq!(Settings::load(&settings_path), settings);
        assert_eq!(AccountSettings::load(&account_path), account);
        assert_eq!(AccountRoster::load(&roster_path).unwrap(), roster);
    }

    #[test]
    fn the_old_default_wallpaper_colours_become_the_theme_once() {
        let (settings, stored) =
            load_from(r#"{"wallpaper_color":"beige","dark_wallpaper_color":"black"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Theme);
        assert_eq!(stored["version"], SETTINGS_VERSION);
        assert_eq!(stored["wallpaper_color"], "theme");

        // Chosen colours survive the migration.
        let (settings, _) =
            load_from(r#"{"wallpaper_color":"cruise","dark_wallpaper_color":"nordic"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Cruise);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Nordic);
        let (settings, _) =
            load_from(r#"{"wallpaper_color":"beige","dark_wallpaper_color":"tiber"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Theme);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Tiber);

        // Once migrated, choosing Beige or Black again sticks.
        let (settings, _) =
            load_from(r#"{"version":1,"wallpaper_color":"beige","dark_wallpaper_color":"black"}"#);
        assert_eq!(settings.wallpaper_color, WallpaperColor::Beige);
        assert_eq!(settings.dark_wallpaper_color, WallpaperColor::Black);

        // A current file round-trips unchanged, image path included.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let chosen = Settings {
            wallpaper_color: WallpaperColor::Beige,
            dark_wallpaper_color: WallpaperColor::Black,
            wallpaper_image: Some(dir.path().join("wallpaper.png")),
            ..Settings::default()
        };
        chosen.save(&path).unwrap();
        assert_eq!(Settings::load(&path), chosen);
        assert_eq!(
            Settings::load(&path),
            chosen,
            "loading again changes nothing"
        );
    }

    #[test]
    fn a_hand_edited_account_id_cannot_leave_the_accounts_folder() {
        use crate::model::AccountId;
        assert!(AccountId::is_safe("1"));
        assert!(AccountId::is_safe("12"));
        assert!(!AccountId::is_safe(""));
        assert!(!AccountId::is_safe("0"));
        assert!(!AccountId::is_safe("01"));
        assert!(!AccountId::is_safe(".."));
        assert!(!AccountId::is_safe("/tmp"));
        assert!(!AccountId::is_safe("1/../etc"));
    }

    #[test]
    fn a_roster_drops_unsafe_ids() {
        let mut roster = AccountRoster {
            next_id: 4,
            active: "../etc".into(),
            order: vec!["1".into(), "..".into(), "/tmp".into()],
        };
        roster.sanitize();
        assert_eq!(roster.order, ["1".to_string()]);
        assert_eq!(roster.active, "1");
        assert!(roster.next_id > 1);
    }

    #[test]
    fn a_roster_keeps_the_first_copy_of_a_repeated_id() {
        let mut roster = AccountRoster {
            next_id: 3,
            active: "1".into(),
            order: vec!["1".into(), "1".into(), "2".into()],
        };
        roster.sanitize();
        assert_eq!(roster.order, ["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn a_broken_roster_file_does_not_become_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.json");
        std::fs::write(&path, "{").unwrap();
        assert!(AccountRoster::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    }

    #[test]
    fn allocating_an_account_advances_the_roster() {
        let mut roster = AccountRoster::default();
        assert_eq!(roster.order, ["1".to_string()]);
        let second = roster.allocate();
        assert_eq!(second.as_str(), "2");
        assert_eq!(roster.next_id, 3);
        assert_eq!(roster.active, "2");
        assert_eq!(roster.order, ["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn a_missing_roster_file_starts_with_the_first_account() {
        let dir = tempfile::tempdir().unwrap();
        let roster = AccountRoster::load(&dir.path().join("accounts.json")).unwrap();
        assert_eq!(roster, AccountRoster::default());
    }
}

#[cfg(test)]
mod giphy_tests {
    use super::*;

    #[test]
    fn the_users_key_wins_and_is_trimmed() {
        let settings = Settings {
            giphy_key: "  abc  ".into(),
            ..Settings::default()
        };
        assert_eq!(settings.effective_giphy_key().as_deref(), Some("abc"));
    }

    #[test]
    fn without_a_key_of_their_own_the_built_in_one_is_used() {
        let settings = Settings {
            giphy_key: "   ".into(),
            ..Settings::default()
        };
        let expected = BUILT_IN_GIPHY_KEY
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned);
        assert_eq!(settings.effective_giphy_key(), expected);
    }

    #[test]
    fn notification_limits_are_off_unless_saved() {
        let settings: AccountSettings = serde_json::from_str(r#"{"notifications":true}"#).unwrap();
        assert_eq!(settings.limit_notifications, NotificationLimit::Off);
        let saved = AccountSettings {
            limit_notifications: NotificationLimit::Group,
            ..AccountSettings::default()
        };
        let again: AccountSettings =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(again, saved);
    }

    #[test]
    fn a_notification_limit_names_the_chats_it_applies_to() {
        for (limit, direct, group) in [
            (NotificationLimit::Off, false, false),
            (NotificationLimit::Direct, true, false),
            (NotificationLimit::Group, false, true),
            (NotificationLimit::Both, true, true),
        ] {
            assert_eq!(limit.applies(false), direct, "{limit:?} for direct chats");
            assert_eq!(limit.applies(true), group, "{limit:?} for groups");
        }
    }
}
