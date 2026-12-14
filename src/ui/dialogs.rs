use crate::editor::EditorState;
use crate::midi::{probe_rsynth_pipe, MidiEngine, RSYNTH_PIPE_PORT_NAME};
use crate::model::{
    gm_drum_kit_name, track_fx, tuning_presets_for, InstrumentKind, Metadata, Track,
    TrackEffectChange, CHORD_TEMPLATES, GM_DRUM_KEYS, GM_DRUM_KITS, GM_INSTRUMENTS,
    SCALE_TEMPLATES,
};
use crate::tbt::{export_ascii_text, export_midi_bytes};
use crate::theme::{builtin_themes, AppOptions, Theme, ThemeColors, UserTuningPreset};
use crate::ui::canvas::CanvasScrollState;
use egui::Context;
use egui_phosphor::regular as icon;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackPropTab {
    Main,
    Tuning,
    Playback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerChoice {
    PitchBend,
    Modulation,
    Pan,
    Reverb,
    Chorus,
}

impl ControllerChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::PitchBend => "Pitch Bend",
            Self::Modulation => "Modulation",
            Self::Pan => "Pan",
            Self::Reverb => "Reverb",
            Self::Chorus => "Chorus",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsTab {
    General,
    Colors,
    Play,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperTab {
    Chord,
    Scale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitDialogDecision {
    None,
    SaveAndExit,
    DiscardAndExit,
}

#[derive(Clone, Debug)]
pub enum ActiveDialog {
    None,
    TitleComments(Metadata),
    TrackProperties {
        track_idx: usize,
        is_new_track: bool,
        tab: TrackPropTab,
        draft: Track,
        selected_preset: String,
        selected_controller: ControllerChoice,
        save_as_open: bool,
        save_as_name: String,
    },
    TrackEffects {
        track_idx: usize,
        space_idx: usize,
        en_tempo: bool,
        tempo_val: u16,
        tap_open: bool,
        last_tap: Option<Instant>,
        tap_intervals: Vec<f64>,
        en_instr: bool,
        prog_val: u8,
        let_ring: bool,
        use_bank: bool,
        bank_val: u8,
        en_volume: bool,
        vol_val: u8,
        stroke_down: bool,
        stroke_up: bool,
        en_pitch_bend: bool,
        pb_val: i16,
        en_modulation: bool,
        mod_val: u8,
        en_pan: bool,
        pan_val: u8,
        en_reverb: bool,
        reverb_val: u8,
        en_chorus: bool,
        chorus_val: u8,
    },
    Tempo {
        bpm: u16,
        apply_initial: bool,
        last_tap: Option<Instant>,
        tap_intervals: Vec<f64>,
    },
    Options {
        tab: OptionsTab,
        draft: AppOptions,
        new_theme_name: String,
    },
    NewSong {
        spaces_per_bar: usize,
        num_bars: usize,
        tempo: u16,
    },
    MoveTracks,
    AddBars {
        num_bars: usize,
        spaces_per_bar: usize,
        at_end: bool,
    },
    RecreateBarLines {
        spaces_per_bar: usize,
    },
    GoToBar {
        bar: usize,
    },
    RepeatClose {
        count: u8,
    },
    Atr {
        den: u8,
        num: u8,
        fallback_plain_len: usize,
    },
    ChordScaleHelper {
        tab: HelperTab,
        root_fret: u8,
        chord_idx: usize,
        scale_idx: usize,
        start_visual_str: usize,
        step_spaces: usize,
    },
    ExportMidi {
        all_tracks: bool,
        include_muted: bool,
        include_bank_selects: bool,
    },
    ExportText {
        all_tracks: bool,
        line_width: usize,
        break_at_bar: bool,
        preview: String,
    },
    TimeAtCursor,
    HelpShortcuts,
    ConfirmExit {
        doc_name: String,
    },
}

impl Default for ActiveDialog {
    fn default() -> Self {
        Self::None
    }
}

pub fn render_active_dialog(
    ctx: &Context,
    dlg: &mut ActiveDialog,
    editor: &mut EditorState,
    options: &mut AppOptions,
    midi: &mut MidiEngine,
    scroll: &mut CanvasScrollState,
    logo_tex: Option<&egui::TextureHandle>,
) -> ExitDialogDecision {
    let mut close = false;
    let mut open_help_shortcuts = false;
    let mut exit_decision = ExitDialogDecision::None;

    match dlg {
        ActiveDialog::None => {}
        ActiveDialog::TitleComments(meta) => {
            egui::Window::new("Title & Song Information")
                .collapsible(false)
                .resizable(true)
                .default_width(440.0)
                .show(ctx, |ui| {
                    egui::Grid::new("meta_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        ui.label("Title:");
                        ui.text_edit_singleline(&mut meta.title);
                        ui.end_row();
                        ui.label("Artist:");
                        ui.text_edit_singleline(&mut meta.artist);
                        ui.end_row();
                        ui.label("Album:");
                        ui.text_edit_singleline(&mut meta.album);
                        ui.end_row();
                        ui.label("Transcribed By:");
                        ui.text_edit_singleline(&mut meta.transcribed_by);
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    ui.label("Comments:");
                    ui.add(egui::TextEdit::multiline(&mut meta.comment).desired_rows(4).desired_width(f32::INFINITY));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            editor.push_undo();
                            editor.song.metadata = meta.clone();
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::TrackProperties {
            track_idx,
            is_new_track,
            tab,
            draft,
            selected_preset,
            selected_controller,
            save_as_open,
            save_as_name,
        } => {
            let ti = *track_idx;
            let title = if *is_new_track {
                format!("Add Track {}", ti + 1)
            } else {
                format!("Track {} Properties", ti + 1)
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(true)
                .default_width(470.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(tab, TrackPropTab::Main, "Main");
                        ui.selectable_value(tab, TrackPropTab::Tuning, "Tuning");
                        ui.selectable_value(tab, TrackPropTab::Playback, "Playback");
                    });
                    ui.separator();

                    match tab {
                        TrackPropTab::Main => {
                            ui.add_space(4.0);
                            ui.strong("Instrument");
                            ui.separator();
                            ui.columns(2, |cols| {
                                let pairs = [
                                    [
                                        InstrumentKind::Bass4,
                                        InstrumentKind::Bass5,
                                        InstrumentKind::Banjo5,
                                    ],
                                    [
                                        InstrumentKind::Guitar6,
                                        InstrumentKind::Drums6,
                                        InstrumentKind::Guitar7,
                                    ],
                                ];
                                for (col_idx, group) in pairs.iter().enumerate() {
                                    for &k in group {
                                        if cols[col_idx]
                                            .radio_value(&mut draft.instrument_kind, k, k.label())
                                            .changed()
                                        {
                                            let was_drum = draft.is_drum;
                                            draft.string_count = k.string_count();
                                            draft.is_drum = k.is_drum();
                                            draft.tuning = options.default_tuning_for(k);
                                            *selected_preset = "(Standard)".to_string();
                                            if *is_new_track || was_drum != draft.is_drum {
                                                let def_prog = k.default_program();
                                                draft.clean_program = def_prog;
                                                draft.muted_program = def_prog;
                                                draft.midi_channel_cfg =
                                                    if draft.is_drum { 9 } else { -1 };
                                                draft.highest_note =
                                                    if draft.is_drum { 99 } else { 24 };
                                                draft.display_midi_notes = draft.is_drum;
                                            }
                                        }
                                    }
                                }
                            });

                            ui.add_space(8.0);
                            ui.strong("Text Lines");
                            ui.separator();
                            ui.checkbox(&mut draft.show_top_line_text, "Text Line on Top");
                            ui.checkbox(&mut draft.show_bottom_line_text, "Text Line on Bottom");

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label("Highest number that may be entered:");
                                ui.add(egui::DragValue::new(&mut draft.highest_note).range(1..=99));
                            });
                            ui.add_space(4.0);
                        }
                        TrackPropTab::Tuning => {
                            let builtin_presets = tuning_presets_for(draft.instrument_kind);
                            let matching_user: Vec<UserTuningPreset> = options
                                .user_tunings
                                .iter()
                                .filter(|u| u.instrument_kind == draft.instrument_kind)
                                .cloned()
                                .collect();

                            ui.columns(2, |cols| {
                                // Left column: Tuning steppers (TabIt style)
                                cols[0].strong("Tuning");
                                cols[0].separator();
                                cols[0].add_space(4.0);
                                for vs in 0..(draft.string_count as usize) {
                                    let ls = EditorState::visual_to_logical(draft, vs as isize);
                                    let (base_lbl, rel) = draft.tuning_display_pair(ls);
                                    let disp = if rel == 0 {
                                        format!("{base_lbl:<3}")
                                    } else if rel > 0 {
                                        format!("{base_lbl:<2} +{rel}")
                                    } else {
                                        format!("{base_lbl:<2} {rel}")
                                    };
                                    cols[0].horizontal(|ui| {
                                        if ui.button(icon::CARET_LEFT).on_hover_text("Tune down 1 semitone").clicked() {
                                            draft.tuning[ls] = (draft.tuning[ls] - 1).clamp(-64, 64);
                                        }
                                        ui.add_sized(
                                            [74.0, 22.0],
                                            egui::Button::new(egui::RichText::new(disp).monospace().strong())
                                                .frame(true),
                                        );
                                        if ui.button(icon::CARET_RIGHT).on_hover_text("Tune up 1 semitone").clicked() {
                                            draft.tuning[ls] = (draft.tuning[ls] + 1).clamp(-64, 64);
                                        }
                                    });
                                }

                                // Right column: Presets list & management
                                cols[1].strong("Presets");
                                cols[1].separator();
                                egui::Frame::group(cols[1].style()).show(&mut cols[1], |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("tuning_presets_scroll")
                                        .max_height(148.0)
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            for p in builtin_presets {
                                                let sel = *selected_preset == p.name;
                                                if ui.selectable_label(sel, p.name).clicked() {
                                                    *selected_preset = p.name.to_string();
                                                    draft.tuning = p.offsets;
                                                }
                                            }
                                            for up in &matching_user {
                                                let sel = *selected_preset == up.name;
                                                let lbl = if up.is_default {
                                                    format!("{} [Default]", up.name)
                                                } else {
                                                    up.name.clone()
                                                };
                                                if ui.selectable_label(sel, lbl).clicked() {
                                                    *selected_preset = up.name.clone();
                                                    draft.tuning = up.offsets;
                                                }
                                            }
                                        });
                                });

                                cols[1].add_space(4.0);
                                let is_user_selected = matching_user.iter().any(|u| u.name == *selected_preset);
                                cols[1].horizontal_wrapped(|ui| {
                                    if ui.button("Save As...").clicked() {
                                        *save_as_open = !*save_as_open;
                                        if save_as_name.is_empty() {
                                            *save_as_name = if is_user_selected {
                                                selected_preset.clone()
                                            } else {
                                                "Custom Tuning".to_string()
                                            };
                                        }
                                    }
                                    if ui.add_enabled(is_user_selected, egui::Button::new("Delete")).clicked() {
                                        options.delete_user_tuning(draft.instrument_kind, selected_preset);
                                        *selected_preset = "(Standard)".to_string();
                                    }
                                    if ui.button("Set Default").clicked() {
                                        let target_name = if selected_preset.trim().is_empty() {
                                            "(Custom Default)".to_string()
                                        } else {
                                            selected_preset.clone()
                                        };
                                        options.save_user_tuning(UserTuningPreset {
                                            name: target_name.clone(),
                                            instrument_kind: draft.instrument_kind,
                                            offsets: draft.tuning,
                                            is_default: true,
                                        });
                                        *selected_preset = target_name;
                                        editor.status_notice = Some(format!(
                                            "Saved default {} tuning preset to tuning folder.",
                                            draft.instrument_kind.label()
                                        ));
                                    }
                                    if ui.button("Reset...").clicked() {
                                        draft.tuning = draft.instrument_kind.default_tuning();
                                        *selected_preset = "(Standard)".to_string();
                                    }
                                });

                                if *save_as_open {
                                    cols[1].add_space(4.0);
                                    cols[1].horizontal(|ui| {
                                        ui.label("Name:");
                                        ui.text_edit_singleline(save_as_name);
                                        if ui.button("Save").clicked() {
                                            let trimmed = save_as_name.trim();
                                            let name = if trimmed.is_empty() {
                                                format!("Custom {}", matching_user.len() + 1)
                                            } else {
                                                trimmed.to_string()
                                            };
                                            options.save_user_tuning(UserTuningPreset {
                                                name: name.clone(),
                                                instrument_kind: draft.instrument_kind,
                                                offsets: draft.tuning,
                                                is_default: false,
                                            });
                                            *selected_preset = name;
                                            *save_as_open = false;
                                        }
                                    });
                                }
                            });

                            ui.add_space(6.0);
                            ui.strong("Options");
                            ui.separator();
                            ui.checkbox(
                                &mut draft.display_midi_notes,
                                "Display MIDI key numbers instead of note names",
                            );
                            ui.horizontal(|ui| {
                                ui.label("When playing, transpose");
                                let mut abs_val = draft.transpose_half_steps.unsigned_abs().min(24);
                                let mut up = draft.transpose_half_steps > 0;
                                let changed_val = ui
                                    .add(egui::DragValue::new(&mut abs_val).range(0..=24))
                                    .changed();
                                ui.label("half-steps");
                                let dir_lbl = if up { "up" } else { "down" };
                                let mut changed_dir = false;
                                egui::ComboBox::from_id_salt("tp_transpose_dir")
                                    .selected_text(dir_lbl)
                                    .width(68.0)
                                    .show_ui(ui, |ui| {
                                        changed_dir |= ui.selectable_value(&mut up, false, "down").changed();
                                        changed_dir |= ui.selectable_value(&mut up, true, "up").changed();
                                    });
                                if changed_val || changed_dir {
                                    let s = abs_val as i8;
                                    draft.transpose_half_steps = if up { s } else { -s };
                                }
                            });
                        }
                        TrackPropTab::Playback => {
                            let auto_ch = {
                                let mut temp_song = editor.song.clone();
                                let mut temp_tr = draft.clone();
                                temp_tr.midi_channel_cfg = -1;
                                if *is_new_track {
                                    temp_song.tracks.push(temp_tr);
                                    let map = temp_song.compute_midi_channel_map();
                                    map.last().copied().unwrap_or(0) + 1
                                } else if ti < temp_song.tracks.len() {
                                    temp_song.tracks[ti] = temp_tr;
                                    let map = temp_song.compute_midi_channel_map();
                                    map.get(ti).copied().unwrap_or(0) + 1
                                } else {
                                    1
                                }
                            };
                            let auto_label = format!("Automatically assign - {auto_ch}");

                            let effective_ch = if draft.midi_channel_cfg >= 0 {
                                draft.midi_channel_cfg as u8
                            } else {
                                auto_ch.saturating_sub(1)
                            };
                            let is_ch10 = effective_ch == 9;

                            egui::Grid::new("tp_pb")
                                .num_columns(2)
                                .spacing([14.0, 8.0])
                                .show(ui, |ui| {
                                    ui.label("Instrument");
                                    let clean_name = if is_ch10 {
                                        gm_drum_kit_name(draft.clean_program)
                                            .unwrap_or("Custom Drum Kit")
                                    } else {
                                        GM_INSTRUMENTS
                                            .get(draft.clean_program as usize)
                                            .copied()
                                            .unwrap_or("Program")
                                    };
                                    egui::ComboBox::from_id_salt("tp_clean_prog")
                                        .width(280.0)
                                        .selected_text(format!(
                                            "{}: {}",
                                            draft.clean_program, clean_name
                                        ))
                                        .show_ui(ui, |ui| {
                                            if is_ch10 {
                                                for &(idx, name) in GM_DRUM_KITS {
                                                    if ui
                                                        .selectable_value(
                                                            &mut draft.clean_program,
                                                            idx,
                                                            format!("{idx}: {name}"),
                                                        )
                                                        .changed()
                                                    {
                                                        draft.muted_program = draft.clean_program;
                                                    }
                                                }
                                            } else {
                                                for (idx, name) in GM_INSTRUMENTS.iter().enumerate() {
                                                    if ui
                                                        .selectable_value(
                                                            &mut draft.clean_program,
                                                            idx as u8,
                                                            format!("{idx}: {name}"),
                                                        )
                                                        .changed()
                                                    {
                                                        draft.muted_program = draft.clean_program;
                                                    }
                                                }
                                            }
                                        });
                                    ui.end_row();

                                    ui.label("Bank");
                                    ui.horizontal(|ui| {
                                        ui.add(egui::DragValue::new(&mut draft.midi_bank).range(0..=127));
                                        if draft.midi_bank == 0 {
                                            ui.weak("(Default)");
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("");
                                    let mut let_notes_ring = !draft.dont_let_ring;
                                    if ui.checkbox(&mut let_notes_ring, "Let Notes Ring").changed() {
                                        draft.dont_let_ring = !let_notes_ring;
                                    }
                                    ui.end_row();

                                    ui.label("Volume");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::Slider::new(&mut draft.volume, 0..=127)
                                                .show_value(false),
                                        );
                                        ui.add(egui::DragValue::new(&mut draft.volume).range(0..=127));
                                    });
                                    ui.end_row();

                                    ui.label("Controllers");
                                    ui.vertical(|ui| {
                                        egui::ComboBox::from_id_salt("tp_ctrl_sel")
                                            .width(180.0)
                                            .selected_text(selected_controller.label())
                                            .show_ui(ui, |ui| {
                                                for c in [
                                                    ControllerChoice::PitchBend,
                                                    ControllerChoice::Modulation,
                                                    ControllerChoice::Pan,
                                                    ControllerChoice::Reverb,
                                                    ControllerChoice::Chorus,
                                                ] {
                                                    ui.selectable_value(
                                                        selected_controller,
                                                        c,
                                                        c.label(),
                                                    );
                                                }
                                            });
                                        ui.horizontal(|ui| match selected_controller {
                                            ControllerChoice::PitchBend => {
                                                ui.add(
                                                    egui::Slider::new(
                                                        &mut draft.pitch_bend,
                                                        -2400..=2400,
                                                    )
                                                    .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.pitch_bend)
                                                        .range(-2400..=2400),
                                                );
                                                ui.weak("cents");
                                            }
                                            ControllerChoice::Modulation => {
                                                ui.add(
                                                    egui::Slider::new(
                                                        &mut draft.modulation,
                                                        0..=127,
                                                    )
                                                    .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.modulation)
                                                        .range(0..=127),
                                                );
                                            }
                                            ControllerChoice::Pan => {
                                                ui.add(
                                                    egui::Slider::new(&mut draft.pan, 0..=127)
                                                        .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.pan)
                                                        .range(0..=127),
                                                );
                                                ui.weak("(64 C)");
                                            }
                                            ControllerChoice::Reverb => {
                                                ui.add(
                                                    egui::Slider::new(&mut draft.reverb, 0..=127)
                                                        .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.reverb)
                                                        .range(0..=127),
                                                );
                                            }
                                            ControllerChoice::Chorus => {
                                                ui.add(
                                                    egui::Slider::new(&mut draft.chorus, 0..=127)
                                                        .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.chorus)
                                                        .range(0..=127),
                                                );
                                            }
                                        });
                                    });
                                    ui.end_row();

                                    ui.label("Channel");
                                    let ch_lbl = if draft.midi_channel_cfg < 0 {
                                        auto_label.clone()
                                    } else {
                                        format!("Channel {}", draft.midi_channel_cfg + 1)
                                    };
                                    egui::ComboBox::from_id_salt("tp_midi_ch")
                                        .width(210.0)
                                        .selected_text(ch_lbl)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut draft.midi_channel_cfg,
                                                -1,
                                                &auto_label,
                                            );
                                            for ch in 0..16i8 {
                                                ui.selectable_value(
                                                    &mut draft.midi_channel_cfg,
                                                    ch,
                                                    format!("Channel {}", ch + 1),
                                                );
                                            }
                                        });
                                    ui.end_row();
                                });
                        }
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            if *is_new_track {
                                editor.insert_configured_track(draft.clone());
                                scroll.scroll_to_cursor = true;
                            } else if ti < editor.song.tracks.len() {
                                editor.push_undo();
                                editor.song.tracks[ti] = draft.clone();
                                editor.clamp_cursor();
                            }
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::TrackEffects {
            track_idx,
            space_idx,
            en_tempo,
            tempo_val,
            tap_open,
            last_tap,
            tap_intervals,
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
        } => {
            let ti = *track_idx;
            let sp = *space_idx;
            let is_ch10 = editor.song.compute_midi_channel_map().get(ti).copied() == Some(9);

            egui::Window::new(format!("Create Track Effects — Track {} Space {}", ti + 1, sp + 1))
                .collapsible(false)
                .resizable(true)
                .default_width(690.0)
                .show(ctx, |ui| {
                    ui.columns(2, |cols| {
                        // Left column: General
                        cols[0].strong("General");
                        cols[0].separator();
                        cols[0].add_space(4.0);

                        cols[0].horizontal(|ui| {
                            ui.checkbox(en_tempo, "Tempo:");
                            ui.add_enabled(*en_tempo, egui::DragValue::new(tempo_val).range(30..=500));
                            if ui.add_enabled(*en_tempo, egui::Button::new("Tap...")).clicked() {
                                *tap_open = !*tap_open;
                            }
                        });
                        if *en_tempo && *tap_open {
                            cols[0].horizontal(|ui| {
                                ui.add_space(22.0);
                                if ui.button("Tap Tempo").clicked() {
                                    let now = Instant::now();
                                    if let Some(prev) = *last_tap {
                                        let dt = now.duration_since(prev).as_secs_f64();
                                        if dt > 2.0 {
                                            tap_intervals.clear();
                                        } else if dt > 0.12 {
                                            tap_intervals.push(dt);
                                            if tap_intervals.len() > 8 {
                                                tap_intervals.remove(0);
                                            }
                                            let avg = tap_intervals.iter().sum::<f64>()
                                                / tap_intervals.len() as f64;
                                            *tempo_val = (60.0 / avg).round().clamp(30.0, 500.0) as u16;
                                        }
                                    }
                                    *last_tap = Some(now);
                                }
                                if ui.small_button("Reset").clicked() {
                                    *last_tap = None;
                                    tap_intervals.clear();
                                }
                            });
                        }

                        cols[0].add_space(4.0);
                        cols[0].horizontal(|ui| {
                            ui.checkbox(en_instr, "Instrument:");
                            let cur_n = if is_ch10 {
                                gm_drum_kit_name(*prog_val).unwrap_or("Custom Drum Kit")
                            } else {
                                GM_INSTRUMENTS
                                    .get(*prog_val as usize)
                                    .copied()
                                    .unwrap_or("Instrument")
                            };
                            ui.add_enabled_ui(*en_instr, |ui| {
                                egui::ComboBox::from_id_salt("fx_prog_combo")
                                    .width(195.0)
                                    .selected_text(format!("{}: {}", *prog_val, cur_n))
                                    .show_ui(ui, |ui| {
                                        if is_ch10 {
                                            for &(i, n) in GM_DRUM_KITS {
                                                ui.selectable_value(prog_val, i, format!("{i}: {n}"));
                                            }
                                        } else {
                                            for (i, n) in GM_INSTRUMENTS.iter().enumerate() {
                                                ui.selectable_value(prog_val, i as u8, format!("{i}: {n}"));
                                            }
                                        }
                                    });
                            });
                        });
                        cols[0].horizontal(|ui| {
                            ui.add_space(22.0);
                            ui.add_enabled(*en_instr, egui::Checkbox::new(let_ring, "Let Notes Ring"));
                        });
                        cols[0].horizontal(|ui| {
                            ui.add_space(22.0);
                            ui.add_enabled(*en_instr, egui::Checkbox::new(use_bank, "Select Bank:"));
                            ui.add_enabled(
                                *en_instr && *use_bank,
                                egui::DragValue::new(bank_val).range(0..=127),
                            );
                        });

                        cols[0].add_space(6.0);
                        cols[0].horizontal(|ui| {
                            ui.checkbox(en_volume, "Volume:");
                            ui.add_enabled(
                                *en_volume,
                                egui::Slider::new(vol_val, 0..=127).show_value(false),
                            );
                            ui.add_enabled(*en_volume, egui::DragValue::new(vol_val).range(0..=127));
                        });

                        cols[0].add_space(6.0);
                        if cols[0].checkbox(stroke_down, "Stroke Down").changed() && *stroke_down {
                            *stroke_up = false;
                        }
                        if cols[0].checkbox(stroke_up, "Stroke Up").changed() && *stroke_up {
                            *stroke_down = false;
                        }

                        // Right column: MIDI Controllers
                        cols[1].strong("MIDI Controllers");
                        cols[1].separator();
                        cols[1].add_space(4.0);

                        egui::Grid::new("fx_ctrl_grid")
                            .num_columns(3)
                            .spacing([8.0, 10.0])
                            .show(&mut cols[1], |ui| {
                                ui.checkbox(en_pitch_bend, "Pitch Bend:");
                                ui.add_enabled(
                                    *en_pitch_bend,
                                    egui::Slider::new(pb_val, -2400..=2400).show_value(false),
                                );
                                ui.add_enabled(
                                    *en_pitch_bend,
                                    egui::DragValue::new(pb_val).range(-2400..=2400),
                                );
                                ui.end_row();

                                ui.checkbox(en_modulation, "Modulation:");
                                ui.add_enabled(
                                    *en_modulation,
                                    egui::Slider::new(mod_val, 0..=127).show_value(false),
                                );
                                ui.add_enabled(
                                    *en_modulation,
                                    egui::DragValue::new(mod_val).range(0..=127),
                                );
                                ui.end_row();

                                ui.checkbox(en_pan, "Pan:");
                                ui.add_enabled(
                                    *en_pan,
                                    egui::Slider::new(pan_val, 0..=127).show_value(false),
                                );
                                ui.add_enabled(
                                    *en_pan,
                                    egui::DragValue::new(pan_val).range(0..=127),
                                );
                                ui.end_row();

                                ui.checkbox(en_reverb, "Reverb:");
                                ui.add_enabled(
                                    *en_reverb,
                                    egui::Slider::new(reverb_val, 0..=127).show_value(false),
                                );
                                ui.add_enabled(
                                    *en_reverb,
                                    egui::DragValue::new(reverb_val).range(0..=127),
                                );
                                ui.end_row();

                                ui.checkbox(en_chorus, "Chorus:");
                                ui.add_enabled(
                                    *en_chorus,
                                    egui::Slider::new(chorus_val, 0..=127).show_value(false),
                                );
                                ui.add_enabled(
                                    *en_chorus,
                                    egui::DragValue::new(chorus_val).range(0..=127),
                                );
                                ui.end_row();
                            });
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            let mut list = Vec::new();
                            if *en_tempo {
                                list.push(TrackEffectChange {
                                    id: track_fx::TEMPO,
                                    value: (*tempo_val).clamp(30, 500),
                                });
                            }
                            if *en_instr {
                                let dont_ring = !*let_ring;
                                let value = (if *use_bank { 0x8000 } else { 0 })
                                    | (((*bank_val & 0x7F) as u16) << 8)
                                    | (if dont_ring { 0x80 } else { 0 })
                                    | ((*prog_val & 0x7F) as u16);
                                list.push(TrackEffectChange {
                                    id: track_fx::INSTRUMENT,
                                    value,
                                });
                            }
                            if *en_volume {
                                list.push(TrackEffectChange {
                                    id: track_fx::VOLUME,
                                    value: *vol_val as u16,
                                });
                            }
                            if *stroke_down {
                                list.push(TrackEffectChange {
                                    id: track_fx::STROKE_DOWN,
                                    value: 0,
                                });
                            } else if *stroke_up {
                                list.push(TrackEffectChange {
                                    id: track_fx::STROKE_UP,
                                    value: 0,
                                });
                            }
                            if *en_pitch_bend {
                                list.push(TrackEffectChange {
                                    id: track_fx::PITCH_BEND,
                                    value: *pb_val as u16,
                                });
                            }
                            if *en_modulation {
                                list.push(TrackEffectChange {
                                    id: track_fx::MODULATION,
                                    value: *mod_val as u16,
                                });
                            }
                            if *en_pan {
                                list.push(TrackEffectChange {
                                    id: track_fx::PAN,
                                    value: *pan_val as u16,
                                });
                            }
                            if *en_reverb {
                                list.push(TrackEffectChange {
                                    id: track_fx::REVERB,
                                    value: *reverb_val as u16,
                                });
                            }
                            if *en_chorus {
                                list.push(TrackEffectChange {
                                    id: track_fx::CHORUS,
                                    value: *chorus_val as u16,
                                });
                            }
                            editor.set_track_effects_at(ti, sp, list);
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::Tempo {
            bpm,
            apply_initial,
            last_tap,
            tap_intervals,
        } => {
            egui::Window::new("Tempo & Tap Tempo")
                .collapsible(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Tempo (BPM):");
                        ui.add(egui::DragValue::new(bpm).range(30..=500));
                    });
                    ui.add(egui::Slider::new(bpm, 30..=300));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Tap Tempo (Click Repeatedly)").clicked() {
                            let now = Instant::now();
                            if let Some(prev) = *last_tap {
                                let dt = now.duration_since(prev).as_secs_f64();
                                if dt > 2.0 {
                                    tap_intervals.clear();
                                } else if dt > 0.12 {
                                    tap_intervals.push(dt);
                                    if tap_intervals.len() > 8 {
                                        tap_intervals.remove(0);
                                    }
                                    let avg = tap_intervals.iter().sum::<f64>() / tap_intervals.len() as f64;
                                    *bpm = (60.0 / avg).round().clamp(30.0, 500.0) as u16;
                                }
                            }
                            *last_tap = Some(now);
                        }
                        if ui.small_button("Reset Taps").clicked() {
                            *last_tap = None;
                            tap_intervals.clear();
                        }
                    });
                    ui.add_space(6.0);
                    ui.radio_value(apply_initial, true, "Update Song Initial Tempo");
                    ui.radio_value(apply_initial, false, "Insert Tempo Effect at Cursor");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Apply").clicked() {
                            if *apply_initial {
                                editor.push_undo();
                                editor.song.initial_tempo = (*bpm).clamp(30, 500);
                            } else {
                                editor.add_or_update_track_effect(TrackEffectChange {
                                    id: track_fx::TEMPO,
                                    value: (*bpm).clamp(30, 500),
                                });
                            }
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::Options {
            tab,
            draft,
            new_theme_name,
        } => {
            egui::Window::new("Rabit Options & About")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal_top(|ui| {
                        // Left Pane: Settings Tabs
                        let left_resp = ui.vertical(|ui| {
                            ui.set_width(515.0);
                            ui.horizontal(|ui| {
                                ui.selectable_value(tab, OptionsTab::General, "General");
                                ui.selectable_value(tab, OptionsTab::Colors, "Colors & Themes");
                                ui.selectable_value(tab, OptionsTab::Play, "Playback");
                            });
                            ui.separator();

                            match tab {
                                OptionsTab::General => {
                                    ui.checkbox(&mut draft.scroll_bar_at_a_time, "Scroll a bar at a time");
                                    ui.checkbox(
                                        &mut draft.mouse_wheel_vertical,
                                        "Mouse wheel scrolls vertically instead of horizontally",
                                    );
                                    ui.checkbox(
                                        &mut draft.draw_numbers_transparently,
                                        "Draw fret numbers transparently over staff lines",
                                    );
                                    ui.checkbox(
                                        &mut draft.always_keep_tuning_visible,
                                        "Always keep tuning gutter visible",
                                    );
                                    ui.checkbox(
                                        &mut draft.hide_cursor_while_playing,
                                        "Hide editing cursor during playback",
                                    );
                                    ui.checkbox(
                                        &mut draft.highlight_notes_during_playback,
                                        "Highlight played notes during playback",
                                    );
                                    ui.checkbox(
                                        &mut draft.display_moving_bar_during_playback,
                                        "Display moving playhead bar during playback",
                                    );
                                    ui.checkbox(
                                        &mut draft.rewind_on_stop,
                                        "Rewind cursor when stopping playback",
                                    );
                                    ui.separator();
                                    ui.checkbox(
                                        &mut draft.debug,
                                        "Debug mode: dump .tbt binary diagnostics to debug/ on Open & Save",
                                    );
                                    ui.add_space(6.0);
                                    if ui
                                        .button(format!(
                                            "{}  Keyboard Shortcuts & Effects Guide...",
                                            icon::QUESTION
                                        ))
                                        .clicked()
                                    {
                                        open_help_shortcuts = true;
                                    }
                                }
                                OptionsTab::Colors => {
                                    ui.horizontal(|ui| {
                                        ui.label("Theme:");
                                        egui::ComboBox::from_id_salt("opt_theme_sel")
                                            .selected_text(&draft.active_theme_name)
                                            .show_ui(ui, |ui| {
                                                for t in &draft.themes {
                                                    ui.selectable_value(
                                                        &mut draft.active_theme_name,
                                                        t.name.clone(),
                                                        &t.name,
                                                    );
                                                }
                                            });
                                        let is_builtin = draft
                                            .themes
                                            .iter()
                                            .find(|t| t.name == draft.active_theme_name)
                                            .is_none_or(|t| t.built_in);
                                        if is_builtin {
                                            if ui.small_button("Reset Built-in").clicked() {
                                                if let Some(factory) = builtin_themes()
                                                    .into_iter()
                                                    .find(|bt| bt.name == draft.active_theme_name)
                                                {
                                                    if let Some(cur) = draft
                                                        .themes
                                                        .iter_mut()
                                                        .find(|t| t.name == draft.active_theme_name)
                                                    {
                                                        *cur = factory;
                                                    }
                                                }
                                            }
                                        } else if ui.small_button("Delete Theme").clicked() {
                                            let del = draft.active_theme_name.clone();
                                            draft.themes.retain(|t| t.name != del);
                                            draft.active_theme_name = "rSynth Dark".to_string();
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.text_edit_singleline(new_theme_name);
                                        if ui.button("Create Custom Copy").clicked() {
                                            let name = if new_theme_name.trim().is_empty() {
                                                format!("Custom {}", draft.themes.len() + 1)
                                            } else {
                                                new_theme_name.trim().to_string()
                                            };
                                            let base = draft
                                                .active_theme()
                                                .cloned()
                                                .unwrap_or_else(|| builtin_themes().remove(0));
                                            if let Some(existing) =
                                                draft.themes.iter_mut().find(|t| t.name == name)
                                            {
                                                existing.colors = base.colors;
                                                existing.font_normal_size = base.font_normal_size;
                                                existing.font_small_size = base.font_small_size;
                                                existing.horizontal_padding = base.horizontal_padding;
                                                existing.built_in = false;
                                            } else {
                                                draft.themes.push(Theme {
                                                    name: name.clone(),
                                                    built_in: false,
                                                    colors: base.colors,
                                                    font_normal_size: base.font_normal_size,
                                                    font_small_size: base.font_small_size,
                                                    horizontal_padding: base.horizontal_padding,
                                                });
                                            }
                                            draft.active_theme_name = name;
                                            new_theme_name.clear();
                                        }
                                    });

                                    ui.weak("Themes (colors, fonts, padding) save individually to %APPDATA%\\rabit\\themes\\.");
                                    ui.separator();

                                    if let Some(active) = draft
                                        .themes
                                        .iter_mut()
                                        .find(|t| t.name == draft.active_theme_name)
                                    {
                                        ui.horizontal_top(|ui| {
                                            // Color Swatches
                                            let colors_resp = ui.vertical(|ui| {
                                                ui.set_width(248.0);
                                                let c = &mut active.colors;
                                                egui::Grid::new("color_pickers")
                                                    .num_columns(2)
                                                    .spacing([10.0, 5.0])
                                                    .show(ui, |ui| {
                                                        color_row(ui, "Canvas Background", &mut c.background);
                                                        ui.end_row();
                                                        color_row(ui, "String Lines", &mut c.lines);
                                                        ui.end_row();
                                                        color_row(ui, "Bar Lines", &mut c.bar_lines);
                                                        ui.end_row();
                                                        color_row(ui, "Tuning Text", &mut c.tuning_text);
                                                        ui.end_row();
                                                        color_row(ui, "Fret Numbers", &mut c.numbers);
                                                        ui.end_row();
                                                        color_row(ui, "String Effects / (Soft)", &mut c.effects);
                                                        ui.end_row();
                                                        color_row(ui, "Track Effects", &mut c.track_effects);
                                                        ui.end_row();
                                                        color_row(ui, "Blank Line Text", &mut c.blank_line_text);
                                                        ui.end_row();
                                                        color_row(ui, "Playback Highlight", &mut c.note_highlight);
                                                        ui.end_row();
                                                        color_row(ui, "Accent / Selection", &mut c.accent);
                                                        ui.end_row();
                                                        color_row(ui, "Chrome Background", &mut c.chrome_bg);
                                                        ui.end_row();
                                                        color_row(ui, "Chrome Surface", &mut c.chrome_surface);
                                                        ui.end_row();
                                                        color_row(ui, "Chrome Border", &mut c.chrome_border);
                                                        ui.end_row();
                                                        color_row(ui, "Chrome Text", &mut c.chrome_text);
                                                        ui.end_row();
                                                    });
                                            }).response;

                                            ui.add_space(12.0);

                                            // Fonts & Horizontal Spacing saved inside this Theme
                                            let fonts_resp = ui.vertical(|ui| {
                                                ui.set_width(232.0);
                                                ui.strong("Fonts & Spacing");
                                                ui.add_space(4.0);
                                                ui.label("Normal Tab Font Size:");
                                                ui.add(
                                                    egui::Slider::new(&mut active.font_normal_size, 9.0..=20.0)
                                                        .step_by(0.5)
                                                        .suffix(" px"),
                                                );
                                                ui.add_space(4.0);
                                                ui.label("Small / Ruler / Effect Font:");
                                                ui.add(
                                                    egui::Slider::new(&mut active.font_small_size, 8.0..=16.0)
                                                        .step_by(0.5)
                                                        .suffix(" px"),
                                                );
                                                ui.add_space(4.0);
                                                ui.label("Horizontal Padding:");
                                                ui.add(
                                                    egui::Slider::new(&mut active.horizontal_padding, 0.0..=20.0)
                                                        .step_by(0.5)
                                                        .suffix(" px"),
                                                );
                                                ui.add_space(8.0);
                                                if ui.small_button("Reset Fonts & Padding").clicked() {
                                                    active.font_normal_size = 13.0;
                                                    active.font_small_size = 10.5;
                                                    active.horizontal_padding = 4.5;
                                                }
                                            }).response;

                                            let inner_div_x = (colors_resp.rect.right() + fonts_resp.rect.left()) * 0.5;
                                            let c_top = colors_resp.rect.top().min(fonts_resp.rect.top());
                                            let c_bot = colors_resp.rect.bottom().max(fonts_resp.rect.bottom());
                                            let sep_stroke = ui.visuals().widgets.noninteractive.bg_stroke;
                                            ui.painter().vline(
                                                inner_div_x,
                                                c_top..=c_bot,
                                                egui::Stroke::new(sep_stroke.width.max(1.0_f32), sep_stroke.color),
                                            );
                                        });
                                    }
                                }
                                OptionsTab::Play => {
                                    let ports = MidiEngine::list_outputs();
                                    let direct_link_live = probe_rsynth_pipe();

                                    ui.strong("MIDI");
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        ui.label("MIDI Output Device:");
                                        let sel_lbl = if draft.preferred_midi_port.is_empty() {
                                            "(Auto — Default Windows Synth)".to_string()
                                        } else {
                                            draft.preferred_midi_port.clone()
                                        };
                                        egui::ComboBox::from_id_salt("opt_midi_port")
                                            .width(210.0)
                                            .selected_text(sel_lbl)
                                            .show_ui(ui, |ui| {
                                                ui.selectable_value(
                                                    &mut draft.preferred_midi_port,
                                                    String::new(),
                                                    "(Auto — Default Windows Synth)",
                                                );
                                                for p in &ports {
                                                    ui.selectable_value(
                                                        &mut draft.preferred_midi_port,
                                                        p.name.clone(),
                                                        &p.name,
                                                    );
                                                }
                                            });
                                        if direct_link_live {
                                            ui.colored_label(
                                                egui::Color32::from_rgb(56, 217, 192),
                                                format!("{} rSynth detected", icon::CHECK_CIRCLE),
                                            );
                                        }
                                    });
                                    ui.checkbox(&mut draft.enable_bank_selection, "Enable bank selection");
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Connect / Test").clicked() {
                                            match midi.open_port(&draft.preferred_midi_port) {
                                                Ok(name) => {
                                                    editor.status_notice =
                                                        Some(format!("Connected MIDI: {name}"))
                                                }
                                                Err(e) => editor.status_notice = Some(e),
                                            }
                                        }
                                        if ui.small_button("Refresh Devices").clicked() {
                                            editor.status_notice = Some(if probe_rsynth_pipe() {
                                                "Detected rSynth (Direct Link) pipe.".to_string()
                                            } else {
                                                "Refreshed MIDI output devices.".to_string()
                                            });
                                        }
                                    });
                                    if !direct_link_live && draft.preferred_midi_port == RSYNTH_PIPE_PORT_NAME {
                                        ui.colored_label(
                                            egui::Color32::from_rgb(245, 158, 11),
                                            "rSynth (Direct Link) selected — launch rSynth to connect.",
                                        );
                                    }

                                    ui.add_space(10.0);
                                    ui.strong("Metronome");
                                    ui.separator();
                                    egui::Grid::new("opt_metro_grid")
                                        .num_columns(2)
                                        .spacing([14.0, 8.0])
                                        .show(ui, |ui| {
                                            ui.label("Metronome Volume:");
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::Slider::new(&mut draft.metronome_volume, 0..=127)
                                                        .show_value(false),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut draft.metronome_volume)
                                                        .range(0..=127),
                                                );
                                            });
                                            ui.end_row();

                                            ui.label("");
                                            ui.checkbox(
                                                &mut draft.accent_first_beat,
                                                "Accent first beat of bar",
                                            );
                                            ui.end_row();

                                            ui.label("Metronome Drum:");
                                            let drum_lbl = GM_DRUM_KEYS
                                                .iter()
                                                .find(|&&(k, _)| k == draft.metronome_drum)
                                                .map_or_else(
                                                    || format!("{} - Drum", draft.metronome_drum),
                                                    |&(k, n)| format!("{k} - {n}"),
                                                );
                                            egui::ComboBox::from_id_salt("opt_metro_drum")
                                                .width(210.0)
                                                .selected_text(drum_lbl)
                                                .show_ui(ui, |ui| {
                                                    for &(k, name) in GM_DRUM_KEYS {
                                                        ui.selectable_value(
                                                            &mut draft.metronome_drum,
                                                            k,
                                                            format!("{k} - {name}"),
                                                        );
                                                    }
                                                });
                                            ui.end_row();
                                        });
                                }
                            }
                        }).response;

                        ui.add_space(12.0);

                        // Right Pane: About Rabit
                        let right_resp = ui.vertical_centered(|ui| {
                            ui.set_width(250.0);
                            ui.add_space(8.0);
                            if let Some(tex) = logo_tex {
                                let (img_r, img_resp) = ui.allocate_exact_size(
                                    egui::Vec2::splat(72.0),
                                    egui::Sense::click(),
                                );
                                ui.painter().image(
                                    tex.id(),
                                    img_r,
                                    egui::Rect::from_min_max(
                                        egui::Pos2::ZERO,
                                        egui::Pos2::new(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );
                                if img_resp.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if img_resp.on_hover_text("https://roph.eu").clicked() {
                                    ctx.open_url(egui::OpenUrl::new_tab("https://roph.eu"));
                                }
                            }
                            ui.add_space(8.0);
                            let title_resp = ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new("Rabit 0.6").size(18.0).strong(),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("https://roph.eu");
                            if title_resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if title_resp.clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab("https://roph.eu"));
                            }

                            ui.add_space(8.0);
                            ui.label(
                                "A native Windows tablature workstation and MIDI player with fast editing and direct rSynth streaming.",
                            );
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.label("Built for ");
                                ui.hyperlink_to("TabIt", "https://www.tabit.net");
                                ui.label(" (.tbt) compatibility.");
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.label(".tbt support thanks to ");
                                ui.hyperlink_to(
                                    "Brenton Bostick",
                                    "https://github.com/bostick/tabit-file-format",
                                );
                                ui.label("'s research.");
                            });
                            ui.add_space(20.0);
                            ui.weak(
                                egui::RichText::new("Written with Gemini, in Rust")
                                    .italics()
                                    .size(11.0),
                            );
                        }).response;

                        let main_div_x = (left_resp.rect.right() + right_resp.rect.left()) * 0.5;
                        let p_top = left_resp.rect.top().min(right_resp.rect.top());
                        let p_bot = left_resp.rect.bottom().max(right_resp.rect.bottom());
                        let sep_stroke = ui.visuals().widgets.noninteractive.bg_stroke;
                        ui.painter().vline(
                            main_div_x,
                            p_top..=p_bot,
                            egui::Stroke::new(sep_stroke.width.max(1.0_f32), sep_stroke.color),
                        );
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            commit_options_draft(ctx, draft, options, midi);
                            close = true;
                        }
                        if ui.button("Apply").clicked() {
                            commit_options_draft(ctx, draft, options, midi);
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::NewSong {
            spaces_per_bar,
            num_bars,
            tempo,
        } => {
            egui::Window::new("New Song").collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Spaces per bar:");
                    ui.add(egui::DragValue::new(spaces_per_bar).range(4..=64));
                });
                ui.horizontal(|ui| {
                    ui.label("Number of bars:");
                    ui.add(egui::DragValue::new(num_bars).range(1..=256));
                });
                ui.horizontal(|ui| {
                    ui.label("Initial tempo (BPM):");
                    ui.add(egui::DragValue::new(tempo).range(30..=500));
                });
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        editor.new_blank_song(*spaces_per_bar, *num_bars, *tempo);
                        scroll.scroll_to_cursor = true;
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::MoveTracks => {
            egui::Window::new("Move / Manage Tracks").collapsible(false).default_width(360.0).show(ctx, |ui| {
                let count = editor.song.tracks.len();
                let mut action_move: Option<(usize, isize)> = None;
                let mut action_del: Option<usize> = None;
                let ch_map = editor.song.compute_midi_channel_map();
                for i in 0..count {
                    let tr = &editor.song.tracks[i];
                    let is_ch10 = ch_map.get(i).copied() == Some(9);
                    let name = if is_ch10 {
                        gm_drum_kit_name(tr.clean_program).unwrap_or("Drums")
                    } else {
                        GM_INSTRUMENTS.get(tr.clean_program as usize).copied().unwrap_or("Instr")
                    };
                    ui.horizontal(|ui| {
                        ui.label(format!("Track {}: {}", i + 1, name));
                        if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                            action_move = Some((i, -1));
                        }
                        if ui.add_enabled(i + 1 < count, egui::Button::new("Down")).clicked() {
                            action_move = Some((i, 1));
                        }
                        if ui.add_enabled(count > 1, egui::Button::new("Delete")).clicked() {
                            action_del = Some(i);
                        }
                    });
                }
                if let Some((idx, dir)) = action_move {
                    editor.move_track(idx, dir);
                }
                if let Some(idx) = action_del {
                    editor.delete_track(idx);
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        }
        ActiveDialog::AddBars {
            num_bars,
            spaces_per_bar,
            at_end,
        } => {
            egui::Window::new("Add Bars").collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Bars to insert:");
                    ui.add(egui::DragValue::new(num_bars).range(1..=128));
                });
                ui.horizontal(|ui| {
                    ui.label("Spaces per bar:");
                    ui.add(egui::DragValue::new(spaces_per_bar).range(4..=64));
                });
                ui.radio_value(at_end, true, "Append at end of song");
                ui.radio_value(at_end, false, "Insert before current bar");
                ui.horizontal(|ui| {
                    if ui.button("Insert").clicked() {
                        editor.add_bars(*num_bars, *spaces_per_bar, *at_end);
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::RecreateBarLines { spaces_per_bar } => {
            egui::Window::new("Recreate Bar Lines").collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Spaces per bar:");
                    ui.add(egui::DragValue::new(spaces_per_bar).range(4..=64));
                });
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        editor.recreate_bar_lines(*spaces_per_bar);
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::GoToBar { bar } => {
            let max_bar = editor.song.sorted_bar_starts().len().max(1);
            egui::Window::new("Go to Bar").collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Bar (1..={max_bar}):"));
                    ui.add(egui::DragValue::new(bar).range(1..=max_bar));
                });
                ui.horizontal(|ui| {
                    if ui.button("Go").clicked() {
                        let bars = editor.song.sorted_bar_starts();
                        if let Some(&plain) = bars.get(bar.saturating_sub(1)) {
                            if let Some(tr) = editor.current_track() {
                                let sp = tr.plain_to_track_space(plain);
                                editor.set_cursor(editor.cursor.track_idx, sp, editor.cursor.visual_string);
                                scroll.scroll_to_cursor = true;
                            }
                        }
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::RepeatClose { count } => {
            egui::Window::new("Repeat Close").collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Total Repeat Plays (1..=32):");
                    ui.add(egui::DragValue::new(count).range(1..=32));
                });
                ui.horizontal(|ui| {
                    if ui.button("Set Close Repeat").clicked() {
                        editor.set_close_repeat(Some(*count));
                        close = true;
                    }
                    if ui.button("Remove Close Repeat").clicked() {
                        editor.set_close_repeat(None);
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::Atr {
            den,
            num,
            fallback_plain_len,
        } => {
            egui::Window::new("Alternate-Time Region (ATR)").collapsible(false).show(ctx, |ui| {
                ui.label("Scales timing by Denominator / Numerator (e.g. 2/3 fits 3 triplets into 2 plain spaces):");
                ui.horizontal(|ui| {
                    if ui.small_button("2/3 (Triplet)").clicked() {
                        *den = 2;
                        *num = 3;
                        *fallback_plain_len = 2;
                    }
                    if ui.small_button("4/5 (Quintuplet)").clicked() {
                        *den = 4;
                        *num = 5;
                        *fallback_plain_len = 4;
                    }
                    if ui.small_button("1/2 (Half Space)").clicked() {
                        *den = 1;
                        *num = 2;
                        *fallback_plain_len = 1;
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(den).range(1..=16));
                    ui.label("/");
                    ui.add(egui::DragValue::new(num).range(1..=16));
                });
                if let Some(sel) = editor.selection {
                    ui.weak(format!(
                        "Applying across active selection ({} space(s)).",
                        sel.end_space - sel.start_space + 1
                    ));
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Plain spaces to replace:");
                        ui.add(egui::DragValue::new(fallback_plain_len).range(1..=16));
                    });
                }
                ui.horizontal(|ui| {
                    if ui.button("Apply ATR").clicked() {
                        editor.apply_atr(*den, *num, *fallback_plain_len);
                        close = true;
                    }
                    if ui.button("Remove ATR at Cursor").clicked() {
                        editor.remove_atr();
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::ChordScaleHelper {
            tab,
            root_fret,
            chord_idx,
            scale_idx,
            start_visual_str,
            step_spaces,
        } => {
            egui::Window::new("Chord & Scale Insertion Helper")
                .collapsible(false)
                .default_width(380.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(tab, HelperTab::Chord, "Insert Chord");
                        ui.selectable_value(tab, HelperTab::Scale, "Insert Scale");
                    });
                    ui.separator();
                    let max_fret = editor.current_track().map_or(24, |t| t.highest_note);
                    let str_count = editor.current_track().map_or(6, |t| t.string_count as usize);
                    ui.horizontal(|ui| {
                        ui.label("Root Fret:");
                        ui.add(egui::DragValue::new(root_fret).range(0..=max_fret));
                    });

                    match tab {
                        HelperTab::Chord => {
                            ui.horizontal(|ui| {
                                ui.label("Lowest Visual String (1=Top .. Bottom):");
                                ui.add(egui::DragValue::new(start_visual_str).range(0..=str_count.saturating_sub(1)));
                            });
                            let lbl = CHORD_TEMPLATES.get(*chord_idx).map_or("Major", |c| c.name);
                            egui::ComboBox::from_label("Chord Voicing")
                                .selected_text(lbl)
                                .show_ui(ui, |ui| {
                                    for (i, c) in CHORD_TEMPLATES.iter().enumerate() {
                                        ui.selectable_value(chord_idx, i, c.name);
                                    }
                                });
                            ui.add_space(6.0);
                            if ui.button("Insert Chord at Cursor").clicked() {
                                if editor.insert_chord(*root_fret, *chord_idx, *start_visual_str) {
                                    midi.preview_space(
                                        &editor.song,
                                        editor.cursor.track_idx,
                                        editor.cursor.space_idx,
                                        editor.play_while_editing,
                                        options,
                                    );
                                }
                                close = true;
                            }
                        }
                        HelperTab::Scale => {
                            ui.horizontal(|ui| {
                                ui.label("Spacing (spaces per note):");
                                ui.add(egui::DragValue::new(step_spaces).range(1..=8));
                            });
                            let lbl = SCALE_TEMPLATES.get(*scale_idx).map_or("Major", |s| s.name);
                            egui::ComboBox::from_label("Scale Pattern")
                                .selected_text(lbl)
                                .show_ui(ui, |ui| {
                                    for (i, s) in SCALE_TEMPLATES.iter().enumerate() {
                                        ui.selectable_value(scale_idx, i, s.name);
                                    }
                                });
                            ui.add_space(6.0);
                            if ui.button("Insert Scale From Cursor").clicked() {
                                editor.insert_scale(*root_fret, *scale_idx, *step_spaces);
                                close = true;
                            }
                        }
                    }

                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
        }
        ActiveDialog::ExportMidi {
            all_tracks,
            include_muted,
            include_bank_selects,
        } => {
            egui::Window::new("Export Standard MIDI (.mid)").collapsible(false).show(ctx, |ui| {
                ui.radio_value(all_tracks, true, "All Tracks");
                ui.radio_value(all_tracks, false, "Current Track Only");
                ui.checkbox(include_muted, "Include muted string ('x') events");
                ui.checkbox(include_bank_selects, "Include Bank Select (CC0)");
                ui.horizontal(|ui| {
                    if ui.button("Save MIDI...").clicked() {
                        let indices: Vec<usize> = if *all_tracks {
                            (0..editor.song.tracks.len()).collect()
                        } else {
                            vec![editor.cursor.track_idx]
                        };
                        let bytes = export_midi_bytes(
                            &editor.song,
                            &indices,
                            *include_muted,
                            *include_bank_selects,
                        );
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("MIDI File", &["mid", "midi"])
                            .set_file_name("song.mid")
                            .save_file()
                        {
                            match std::fs::write(&path, bytes) {
                                Ok(_) => editor.status_notice = Some(format!("Exported MIDI: {}", path.display())),
                                Err(e) => editor.status_notice = Some(format!("MIDI export failed: {e}")),
                            }
                        }
                        close = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        }
        ActiveDialog::ExportText {
            all_tracks,
            line_width,
            break_at_bar,
            preview,
        } => {
            egui::Window::new("Export ASCII Tablature (.txt)")
                .collapsible(false)
                .resizable(true)
                .default_width(560.0)
                .show(ctx, |ui| {
                    let mut regen = false;
                    ui.horizontal(|ui| {
                        regen |= ui.radio_value(all_tracks, true, "All Tracks").changed();
                        regen |= ui.radio_value(all_tracks, false, "Current Track").changed();
                        regen |= ui.checkbox(break_at_bar, "Break at Bar Lines").changed();
                        ui.label("Width:");
                        regen |= ui.add(egui::DragValue::new(line_width).range(40..=140)).changed();
                    });
                    if regen {
                        let indices: Vec<usize> = if *all_tracks {
                            (0..editor.song.tracks.len()).collect()
                        } else {
                            vec![editor.cursor.track_idx]
                        };
                        *preview = export_ascii_text(&editor.song, *line_width, *break_at_bar, &indices);
                    }
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(preview)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Copy to Clipboard").clicked() {
                            ctx.copy_text(preview.clone());
                            editor.status_notice = Some("Copied ASCII tablature to clipboard.".to_string());
                        }
                        if ui.button("Save .txt...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Text File", &["txt"])
                                .set_file_name("tablature.txt")
                                .save_file()
                            {
                                let _ = std::fs::write(&path, preview.as_bytes());
                                editor.status_notice = Some(format!("Saved {}", path.display()));
                            }
                            close = true;
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
        }
        ActiveDialog::TimeAtCursor => {
            egui::Window::new("Time at Cursor").collapsible(false).show(ctx, |ui| {
                let plain = editor
                    .current_track()
                    .map_or(0, |t| t.track_space_to_plain(editor.cursor.space_idx));
                let ms_rep = editor.song.time_at_cursor_ms(plain, false);
                let ms_norep = editor.song.time_at_cursor_ms(plain, true);
                let bar = editor.song.bar_number_for_plain(plain);
                ui.label(format!("Track: {} | Bar: {} | Space: {}", editor.cursor.track_idx + 1, bar, editor.cursor.space_idx + 1));
                ui.label(format!("Time (with repeats): {}", fmt_ms(ms_rep)));
                ui.label(format!("Time (linear / no repeats): {}", fmt_ms(ms_norep)));
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        }
        ActiveDialog::HelpShortcuts => {
            egui::Window::new("Rabit Keyboard & Tablature Guide")
                .collapsible(false)
                .resizable(true)
                .default_width(540.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        ui.heading("Navigation & Editing");
                        ui.label("• 0–9: Enter fret / drum note (two digits combine up to Track Highest Note)");
                        ui.label("• x / *: Enter Muted ('x') or Stop Ring ('*')");
                        ui.label("• Spacebar / Backspace: Clear fret or text at cursor / selection");
                        ui.label("• Ctrl+Backspace: Clear Track Effects at cursor / selection");
                        ui.label("• Arrows / PageUp / PageDown / Home / End: Navigate strings, spaces, bars, tracks");
                        ui.label("• Click & Drag or Shift+Arrows: Select range (Shift+PgDn expands to all tracks)");
                        ui.label("• Ctrl+A: Open Track Properties for current track");
                        ui.label("• Ctrl+Z / Ctrl+Y: Multi-level Undo / Redo");
                        ui.label("• Ctrl+D / Ctrl+Shift+D: Duplicate current bar / Copy bar into next bar");
                        ui.label("• Ctrl+Up / Ctrl+Down: Move note vertically between strings (pitch-preserving)");
                        ui.label("• Del / Ins: Shift notes left / right on current track (Ctrl+ adds All Tracks)");
                        ui.label("• Shift+Del / Shift+Ins: Shift bar lines left / right");
                        ui.label("• Ctrl+G: Go to Bar");
                        ui.add_space(6.0);
                        ui.heading("Effects & Bar Markings");
                        ui.label("• ( : Soft Note (85% velocity)");
                        ui.label("• h / p / b / ^ / r / / / \\ / ~ / < / s / t / w / {: Visual guitar phrasing effects");
                        ui.label("• F: Open Track Effects (V Volume, T Tempo, I Instrument, P Pan, R Reverb, C Chorus, M Mod, B Bend)");
                        ui.label("• Shift+F: Quick-open Track Effects with last used effect");
                        ui.label("• | (Pipe): Toggle Bar Line   |   Ctrl+B: Toggle Double Bar / Staff Break");
                        ui.label("• [ and ]: Open Repeat / Close Repeat");
                        ui.add_space(6.0);
                        ui.heading("Playback & Zoom");
                        ui.label("• F5 / F6 / F8: Play Current Track / Play All Tracks / Stop");
                        ui.label("• Ctrl++ / Ctrl+- / Ctrl+0 / Ctrl+MouseWheel: Zoom canvas");
                    });
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
        }
        ActiveDialog::ConfirmExit { doc_name } => {
            egui::Window::new("Unsaved Changes")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!(
                        "Save changes to \"{doc_name}\" before exiting Rabit?"
                    ));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            exit_decision = ExitDialogDecision::SaveAndExit;
                            close = true;
                        }
                        if ui.button("Exit Anyway").clicked() {
                            exit_decision = ExitDialogDecision::DiscardAndExit;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
        }
    }

    if open_help_shortcuts {
        *dlg = ActiveDialog::HelpShortcuts;
    } else if close {
        *dlg = ActiveDialog::None;
    }
    exit_decision
}

fn commit_options_draft(
    ctx: &Context,
    draft: &mut AppOptions,
    options: &mut AppOptions,
    midi: &mut MidiEngine,
) {
    for old_t in &options.themes {
        if !old_t.built_in && !draft.themes.iter().any(|nt| nt.name == old_t.name) {
            AppOptions::delete_theme_file(&old_t.name);
        }
    }
    for new_t in &draft.themes {
        let _ = AppOptions::save_theme_file(new_t);
    }
    draft.fonts.normal_size = draft.active_normal_font();
    draft.fonts.small_size = draft.active_small_font();

    let port_changed = options.preferred_midi_port != draft.preferred_midi_port;
    *options = draft.clone();
    options.save();
    apply_theme_to_egui(ctx, &options.active_colors());
    if port_changed || !midi.is_connected() {
        let _ = midi.open_port(&options.preferred_midi_port);
    }
}

fn color_row(ui: &mut egui::Ui, label: &str, rgb: &mut [u8; 3]) {
    ui.label(label);
    ui.color_edit_button_srgb(rgb);
}

fn fmt_ms(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms % 60_000) / 1000;
    let hundredths = (ms % 1000) / 10;
    format!("{mins:02}:{secs:02}.{hundredths:02}")
}

pub fn apply_theme_to_egui(ctx: &Context, colors: &ThemeColors) {
    let bg = ThemeColors::c(colors.chrome_bg);
    let surface = ThemeColors::c(colors.chrome_surface);
    let border = ThemeColors::c(colors.chrome_border);
    let text = ThemeColors::c(colors.chrome_text);
    let accent = ThemeColors::c(colors.accent);

    let mut style = (*ctx.style()).clone();
    let is_light = (colors.chrome_bg[0] as u16 + colors.chrome_bg[1] as u16 + colors.chrome_bg[2] as u16) > 384;
    let mut visuals = if is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = bg;
    visuals.window_fill = bg;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border);
    visuals.widgets.noninteractive.bg_fill = surface;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    visuals.widgets.inactive.bg_fill = surface;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text);
    visuals.widgets.hovered.bg_fill = accent;
    visuals.selection.bg_fill = accent;
    style.visuals = visuals;
    ctx.set_style(style);
}
