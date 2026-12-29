use std::collections::BTreeMap;
use std::path::PathBuf;

use egui_phosphor::regular as icon;

use crate::skills::{
    parse_note_name, LoadedSkill, ParamVal, SkillOutputMode, SkillParamDef, SkillParamKind,
    SkillScope, SkillSpec, SkillStep, SKILL_DOCS_URL, SKILL_SCHEMA_VERSION,
};
use crate::ui::widgets::{
    form_label, modern_checkbox, modern_combo, modern_number_box, modern_secondary_button,
    modern_section_header, modern_text_input, ThemePalette,
};

const FOLD_MODES: &[&str] = &["octave_fold", "clamp", "drop"];
const COLLISION_MODES: &[&str] = &["drop_dupes", "keep"];
const VOICE_STRATEGIES: &[&str] = &["outer", "highest", "lowest", "inner"];
const SCALES: &[&str] = &[
    "major",
    "natural_minor",
    "harmonic_minor",
    "melodic_minor",
    "pentatonic_major",
    "pentatonic_minor",
    "blues",
    "dorian",
    "phrygian",
    "lydian",
    "mixolydian",
    "chromatic",
];
const TUNING_TARGETS: &[&str] = &[
    "Guitar 6 Standard",
    "Guitar 6 Drop D",
    "Guitar 7 Standard",
    "Guitar 8 Standard",
    "Bass 4 Standard",
    "Bass 5 Standard",
    "Banjo 5 Open G",
    "Auto Free-Form (7 str)",
    "Auto Free-Form (8 str)",
];
const TRACK_FX_IDS: &[&str] = &[
    "reverb",
    "chorus",
    "modulation",
    "pan",
    "volume",
    "ext_cc7",
    "ext_cc11",
];

const OP_SPECS: &[(&str, &str, &str)] = &[
    (
        "fold_range",
        "Fold Range",
        "Shifts, clamps, or drops notes outside [min, max] (e.g. C3 to C6).",
    ),
    (
        "transpose",
        "Transpose",
        "Moves all pitched notes up or down by a fixed number of semitones.",
    ),
    (
        "snap_scale",
        "Snap to Scale",
        "Quantizes out-of-key pitches to the nearest note in a chosen scale.",
    ),
    (
        "keep_voices",
        "Keep Voices",
        "Limits simultaneous notes per column to max_voices using a selection strategy.",
    ),
    (
        "convert_power_chord",
        "Convert to Power Chord",
        "Rebuilds each column as a root + fifth (and optional octave) power chord.",
    ),
    (
        "simplify_triad",
        "Simplify to Triad",
        "Reduces dense chords down to a clean three-note triad.",
    ),
    (
        "octave_double",
        "Octave Double",
        "Duplicates existing notes shifted by the given number of semitones (usually +12 or -12).",
    ),
    (
        "dedupe_pitches",
        "Dedupe Pitches",
        "Removes duplicate sounding pitches occurring on the same column.",
    ),
    (
        "pitch_map",
        "Pitch / Drum Map",
        "Remaps specific MIDI note numbers or drum keys to target pitches.",
    ),
    (
        "strip_fx",
        "Strip FX & Markers",
        "Removes selected string effects, muted hits, stop markers, or track effects.",
    ),
    (
        "cleanup_stops",
        "Cleanup Stops",
        "Removes redundant stop ('*') markers that don't affect any ringing note.",
    ),
    (
        "accent_pattern",
        "Accent Pattern",
        "Marks strong or weak beats as soft ('(') using a repeating beat stride.",
    ),
    (
        "set_tuning",
        "Set Tuning",
        "Changes the track's instrument/tuning preset (often followed by Remap to Track).",
    ),
    (
        "remap_to_track",
        "Remap to Track",
        "Re-places sounding pitches onto playable strings and frets on the target track.",
    ),
    (
        "remap_track_fx",
        "Remap Track Effect",
        "Moves or copies track-level effect changes (and optionally initial track properties) from one effect to another, e.g. Reverb to Track Volume (CC7).",
    ),
];

fn op_id(step: &SkillStep) -> &'static str {
    match step {
        SkillStep::FoldRange { .. } => "fold_range",
        SkillStep::Transpose { .. } => "transpose",
        SkillStep::SnapScale { .. } => "snap_scale",
        SkillStep::KeepVoices { .. } => "keep_voices",
        SkillStep::ConvertPowerChord { .. } => "convert_power_chord",
        SkillStep::SimplifyTriad => "simplify_triad",
        SkillStep::OctaveDouble { .. } => "octave_double",
        SkillStep::DedupePitches => "dedupe_pitches",
        SkillStep::PitchMap { .. } => "pitch_map",
        SkillStep::StripFx { .. } => "strip_fx",
        SkillStep::CleanupStops => "cleanup_stops",
        SkillStep::AccentPattern { .. } => "accent_pattern",
        SkillStep::SetTuning { .. } => "set_tuning",
        SkillStep::RemapToTrack { .. } => "remap_to_track",
        SkillStep::RemapTrackFx { .. } => "remap_track_fx",
    }
}

fn op_meta(id: &str) -> (&'static str, &'static str) {
    OP_SPECS
        .iter()
        .find(|&&(k, _, _)| k == id)
        .map(|&(_, label, tip)| (label, tip))
        .unwrap_or(("Unknown", ""))
}

fn default_step(id: &str) -> SkillStep {
    match id {
        "fold_range" => SkillStep::FoldRange {
            min: ParamVal::Str("C3".into()),
            max: ParamVal::Str("C6".into()),
            mode: ParamVal::Str("octave_fold".into()),
            collision: ParamVal::Str("drop_dupes".into()),
        },
        "transpose" => SkillStep::Transpose {
            semitones: ParamVal::Int(0),
        },
        "snap_scale" => SkillStep::SnapScale {
            root: ParamVal::Str("C".into()),
            scale: ParamVal::Str("major".into()),
        },
        "keep_voices" => SkillStep::KeepVoices {
            max_voices: ParamVal::Int(1),
            strategy: ParamVal::Str("outer".into()),
        },
        "convert_power_chord" => SkillStep::ConvertPowerChord {
            include_octave: ParamVal::Bool(false),
        },
        "simplify_triad" => SkillStep::SimplifyTriad,
        "octave_double" => SkillStep::OctaveDouble {
            shift: ParamVal::Int(12),
        },
        "dedupe_pitches" => SkillStep::DedupePitches,
        "pitch_map" => SkillStep::PitchMap {
            map: BTreeMap::new(),
            from_note: Some(ParamVal::Str("38".into())),
            to_note: Some(ParamVal::Str("40".into())),
            drop_unmapped: ParamVal::Bool(false),
        },
        "strip_fx" => SkillStep::StripFx {
            string_fx: ParamVal::Bool(true),
            muted: ParamVal::Bool(true),
            stops: ParamVal::Bool(false),
            track_fx: ParamVal::Bool(false),
        },
        "cleanup_stops" => SkillStep::CleanupStops,
        "accent_pattern" => SkillStep::AccentPattern {
            every: ParamVal::Int(4),
            offset: ParamVal::Int(0),
            strong_soft: ParamVal::Bool(false),
            weak_soft: ParamVal::Bool(true),
        },
        "set_tuning" => SkillStep::SetTuning {
            target: ParamVal::Str("Guitar 6 Standard".into()),
        },
        "remap_to_track" => SkillStep::RemapToTrack {
            prefer_low_frets: ParamVal::Bool(true),
            allow_overflow: ParamVal::Bool(true),
        },
        "remap_track_fx" => SkillStep::RemapTrackFx {
            from: ParamVal::Str("reverb".into()),
            to: ParamVal::Str("ext_cc7".into()),
            remove_source: ParamVal::Bool(true),
            move_initial: ParamVal::Bool(false),
            reset_source_initial: ParamVal::Bool(true),
        },
        _ => SkillStep::DedupePitches,
    }
}

pub fn slugify_skill_id(name: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "custom_skill".to_string()
    } else {
        out
    }
}

#[derive(Clone, Debug)]
pub struct SkillBuilderState {
    pub draft: SkillSpec,
    /// Path of the custom skill file being edited (None for new skills or built-in copies).
    pub source_path: Option<PathBuf>,
    pub from_builtin: bool,
    pub error: Option<String>,
    pub info: Option<String>,
    pub new_step_op: String,
    pub param_choice_buffers: Vec<String>,
    pub pitch_map_new_from: String,
    pub pitch_map_new_to: String,
}

impl SkillBuilderState {
    pub fn new_blank() -> Self {
        let draft = SkillSpec {
            version: SKILL_SCHEMA_VERSION,
            id: "my_custom_skill".to_string(),
            name: "My Custom Skill".to_string(),
            category: "Custom".to_string(),
            description: String::new(),
            default_scope: SkillScope::Track,
            skip_drums: true,
            output_mode: SkillOutputMode::InPlace,
            params: Vec::new(),
            steps: vec![default_step("fold_range")],
        };
        Self {
            draft,
            source_path: None,
            from_builtin: false,
            error: None,
            info: None,
            new_step_op: "transpose".to_string(),
            param_choice_buffers: Vec::new(),
            pitch_map_new_from: "38".to_string(),
            pitch_map_new_to: "40".to_string(),
        }
    }

    pub fn from_loaded(loaded: &LoadedSkill) -> Self {
        let mut draft = loaded.spec.clone();
        if loaded.built_in {
            draft.id = format!("{}_custom", draft.id);
            draft.name = format!("{} (Custom)", draft.name);
        }
        let param_choice_buffers = draft
            .params
            .iter()
            .map(|p| match &p.kind {
                SkillParamKind::Choice { options, .. } => options.join(", "),
                _ => String::new(),
            })
            .collect();
        Self {
            draft,
            source_path: if loaded.built_in {
                None
            } else {
                loaded.file_path.clone()
            },
            from_builtin: loaded.built_in,
            error: None,
            info: if loaded.built_in {
                Some("Editing a copy of a built-in skill — saving creates a new Custom skill.".into())
            } else {
                None
            },
            new_step_op: "transpose".to_string(),
            param_choice_buffers,
            pitch_map_new_from: "38".to_string(),
            pitch_map_new_to: "40".to_string(),
        }
    }

    pub fn sync_buffers(&mut self) {
        if self.param_choice_buffers.len() != self.draft.params.len() {
            self.param_choice_buffers = self
                .draft
                .params
                .iter()
                .map(|p| match &p.kind {
                    SkillParamKind::Choice { options, .. } => options.join(", "),
                    _ => String::new(),
                })
                .collect();
        }
    }

    pub fn validate(&mut self) -> Result<SkillSpec, String> {
        let mut spec = self.draft.clone();
        spec.version = SKILL_SCHEMA_VERSION;
        spec.name = spec.name.trim().to_string();
        if spec.name.is_empty() {
            return Err("Skill name cannot be empty.".to_string());
        }
        if spec.id.trim().is_empty() {
            spec.id = slugify_skill_id(&spec.name);
        } else {
            spec.id = slugify_skill_id(&spec.id);
        }
        spec.category = spec.category.trim().to_string();
        spec.description = spec.description.trim().to_string();

        let mut seen_keys = std::collections::HashSet::new();
        for (i, p) in spec.params.iter_mut().enumerate() {
            let key = slugify_skill_id(&p.key);
            if key.is_empty() {
                return Err(format!("Parameter #{} needs a non-empty key.", i + 1));
            }
            if !seen_keys.insert(key.clone()) {
                return Err(format!("Duplicate parameter key '{key}'."));
            }
            p.key = key;
            if p.label.trim().is_empty() {
                p.label = p.key.clone();
            }
            match &mut p.kind {
                SkillParamKind::Note { default } => {
                    if let Err(e) = parse_note_name(default) {
                        return Err(format!("Parameter '{}': {e}", p.key));
                    }
                }
                SkillParamKind::Int { default, min, max } => {
                    if *min > *max {
                        std::mem::swap(min, max);
                    }
                    *default = (*default).clamp(*min, *max);
                }
                SkillParamKind::Bool { .. } => {}
                SkillParamKind::Choice { options, default } => {
                    options.retain(|o| !o.trim().is_empty());
                    if options.is_empty() {
                        return Err(format!(
                            "Choice parameter '{}' needs at least one option.",
                            p.key
                        ));
                    }
                    if !options.iter().any(|o| o == default) {
                        *default = options[0].clone();
                    }
                }
            }
        }

        if spec.steps.is_empty() {
            return Err("Add at least one step to the skill pipeline.".to_string());
        }
        self.draft = spec.clone();
        Ok(spec)
    }
}

fn tree_branch_frame(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    width: f32,
    accent_bar: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let resp = egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin {
            left: 12,
            right: 8,
            top: 6,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 22.0).max(160.0));
                add_contents(ui);
            });
        });
    let r = resp.response.rect;
    let bar = egui::Rect::from_min_max(
        egui::Pos2::new(r.left() + 1.0, r.top() + 3.0),
        egui::Pos2::new(r.left() + 4.0, r.bottom() - 3.0),
    );
    ui.painter()
        .rect_filled(bar, egui::CornerRadius::same(2), accent_bar);
}

fn param_ref_picker(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    id_salt: impl std::hash::Hash,
    val: &mut ParamVal,
    param_keys: &[String],
) {
    if param_keys.is_empty() {
        return;
    }
    let current_ref = val
        .as_str()
        .and_then(|s| s.strip_prefix('$'))
        .map(|s| format!("${s}"));
    let btn_label = current_ref.as_deref().unwrap_or("$");
    modern_combo(ui, palette, id_salt, 86.0, btn_label, |ui| {
        if ui
            .selectable_label(current_ref.is_none(), "(literal)")
            .on_hover_text("Use a fixed literal value instead of a parameter.")
            .clicked()
        {
            if current_ref.is_some() {
                *val = ParamVal::Str(String::new());
            }
        }
        for key in param_keys {
            let ref_str = format!("${key}");
            if ui
                .selectable_label(current_ref.as_deref() == Some(ref_str.as_str()), &ref_str)
                .clicked()
            {
                *val = ParamVal::Str(ref_str);
            }
        }
    })
    .response
    .on_hover_text("Bind this field to a user-editable parameter ($key).");
}

fn edit_string_field(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    id_salt: impl std::hash::Hash + Copy,
    label: &str,
    tooltip: &str,
    val: &mut ParamVal,
    choices: Option<&[&str]>,
    param_keys: &[String],
    is_note: bool,
) {
    ui.horizontal(|ui| {
        form_label(ui, palette, label).on_hover_text(tooltip);
        let is_param_ref = val.as_str().is_some_and(|s| s.starts_with('$'));
        if is_param_ref {
            let mut s = val.as_str().unwrap_or("").to_string();
            if modern_text_input(ui, palette, &mut s, 128.0, "$param").changed() {
                *val = ParamVal::Str(s);
            }
        } else if let Some(opts) = choices {
            let cur = val.as_str().unwrap_or(opts[0]).to_string();
            let mut selected = cur.clone();
            modern_combo(ui, palette, (id_salt, "combo"), 150.0, cur.replace('_', " "), |ui| {
                for &opt in opts {
                    ui.selectable_value(&mut selected, opt.to_string(), opt.replace('_', " "));
                }
            })
            .response
            .on_hover_text(tooltip);
            if selected != cur {
                *val = ParamVal::Str(selected);
            }
        } else {
            let mut s = val.as_str().unwrap_or("").to_string();
            if modern_text_input(
                ui,
                palette,
                &mut s,
                110.0,
                if is_note { "C3 / 48" } else { "value" },
            )
            .on_hover_text(tooltip)
            .changed()
            {
                *val = ParamVal::Str(s);
            }
            if is_note {
                if let Ok(midi) = parse_note_name(val.as_str().unwrap_or("")) {
                    ui.label(
                        egui::RichText::new(format!("MIDI {midi}"))
                            .size(10.0)
                            .color(palette.text_muted),
                    );
                } else {
                    ui.label(
                        egui::RichText::new("invalid")
                            .size(10.0)
                            .color(egui::Color32::from_rgb(220, 60, 60)),
                    );
                }
            }
        }
        param_ref_picker(ui, palette, (id_salt, "ref"), val, param_keys);
    });
}

fn edit_int_field(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    id_salt: impl std::hash::Hash + Copy,
    label: &str,
    tooltip: &str,
    val: &mut ParamVal,
    range: std::ops::RangeInclusive<i32>,
    param_keys: &[String],
) {
    ui.horizontal(|ui| {
        form_label(ui, palette, label).on_hover_text(tooltip);
        let is_param_ref = val.as_str().is_some_and(|s| s.starts_with('$'));
        if is_param_ref {
            let mut s = val.as_str().unwrap_or("").to_string();
            if modern_text_input(ui, palette, &mut s, 100.0, "$param").changed() {
                *val = ParamVal::Str(s);
            }
        } else {
            let mut n = val.as_i32().unwrap_or(*range.start());
            if modern_number_box(ui, palette, &mut n, range, 88.0)
                .on_hover_text(tooltip)
                .changed()
            {
                *val = ParamVal::Int(n);
            }
        }
        param_ref_picker(ui, palette, (id_salt, "ref"), val, param_keys);
    });
}

fn edit_bool_field(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    id_salt: impl std::hash::Hash + Copy,
    label: &str,
    tooltip: &str,
    val: &mut ParamVal,
    param_keys: &[String],
) {
    ui.horizontal(|ui| {
        let is_param_ref = val.as_str().is_some_and(|s| s.starts_with('$'));
        if is_param_ref {
            form_label(ui, palette, label).on_hover_text(tooltip);
            let mut s = val.as_str().unwrap_or("").to_string();
            if modern_text_input(ui, palette, &mut s, 100.0, "$param").changed() {
                *val = ParamVal::Str(s);
            }
        } else {
            let mut b = val.as_bool().unwrap_or(false);
            if modern_checkbox(ui, palette, &mut b, label)
                .on_hover_text(tooltip)
                .changed()
            {
                *val = ParamVal::Bool(b);
            }
        }
        param_ref_picker(ui, palette, (id_salt, "ref"), val, param_keys);
    });
}

pub fn render_skill_builder(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    builder: &mut SkillBuilderState,
    detail_w: f32,
) {
    builder.sync_buffers();
    let content_w = (detail_w - 16.0).max(220.0);

    // Header + Wiki Documentation link
    let title = if builder.from_builtin {
        "Edit Skill Copy"
    } else if builder.source_path.is_some() {
        "Edit Custom Skill"
    } else {
        "New Skill Builder"
    };
    modern_section_header(
        ui,
        palette,
        title,
        Some("Visual tree editor for declarative Rabit skill pipelines"),
        false,
    );
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.hyperlink_to(
            egui::RichText::new(format!(
                "{} Rabit Skills Documentation (GitHub Wiki)",
                icon::BOOK_OPEN
            ))
            .size(11.5)
            .color(palette.accent),
            SKILL_DOCS_URL,
        );
    });

    if let Some(err) = &builder.error {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!("{} {err}", icon::WARNING))
                .size(11.0)
                .color(egui::Color32::from_rgb(220, 60, 60)),
        );
    }
    if let Some(info) = &builder.info {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(info)
                .size(11.0)
                .color(palette.text_muted),
        );
    }

    ui.add_space(6.0);
    let root_bar = palette.accent;
    let param_bar = egui::Color32::from_rgb(56, 189, 248);
    let step_bar = egui::Color32::from_rgb(16, 185, 129);

    // Root metadata card
    tree_branch_frame(ui, palette, content_w, root_bar, |ui| {
        ui.label(
            egui::RichText::new("skill { ... }")
                .size(11.0)
                .strong()
                .monospace()
                .color(palette.text_muted),
        );
        ui.add_space(4.0);
        egui::Grid::new("skill_builder_meta_grid")
            .num_columns(2)
            .spacing([10.0, 5.0])
            .show(ui, |ui| {
                let field_w = (content_w - 150.0).clamp(140.0, 320.0);
                form_label(ui, palette, "Name")
                    .on_hover_text("Display name shown in the Skills browser.");
                modern_text_input(ui, palette, &mut builder.draft.name, field_w, "My Skill");
                ui.end_row();

                form_label(ui, palette, "ID")
                    .on_hover_text("Unique slug used for the .json filename (letters, numbers, _).");
                modern_text_input(ui, palette, &mut builder.draft.id, field_w, "my_skill");
                ui.end_row();

                form_label(ui, palette, "Category")
                    .on_hover_text("Groups this skill in the left sidebar list.");
                modern_text_input(ui, palette, &mut builder.draft.category, field_w, "Custom");
                ui.end_row();

                form_label(ui, palette, "Description")
                    .on_hover_text("Short explanation shown when running this skill.");
                modern_text_input(
                    ui,
                    palette,
                    &mut builder.draft.description,
                    field_w,
                    "What this skill does...",
                );
                ui.end_row();

                form_label(ui, palette, "Default Scope")
                    .on_hover_text("Initial scope selected when opening this skill.");
                let cur_scope_lbl = match builder.draft.default_scope {
                    SkillScope::Selection => "Selection",
                    SkillScope::Track => "Active Track",
                    SkillScope::Song => "All Tracks",
                };
                modern_combo(ui, palette, "sb_default_scope", 150.0, cur_scope_lbl, |ui| {
                    ui.selectable_value(
                        &mut builder.draft.default_scope,
                        SkillScope::Selection,
                        "Selection",
                    );
                    ui.selectable_value(
                        &mut builder.draft.default_scope,
                        SkillScope::Track,
                        "Active Track",
                    );
                    ui.selectable_value(
                        &mut builder.draft.default_scope,
                        SkillScope::Song,
                        "All Tracks",
                    );
                });
                ui.end_row();

                form_label(ui, palette, "Output Mode")
                    .on_hover_text("Modify target tracks in place or write results to a new track.");
                let cur_out_lbl = match builder.draft.output_mode {
                    SkillOutputMode::InPlace => "In Place",
                    SkillOutputMode::NewTrack => "New Track",
                };
                modern_combo(ui, palette, "sb_output_mode", 150.0, cur_out_lbl, |ui| {
                    ui.selectable_value(
                        &mut builder.draft.output_mode,
                        SkillOutputMode::InPlace,
                        "In Place",
                    );
                    ui.selectable_value(
                        &mut builder.draft.output_mode,
                        SkillOutputMode::NewTrack,
                        "New Track",
                    );
                });
                ui.end_row();

                form_label(ui, palette, "Drums")
                    .on_hover_text("Skip percussion/drum tracks when running this skill.");
                modern_checkbox(ui, palette, &mut builder.draft.skip_drums, "Skip drum tracks");
                ui.end_row();
            });
    });

    // Parameters branch
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("params: [ {} ]", builder.draft.params.len()))
                .size(11.5)
                .strong()
                .monospace()
                .color(palette.text),
        )
        .on_hover_text("Optional user-facing inputs referenced inside steps as $key.");
        if modern_secondary_button(ui, palette, "+ Add Parameter")
            .on_hover_text("Add a new input parameter that users can tweak before running the skill.")
            .clicked()
        {
            let idx = builder.draft.params.len() + 1;
            builder.draft.params.push(SkillParamDef {
                key: format!("param_{idx}"),
                label: format!("Parameter {idx}"),
                kind: SkillParamKind::Int {
                    default: 0,
                    min: -24,
                    max: 24,
                },
            });
            builder.param_choice_buffers.push(String::new());
        }
    });
    ui.add_space(4.0);

    let mut rm_param: Option<usize> = None;
    let mut move_param: Option<(usize, isize)> = None;
    let param_count = builder.draft.params.len();
    for pi in 0..param_count {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            tree_branch_frame(ui, palette, (content_w - 14.0).max(180.0), param_bar, |ui| {
                let p = &mut builder.draft.params[pi];
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("#{}: ${}", pi + 1, p.key))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(palette.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Remove parameter").clicked() {
                            rm_param = Some(pi);
                        }
                        if ui
                            .add_enabled(pi + 1 < param_count, egui::Button::new("↓").small())
                            .on_hover_text("Move down")
                            .clicked()
                        {
                            move_param = Some((pi, 1));
                        }
                        if ui
                            .add_enabled(pi > 0, egui::Button::new("↑").small())
                            .on_hover_text("Move up")
                            .clicked()
                        {
                            move_param = Some((pi, -1));
                        }
                    });
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    form_label(ui, palette, "Key")
                        .on_hover_text("Identifier referenced inside steps as $key.");
                    modern_text_input(ui, palette, &mut p.key, 96.0, "min_note");
                    ui.add_space(6.0);
                    form_label(ui, palette, "Label").on_hover_text("Friendly label shown in UI.");
                    modern_text_input(ui, palette, &mut p.label, 140.0, "Lowest note");
                });
                ui.add_space(3.0);
                let cur_type_id = match &p.kind {
                    SkillParamKind::Note { .. } => "note",
                    SkillParamKind::Int { .. } => "int",
                    SkillParamKind::Bool { .. } => "bool",
                    SkillParamKind::Choice { .. } => "choice",
                };
                let mut next_type_id = cur_type_id;
                ui.horizontal(|ui| {
                    form_label(ui, palette, "Type")
                        .on_hover_text("Input widget type shown when running this skill.");
                    modern_combo(ui, palette, ("sb_ptype", pi), 96.0, cur_type_id, |ui| {
                        ui.selectable_value(&mut next_type_id, "note", "note");
                        ui.selectable_value(&mut next_type_id, "int", "int");
                        ui.selectable_value(&mut next_type_id, "bool", "bool");
                        ui.selectable_value(&mut next_type_id, "choice", "choice");
                    });
                    if next_type_id != cur_type_id {
                        p.kind = match next_type_id {
                            "note" => SkillParamKind::Note {
                                default: "C3".into(),
                            },
                            "int" => SkillParamKind::Int {
                                default: 0,
                                min: -24,
                                max: 24,
                            },
                            "bool" => SkillParamKind::Bool { default: false },
                            _ => SkillParamKind::Choice {
                                options: vec!["option_a".into(), "option_b".into()],
                                default: "option_a".into(),
                            },
                        };
                        if let SkillParamKind::Choice { options, .. } = &p.kind {
                            builder.param_choice_buffers[pi] = options.join(", ");
                        }
                    }
                    ui.add_space(6.0);
                    match &mut p.kind {
                        SkillParamKind::Note { default } => {
                            form_label(ui, palette, "Default");
                            modern_text_input(ui, palette, default, 76.0, "C3");
                            if let Ok(midi) = parse_note_name(default) {
                                ui.label(
                                    egui::RichText::new(format!("MIDI {midi}"))
                                        .size(10.0)
                                        .color(palette.text_muted),
                                );
                            }
                        }
                        SkillParamKind::Int { default, min, max } => {
                            form_label(ui, palette, "Def");
                            modern_number_box(ui, palette, default, -1000..=1000, 56.0);
                            form_label(ui, palette, "Min");
                            modern_number_box(ui, palette, min, -1000..=1000, 56.0);
                            form_label(ui, palette, "Max");
                            modern_number_box(ui, palette, max, -1000..=1000, 56.0);
                        }
                        SkillParamKind::Bool { default } => {
                            modern_checkbox(ui, palette, default, "Default enabled");
                        }
                        SkillParamKind::Choice { options, default } => {
                            form_label(ui, palette, "Default");
                            let cur_def = default.clone();
                            modern_combo(
                                ui,
                                palette,
                                ("sb_pchoice_def", pi),
                                118.0,
                                cur_def,
                                |ui| {
                                    for opt in options.iter() {
                                        ui.selectable_value(default, opt.clone(), opt);
                                    }
                                },
                            );
                        }
                    }
                });
                if let SkillParamKind::Choice { options, default } = &mut p.kind {
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        form_label(ui, palette, "Options")
                            .on_hover_text("Comma-separated list of choice values.");
                        let buf = &mut builder.param_choice_buffers[pi];
                        if modern_text_input(
                            ui,
                            palette,
                            buf,
                            (content_w - 150.0).max(140.0),
                            "octave_fold, clamp, drop",
                        )
                        .changed()
                        {
                            let parsed: Vec<String> = buf
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                            *options = parsed;
                            if !options.is_empty() && !options.iter().any(|o| o == default) {
                                *default = options[0].clone();
                            }
                        }
                    });
                }
            });
        });
        ui.add_space(4.0);
    }
    if let Some(i) = rm_param {
        builder.draft.params.remove(i);
        builder.param_choice_buffers.remove(i);
    }
    if let Some((i, dir)) = move_param {
        let j = (i as isize + dir) as usize;
        if j < builder.draft.params.len() {
            builder.draft.params.swap(i, j);
            builder.param_choice_buffers.swap(i, j);
        }
    }

    let param_keys: Vec<String> = builder
        .draft
        .params
        .iter()
        .map(|p| p.key.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    // Steps branch
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("steps: [ {} ]", builder.draft.steps.len()))
                .size(11.5)
                .strong()
                .monospace()
                .color(palette.text),
        )
        .on_hover_text("Ordered pipeline of operations applied from top to bottom.");
        let cur_op_lbl = op_meta(&builder.new_step_op).0;
        modern_combo(ui, palette, "sb_new_step_op", 156.0, cur_op_lbl, |ui| {
            for &(id, label, tip) in OP_SPECS {
                ui.selectable_value(&mut builder.new_step_op, id.to_string(), label)
                    .on_hover_text(tip);
            }
        });
        if modern_secondary_button(ui, palette, "+ Add Step").clicked() {
            builder.draft.steps.push(default_step(&builder.new_step_op));
        }
    });
    ui.add_space(4.0);

    let mut rm_step: Option<usize> = None;
    let mut dup_step: Option<usize> = None;
    let mut move_step: Option<(usize, isize)> = None;
    let step_count = builder.draft.steps.len();

    for si in 0..step_count {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            tree_branch_frame(ui, palette, (content_w - 14.0).max(180.0), step_bar, |ui| {
                let cur_id = op_id(&builder.draft.steps[si]);
                let (cur_label, cur_tip) = op_meta(cur_id);
                let mut next_id = cur_id;

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Step {}", si + 1))
                            .size(10.5)
                            .strong()
                            .monospace()
                            .color(palette.text_muted),
                    );
                    modern_combo(ui, palette, ("sb_step_op", si), 165.0, cur_label, |ui| {
                        for &(id, label, tip) in OP_SPECS {
                            ui.selectable_value(&mut next_id, id, label)
                                .on_hover_text(tip);
                        }
                    })
                    .response
                    .on_hover_text(cur_tip);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Remove step").clicked() {
                            rm_step = Some(si);
                        }
                        if ui
                            .small_button(icon::COPY)
                            .on_hover_text("Duplicate step")
                            .clicked()
                        {
                            dup_step = Some(si);
                        }
                        if ui
                            .add_enabled(si + 1 < step_count, egui::Button::new("↓").small())
                            .on_hover_text("Move step down")
                            .clicked()
                        {
                            move_step = Some((si, 1));
                        }
                        if ui
                            .add_enabled(si > 0, egui::Button::new("↑").small())
                            .on_hover_text("Move step up")
                            .clicked()
                        {
                            move_step = Some((si, -1));
                        }
                    });
                });

                if next_id != cur_id {
                    builder.draft.steps[si] = default_step(next_id);
                }

                ui.add_space(4.0);
                ui.indent(("sb_step_fields", si), |ui| {
                    match &mut builder.draft.steps[si] {
                        SkillStep::FoldRange {
                            min,
                            max,
                            mode,
                            collision,
                        } => {
                            edit_string_field(
                                ui,
                                palette,
                                ("fr_min", si),
                                "min",
                                "Lowest allowed pitch (e.g. C3 or MIDI 48).",
                                min,
                                None,
                                &param_keys,
                                true,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("fr_max", si),
                                "max",
                                "Highest allowed pitch (e.g. C6 or MIDI 84).",
                                max,
                                None,
                                &param_keys,
                                true,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("fr_mode", si),
                                "mode",
                                "octave_fold: shift by octaves · clamp: pin to boundary · drop: remove out-of-range notes.",
                                mode,
                                Some(FOLD_MODES),
                                &param_keys,
                                false,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("fr_coll", si),
                                "collision",
                                "drop_dupes: merge colliding pitches · keep: allow duplicate pitches.",
                                collision,
                                Some(COLLISION_MODES),
                                &param_keys,
                                false,
                            );
                        }
                        SkillStep::Transpose { semitones } => {
                            edit_int_field(
                                ui,
                                palette,
                                ("tr_semi", si),
                                "semitones",
                                "Semitones to shift (-48 to +48).",
                                semitones,
                                -48..=48,
                                &param_keys,
                            );
                        }
                        SkillStep::SnapScale { root, scale } => {
                            edit_string_field(
                                ui,
                                palette,
                                ("ss_root", si),
                                "root",
                                "Key root note name (e.g. C, F#, Bb).",
                                root,
                                None,
                                &param_keys,
                                false,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("ss_scale", si),
                                "scale",
                                "Scale / mode to snap notes into.",
                                scale,
                                Some(SCALES),
                                &param_keys,
                                false,
                            );
                        }
                        SkillStep::KeepVoices {
                            max_voices,
                            strategy,
                        } => {
                            edit_int_field(
                                ui,
                                palette,
                                ("kv_max", si),
                                "max_voices",
                                "Maximum simultaneous notes kept per column.",
                                max_voices,
                                1..=8,
                                &param_keys,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("kv_strat", si),
                                "strategy",
                                "Which notes to keep when trimming chords (outer, highest, lowest, inner).",
                                strategy,
                                Some(VOICE_STRATEGIES),
                                &param_keys,
                                false,
                            );
                        }
                        SkillStep::ConvertPowerChord { include_octave } => {
                            edit_bool_field(
                                ui,
                                palette,
                                ("pc_oct", si),
                                "Include octave (+12)",
                                "Adds a doubled root one octave above the fifth.",
                                include_octave,
                                &param_keys,
                            );
                        }
                        SkillStep::SimplifyTriad => {
                            ui.label(
                                egui::RichText::new("No extra options — keeps 3-note triad voicings.")
                                    .size(10.5)
                                    .color(palette.text_muted),
                            );
                        }
                        SkillStep::OctaveDouble { shift } => {
                            edit_int_field(
                                ui,
                                palette,
                                ("od_shift", si),
                                "shift",
                                "Interval in semitones to double (e.g. +12 or -12).",
                                shift,
                                -36..=36,
                                &param_keys,
                            );
                        }
                        SkillStep::DedupePitches => {
                            ui.label(
                                egui::RichText::new(
                                    "No extra options — removes duplicate sounding pitches per column.",
                                )
                                .size(10.5)
                                .color(palette.text_muted),
                            );
                        }
                        SkillStep::PitchMap {
                            map,
                            from_note,
                            to_note,
                            drop_unmapped,
                        } => {
                            let mut use_pair = from_note.is_some() || to_note.is_some();
                            if modern_checkbox(
                                ui,
                                palette,
                                &mut use_pair,
                                "Single from/to note pair",
                            )
                            .on_hover_text("Remap a single note (supports $param references).")
                            .changed()
                            {
                                if use_pair {
                                    *from_note = Some(ParamVal::Str("38".into()));
                                    *to_note = Some(ParamVal::Str("40".into()));
                                } else {
                                    *from_note = None;
                                    *to_note = None;
                                }
                            }
                            if use_pair {
                                let fn_ref =
                                    from_note.get_or_insert_with(|| ParamVal::Str("38".into()));
                                edit_string_field(
                                    ui,
                                    palette,
                                    ("pm_from", si),
                                    "from_note",
                                    "Source MIDI note or note name (e.g. 38 or D2).",
                                    fn_ref,
                                    None,
                                    &param_keys,
                                    true,
                                );
                                let tn_ref =
                                    to_note.get_or_insert_with(|| ParamVal::Str("40".into()));
                                edit_string_field(
                                    ui,
                                    palette,
                                    ("pm_to", si),
                                    "to_note",
                                    "Destination MIDI note or note name (e.g. 40 or E2).",
                                    tn_ref,
                                    None,
                                    &param_keys,
                                    true,
                                );
                            }
                            edit_bool_field(
                                ui,
                                palette,
                                ("pm_drop", si),
                                "Drop unmapped notes",
                                "Remove notes not matched by this mapping.",
                                drop_unmapped,
                                &param_keys,
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(format!("map: {{ {} entries }}", map.len()))
                                    .size(10.5)
                                    .monospace()
                                    .color(palette.text_muted),
                            );
                            let mut rm_key: Option<u8> = None;
                            for (&src, &dst) in map.iter() {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("MIDI {src} → MIDI {dst}"))
                                            .size(10.5)
                                            .monospace()
                                            .color(palette.text),
                                    );
                                    if ui.small_button("×").clicked() {
                                        rm_key = Some(src);
                                    }
                                });
                            }
                            if let Some(k) = rm_key {
                                map.remove(&k);
                            }
                            ui.horizontal(|ui| {
                                modern_text_input(
                                    ui,
                                    palette,
                                    &mut builder.pitch_map_new_from,
                                    58.0,
                                    "38",
                                );
                                ui.label("→");
                                modern_text_input(
                                    ui,
                                    palette,
                                    &mut builder.pitch_map_new_to,
                                    58.0,
                                    "40",
                                );
                                if modern_secondary_button(ui, palette, "+ Add Pair").clicked() {
                                    if let (Ok(s), Ok(d)) = (
                                        parse_note_name(&builder.pitch_map_new_from),
                                        parse_note_name(&builder.pitch_map_new_to),
                                    ) {
                                        map.insert(s.clamp(0, 127) as u8, d.clamp(0, 127) as u8);
                                    }
                                }
                            });
                        }
                        SkillStep::StripFx {
                            string_fx,
                            muted,
                            stops,
                            track_fx,
                        } => {
                            edit_bool_field(
                                ui,
                                palette,
                                ("sf_sfx", si),
                                "Strip string FX (h/p/b/s/v/...)",
                                "Clears per-note articulations and soft markers.",
                                string_fx,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("sf_mut", si),
                                "Strip muted ('x') notes",
                                "Removes muted dead-note hits.",
                                muted,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("sf_stp", si),
                                "Strip stop ('*') markers",
                                "Removes all stop markers in the target range.",
                                stops,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("sf_tfx", si),
                                "Strip track effects",
                                "Removes track-level volume/pan/tempo/controller events.",
                                track_fx,
                                &param_keys,
                            );
                        }
                        SkillStep::CleanupStops => {
                            ui.label(
                                egui::RichText::new(
                                    "No extra options — removes redundant stop ('*') markers.",
                                )
                                .size(10.5)
                                .color(palette.text_muted),
                            );
                        }
                        SkillStep::AccentPattern {
                            every,
                            offset,
                            strong_soft,
                            weak_soft,
                        } => {
                            edit_int_field(
                                ui,
                                palette,
                                ("ap_ev", si),
                                "every",
                                "Beat repeat stride in spaces (e.g. 4 = every quarter note).",
                                every,
                                1..=64,
                                &param_keys,
                            );
                            edit_int_field(
                                ui,
                                palette,
                                ("ap_off", si),
                                "offset",
                                "Phase offset in spaces before strong beats.",
                                offset,
                                0..=63,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("ap_ss", si),
                                "Mark strong beats soft",
                                "Applies '(' soft marker on accented hits.",
                                strong_soft,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("ap_ws", si),
                                "Mark weak beats soft",
                                "Applies '(' soft marker on non-accented hits.",
                                weak_soft,
                                &param_keys,
                            );
                        }
                        SkillStep::SetTuning { target } => {
                            edit_string_field(
                                ui,
                                palette,
                                ("st_tgt", si),
                                "target",
                                "Target instrument & tuning preset.",
                                target,
                                Some(TUNING_TARGETS),
                                &param_keys,
                                false,
                            );
                        }
                        SkillStep::RemapToTrack {
                            prefer_low_frets,
                            allow_overflow,
                        } => {
                            edit_bool_field(
                                ui,
                                palette,
                                ("rt_low", si),
                                "Prefer lower / open frets",
                                "Favors lower fret positions when choosing strings.",
                                prefer_low_frets,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("rt_ovf", si),
                                "Allow fret overflow",
                                "Allows placing notes beyond the track's highest fret limit.",
                                allow_overflow,
                                &param_keys,
                            );
                        }
                        SkillStep::RemapTrackFx {
                            from,
                            to,
                            remove_source,
                            move_initial,
                            reset_source_initial,
                        } => {
                            edit_string_field(
                                ui,
                                palette,
                                ("rfx_from", si),
                                "from",
                                "Source track effect to read (reverb, chorus, modulation, pan, volume, ext_cc7, ext_cc11).",
                                from,
                                Some(TRACK_FX_IDS),
                                &param_keys,
                                false,
                            );
                            edit_string_field(
                                ui,
                                palette,
                                ("rfx_to", si),
                                "to",
                                "Destination track effect to write with the same value.",
                                to,
                                Some(TRACK_FX_IDS),
                                &param_keys,
                                false,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("rfx_rm", si),
                                "Remove source events",
                                "Delete matching source effect events inside the target range after copying.",
                                remove_source,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("rfx_init", si),
                                "Convert initial track property",
                                "When the track's initial source setting is non-default, copy it to the target initial setting (e.g. initial Reverb → initial CC7).",
                                move_initial,
                                &param_keys,
                            );
                            edit_bool_field(
                                ui,
                                palette,
                                ("rfx_rst", si),
                                "Reset source initial to default",
                                "Reset the source initial property back to its default (e.g. Reverb → 0) when converting initial properties.",
                                reset_source_initial,
                                &param_keys,
                            );
                        }
                    }
                });
            });
        });
        ui.add_space(4.0);
    }

    if let Some(i) = rm_step {
        builder.draft.steps.remove(i);
    } else if let Some(i) = dup_step {
        let cloned = builder.draft.steps[i].clone();
        builder.draft.steps.insert(i + 1, cloned);
    } else if let Some((i, dir)) = move_step {
        let j = (i as isize + dir) as usize;
        if j < builder.draft.steps.len() {
            builder.draft.steps.swap(i, j);
        }
    }

    // Live JSON preview
    ui.add_space(8.0);
    egui::CollapsingHeader::new(
        egui::RichText::new("Generated JSON Preview")
            .size(11.0)
            .color(palette.text_muted),
    )
    .id_salt("sb_json_preview_hdr")
    .show(ui, |ui| {
        let json_txt =
            serde_json::to_string_pretty(&builder.draft).unwrap_or_else(|e| format!("Error: {e}"));
        if modern_secondary_button(ui, palette, "Copy JSON").clicked() {
            ui.ctx().copy_text(json_txt.clone());
            builder.info = Some("Copied skill JSON to clipboard.".to_string());
        }
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(palette.input_bg)
            .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
            .corner_radius(egui::CornerRadius::same(4))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(json_txt)
                            .monospace()
                            .size(10.5)
                            .color(palette.text),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
    });
}
