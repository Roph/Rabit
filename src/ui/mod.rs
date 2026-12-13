pub mod canvas;
pub mod dialogs;

use crate::editor::{EditorState, PlayWhileEditingMode};
use crate::midi::MidiEngine;
use crate::model::{
    string_effect_from_char, track_fx, tuning_presets_for, InstrumentKind, MUTED_STRING,
    STOPPED_STRING, STRING_EFFECTS,
};
use crate::tbt::{export_ascii_text, parse_tbt_file, write_tbt_file};
use crate::theme::{AppOptions, ThemeColors};
use canvas::{render_tab_canvas, CanvasAction, CanvasScrollState};
use dialogs::{
    apply_theme_to_egui, render_active_dialog, ActiveDialog, HelperTab, OptionsTab, TrackPropTab,
};
use egui::{Context, Event, Key};
use egui_phosphor::regular as icon;
use std::path::PathBuf;
use std::time::Duration;

pub struct RabitApp {
    pub editor: EditorState,
    pub options: AppOptions,
    pub midi: MidiEngine,
    pub dialog: ActiveDialog,
    pub scroll: CanvasScrollState,
    pub logo_tex: Option<egui::TextureHandle>,
    last_theme_name: String,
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

        // Optional CLI argument to open a .tbt file directly
        let mut editor = EditorState::new();
        if let Some(arg_path) = std::env::args().nth(1) {
            let p = PathBuf::from(arg_path);
            if let Ok(bytes) = std::fs::read(&p) {
                match parse_tbt_file(&bytes) {
                    Ok(song) => editor.load_song(song, Some(p)),
                    Err(e) => editor.status_notice = Some(e),
                }
            }
        }

        Self {
            last_theme_name: options.active_theme_name.clone(),
            editor,
            options,
            midi,
            dialog: ActiveDialog::None,
            scroll: CanvasScrollState::default(),
            logo_tex,
        }
    }

    fn open_tbt_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("TabIt Files", &["tbt"])
            .pick_file()
        {
            match std::fs::read(&path) {
                Ok(bytes) => match parse_tbt_file(&bytes) {
                    Ok(song) => {
                        self.midi.stop();
                        self.editor.load_song(song, Some(path.clone()));
                        self.editor.status_notice = Some(format!("Opened {}", path.display()));
                        self.scroll.scroll_to_cursor = true;
                    }
                    Err(e) => self.editor.status_notice = Some(e),
                },
                Err(e) => self.editor.status_notice = Some(format!("Read error: {e}")),
            }
        }
    }

    fn save_tbt(&mut self, save_as: bool) {
        let target = if save_as || self.editor.file_path.is_none() {
            let default_name = if self.editor.song.metadata.title.trim().is_empty() {
                "untitled.tbt".to_string()
            } else {
                format!("{}.tbt", self.editor.song.metadata.title.trim())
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
            Ok(bytes) => match std::fs::write(&path, bytes) {
                Ok(_) => {
                    self.editor.file_path = Some(path.clone());
                    self.editor.dirty = false;
                    self.editor.status_notice = Some(format!("Saved {}", path.display()));
                }
                Err(e) => self.editor.status_notice = Some(format!("Write error: {e}")),
            },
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
                tab: TrackPropTab::Main,
                draft: tr.clone(),
                selected_preset: matched,
                save_as_open: false,
                save_as_name: String::new(),
            };
        }
    }

    fn open_track_effects(&mut self, quick_last: bool) {
        let fx_id = if quick_last {
            self.editor.last_track_fx_id.unwrap_or(track_fx::VOLUME)
        } else {
            track_fx::VOLUME
        };
        let tr_opt = self.editor.current_track();
        self.dialog = ActiveDialog::TrackEffects {
            track_idx: self.editor.cursor.track_idx,
            space_idx: self.editor.cursor.space_idx,
            selected_fx_id: fx_id,
            tempo_val: self.editor.song.initial_tempo.clamp(30, 500),
            prog_val: tr_opt.map_or(27, |t| t.clean_program),
            bank_val: tr_opt.map_or(0, |t| t.midi_bank),
            use_bank: false,
            dont_ring: tr_opt.is_some_and(|t| t.dont_let_ring),
            byte_val: tr_opt.map_or(96, |t| t.volume),
            pb_val: 0,
        };
    }

    fn start_play(&mut self, current_track_only: bool) {
        let start_plain = self
            .editor
            .current_track()
            .map_or(0, |t| t.track_space_to_plain(self.editor.cursor.space_idx));
        let only = if current_track_only {
            Some(self.editor.cursor.track_idx)
        } else {
            None
        };
        if let Err(e) = self.midi.start_playback(
            &self.editor.song,
            start_plain,
            only,
            self.editor.ignore_repeats_on_playback,
            &self.options,
        ) {
            self.editor.status_notice = Some(e);
        }
    }

    fn adjust_zoom(&mut self, new_zoom: f32) {
        self.options.zoom = new_zoom.clamp(0.6, 2.2);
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

        // Handle Ctrl+Wheel / Trackpad Pinch zoom
        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if (zoom_delta - 1.0).abs() > 0.001 {
            self.adjust_zoom(self.options.zoom * zoom_delta);
        }

        let events = ctx.input(|i| i.events.clone());
        let mods = ctx.input(|i| i.modifiers);
        let ctrl = mods.ctrl || mods.command;
        let shift = mods.shift;
        let alt = mods.alt;

        // Global Playback Keys
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.start_play(true);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F6)) {
            self.start_play(false);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F8)) {
            self.midi.stop();
            return;
        }

        // Ctrl Shortcuts
        if ctrl {
            if ctx.input(|i| i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.adjust_zoom(self.options.zoom + 0.1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Minus)) {
                self.adjust_zoom(self.options.zoom - 0.1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::Num0)) {
                self.adjust_zoom(1.0);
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
                self.editor.select_all_tracks = !self.editor.select_all_tracks;
                self.editor.status_notice = Some(if self.editor.select_all_tracks {
                    "Selection Mode: All Tracks".to_string()
                } else {
                    "Selection Mode: Current Track".to_string()
                });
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

        // Alt Shortcuts
        if alt {
            if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
                self.editor.move_note_string(-1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
                self.editor.move_note_string(1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.editor.shift_bar_lines(-1);
                return;
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.editor.shift_bar_lines(1);
                return;
            }
        }

        // Navigation Keys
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
            self.editor.move_cursor_bar(1, shift);
            self.scroll.scroll_to_cursor = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Home)) {
            self.editor.set_cursor(self.editor.cursor.track_idx, 0, self.editor.cursor.visual_string);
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
            self.editor.clear_at_cursor_or_selection(false);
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

        // Text / Printable Character Input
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
}

impl eframe::App for RabitApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.last_theme_name != self.options.active_theme_name {
            apply_theme_to_egui(ctx, &self.options.active_colors());
            self.last_theme_name = self.options.active_theme_name.clone();
        }

        let playback = self.midi.snapshot();
        if playback.is_playing {
            ctx.request_repaint_after(Duration::from_millis(20));
        }

        // Update OS Window Title with dirty/filename indicator
        let song_title = if self.editor.song.metadata.title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            self.editor.song.metadata.title.clone()
        };
        let dirty_mark = if self.editor.dirty { " *" } else { "" };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "Rabit v0.2 — {song_title}{dirty_mark}"
        )));

        self.handle_global_shortcuts(ctx);

        let colors = self.options.active_colors();
        let icon_fg = ThemeColors::contrast_fg(colors.chrome_surface);
        let text_fg = ThemeColors::c(colors.chrome_text);
        let accent_c = ThemeColors::c(colors.accent);
        let accent_fg = ThemeColors::contrast_fg(colors.accent);

        // Top Menu Bar
        egui::TopBottomPanel::top("rabit_menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                if let Some(tex) = &self.logo_tex {
                    ui.image((tex.id(), egui::vec2(18.0, 18.0)));
                }
                ui.strong("Rabit");
                ui.separator();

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
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if ui.add_enabled(!self.editor.undo_stack.is_empty(), egui::Button::new("Undo (Ctrl+Z)")).clicked() {
                        self.editor.undo();
                        ui.close_menu();
                    }
                    if ui.add_enabled(!self.editor.redo_stack.is_empty(), egui::Button::new("Redo (Ctrl+Y)")).clicked() {
                        self.editor.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Cut (Ctrl+X)").clicked() {
                        self.editor.copy(true);
                        ui.close_menu();
                    }
                    if ui.button("Copy (Ctrl+C)").clicked() {
                        self.editor.copy(false);
                        ui.close_menu();
                    }
                    if ui.button("Paste (Ctrl+V)").clicked() {
                        self.editor.paste();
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
                    if ui.button("Go to Bar...").clicked() {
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
                    if ui.button("Track Properties...").clicked() {
                        self.open_track_properties(self.editor.cursor.track_idx);
                        ui.close_menu();
                    }
                    if ui.button("Track Effects at Cursor (F)...").clicked() {
                        self.open_track_effects(false);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Add Track...").clicked() {
                        self.dialog = ActiveDialog::AddTrack {
                            kind: InstrumentKind::Guitar6,
                        };
                        ui.close_menu();
                    }
                    if ui.button("Move / Delete Tracks...").clicked() {
                        self.dialog = ActiveDialog::MoveTracks;
                        ui.close_menu();
                    }
                });

                ui.menu_button("Play", |ui| {
                    if ui.button("Play Current Track (F5)").clicked() {
                        self.start_play(true);
                        ui.close_menu();
                    }
                    if ui.button("Play All Tracks (F6)").clicked() {
                        self.start_play(false);
                        ui.close_menu();
                    }
                    if ui.button("Stop (F8)").clicked() {
                        self.midi.stop();
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut self.editor.ignore_repeats_on_playback,
                        "Ignore Repeats During Playback",
                    );
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Zoom In (Ctrl++)").clicked() {
                        self.adjust_zoom(self.options.zoom + 0.1);
                        ui.close_menu();
                    }
                    if ui.button("Zoom Out (Ctrl+-)").clicked() {
                        self.adjust_zoom(self.options.zoom - 0.1);
                        ui.close_menu();
                    }
                    if ui.button("Reset Zoom 100% (Ctrl+0)").clicked() {
                        self.adjust_zoom(1.0);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Options & Theme Customizer...").clicked() {
                        self.dialog = ActiveDialog::Options {
                            tab: OptionsTab::Colors,
                            draft: self.options.clone(),
                            new_theme_name: String::new(),
                        };
                        ui.close_menu();
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui.button(icon_btn_text(icon::QUESTION, "Keyboard Shortcuts & Effects Guide...", icon_fg, text_fg, 13.0)).clicked() {
                        self.dialog = ActiveDialog::HelpShortcuts;
                        ui.close_menu();
                    }
                });
            });
        });

        // Compact Studio Toolbar with Contrast-Aware Phosphor Icons
        egui::TopBottomPanel::top("rabit_toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(icon_btn_text(icon::FOLDER_OPEN, "Open", icon_fg, text_fg, 12.5)).clicked() {
                    self.open_tbt_dialog();
                }
                if ui.button(icon_btn_text(icon::FLOPPY_DISK, "Save", icon_fg, text_fg, 12.5)).clicked() {
                    self.save_tbt(false);
                }
                ui.separator();
                if ui
                    .add_enabled(
                        !self.editor.undo_stack.is_empty(),
                        egui::Button::new(icon_btn_text(icon::ARROW_COUNTER_CLOCKWISE, "Undo", icon_fg, text_fg, 12.5)),
                    )
                    .clicked()
                {
                    self.editor.undo();
                }
                if ui
                    .add_enabled(
                        !self.editor.redo_stack.is_empty(),
                        egui::Button::new(icon_btn_text(icon::ARROW_CLOCKWISE, "Redo", icon_fg, text_fg, 12.5)),
                    )
                    .clicked()
                {
                    self.editor.redo();
                }
                if ui
                    .button(icon_btn_text(icon::SCISSORS, "Cut", icon_fg, text_fg, 12.5))
                    .on_hover_text("Cut (Ctrl+X)")
                    .clicked()
                {
                    self.editor.copy(true);
                }
                if ui
                    .button(icon_btn_text(icon::COPY, "Copy", icon_fg, text_fg, 12.5))
                    .on_hover_text("Copy (Ctrl+C)")
                    .clicked()
                {
                    self.editor.copy(false);
                }
                if ui
                    .button(icon_btn_text(icon::CLIPBOARD, "Paste", icon_fg, text_fg, 12.5))
                    .on_hover_text("Paste (Ctrl+V)")
                    .clicked()
                {
                    self.editor.paste();
                }
                if ui
                    .button(icon_btn_text(icon::PLUS, "Dup Bar", icon_fg, text_fg, 12.5))
                    .on_hover_text("Duplicate current bar (Ctrl+D)")
                    .clicked()
                {
                    self.editor.duplicate_current_bar();
                }
                if ui
                    .button(icon_btn_text(icon::MUSIC_NOTES, "Chord / Scale", icon_fg, text_fg, 12.5))
                    .clicked()
                {
                    self.dialog = ActiveDialog::ChordScaleHelper {
                        tab: HelperTab::Chord,
                        root_fret: 0,
                        chord_idx: 0,
                        scale_idx: 2,
                        start_visual_str: self.editor.cursor.visual_string.max(0) as usize,
                        step_spaces: 2,
                    };
                }
                ui.separator();

                // Transport
                let play_btn = egui::Button::new(icon_btn_text(
                    icon::PLAY,
                    "Track (F5)",
                    if playback.is_playing { accent_fg } else { icon_fg },
                    if playback.is_playing { accent_fg } else { text_fg },
                    12.5,
                ));
                let play_all_btn = egui::Button::new(icon_btn_text(
                    icon::PLAY,
                    "All (F6)",
                    if playback.is_playing { accent_fg } else { icon_fg },
                    if playback.is_playing { accent_fg } else { text_fg },
                    12.5,
                ));
                if ui
                    .add(if playback.is_playing { play_btn.fill(accent_c) } else { play_btn })
                    .clicked()
                {
                    self.start_play(true);
                }
                if ui
                    .add(if playback.is_playing { play_all_btn.fill(accent_c) } else { play_all_btn })
                    .clicked()
                {
                    self.start_play(false);
                }
                if ui
                    .add_enabled(
                        playback.is_playing,
                        egui::Button::new(icon_btn_text(icon::STOP, "Stop (F8)", icon_fg, text_fg, 12.5)),
                    )
                    .clicked()
                {
                    self.midi.stop();
                }
                ui.separator();

                if ui
                    .button(icon_btn_text(
                        icon::METRONOME,
                        &format!("{} BPM", self.editor.song.initial_tempo),
                        icon_fg,
                        text_fg,
                        12.5,
                    ))
                    .clicked()
                {
                    self.dialog = ActiveDialog::Tempo {
                        bpm: self.editor.song.initial_tempo.clamp(30, 500),
                        apply_initial: true,
                        last_tap: None,
                        tap_intervals: Vec::new(),
                    };
                }
                if ui
                    .button(icon_btn_text(icon::SLIDERS_HORIZONTAL, "Track Props", icon_fg, text_fg, 12.5))
                    .clicked()
                {
                    self.open_track_properties(self.editor.cursor.track_idx);
                }
                if ui
                    .button(icon_btn_text(icon::FADERS, "Track FX (F)", icon_fg, text_fg, 12.5))
                    .clicked()
                {
                    self.open_track_effects(false);
                }
                if ui
                    .button(icon_btn_text(icon::PALETTE, "Themes & Options", icon_fg, text_fg, 12.5))
                    .clicked()
                {
                    self.dialog = ActiveDialog::Options {
                        tab: OptionsTab::Colors,
                        draft: self.options.clone(),
                        new_theme_name: String::new(),
                    };
                }
                ui.separator();

                // Quick Play-While-Editing Mode
                egui::ComboBox::from_id_salt("pwe_combo")
                    .selected_text(match self.editor.play_while_editing {
                        PlayWhileEditingMode::Off => "Preview: Off",
                        PlayWhileEditingMode::CurrentTrack => "Preview: Track",
                        PlayWhileEditingMode::AllTracks => "Preview: All",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.editor.play_while_editing,
                            PlayWhileEditingMode::Off,
                            "Preview: Off",
                        );
                        ui.selectable_value(
                            &mut self.editor.play_while_editing,
                            PlayWhileEditingMode::CurrentTrack,
                            "Preview: Current Track",
                        );
                        ui.selectable_value(
                            &mut self.editor.play_while_editing,
                            PlayWhileEditingMode::AllTracks,
                            "Preview: All Tracks",
                        );
                    });

                // Zoom Controls
                if ui
                    .small_button(icon_btn_text(icon::MAGNIFYING_GLASS_MINUS, "", icon_fg, text_fg, 12.0))
                    .on_hover_text("Zoom Out (Ctrl+-)")
                    .clicked()
                {
                    self.adjust_zoom(self.options.zoom - 0.1);
                }
                ui.label(format!("{}%", (self.options.zoom * 100.0).round() as i32));
                if ui
                    .small_button(icon_btn_text(icon::MAGNIFYING_GLASS_PLUS, "", icon_fg, text_fg, 12.0))
                    .on_hover_text("Zoom In (Ctrl++)")
                    .clicked()
                {
                    self.adjust_zoom(self.options.zoom + 0.1);
                }
            });

            // Quick String Effect Ribbon
            ui.horizontal_wrapped(|ui| {
                ui.small("String Effects:");
                for eff in STRING_EFFECTS {
                    let active = self
                        .editor
                        .current_track()
                        .and_then(|tr| {
                            if self.editor.cursor.visual_string >= 0
                                && self.editor.cursor.visual_string < tr.string_count as isize
                            {
                                let ls = EditorState::visual_to_logical(tr, self.editor.cursor.visual_string);
                                Some(tr.spaces[self.editor.cursor.space_idx].effects[ls] == eff.code)
                            } else {
                                None
                            }
                        })
                        .unwrap_or(false);
                    if ui
                        .selectable_label(active, eff.symbol.to_string())
                        .on_hover_text(eff.label)
                        .clicked()
                    {
                        self.editor.toggle_string_effect(eff.code);
                    }
                }
                ui.separator();
                if ui.small_button("x Mute").clicked() {
                    self.editor.enter_muted_or_stopped(MUTED_STRING);
                }
                if ui.small_button("* Stop").clicked() {
                    self.editor.enter_muted_or_stopped(STOPPED_STRING);
                }
                if ui.small_button("| Bar").clicked() {
                    self.editor.toggle_barline_at_cursor();
                }
                if ui.small_button("|| Break").clicked() {
                    self.editor.toggle_staff_break();
                }
            });
        });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("rabit_status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let plain = self
                    .editor
                    .current_track()
                    .map_or(0, |t| t.track_space_to_plain(self.editor.cursor.space_idx));
                let bar = self.editor.song.bar_number_for_plain(plain);
                ui.label(format!(
                    "Track {}  |  Bar {}  |  Space {}  |  Zoom {}%",
                    self.editor.cursor.track_idx + 1,
                    bar,
                    self.editor.cursor.space_idx + 1,
                    (self.options.zoom * 100.0).round() as i32
                ));
                ui.separator();
                let midi_lbl = if self.midi.is_connected() {
                    format!("MIDI: {}", self.midi.connected_port_name())
                } else {
                    "MIDI: Disconnected".to_string()
                };
                ui.label(midi_lbl);
                if playback.is_playing {
                    ui.separator();
                    ui.colored_label(
                        egui::Color32::from_rgb(56, 217, 192),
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
                }
            });

        // Modals
        render_active_dialog(
            ctx,
            &mut self.dialog,
            &mut self.editor,
            &mut self.options,
            &mut self.midi,
            &mut self.scroll,
        );
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.midi.stop();
        self.options.save();
    }
}

fn icon_btn_text(
    glyph: &str,
    label: &str,
    icon_color: egui::Color32,
    text_color: egui::Color32,
    size: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        glyph,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(size + 1.0),
            color: icon_color,
            ..Default::default()
        },
    );
    if !label.is_empty() {
        job.append(
            &format!(" {label}"),
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(size),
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
