use egui::Color32;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeColors {
    pub background: [u8; 3],
    pub lines: [u8; 3],
    pub bar_lines: [u8; 3],
    pub tuning_text: [u8; 3],
    pub numbers: [u8; 3],
    pub effects: [u8; 3],
    pub track_effects: [u8; 3],
    pub blank_line_text: [u8; 3],
    pub note_highlight: [u8; 3],
    pub chrome_bg: [u8; 3],
    pub chrome_surface: [u8; 3],
    pub chrome_border: [u8; 3],
    pub chrome_text: [u8; 3],
    pub accent: [u8; 3],
}

impl ThemeColors {
    pub fn c(rgb: [u8; 3]) -> Color32 {
        Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }

    pub fn ca(rgb: [u8; 3], alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], alpha)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeScheme {
    pub name: String,
    pub built_in: bool,
    pub colors: ThemeColors,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FontSettings {
    pub normal_size: f32,
    pub small_size: f32,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            normal_size: 13.0,
            small_size: 10.5,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppOptions {
    pub scroll_bar_at_a_time: bool,
    pub mouse_wheel_vertical: bool,
    pub draw_numbers_transparently: bool,
    pub always_keep_tuning_visible: bool,
    pub hide_cursor_while_playing: bool,
    pub highlight_notes_during_playback: bool,
    pub display_moving_bar_during_playback: bool,
    pub enable_bank_selection: bool,
    pub preferred_midi_port: String,
    pub metronome_volume: u8,
    pub accent_first_beat: bool,
    pub metronome_drum: u8,
    pub zoom: f32,
    pub active_scheme_name: String,
    pub schemes: Vec<ThemeScheme>,
    pub fonts: FontSettings,
}

pub fn builtin_schemes() -> Vec<ThemeScheme> {
    vec![
        ThemeScheme {
            name: "rSynth Dark".to_string(),
            built_in: true,
            colors: ThemeColors {
                background: [0x08, 0x1A, 0x24],
                lines: [0x19, 0x3A, 0x4D],
                bar_lines: [0x44, 0x79, 0x99],
                tuning_text: [0x82, 0xBA, 0xD9],
                numbers: [0xC7, 0xEC, 0xFF],
                effects: [0x4E, 0xB8, 0xFF],
                track_effects: [0x38, 0xD9, 0xC0],
                blank_line_text: [0x93, 0xC5, 0xFD],
                note_highlight: [0x1B, 0x49, 0x65],
                chrome_bg: [0x1E, 0x22, 0x28],
                chrome_surface: [0x27, 0x2D, 0x35],
                chrome_border: [0x35, 0x3D, 0x47],
                chrome_text: [0xE2, 0xE8, 0xF0],
                accent: [0x2D, 0x7D, 0xD2],
            },
        },
        ThemeScheme {
            name: "Midnight Studio".to_string(),
            built_in: true,
            colors: ThemeColors {
                background: [0x0F, 0x13, 0x1A],
                lines: [0x24, 0x2D, 0x3D],
                bar_lines: [0x58, 0x6E, 0x91],
                tuning_text: [0x94, 0xA3, 0xB8],
                numbers: [0xF1, 0xF5, 0xF9],
                effects: [0x60, 0xA5, 0xFA],
                track_effects: [0x2D, 0xD4, 0xBF],
                blank_line_text: [0xCB, 0xD5, 0xE1],
                note_highlight: [0x1E, 0x3A, 0x5F],
                chrome_bg: [0x16, 0x19, 0x20],
                chrome_surface: [0x1F, 0x24, 0x2D],
                chrome_border: [0x2F, 0x36, 0x44],
                chrome_text: [0xF1, 0xF5, 0xF9],
                accent: [0x3B, 0x82, 0xF6],
            },
        },
        ThemeScheme {
            name: "Classic TabIt Light".to_string(),
            built_in: true,
            colors: ThemeColors {
                background: [0xFF, 0xFF, 0xFF],
                lines: [0xC4, 0xC4, 0xC4],
                bar_lines: [0x11, 0x18, 0x27],
                tuning_text: [0x11, 0x18, 0x27],
                numbers: [0x00, 0x00, 0x00],
                effects: [0x00, 0x00, 0xFF],
                track_effects: [0x00, 0x80, 0x80],
                blank_line_text: [0x00, 0x00, 0x80],
                note_highlight: [0xC0, 0xC0, 0xC0],
                chrome_bg: [0xF0, 0xF0, 0xF0],
                chrome_surface: [0xE5, 0xE7, 0xEB],
                chrome_border: [0xCB, 0xD5, 0xE1],
                chrome_text: [0x11, 0x18, 0x27],
                accent: [0x25, 0x63, 0xEB],
            },
        },
    ]
}

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            scroll_bar_at_a_time: true,
            mouse_wheel_vertical: false,
            draw_numbers_transparently: false,
            always_keep_tuning_visible: true,
            hide_cursor_while_playing: false,
            highlight_notes_during_playback: true,
            display_moving_bar_during_playback: true,
            enable_bank_selection: true,
            preferred_midi_port: String::new(),
            metronome_volume: 96,
            accent_first_beat: true,
            metronome_drum: 37,
            zoom: 1.0,
            active_scheme_name: "rSynth Dark".to_string(),
            schemes: builtin_schemes(),
            fonts: FontSettings::default(),
        }
    }
}

impl AppOptions {
    pub fn active_colors(&self) -> ThemeColors {
        self.schemes
            .iter()
            .find(|s| s.name == self.active_scheme_name)
            .map(|s| s.colors.clone())
            .unwrap_or_else(|| builtin_schemes()[0].colors.clone())
    }

    pub fn config_path() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        let base = std::env::var_os("APPDATA").map(PathBuf::from);
        #[cfg(not(target_os = "windows"))]
        let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
        base.map(|p| p.join("rabit").join("options.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut loaded) = serde_json::from_str::<AppOptions>(&raw) else {
            return Self::default();
        };
        // Ensure built-in schemes are always up to date
        let mut merged = builtin_schemes();
        for s in loaded.schemes.drain(..) {
            if !s.built_in && !merged.iter().any(|b| b.name == s.name) {
                merged.push(s);
            }
        }
        loaded.schemes = merged;
        loaded.zoom = loaded.zoom.clamp(0.6, 2.2);
        loaded
    }

    pub fn save(&self) {
        if let Some(path) = Self::config_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(path, json);
            }
        }
    }
}
