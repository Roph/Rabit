pub mod canvas;
pub mod dialogs;

use crate::editor::{EditorState, PlayWhileEditingMode};
use crate::midi::MidiEngine;
use crate::model::{
    string_effect_from_char, track_fx, tuning_presets_for, InstrumentKind, Track, MUTED_STRING,
    STOPPED_STRING,
};
use crate::tbt::{dump_tbt_debug_report, export_ascii_text, parse_tbt_file, write_tbt_file};
use crate::theme::{AppOptions, ThemeColors};
use canvas::{render_tab_canvas, CanvasAction, CanvasScrollState};
use dialogs::{
    apply_theme_to_egui, render_active_dialog, ActiveDialog, ControllerChoice, ExitDialogDecision,
    HelperTab, OptionsTab, TrackPropTab,
};
use egui::{
    Align, Align2, Color32, Context, CornerRadius, Event, FontId, Key, Layout, Pos2, Rect, Sense,
    Stroke, StrokeKind, Vec2,
};
use egui_phosphor::regular as icon;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct RabitApp {
    pub editor: EditorState,
    pub options: AppOptions,
    pub midi: MidiEngine,
    pub dialog: ActiveDialog,
    pub scroll: CanvasScrollState,
    pub logo_tex: Option<egui::TextureHandle>,
    last_theme_name: String,
    last_non_zero_metro_vol: u8,
    playback_mode_all: Option<bool>,
    playback_start_pos: Option<(usize, usize)>,
    was_playing: bool,
    allow_close: bool,
}

impl RabitApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
        cc.egui_ctx.set_fonts(fonts);

        let options = AppOptions::load();
        apply_theme_to_egui(&cc.egui_ctx, &options.active_colors());

        let mut midi = MidiEngine::new();
        let _ = midi.open_port(&options.preferred_midi_port);

        let logo_tex = load_logo_texture(&cc.egui_ctx);

        let last_non_zero_metro_vol = if options.metronome_volume > 0 {
            options.metronome_volume
        } else {
            110
        };

        let mut app = Self {
            last_theme_name: options.active_theme_name.clone(),
            last_non_zero_metro_vol,
            playback_mode_all: None,
            playback_start_pos: None,
            was_playing: false,
            allow_close: false,
            editor: EditorState::new(),
            options,
            midi,
            dialog: ActiveDialog::None,
            scroll: CanvasScrollState::default(),
            logo_tex,
        };

        if let Some(arg_path) = std::env::args().nth(1) {
            app.open_path(PathBuf::from(arg_path));
        }

        app
    }

    fn document_base_name(&self) -> String {
        if let Some(path) = &self.editor.file_path {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled".to_string())
        } else if !self.editor.song.metadata.title.trim().is_empty() {
            self.editor.song.metadata.title.trim().to_string()
        } else {
            "Untitled".to_string()
        }
    }

    fn document_display_name(&self) -> String {
        let base = self.document_base_name();
        if self.editor.dirty {
            format!("{base} *")
        } else {
            base
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let dbg_path = if self.options.debug {
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "opened".to_string());
                    let report = dump_tbt_debug_report(&bytes, &path.display().to_string());
                    AppOptions::write_debug_report("open", &stem, &report)
                } else {
                    None
                };

                match parse_tbt_file(&bytes) {
                    Ok(song) => {
                        self.stop_playback_now(false);
                        self.editor.load_song(song, Some(path.clone()));
                        self.options.record_recent_file(&path);
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.editor.status_notice = Some(match dbg_path {
                            Some(dp) => format!("Opened {name} | Debug: {}", dp.display()),
                            None => format!("Opened {name}"),
                        });
                        self.scroll.scroll_to_cursor = true;
                    }
                    Err(e) => {
                        self.editor.status_notice = Some(match dbg_path {
                            Some(dp) => format!("{e} | Debug: {}", dp.display()),
                            None => e,
                        });
                    }
                }
            }
            Err(e) => {
                self.editor.status_notice =
                    Some(format!("Could not read {}: {e}", path.display()));
            }
        }
    }

    fn open_tbt_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("TabIt Files", &["tbt"])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    fn request_exit(&mut self, ctx: &Context) {
        if !self.allow_close && self.editor.dirty {
            self.dialog = ActiveDialog::ConfirmExit {
                doc_name: self.document_base_name(),
            };
        } else {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn save_tbt(&mut self, save_as: bool) {
        let target = if save_as || self.editor.file_path.is_none() {
            let default_name = if let Some(p) = &self.editor.file_path {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "untitled.tbt".to_string())
            } else if !self.editor.song.metadata.title.trim().is_empty() {
                format!("{}.tbt", self.editor.song.metadata.title.trim())
            } else {
                "untitled.tbt".to_string()
            };
            rfd::FileDialog::new()
                .add_filter("TabIt Files", &["tbt"])
                .set_file_name(&default_name)
                .save_file()
        } else {
            self.editor.file_path.clone()
        };

        let Some(path) = target else { return };
        match write_tbt_file(&self.editor.song) {
            Ok(bytes) => {
                let dbg_path = if self.options.debug {
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "saved".to_string());
                    let report = dump_tbt_debug_report(&bytes, &path.display().to_string());
                    AppOptions::write_debug_report("save", &stem, &report)
                } else {
                    None
                };
                match std::fs::write(&path, bytes) {
                    Ok(_) => {
                        self.editor.file_path = Some(path.clone());
                        self.editor.dirty = false;
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.editor.status_notice = Some(match dbg_path {
                            Some(dp) => format!("Saved {name} | Debug: {}", dp.display()),
                            None => format!("Saved {name}"),
                        });
                    }
                    Err(e) => self.editor.status_notice = Some(format!("Write error: {e}")),
                }
            }
            Err(e) => self.editor.status_notice = Some(e),
        }
    }

    fn open_track_properties(&mut self, track_idx: usize) {
        if let Some(tr) = self.editor.song.tracks.get(track_idx) {
            let matched = tuning_presets_for(tr.instrument_kind)
                .iter()
                .find(|p| p.offsets == tr.tuning)
                .map(|p| p.name.to_string())
                .or_else(|| {
                    self.options
                        .user_tunings
                        .iter()
                        .find(|u| u.instrument_kind == tr.instrument_kind && u.offsets == tr.tuning)
                        .map(|u| u.name.clone())
                })
                .unwrap_or_else(|| "(Custom)".to_string());
            self.dialog = ActiveDialog::TrackProperties {
                track_idx,
                is_new_track: false,
                tab: TrackPropTab::Main,
                draft: tr.clone(),
                selected_preset: matched,
                selected_controller: ControllerChoice::PitchBend,
                save_as_open: false,
                save_as_name: String::new(),
            };
        }
    }

    fn open_add_track_dialog(&mut self) {
        let kind = InstrumentKind::Guitar6;
        let space_count = self
            .editor
            .song
            .tracks
            .first()
            .map_or(self.editor.song.plain_space_count, |t| t.spaces.len());
        let mut draft = Track::new(kind, space_count, 0);
        draft.tuning = self.options.default_tuning_for(kind);
        let matched = tuning_presets_for(kind)
            .iter()
            .find(|p| p.offsets == draft.tuning)
            .map(|p| p.name.to_string())
            .or_else(|| {
                self.options
                    .user_tunings
                    .iter()
                    .find(|u| u.instrument_kind == kind && u.offsets == draft.tuning)
                    .map(|u| u.name.clone())
            })
            .unwrap_or_else(|| "(Custom)".to_string());
        self.dialog = ActiveDialog::TrackProperties {
            track_idx: self.editor.song.tracks.len(),
            is_new_track: true,
            tab: TrackPropTab::Main,
            draft,
            selected_preset: matched,
            selected_controller: ControllerChoice::PitchBend,
            save_as_open: false,
            save_as_name: String::new(),
        };
    }

    fn open_track_effects(&mut self, quick_last: bool) {
        let ti = self.editor.cursor.track_idx;
        let sp = self.editor.cursor.space_idx;

        let mut tempo_val = self.editor.song.initial_tempo.clamp(30, 500);
        let (
            mut prog_val,
            mut let_ring,
            mut use_bank,
            mut bank_val,
            mut vol_val,
            mut pb_val,
            mut mod_val,
            mut pan_val,
            mut reverb_val,
            mut chorus_val,
        ) = if let Some(tr) = self.editor.song.tracks.get(ti) {
            (
                tr.clean_program,
                !tr.dont_let_ring,
                false,
                tr.midi_bank,
                tr.volume,
                tr.pitch_bend,
                tr.modulation,
                tr.pan,
                tr.reverb,
                tr.chorus,
            )
        } else {
            (27, true, false, 0, 96, 0, 0, 64, 0, 0)
        };

        let mut en_tempo = false;
        let mut en_instr = false;
        let mut en_volume = false;
        let mut stroke_down = false;
        let mut stroke_up = false;
        let mut en_pitch_bend = false;
        let mut en_modulation = false;
        let mut en_pan = false;
        let mut en_reverb = false;
        let mut en_chorus = false;

        if let Some(tr) = self.editor.song.tracks.get(ti) {
            for (&eff_sp, list) in tr.track_effects.range(..=sp) {
                for fx in list {
                    match fx.id {
                        track_fx::TEMPO => {
                            tempo_val = fx.value.clamp(30, 500);
                            if eff_sp == sp {
                                en_tempo = true;
                            }
                        }
                        track_fx::INSTRUMENT => {
                            use_bank = (fx.value & 0x8000) != 0;
                            bank_val = ((fx.value >> 8) & 0x7F) as u8;
                            let_ring = (fx.value & 0x80) == 0;
                            prog_val = (fx.value & 0x7F) as u8;
                            if eff_sp == sp {
                                en_instr = true;
                            }
                        }
                        track_fx::VOLUME => {
                            vol_val = (fx.value as u8).min(127);
                            if eff_sp == sp {
                                en_volume = true;
                            }
                        }
                        track_fx::STROKE_DOWN if eff_sp == sp => {
                            stroke_down = true;
                            stroke_up = false;
                        }
                        track_fx::STROKE_UP if eff_sp == sp => {
                            stroke_up = true;
                            stroke_down = false;
                        }
                        track_fx::PITCH_BEND => {
                            pb_val = (fx.value as i16).clamp(-2400, 2400);
                            if eff_sp == sp {
                                en_pitch_bend = true;
                            }
                        }
                        track_fx::MODULATION => {
                            mod_val = (fx.value as u8).min(127);
                            if eff_sp == sp {
                                en_modulation = true;
                            }
                        }
                        track_fx::PAN => {
                            pan_val = (fx.value as u8).min(127);
                            if eff_sp == sp {
                                en_pan = true;
                            }
                        }
                        track_fx::REVERB => {
                            reverb_val = (fx.value as u8).min(127);
                            if eff_sp == sp {
                                en_reverb = true;
                            }
                        }
                        track_fx::CHORUS => {
                            chorus_val = (fx.value as u8).min(127);
                            if eff_sp == sp {
                                en_chorus = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        if quick_last
            && !(en_tempo
                || en_instr
                || en_volume
                || stroke_down
                || stroke_up
                || en_pitch_bend
                || en_modulation
                || en_pan
                || en_reverb
                || en_chorus)
        {
            match self.editor.last_track_fx_id.unwrap_or(track_fx::VOLUME) {
                track_fx::TEMPO => en_tempo = true,
                track_fx::INSTRUMENT => en_instr = true,
                track_fx::VOLUME => en_volume = true,
                track_fx::STROKE_DOWN => stroke_down = true,
                track_fx::STROKE_UP => stroke_up = true,
                track_fx::PITCH_BEND => en_pitch_bend = true,
                track_fx::MODULATION => en_modulation = true,
                track_fx::PAN => en_pan = true,
                track_fx::REVERB => en_reverb = true,
                track_fx::CHORUS => en_chorus = true,
                _ => en_volume = true,
            }
        }

        self.dialog = ActiveDialog::TrackEffects {
            track_idx: ti,
            space_idx: sp,
            en_tempo,
            tempo_val,
            tap_open: false,
            last_tap: None,
            tap_intervals: Vec::new(),
            en_instr,
            prog_val,
            let_ring,
            use_bank,
            bank_val,
            en_volume,
            vol_val,
            stroke_down,
            stroke_up,
            en_pitch_bend,
            pb_val,
            en_modulation,
            mod_val,
            en_pan,
            pan_val,
            en_reverb,
            reverb_val,
            en_chorus,
            chorus_val,
        };
    }

    fn start_play(&mut self, current_track_only: bool) {
        self.playback_start_pos = Some((self.editor.cursor.track_idx, self.editor.cursor.space_idx));
        let start_plain = self
            .editor
            .current_track()
            .map_or(0, |t| t.track_space_to_plain(self.editor.cursor.space_idx));
        let only = if current_track_only {
            Some(self.editor.cursor.track_idx)
        } else {
            None
        };
        match self.midi.start_playback(
            &self.editor.song,
            start_plain,
            only,
            self.editor.ignore_repeats_on_playback,
            &self.options,
        ) {
            Ok(()) => {
                self.playback_mode_all = Some(!current_track_only);
                self.was_playing = true;
            }
            Err(e) => {
                self.playback_mode_all = None;
                self.playback_start_pos = None;
                self.was_playing = false;
                self.editor.status_notice = Some(e);
            }
        }
    }

    fn stop_playback_now(&mut self, apply_rewind: bool) {
        let snap = self.midi.snapshot();
        self.midi.stop();
        self.was_playing = false;
        self.playback_mode_all = None;
        if apply_rewind {
            if self.options.rewind_on_stop {
                if let Some((start_ti, start_sp)) = self.playback_start_pos.take() {
                    let ti = start_ti.min(self.editor.song.tracks.len().saturating_sub(1));
                    self.editor
                        .set_cursor(ti, start_sp, self.editor.cursor.visual_string);
                    self.scroll.scroll_to_cursor = true;
                }
            } else if snap.is_playing {
                if let Some(tr) = self.editor.current_track() {
                    let stopped_sp = tr.plain_to_track_space(snap.current_plain_space);
                    self.editor.set_cursor(
                        self.editor.cursor.track_idx,
                        stopped_sp,
                        self.editor.cursor.visual_string,
                    );
                    self.scroll.scroll_to_cursor = true;
                }
            }
        }
        self.playback_start_pos = None;
    }

    fn toggle_metronome(&mut self) {
        if self.options.metronome_volume > 0 {
            self.last_non_zero_metro_vol = self.options.metronome_volume;
            self.options.metronome_volume = 0;
        } else {
            self.options.metronome_volume = self.last_non_zero_metro_vol.max(100);
        }
        self.options.save();
    }

    fn set_zoom_pct(&mut self, pct: i32) {
        let snapped = (((pct + 2) / 5) * 5).clamp(60, 220);
        self.options.zoom = snapped as f32 / 100.0;
    }

    fn step_zoom(&mut self, steps_5pct: i32) {
        let cur_pct = (self.options.zoom * 100.0).round() as i32;
        let cur_snapped = (((cur_pct + 2) / 5) * 5).clamp(60, 220);
        let next_pct = (cur_snapped + steps_5pct * 5).clamp(60, 220);
        self.options.zoom = next_pct as f32 / 100.0;
    }

    fn handle_global_shortcuts(&mut self, ctx: &Context) {
        let dialog_open = !matches!(self.dialog, ActiveDialog::None);
        if dialog_open {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.dialog = ActiveDialog::None;
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }

        let events = ctx.input(|i| i.events.clone());
        let mods = ctx.input(|i| i.modifiers);
        let ctrl = mods.ctrl || mods.command;
        let shift = mods.shift;
        let alt = mods.alt;

        // Discrete Ctrl+MouseWheel zoom: strictly 1 ±5% step per physical wheel event
        // (avoids egui's multi-frame smoothed zoom_delta() jumping multiple steps).
        let mut wheel_zoom_steps = 0_i32;
        for ev in &events {
            match ev {
                Event::MouseWheel {
                    delta, modifiers, ..
                } if modifiers.ctrl || modifiers.command => {
                    if delta.y > 0.0 {
                        wheel_zoom_steps += 1;
                    } else if delta.y < 0.0 {
                        wheel_zoom_steps -= 1;
                    }
                }
                Event::Zoom(factor) => {
                    if *factor > 1.02 {
                        wheel_zoom_steps += 1;
                    } else if *factor < 0.98 {
                        wheel_zoom_steps -= 1;
                    }
                }
                _ => {}
            }
        }
        if wheel_zoom_steps != 0 {
            self.step_zoom(wheel_zoom_steps);
        }

        if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.start_play(true);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F6)) {
            self.start_play(false);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F8)) {
            self.stop_playback_now(true);
            return;
        }

        if ctrl {
            if ctx.input(|i| i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.step_zoom(1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Minus)) {
                self.step_zoom(-1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Num0)) {
                self.set_zoom_pct(100);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::N)) {
                self.dialog = ActiveDialog::NewSong {
                    spaces_per_bar: 16,
                    num_bars: 8,
                    tempo: 120,
                };
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::O)) {
                self.open_tbt_dialog();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::S)) {
                self.save_tbt(shift);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Z)) {
                self.editor.undo();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Y)) {
                self.editor.redo();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::X)) {
                self.editor.copy(true);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::C)) {
                self.editor.copy(false);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::V)) {
                self.editor.paste();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::D)) {
                if shift {
                    self.editor.paste_bar_into_next();
                } else {
                    self.editor.duplicate_current_bar();
                }
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::B)) {
                self.editor.toggle_staff_break();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::A)) {
                self.open_track_properties(self.editor.cursor.track_idx);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::G)) {
                self.dialog = ActiveDialog::GoToBar { bar: 1 };
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Backspace)) {
                self.editor.clear_track_effects_at_cursor_or_selection();
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Delete)) {
                self.editor.shift_notes(true, -1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Insert)) {
                self.editor.shift_notes(true, 1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
                self.editor.move_note_vertical(-1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
                self.editor.move_note_vertical(1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.editor.shift_notes(shift, -1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.editor.shift_notes(shift, 1);
                return;
            }
            return;
        }

        if alt {
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.editor.shift_bar_lines(-1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.editor.shift_bar_lines(1);
                return;
            }
        }

        if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
            self.editor.move_cursor_spaces(-1, shift);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
            self.editor.move_cursor_spaces(1, shift);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            self.editor.move_cursor_string(-1);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            self.editor.move_cursor_string(1);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::PageUp)) {
            self.editor.move_cursor_bar(-1, shift);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::PageDown)) {
            if shift && self.editor.selection.is_some() && !self.editor.select_all_tracks {
                self.editor.select_all_tracks = true;
                self.editor.status_notice = Some("Selection Mode: All Tracks".to_string());
            } else {
                self.editor.move_cursor_bar(1, shift);
                self.scroll.scroll_to_cursor = true;
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Home)) {
            self.editor
                .set_cursor(self.editor.cursor.track_idx, 0, self.editor.cursor.visual_string);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::End)) {
            let last = self
                .editor
                .current_track()
                .map_or(0, |t| t.spaces.len().saturating_sub(1));
            self.editor
                .set_cursor(self.editor.cursor.track_idx, last, self.editor.cursor.visual_string);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Backspace)) {
            self.editor.clear_at_cursor_or_selection(true);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Delete)) {
            if shift {
                self.editor.shift_bar_lines(-1);
            } else {
                self.editor.shift_notes(false, -1);
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Insert)) {
            if shift {
                self.editor.shift_bar_lines(1);
            } else {
                self.editor.shift_notes(false, 1);
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Space)) {
            let on_text_row = self.editor.current_track().is_some_and(|t| {
                self.editor.cursor.visual_string == -1
                    || self.editor.cursor.visual_string == t.string_count as isize
            });
            if !on_text_row {
                self.editor.clear_at_cursor_or_selection(false);
                return;
            }
        }

        for ev in events {
            if let Event::Text(text) = ev {
                for ch in text.chars() {
                    let on_text_row = self.editor.current_track().is_some_and(|t| {
                        self.editor.cursor.visual_string == -1
                            || self.editor.cursor.visual_string == t.string_count as isize
                    });
                    if on_text_row {
                        self.editor.enter_text_char(ch);
                        continue;
                    }

                    if let Some(digit) = ch.to_digit(10) {
                        if self.editor.enter_fret_digit(digit as u8) {
                            self.midi.preview_space(
                                &self.editor.song,
                                self.editor.cursor.track_idx,
                                self.editor.cursor.space_idx,
                                self.editor.play_while_editing,
                                &self.options,
                            );
                        }
                    } else if ch == 'x' || ch == 'X' {
                        if self.editor.enter_muted_or_stopped(MUTED_STRING) {
                            self.midi.preview_space(
                                &self.editor.song,
                                self.editor.cursor.track_idx,
                                self.editor.cursor.space_idx,
                                self.editor.play_while_editing,
                                &self.options,
                            );
                        }
                    } else if ch == '*' {
                        self.editor.enter_muted_or_stopped(STOPPED_STRING);
                    } else if ch == 'f' || ch == 'F' {
                        self.open_track_effects(shift);
                    } else if ch == '|' {
                        self.editor.toggle_barline_at_cursor();
                    } else if ch == '[' {
                        self.editor.toggle_open_repeat();
                    } else if ch == ']' {
                        self.dialog = ActiveDialog::RepeatClose { count: 2 };
                    } else if let Some(eff_code) = string_effect_from_char(ch) {
                        self.editor.toggle_string_effect(eff_code);
                    }
                }
            }
        }
    }

    fn render_menus(&mut self, ui: &mut egui::Ui, ctx: &Context) {
        ui.menu_button("File", |ui| {
            if ui.button("New Song... (Ctrl+N)").clicked() {
                self.dialog = ActiveDialog::NewSong {
                    spaces_per_bar: 16,
                    num_bars: 8,
                    tempo: 120,
                };
                ui.close_menu();
            }
            if ui.button("Open .tbt... (Ctrl+O)").clicked() {
                self.open_tbt_dialog();
                ui.close_menu();
            }
            if ui.button("Save .tbt (Ctrl+S)").clicked() {
                self.save_tbt(false);
                ui.close_menu();
            }
            if ui.button("Save As .tbt... (Ctrl+Shift+S)").clicked() {
                self.save_tbt(true);
                ui.close_menu();
            }
            ui.separator();
            if self.options.recent_files.is_empty() {
                ui.add_enabled(false, egui::Button::new("No Recent Files"));
            } else {
                let mut open_recent: Option<PathBuf> = None;
                let recents = self.options.recent_files.clone();
                for (idx, path_str) in recents.iter().enumerate() {
                    let p = Path::new(path_str);
                    let fname = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path_str.clone());
                    if ui
                        .button(format!("{}  {}", idx + 1, fname))
                        .on_hover_text(path_str)
                        .clicked()
                    {
                        open_recent = Some(PathBuf::from(path_str));
                        ui.close_menu();
                    }
                }
                if let Some(rp) = open_recent {
                    self.open_path(rp);
                }
            }
            ui.separator();
            if ui.button("Export Standard MIDI (.mid)...").clicked() {
                self.dialog = ActiveDialog::ExportMidi {
                    all_tracks: true,
                    include_muted: true,
                    include_bank_selects: self.options.enable_bank_selection,
                };
                ui.close_menu();
            }
            if ui.button("Export ASCII Text (.txt)...").clicked() {
                let indices: Vec<usize> = (0..self.editor.song.tracks.len()).collect();
                let preview = export_ascii_text(&self.editor.song, 80, true, &indices);
                self.dialog = ActiveDialog::ExportText {
                    all_tracks: true,
                    line_width: 80,
                    break_at_bar: true,
                    preview,
                };
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Options...").clicked() {
                self.dialog = ActiveDialog::Options {
                    tab: OptionsTab::General,
                    draft: self.options.clone(),
                    new_theme_name: String::new(),
                };
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Quit").clicked() {
                self.request_exit(ctx);
                ui.close_menu();
            }
        });

        ui.menu_button("Edit", |ui| {
            if ui
                .add_enabled(
                    !self.editor.undo_stack.is_empty(),
                    egui::Button::new("Undo (Ctrl+Z)"),
                )
                .clicked()
            {
                self.editor.undo();
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    !self.editor.redo_stack.is_empty(),
                    egui::Button::new("Redo (Ctrl+Y)"),
                )
                .clicked()
            {
                self.editor.redo();
                ui.close_menu();
            }
            ui.separator();
            let can_sel_all = self.editor.selection.is_some() && !self.editor.select_all_tracks;
            if ui
                .add_enabled(
                    can_sel_all,
                    egui::Button::new("Select All Tracks (Shift+PgDn)"),
                )
                .clicked()
            {
                self.editor.select_all_tracks = true;
                self.editor.status_notice = Some("Selection Mode: All Tracks".to_string());
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    self.editor.has_copyable_content(),
                    egui::Button::new("Cut (Ctrl+X)"),
                )
                .clicked()
            {
                self.editor.copy(true);
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    self.editor.has_copyable_content(),
                    egui::Button::new("Copy (Ctrl+C)"),
                )
                .clicked()
            {
                self.editor.copy(false);
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    self.editor.has_valid_clipboard(),
                    egui::Button::new("Paste (Ctrl+V)"),
                )
                .clicked()
            {
                self.editor.paste();
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Clear (Space)").clicked() {
                self.editor.clear_at_cursor_or_selection(false);
                ui.close_menu();
            }
            if ui.button("Clear Track Effects (Ctrl+BkSp)").clicked() {
                self.editor.clear_track_effects_at_cursor_or_selection();
                ui.close_menu();
            }
            ui.separator();
            ui.menu_button("Shift", |ui| {
                if ui.button("Shift Notes Left (Del)").clicked() {
                    self.editor.shift_notes(false, -1);
                    ui.close_menu();
                }
                if ui.button("Shift Notes Right (Ins)").clicked() {
                    self.editor.shift_notes(false, 1);
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Shift Notes Left on All Tracks (Ctrl+Del)").clicked() {
                    self.editor.shift_notes(true, -1);
                    ui.close_menu();
                }
                if ui.button("Shift Notes Right on All Tracks (Ctrl+Ins)").clicked() {
                    self.editor.shift_notes(true, 1);
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Shift Bar Lines Left (Shift+Del)").clicked() {
                    self.editor.shift_bar_lines(-1);
                    ui.close_menu();
                }
                if ui.button("Shift Bar Lines Right (Shift+Ins)").clicked() {
                    self.editor.shift_bar_lines(1);
                    ui.close_menu();
                }
            });
            if ui.button("Move Note Up (Ctrl+Up)").clicked() {
                self.editor.move_note_vertical(-1);
                ui.close_menu();
            }
            if ui.button("Move Note Down (Ctrl+Down)").clicked() {
                self.editor.move_note_vertical(1);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Duplicate Current Bar (Ctrl+D)").clicked() {
                self.editor.duplicate_current_bar();
                ui.close_menu();
            }
            if ui.button("Copy Bar Into Next Bar (Ctrl+Shift+D)").clicked() {
                self.editor.paste_bar_into_next();
                ui.close_menu();
            }
            if ui.button("Insert Chord / Scale Helper...").clicked() {
                self.dialog = ActiveDialog::ChordScaleHelper {
                    tab: HelperTab::Chord,
                    root_fret: 0,
                    chord_idx: 0,
                    scale_idx: 2,
                    start_visual_str: self.editor.cursor.visual_string.max(0) as usize,
                    step_spaces: 2,
                };
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Go to Bar... (Ctrl+G)").clicked() {
                self.dialog = ActiveDialog::GoToBar { bar: 1 };
                ui.close_menu();
            }
        });

        ui.menu_button("Song", |ui| {
            if ui.button("Title & Comments...").clicked() {
                self.dialog = ActiveDialog::TitleComments(self.editor.song.metadata.clone());
                ui.close_menu();
            }
            if ui.button("Tempo & Tap Tempo...").clicked() {
                self.dialog = ActiveDialog::Tempo {
                    bpm: self.editor.song.initial_tempo.clamp(30, 500),
                    apply_initial: true,
                    last_tap: None,
                    tap_intervals: Vec::new(),
                };
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Add Bars...").clicked() {
                self.dialog = ActiveDialog::AddBars {
                    num_bars: 4,
                    spaces_per_bar: 16,
                    at_end: true,
                };
                ui.close_menu();
            }
            if ui.button("Recreate Bar Lines...").clicked() {
                self.dialog = ActiveDialog::RecreateBarLines { spaces_per_bar: 16 };
                ui.close_menu();
            }
            if ui.button("Toggle Bar Line at Cursor (|)").clicked() {
                self.editor.toggle_barline_at_cursor();
                ui.close_menu();
            }
            if ui.button("Toggle Double Bar / Staff Break (Ctrl+B)").clicked() {
                self.editor.toggle_staff_break();
                ui.close_menu();
            }
            if ui.button("Toggle Open Repeat ([)").clicked() {
                self.editor.toggle_open_repeat();
                ui.close_menu();
            }
            if ui.button("Repeat Close (])...").clicked() {
                self.dialog = ActiveDialog::RepeatClose { count: 2 };
                ui.close_menu();
            }
            if ui.button("Alternate-Time Region (ATR)...").clicked() {
                self.dialog = ActiveDialog::Atr {
                    den: 2,
                    num: 3,
                    fallback_plain_len: 2,
                };
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Time at Cursor...").clicked() {
                self.dialog = ActiveDialog::TimeAtCursor;
                ui.close_menu();
            }
        });

        ui.menu_button("Track", |ui| {
            if ui.button("Track Properties... (Ctrl+A)").clicked() {
                self.open_track_properties(self.editor.cursor.track_idx);
                ui.close_menu();
            }
            if ui.button("Track Effects at Cursor (F)...").clicked() {
                self.open_track_effects(false);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Add Track...").clicked() {
                self.open_add_track_dialog();
                ui.close_menu();
            }
            if ui.button("Move / Delete Tracks...").clicked() {
                self.dialog = ActiveDialog::MoveTracks;
                ui.close_menu();
            }
        });
    }
}

impl eframe::App for RabitApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.last_theme_name != self.options.active_theme_name {
            apply_theme_to_egui(ctx, &self.options.active_colors());
            self.last_theme_name = self.options.active_theme_name.clone();
        }
        if self.options.metronome_volume > 0 {
            self.last_non_zero_metro_vol = self.options.metronome_volume;
        }

        let playback = self.midi.snapshot();
        if playback.is_playing {
            ctx.request_repaint_after(Duration::from_millis(20));
        } else if self.was_playing {
            // Natural end of song playback
            self.was_playing = false;
            self.playback_mode_all = None;
            if self.options.rewind_on_stop {
                if let Some((start_ti, start_sp)) = self.playback_start_pos.take() {
                    let ti = start_ti.min(self.editor.song.tracks.len().saturating_sub(1));
                    self.editor
                        .set_cursor(ti, start_sp, self.editor.cursor.visual_string);
                    self.scroll.scroll_to_cursor = true;
                }
            } else {
                if let Some(tr) = self.editor.current_track() {
                    let end_sp = tr.plain_to_track_space(playback.current_plain_space);
                    self.editor.set_cursor(
                        self.editor.cursor.track_idx,
                        end_sp,
                        self.editor.cursor.visual_string,
                    );
                    self.scroll.scroll_to_cursor = true;
                }
                self.playback_start_pos = None;
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.editor.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = ActiveDialog::ConfirmExit {
                doc_name: self.document_base_name(),
            };
        }

        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        handle_borderless_window_resize(ctx, is_maximized);

        let doc_name = self.document_display_name();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{doc_name} — Rabit")));

        self.handle_global_shortcuts(ctx);

        let colors = self.options.active_colors();
        let bg_chrome = ThemeColors::c(colors.chrome_bg);
        let surface = ThemeColors::c(colors.chrome_surface);
        let border_c = ThemeColors::c(colors.chrome_border);
        let accent_c = ThemeColors::c(colors.accent);
        let icon_fg = ThemeColors::contrast_fg(colors.chrome_surface);
        let title_fg = ThemeColors::contrast_fg(colors.chrome_bg);
        let title_muted = ThemeColors::contrast_fg_muted(colors.chrome_bg);
        let text_fg = ThemeColors::c(colors.chrome_text);
        let disabled_fg = Color32::from_rgba_unmultiplied(icon_fg.r(), icon_fg.g(), icon_fg.b(), 72);

        // Custom Integrated Windows Title Bar + Menu Bar
        let bar_h = 34.0_f32;
        egui::TopBottomPanel::top("rabit_title_bar")
            .exact_height(bar_h)
            .frame(
                egui::Frame::new()
                    .fill(bg_chrome)
                    .stroke(Stroke::new(1.0_f32, border_c))
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();

                ui.allocate_ui_with_layout(
                    Vec2::new(bar_rect.width(), bar_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(10.0);

                        // Inert, draggable / double-click brand block (logo + bold larger "Rabit")
                        let brand_font = FontId::proportional(15.5);
                        let brand_galley = ui.painter().layout_no_wrap(
                            "Rabit".to_string(),
                            brand_font,
                            title_fg,
                        );
                        let logo_size = if self.logo_tex.is_some() { 20.0 } else { 0.0 };
                        let logo_gap = if self.logo_tex.is_some() { 7.0 } else { 0.0 };
                        let brand_w = logo_size + logo_gap + brand_galley.size().x + 14.0;
                        let (brand_r, brand_resp) = ui
                            .allocate_exact_size(Vec2::new(brand_w, bar_h), Sense::click_and_drag());
                        if brand_resp.double_clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        } else if brand_resp.drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }

                        let mut x_cur = brand_r.left();
                        if let Some(tex) = &self.logo_tex {
                            let img_rect = Rect::from_center_size(
                                Pos2::new(x_cur + logo_size * 0.5, bar_rect.center().y),
                                Vec2::splat(logo_size),
                            );
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            x_cur += logo_size + logo_gap;
                        }
                        let text_pos =
                            Pos2::new(x_cur, bar_rect.center().y - brand_galley.size().y * 0.5);
                        ui.painter()
                            .galley(text_pos, brand_galley.clone(), title_fg);
                        ui.painter().galley(
                            Pos2::new(text_pos.x + 0.45, text_pos.y),
                            brand_galley,
                            title_fg,
                        );

                        // Top-level menus (vertically centered with spacious horizontal padding)
                        let menu_scope = ui.scope(|ui| {
                            ui.visuals_mut().button_frame = false;
                            ui.style_mut().text_styles.insert(
                                egui::TextStyle::Button,
                                FontId::proportional(13.5),
                            );
                            ui.spacing_mut().button_padding = Vec2::new(11.0, 5.0);
                            ui.spacing_mut().item_spacing.x = 10.0;
                            self.render_menus(ui, ctx);
                        });
                        let menus_right_x = menu_scope.response.rect.right();

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;

                            // Close button
                            let (close_r, close_resp) =
                                ui.allocate_exact_size(Vec2::new(40.0, bar_h), Sense::click());
                            if close_resp.hovered() {
                                ui.painter().rect_filled(
                                    close_r,
                                    CornerRadius::ZERO,
                                    Color32::from_rgb(0xDC, 0x26, 0x26),
                                );
                            }
                            ui.painter().text(
                                close_r.center(),
                                Align2::CENTER_CENTER,
                                icon::X,
                                FontId::proportional(13.0),
                                if close_resp.hovered() { Color32::WHITE } else { title_fg },
                            );
                            if close_resp.on_hover_text("Close").clicked() {
                                self.request_exit(ctx);
                            }

                            // Maximize / Restore button
                            let (max_r, max_resp) =
                                ui.allocate_exact_size(Vec2::new(38.0, bar_h), Sense::click());
                            if max_resp.hovered() {
                                ui.painter().rect_filled(max_r, CornerRadius::ZERO, surface);
                            }
                            ui.painter().text(
                                max_r.center(),
                                Align2::CENTER_CENTER,
                                if is_maximized { icon::COPY } else { icon::SQUARE },
                                FontId::proportional(12.5),
                                title_fg,
                            );
                            if max_resp
                                .on_hover_text(if is_maximized { "Restore" } else { "Maximize" })
                                .clicked()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                                    !is_maximized,
                                ));
                            }

                            // Minimize button
                            let (min_r, min_resp) =
                                ui.allocate_exact_size(Vec2::new(38.0, bar_h), Sense::click());
                            if min_resp.hovered() {
                                ui.painter().rect_filled(min_r, CornerRadius::ZERO, surface);
                            }
                            ui.painter().text(
                                min_r.center(),
                                Align2::CENTER_CENTER,
                                icon::MINUS,
                                FontId::proportional(13.0),
                                title_fg,
                            );
                            if min_resp.on_hover_text("Minimize").clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                            }

                            // Draggable / Double-click title strip spanning the remaining middle gap
                            let controls_left_x = ui.cursor().max.x;
                            let drag_w = (controls_left_x - menus_right_x).max(0.0);
                            let (drag_r, drag_resp) = ui.allocate_exact_size(
                                Vec2::new(drag_w, bar_h),
                                Sense::click_and_drag(),
                            );
                            if drag_resp.double_clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                                    !is_maximized,
                                ));
                            } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }

                            // Centered document filename that gracefully joins right of Help when narrow
                            if drag_r.width() > 24.0 {
                                let galley = ui.painter().layout_no_wrap(
                                    doc_name.clone(),
                                    FontId::proportional(12.5),
                                    title_muted,
                                );
                                let ideal_x = bar_rect.center().x - galley.size().x * 0.5;
                                let min_x = menus_right_x + 14.0;
                                let max_right = controls_left_x - 10.0;
                                let draw_x = ideal_x.max(min_x);
                                let draw_y = bar_rect.center().y - galley.size().y * 0.5;
                                if draw_x < max_right {
                                    let clip = Rect::from_min_max(
                                        Pos2::new(min_x - 2.0, bar_rect.top()),
                                        Pos2::new(max_right, bar_rect.bottom()),
                                    );
                                    ui.painter().with_clip_rect(clip).galley(
                                        Pos2::new(draw_x, draw_y),
                                        galley,
                                        title_muted,
                                    );
                                }
                            }
                        });
                    },
                );
            });

        // Compact Icon-Only Studio Toolbar
        egui::TopBottomPanel::top("rabit_toolbar")
            .frame(
                egui::Frame::new()
                    .fill(bg_chrome)
                    .stroke(Stroke::new(1.0_f32, border_c))
                    .inner_margin(egui::Margin::symmetric(8, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;

                    // 1. New file
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "New Song (Ctrl+N)",
                        |p, rect, _| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::FILE_PLUS,
                                FontId::proportional(15.0),
                                icon_fg,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.dialog = ActiveDialog::NewSong {
                            spaces_per_bar: 16,
                            num_bars: 8,
                            tempo: 120,
                        };
                    }

                    // 2. Open (folder-open duotone #ebe6a9)
                    let open_tint = Color32::from_rgb(0xEB, 0xE6, 0xA9);
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Open .tbt (Ctrl+O)",
                        |p, rect, _| {
                            paint_duotone_icon(p, rect.center(), icon::FOLDER_OPEN, 15.0, open_tint, true);
                        },
                    )
                    .clicked()
                    {
                        self.open_tbt_dialog();
                    }

                    // 3. Save (floppy-disk duotone #5454e9)
                    let save_tint = Color32::from_rgb(0x54, 0x54, 0xE9);
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Save .tbt (Ctrl+S)",
                        |p, rect, _| {
                            paint_duotone_icon(p, rect.center(), icon::FLOPPY_DISK, 15.0, save_tint, false);
                        },
                    )
                    .clicked()
                    {
                        self.save_tbt(false);
                    }

                    ui.separator();

                    // 4. Title & Comments
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Title & Comments...",
                        |p, rect, _| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::NOTE_PENCIL,
                                FontId::proportional(15.0),
                                icon_fg,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.dialog = ActiveDialog::TitleComments(self.editor.song.metadata.clone());
                    }

                    ui.separator();

                    // 5. Cut, Copy, Paste, Undo, Redo (greyed out when unavailable)
                    let can_copy = self.editor.has_copyable_content();
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        can_copy,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Cut (Ctrl+X)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::SCISSORS,
                                FontId::proportional(15.0),
                                if en { icon_fg } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.copy(true);
                    }

                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        can_copy,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Copy (Ctrl+C)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::COPY,
                                FontId::proportional(15.0),
                                if en { icon_fg } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.copy(false);
                    }

                    let can_paste = self.editor.has_valid_clipboard();
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        can_paste,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Paste (Ctrl+V)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::CLIPBOARD,
                                FontId::proportional(15.0),
                                if en { icon_fg } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.paste();
                    }

                    let can_undo = !self.editor.undo_stack.is_empty();
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        can_undo,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Undo (Ctrl+Z)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::ARROW_COUNTER_CLOCKWISE,
                                FontId::proportional(15.0),
                                if en { icon_fg } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.undo();
                    }

                    let can_redo = !self.editor.redo_stack.is_empty();
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        can_redo,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Redo (Ctrl+Y)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::ARROW_CLOCKWISE,
                                FontId::proportional(15.0),
                                if en { icon_fg } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.redo();
                    }

                    ui.separator();

                    // 6. Play (single green triangle), Play All (double green triangles), Stop (red / greyed)
                    let green_play = Color32::from_rgb(0x22, 0xC5, 0x5E);
                    let green_active_bg = Color32::from_rgba_unmultiplied(0x22, 0xC5, 0x5E, 42);
                    let play_track_active = playback.is_playing && self.playback_mode_all == Some(false);
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        play_track_active,
                        surface,
                        green_active_bg,
                        green_play,
                        "Play Current Track (F5)",
                        |p, rect, _| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::PLAY,
                                FontId::proportional(15.0),
                                green_play,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.start_play(true);
                    }

                    let play_all_active = playback.is_playing && self.playback_mode_all == Some(true);
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(32.0, 24.0),
                        true,
                        play_all_active,
                        surface,
                        green_active_bg,
                        green_play,
                        "Play All Tracks (F6)",
                        |p, rect, _| {
                            let c = rect.center();
                            p.text(
                                Pos2::new(c.x - 4.0, c.y),
                                Align2::CENTER_CENTER,
                                icon::PLAY,
                                FontId::proportional(13.5),
                                green_play,
                            );
                            p.text(
                                Pos2::new(c.x + 4.0, c.y),
                                Align2::CENTER_CENTER,
                                icon::PLAY,
                                FontId::proportional(13.5),
                                green_play,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.start_play(false);
                    }

                    let red_stop = Color32::from_rgb(0xEF, 0x44, 0x44);
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        playback.is_playing,
                        false,
                        surface,
                        accent_c,
                        border_c,
                        "Stop Playback (F8)",
                        |p, rect, en| {
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::STOP,
                                FontId::proportional(15.0),
                                if en { red_stop } else { disabled_fg },
                            );
                        },
                    )
                    .clicked()
                    {
                        self.stop_playback_now(true);
                    }

                    ui.separator();

                    // 7. Preview While Editing (Ear icon + dropdown popup)
                    let preview_on = !matches!(self.editor.play_while_editing, PlayWhileEditingMode::Off);
                    let preview_tip = match self.editor.play_while_editing {
                        PlayWhileEditingMode::Off => "Preview While Editing: Off (click to change)",
                        PlayWhileEditingMode::CurrentTrack => {
                            "Preview While Editing: Current Track (click to change)"
                        }
                        PlayWhileEditingMode::AllTracks => {
                            "Preview While Editing: All Tracks (click to change)"
                        }
                    };
                    let preview_resp = toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        preview_on,
                        surface,
                        accent_c,
                        accent_c,
                        preview_tip,
                        |p, rect, _| {
                            let g = if preview_on { icon::EAR } else { icon::EAR_SLASH };
                            let col = if preview_on {
                                ThemeColors::contrast_fg(colors.accent)
                            } else {
                                icon_fg
                            };
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                g,
                                FontId::proportional(15.0),
                                col,
                            );
                        },
                    );
                    let preview_popup_id = ui.make_persistent_id("preview_mode_popup");
                    if preview_resp.clicked() {
                        ui.memory_mut(|mem| mem.toggle_popup(preview_popup_id));
                    }
                    egui::popup_below_widget(
                        ui,
                        preview_popup_id,
                        &preview_resp,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            ui.set_min_width(145.0);
                            if ui
                                .selectable_label(
                                    matches!(self.editor.play_while_editing, PlayWhileEditingMode::Off),
                                    "Preview: Off",
                                )
                                .clicked()
                            {
                                self.editor.play_while_editing = PlayWhileEditingMode::Off;
                                ui.memory_mut(|mem| mem.close_popup());
                            }
                            if ui
                                .selectable_label(
                                    matches!(
                                        self.editor.play_while_editing,
                                        PlayWhileEditingMode::CurrentTrack
                                    ),
                                    "Preview: Current Track",
                                )
                                .clicked()
                            {
                                self.editor.play_while_editing = PlayWhileEditingMode::CurrentTrack;
                                ui.memory_mut(|mem| mem.close_popup());
                            }
                            if ui
                                .selectable_label(
                                    matches!(
                                        self.editor.play_while_editing,
                                        PlayWhileEditingMode::AllTracks
                                    ),
                                    "Preview: All Tracks",
                                )
                                .clicked()
                            {
                                self.editor.play_while_editing = PlayWhileEditingMode::AllTracks;
                                ui.memory_mut(|mem| mem.close_popup());
                            }
                        },
                    );

                    ui.separator();

                    // 8. Current BPM (only text button on toolbar)
                    let bpm_btn = egui::Button::new(
                        egui::RichText::new(format!("{} BPM", self.editor.song.initial_tempo))
                            .size(12.0)
                            .strong()
                            .color(text_fg),
                    )
                    .fill(surface)
                    .min_size(Vec2::new(58.0, 24.0));
                    if ui
                        .add(bpm_btn)
                        .on_hover_text("Tempo & Tap Tempo...")
                        .clicked()
                    {
                        self.dialog = ActiveDialog::Tempo {
                            bpm: self.editor.song.initial_tempo.clamp(30, 500),
                            apply_initial: true,
                            last_tap: None,
                            tap_intervals: Vec::new(),
                        };
                    }

                    // 9. Metronome toggle
                    let metro_on = self.options.metronome_volume > 0;
                    let metro_tip = if metro_on {
                        "Metronome: On (click to mute)"
                    } else {
                        "Metronome: Off (click to enable)"
                    };
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        metro_on,
                        surface,
                        accent_c,
                        accent_c,
                        metro_tip,
                        |p, rect, _| {
                            let col = if metro_on {
                                ThemeColors::contrast_fg(colors.accent)
                            } else {
                                icon_fg
                            };
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::METRONOME,
                                FontId::proportional(15.0),
                                col,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.toggle_metronome();
                    }

                    // 10. Rewind on Stop toggle
                    let rewind_on = self.options.rewind_on_stop;
                    let rewind_tip = if rewind_on {
                        "Rewind on Stop: On (cursor returns to playback start)"
                    } else {
                        "Rewind on Stop: Off (cursor stays at stopped position)"
                    };
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        rewind_on,
                        surface,
                        accent_c,
                        accent_c,
                        rewind_tip,
                        |p, rect, _| {
                            let col = if rewind_on {
                                ThemeColors::contrast_fg(colors.accent)
                            } else {
                                icon_fg
                            };
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::SKIP_BACK,
                                FontId::proportional(15.0),
                                col,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.options.rewind_on_stop = !self.options.rewind_on_stop;
                        self.options.save();
                    }

                    // 11. Ignore Repeats During Playback toggle
                    let ignore_rep = self.editor.ignore_repeats_on_playback;
                    let rep_tip = if ignore_rep {
                        "Ignore Repeats During Playback: On (click to play repeats)"
                    } else {
                        "Ignore Repeats During Playback: Off (click to skip repeats)"
                    };
                    if toolbar_icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        true,
                        ignore_rep,
                        surface,
                        accent_c,
                        accent_c,
                        rep_tip,
                        |p, rect, _| {
                            let col = if ignore_rep {
                                ThemeColors::contrast_fg(colors.accent)
                            } else {
                                icon_fg
                            };
                            p.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                icon::ARROWS_COUNTER_CLOCKWISE,
                                FontId::proportional(15.0),
                                col,
                            );
                        },
                    )
                    .clicked()
                    {
                        self.editor.ignore_repeats_on_playback =
                            !self.editor.ignore_repeats_on_playback;
                    }
                });
            });

        // Bottom Status Bar (Note at cursor on left; Zoom controls aligned bottom-right)
        egui::TopBottomPanel::bottom("rabit_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(bg_chrome)
                    .stroke(Stroke::new(1.0_f32, border_c))
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let plain = self
                        .editor
                        .current_track()
                        .map_or(0, |t| t.track_space_to_plain(self.editor.cursor.space_idx));
                    let bar = self.editor.song.bar_number_for_plain(plain);

                    ui.label(format!(
                        "Track {}  |  Bar {}",
                        self.editor.cursor.track_idx + 1,
                        bar,
                    ));
                    ui.separator();

                    let note_readout = self
                        .editor
                        .current_track()
                        .and_then(|tr| {
                            if self.editor.cursor.visual_string >= 0
                                && self.editor.cursor.visual_string < tr.string_count as isize
                            {
                                let ls = EditorState::visual_to_logical(
                                    tr,
                                    self.editor.cursor.visual_string,
                                );
                                tr.format_cell_note_label(self.editor.cursor.space_idx, ls)
                            } else {
                                None
                            }
                        })
                        .unwrap_or_else(|| "—".to_string());

                    egui::Frame::new()
                        .fill(surface)
                        .stroke(Stroke::new(1.0_f32, border_c))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(8, 1))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(note_readout)
                                    .monospace()
                                    .size(12.0)
                                    .color(text_fg),
                            );
                        });

                    if playback.is_playing {
                        ui.separator();
                        ui.colored_label(
                            Color32::from_rgb(56, 217, 192),
                            format!(
                                "PLAYING Bar {} @ {} BPM",
                                playback.current_bar, playback.current_bpm
                            ),
                        );
                    }
                    if let Some(msg) = &self.editor.status_notice {
                        ui.separator();
                        ui.weak(msg);
                    }

                    // Bottom-Right Zoom Controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .small_button(icon_menu_text(
                                icon::MAGNIFYING_GLASS_PLUS,
                                "",
                                icon_fg,
                                text_fg,
                                12.0,
                            ))
                            .on_hover_text("Zoom In (+5%)")
                            .clicked()
                        {
                            self.step_zoom(1);
                        }
                        if ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{}%",
                                        (self.options.zoom * 100.0).round() as i32
                                    ))
                                    .size(11.5)
                                    .color(text_fg),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_text("Click to reset zoom to 100%")
                            .clicked()
                        {
                            self.set_zoom_pct(100);
                        }
                        if ui
                            .small_button(icon_menu_text(
                                icon::MAGNIFYING_GLASS_MINUS,
                                "",
                                icon_fg,
                                text_fg,
                                12.0,
                            ))
                            .on_hover_text("Zoom Out (-5%)")
                            .clicked()
                        {
                            self.step_zoom(-1);
                        }
                    });
                });
            });

        // Main Central Tablature Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let action = render_tab_canvas(
                    ui,
                    &mut self.editor,
                    &self.options,
                    playback,
                    &mut self.scroll,
                );
                match action {
                    CanvasAction::None => {}
                    CanvasAction::PreviewSpace => {
                        self.midi.preview_space(
                            &self.editor.song,
                            self.editor.cursor.track_idx,
                            self.editor.cursor.space_idx,
                            self.editor.play_while_editing,
                            &self.options,
                        );
                    }
                    CanvasAction::OpenTrackEffects => {
                        self.open_track_effects(false);
                    }
                    CanvasAction::OpenTrackProperties(ti) => {
                        self.open_track_properties(ti);
                    }
                    CanvasAction::OpenAddTrack => {
                        self.open_add_track_dialog();
                    }
                }
            });

        // Modals & Unsaved Changes Exit Prompt
        let exit_decision = render_active_dialog(
            ctx,
            &mut self.dialog,
            &mut self.editor,
            &mut self.options,
            &mut self.midi,
            &mut self.scroll,
            self.logo_tex.as_ref(),
        );
        match exit_decision {
            ExitDialogDecision::None => {}
            ExitDialogDecision::SaveAndExit => {
                self.save_tbt(false);
                if !self.editor.dirty {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ExitDialogDecision::DiscardAndExit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Crisp 1px outer frame around borderless window when not maximized
        if !is_maximized {
            let fg_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("rabit_outer_border"),
            ));
            fg_painter.rect_stroke(
                ctx.screen_rect(),
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, border_c),
                StrokeKind::Inside,
            );
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.midi.stop();
        self.options.save();
    }
}

fn handle_borderless_window_resize(ctx: &Context, is_maximized: bool) {
    if is_maximized {
        return;
    }
    let screen = ctx.screen_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let edge = 5.0;
    let left = pos.x <= screen.left() + edge;
    let right = pos.x >= screen.right() - edge;
    let top = pos.y <= screen.top() + edge;
    let bottom = pos.y >= screen.bottom() - edge;

    let dir = match (left, right, top, bottom) {
        (true, false, true, false) => Some((
            egui::viewport::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNorthWest,
        )),
        (false, true, true, false) => Some((
            egui::viewport::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNorthEast,
        )),
        (true, false, false, true) => Some((
            egui::viewport::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeSouthWest,
        )),
        (false, true, false, true) => Some((
            egui::viewport::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeSouthEast,
        )),
        (true, false, false, false) => Some((
            egui::viewport::ResizeDirection::West,
            egui::CursorIcon::ResizeHorizontal,
        )),
        (false, true, false, false) => Some((
            egui::viewport::ResizeDirection::East,
            egui::CursorIcon::ResizeHorizontal,
        )),
        (false, false, true, false) => Some((
            egui::viewport::ResizeDirection::North,
            egui::CursorIcon::ResizeVertical,
        )),
        (false, false, false, true) => Some((
            egui::viewport::ResizeDirection::South,
            egui::CursorIcon::ResizeVertical,
        )),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn toolbar_icon_btn(
    ui: &mut egui::Ui,
    size: Vec2,
    enabled: bool,
    active: bool,
    surface: Color32,
    active_fill: Color32,
    active_stroke: Color32,
    tooltip: &str,
    paint_glyph: impl FnOnce(&egui::Painter, Rect, bool),
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        Color32::from_rgba_unmultiplied(surface.r(), surface.g(), surface.b(), 140)
    } else if active {
        active_fill
    } else if resp.is_pointer_button_down_on() {
        active_fill
    } else if resp.hovered() {
        Color32::from_rgb(
            surface.r().saturating_add(18),
            surface.g().saturating_add(18),
            surface.b().saturating_add(18),
        )
    } else {
        surface
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    if active && enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, active_stroke),
            StrokeKind::Inside,
        );
    }
    paint_glyph(ui.painter(), rect, enabled);
    resp.on_hover_text(tooltip)
}

fn paint_duotone_icon(
    painter: &egui::Painter,
    center: Pos2,
    glyph: &str,
    size: f32,
    tint: Color32,
    is_folder: bool,
) {
    let fill_color = Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), 64);
    let fill_rect = if is_folder {
        Rect::from_center_size(Pos2::new(center.x, center.y + 1.5), Vec2::new(10.5, 7.0))
    } else {
        Rect::from_center_size(center, Vec2::new(9.5, 9.5))
    };
    painter.rect_filled(fill_rect, CornerRadius::same(2), fill_color);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(size),
        tint,
    );
}

fn icon_menu_text(
    glyph: &str,
    label: &str,
    icon_color: Color32,
    text_color: Color32,
    size: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        glyph,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(size + 1.0),
            color: icon_color,
            ..Default::default()
        },
    );
    if !label.is_empty() {
        job.append(
            &format!(" {label}"),
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(size),
                color: text_color,
                ..Default::default()
            },
        );
    }
    job
}

fn load_logo_texture(ctx: &Context) -> Option<egui::TextureHandle> {
    #[cfg(has_embedded_logo)]
    {
        let embedded = include_bytes!("../../assets/logo.png");
        if let Ok(img) = image::load_from_memory(embedded) {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            return Some(ctx.load_texture("rabit_logo", color_img, egui::TextureOptions::LINEAR));
        }
    }

    let mut candidates = vec![PathBuf::from("assets/logo.png")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("logo.png"));
            if let Some(p2) = dir.parent().and_then(|d| d.parent()) {
                candidates.push(p2.join("assets").join("logo.png"));
            }
        }
    }
    for p in candidates {
        if p.exists() {
            if let Ok(img) = image::open(&p) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                return Some(ctx.load_texture("rabit_logo", color_img, egui::TextureOptions::LINEAR));
            }
        }
    }
    None
}
