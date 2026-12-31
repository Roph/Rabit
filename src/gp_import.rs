use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use guitarpro::model::legacy::effects::{BendEffect, BEND_EFFECT_MAX_POSITION};
use guitarpro::model::legacy::key_signature::Duration as GpDuration;
use guitarpro::model::legacy::mix_table::MixTableChange;
use guitarpro::{
    BeatStatus, BeatStrokeDirection, MeasureHeader, NoteType, SlapEffect, SlideType,
    Song as GpSong, Track as GpTrack,
};

use crate::midi2tab::MAX_RABIT_TRACKS;
use crate::model::{
    track_fx, AtrRatio, BarLine, InstrumentKind, Metadata, Song, SongSection, Track,
    TrackEffectChange, TrackSpace, MUTED_STRING, OPEN_STRING_TO_MIDI_NOTE, STOPPED_STRING,
};

const GP_QUARTER_TICKS: u32 = 960;
const GP_SIXTEENTH_TICKS: u32 = 240; // 1 Rabit plain space = 1/4 of a quarter note
const CANDIDATE_SUBDIVS: &[u8] = &[1, 2, 3, 4, 6]; // All divide Rabit's 48 ticks/space evenly
const MOD_VIBRATO_NORMAL: u16 = 64;
const MOD_VIBRATO_WIDE: u16 = 88;

pub const SUPPORTED_GP_EXTENSIONS: &[&str] = &["gp3", "gp4", "gp5", "gpx", "gp"];

pub fn is_supported_gp_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_GP_EXTENSIONS.contains(&lower.as_str())
}

#[derive(Debug)]
pub struct GpImportResult {
    pub song: Song,
    pub warnings: Vec<String>,
    pub format_label: String,
}

#[derive(Clone, Copy)]
enum GpFormat {
    Gp3,
    Gp4,
    Gp5,
    Gpx,
    Gp,
}

impl GpFormat {
    fn label(self) -> &'static str {
        match self {
            Self::Gp3 => "Guitar Pro 3 (.gp3)",
            Self::Gp4 => "Guitar Pro 4 (.gp4)",
            Self::Gp5 => "Guitar Pro 5 (.gp5)",
            Self::Gpx => "Guitar Pro 6 (.gpx)",
            Self::Gp => "Guitar Pro 7/8 (.gp)",
        }
    }

    fn is_legacy_binary(self) -> bool {
        matches!(self, Self::Gp3 | Self::Gp4 | Self::Gp5)
    }
}

fn detect_format(bytes: &[u8], ext_hint: &str) -> Option<GpFormat> {
    match ext_hint
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "gp3" => return Some(GpFormat::Gp3),
        "gp4" => return Some(GpFormat::Gp4),
        "gp5" => return Some(GpFormat::Gp5),
        "gpx" => return Some(GpFormat::Gpx),
        "gp" => return Some(GpFormat::Gp),
        _ => {}
    }

    if bytes.starts_with(b"PK\x03\x04") {
        return Some(GpFormat::Gp);
    }
    if bytes.starts_with(b"BCFZ") || bytes.starts_with(b"BCFS") {
        return Some(GpFormat::Gpx);
    }
    if bytes.len() >= 25 {
        let header = &bytes[1..bytes.len().min(31)];
        if let Ok(s) = std::str::from_utf8(header) {
            if s.contains("v3.") {
                return Some(GpFormat::Gp3);
            }
            if s.contains("v4.") {
                return Some(GpFormat::Gp4);
            }
            if s.contains("v5.") {
                return Some(GpFormat::Gp5);
            }
        }
    }
    None
}

pub fn import_guitarpro_file(path: &Path) -> Result<GpImportResult, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Guitar Pro");
    let mut res = import_guitarpro_bytes(&bytes, ext)?;
    if res.song.metadata.title.trim().is_empty() {
        res.song.metadata.title = stem.to_string();
    }
    Ok(res)
}

pub fn import_guitarpro_bytes(bytes: &[u8], ext_hint: &str) -> Result<GpImportResult, String> {
    let fmt = detect_format(bytes, ext_hint).ok_or_else(|| {
        "Unrecognized Guitar Pro format. Expected .gp3, .gp4, .gp5, .gpx, or .gp.".to_string()
    })?;

    let mut gp = GpSong::default();
    let parse_res = match fmt {
        GpFormat::Gp3 => gp.read_gp3(bytes),
        GpFormat::Gp4 => gp.read_gp4(bytes),
        GpFormat::Gp5 => gp.read_gp5(bytes),
        GpFormat::Gpx => gp.read_gpx(bytes),
        GpFormat::Gp => gp.read_gp(bytes),
    };
    if let Err(err) = parse_res {
        return Err(format!("Failed to parse {}: {err}", fmt.label()));
    }

    let format_label = if gp.version.data.trim().is_empty() {
        fmt.label().to_string()
    } else {
        format!("{} ({})", fmt.label(), gp.version.data.trim())
    };

    let (song, warnings) = convert_gp_song(&gp, fmt);
    Ok(GpImportResult {
        song,
        warnings,
        format_label,
    })
}

fn duration_ticks(dur: &GpDuration) -> u32 {
    let denom = dur.value.max(1) as f64;
    let mut ticks = (GP_QUARTER_TICKS as f64 * 4.0) / denom;
    if dur.double_dotted {
        ticks *= 1.75;
    } else if dur.dotted {
        ticks *= 1.5;
    }
    let enters = dur.tuplet_enters.max(1) as f64;
    let times = dur.tuplet_times.max(1) as f64;
    if dur.tuplet_enters > 0
        && dur.tuplet_times > 0
        && (dur.tuplet_enters != 1 || dur.tuplet_times != 1)
    {
        ticks = ticks * times / enters;
    }
    ticks.round().max(1.0) as u32
}

fn note_duration_percent(pct: f32) -> f64 {
    if pct.is_finite() && pct > 0.01 {
        pct.clamp(0.05, 1.0) as f64
    } else {
        1.0
    }
}

fn measure_length_ticks(header: &MeasureHeader) -> u32 {
    let num = header.time_signature.numerator.max(1) as u32;
    let den = header.time_signature.denominator.value.max(1) as u32;
    ((num * GP_QUARTER_TICKS * 4) / den).max(GP_SIXTEENTH_TICKS)
}

fn gp_level_to_midi(level: i8, is_legacy: bool) -> u8 {
    let clamped = level.clamp(0, 127) as u8;
    if is_legacy && clamped <= 16 {
        (clamped.saturating_mul(8)).min(127)
    } else {
        clamped
    }
}

fn gp_u8_level_to_midi(level: u8, is_legacy: bool) -> u8 {
    let clamped = level.min(127);
    if is_legacy && clamped <= 16 {
        (clamped.saturating_mul(8)).min(127)
    } else {
        clamped
    }
}

fn format_gp_color_opt(color: i32) -> Option<String> {
    let rgb = (color as u32) & 0x00FF_FFFF;
    if rgb == 0 {
        return None;
    }
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn is_drum_track(gp: &GpSong, gt: &GpTrack) -> bool {
    if gt.percussion_track {
        return true;
    }
    gp.channels
        .get(gt.channel_index)
        .is_some_and(|ch| ch.midi_channel() == 9)
}

fn map_note_effect(note: &guitarpro::Note, beat_vibrato: bool, slap: &SlapEffect) -> u8 {
    let eff = &note.effect;
    if eff.hammer {
        return 0x68; // 'h' Hammer On / Pull Off
    }
    if eff.bend.is_some() {
        return 0x62; // 'b' Bend
    }
    for slide in &eff.slides {
        match slide {
            SlideType::IntoFromBelow
            | SlideType::ShiftSlideTo
            | SlideType::LegatoSlideTo
            | SlideType::OutUpWards => return 0x2F, // '/'
            SlideType::IntoFromAbove | SlideType::OutDownwards => return 0x5C, // '\'
            SlideType::None => {}
        }
    }
    if eff.harmonic.is_some() {
        return 0x3C; // '<' Harmonic
    }
    if eff.vibrato || beat_vibrato {
        return 0x7E; // '~' Vibrato
    }
    if eff.tremolo_picking.is_some() {
        return 0x7B; // '{' Tremolo
    }
    match slap {
        SlapEffect::Tapping => return 0x74, // 't' Tap
        SlapEffect::Slapping | SlapEffect::Popping => return 0x73, // 's' Slap
        SlapEffect::None => {}
    }
    if eff.ghost_note || note.velocity < 70 {
        return 0x28; // '(' Soft
    }
    0
}

/// Converts a Guitar Pro `BendEffect` into `(abs_tick, cents)` events.
/// `BendPoint.position` spans `0..=12` across `[start_tick, start_tick + dur_ticks]`,
/// and `BendPoint.value` is in quarter tones (`1 unit = 50 cents`, `4 units = 200 cents`).
fn collect_bend_points_ticks(
    bend: &BendEffect,
    start_tick: u32,
    dur_ticks: u32,
) -> Vec<(u32, i16)> {
    if bend.points.is_empty() {
        return Vec::new();
    }
    let max_pos = bend.max_position.max(BEND_EFFECT_MAX_POSITION).max(1) as f64;
    let mut out: Vec<(u32, i16)> = Vec::with_capacity(bend.points.len());
    for bp in &bend.points {
        let frac = (bp.position as f64 / max_pos).clamp(0.0, 1.0);
        let t = start_tick.saturating_add((dur_ticks as f64 * frac).round() as u32);
        // Quarter tones -> cents (1 quarter tone = 50 cents)
        let cents = ((bp.value as i32) * 50).clamp(-2400, 2400) as i16;
        if let Some(last) = out.last_mut() {
            if last.0 == t {
                last.1 = cents;
                continue;
            }
        }
        out.push((t, cents));
    }
    out
}

fn choose_slot_subdiv(in_slot_offsets: &[u32]) -> (u8, bool) {
    if in_slot_offsets.is_empty() {
        return (1, false);
    }
    for &sub in CANDIDATE_SUBDIVS {
        let step = GP_SIXTEENTH_TICKS / (sub as u32);
        let ok = in_slot_offsets.iter().all(|&off| {
            let rem = off % step;
            rem <= 2 || step.saturating_sub(rem) <= 2
        });
        if ok {
            return (sub, false);
        }
    }
    (6, true)
}

/// Per-track mapping between GP tick positions and Rabit track-space indices
/// using per-plain-space `AtrRatio { den: 1, num: subdiv }` subdivisions.
/// Keeping grids per-track ensures only tracks that actually need extra resolution
/// carry ATR regions, while every track sums to `total_plain` exact 16th-note slots.
struct TrackTimeGrid {
    total_plain: usize,
    total_track_spaces: usize,
    plain_to_first_track: Vec<usize>,
    slot_subdivs: Vec<u8>,
    space_atrs: Vec<Option<AtrRatio>>,
}

impl TrackTimeGrid {
    fn from_slot_offsets(slot_offsets: &[Vec<u32>]) -> (Self, usize) {
        let total_plain = slot_offsets.len().max(1);
        let mut slot_subdivs = Vec::with_capacity(total_plain);
        let mut plain_to_first_track = Vec::with_capacity(total_plain);
        let mut space_atrs = Vec::new();
        let mut quantized = 0usize;

        for offsets in slot_offsets {
            let (sub, approx) = choose_slot_subdiv(offsets);
            if approx {
                quantized += 1;
            }
            plain_to_first_track.push(space_atrs.len());
            slot_subdivs.push(sub);
            let atr = if sub > 1 {
                Some(AtrRatio { den: 1, num: sub })
            } else {
                None
            };
            for _ in 0..sub {
                space_atrs.push(atr);
            }
        }

        let total_track_spaces = space_atrs.len().max(1);
        (
            Self {
                total_plain,
                total_track_spaces,
                plain_to_first_track,
                slot_subdivs,
                space_atrs,
            },
            quantized,
        )
    }

    fn tick_to_track_space(&self, abs_tick: u32) -> usize {
        if self.total_track_spaces == 0 {
            return 0;
        }
        let plain_idx = (abs_tick / GP_SIXTEENTH_TICKS) as usize;
        if plain_idx >= self.total_plain {
            return self.total_track_spaces.saturating_sub(1);
        }
        let rem_ticks = abs_tick - (plain_idx as u32) * GP_SIXTEENTH_TICKS;
        let sub = self.slot_subdivs[plain_idx] as u32;
        let frac_idx = ((rem_ticks as f64 * sub as f64) / (GP_SIXTEENTH_TICKS as f64)).round() as u32;
        let raw = self.plain_to_first_track[plain_idx] + frac_idx as usize;
        raw.min(self.total_track_spaces.saturating_sub(1))
    }
}

/// Collapses any subdivided plain slot whose extra sub-spaces (`1..sub`) ended up empty
/// back into a single plain space (`atr: None`), keeping `sum(atr.factor()) == total_plain`.
fn collapse_empty_atr_slots(tr: &mut Track, grid: &TrackTimeGrid) {
    let mut new_spaces = Vec::with_capacity(grid.total_track_spaces);
    let mut new_fx: BTreeMap<usize, Vec<TrackEffectChange>> = BTreeMap::new();
    let mut changed = false;

    for p in 0..grid.total_plain {
        let base = grid.plain_to_first_track[p];
        let sub = grid.slot_subdivs[p] as usize;
        if sub <= 1 {
            if let Some(sp) = tr.spaces.get(base) {
                let new_idx = new_spaces.len();
                if let Some(evs) = tr.track_effects.get(&base) {
                    new_fx.insert(new_idx, evs.clone());
                }
                new_spaces.push(sp.clone());
            }
            continue;
        }

        let extra_empty = (1..sub).all(|off| {
            let idx = base + off;
            let sp_empty = tr.spaces.get(idx).is_none_or(|sp| {
                sp.notes.iter().all(|&n| n == 0)
                    && sp.effects.iter().all(|&e| e == 0)
                    && sp.top_text.is_none()
                    && sp.bottom_text.is_none()
            });
            sp_empty && !tr.track_effects.contains_key(&idx)
        });

        if extra_empty {
            changed = true;
            if let Some(mut sp) = tr.spaces.get(base).cloned() {
                sp.atr = None;
                let new_idx = new_spaces.len();
                if let Some(evs) = tr.track_effects.get(&base) {
                    new_fx.insert(new_idx, evs.clone());
                }
                new_spaces.push(sp);
            }
        } else {
            for off in 0..sub {
                let idx = base + off;
                if let Some(sp) = tr.spaces.get(idx) {
                    let new_idx = new_spaces.len();
                    if let Some(evs) = tr.track_effects.get(&idx) {
                        new_fx.insert(new_idx, evs.clone());
                    }
                    new_spaces.push(sp.clone());
                }
            }
        }
    }

    if changed {
        tr.spaces = new_spaces;
        tr.track_effects = new_fx;
    }
}

struct PendingNoteChain {
    ls: usize,
    start_space: usize,
    end_abs_tick: u32,
    let_ring: bool,
}

fn convert_track_setup(
    gp: &GpSong,
    gt: &GpTrack,
    total_spaces: usize,
    space_atrs: &[Option<AtrRatio>],
    uid: u64,
    is_legacy: bool,
    warnings: &mut Vec<String>,
) -> (Track, HashMap<i8, usize>, [i16; 8], bool) {
    let drum = is_drum_track(gp, gt);
    let raw_string_count = gt.strings.len();

    let kind = if drum {
        if raw_string_count > 6 {
            InstrumentKind::Drums8
        } else {
            InstrumentKind::Drums6
        }
    } else if gt.banjo_track {
        InstrumentKind::Banjo5
    } else {
        match raw_string_count {
            0..=4 => InstrumentKind::Bass4,
            5 => InstrumentKind::Bass5,
            6 => InstrumentKind::Guitar6,
            7 => InstrumentKind::Guitar7,
            _ => InstrumentKind::Guitar8,
        }
    };

    let mut tr = Track::new(kind, total_spaces, uid);
    for (sp, &atr) in tr.spaces.iter_mut().zip(space_atrs.iter()) {
        sp.atr = atr;
    }

    tr.is_drum = drum;
    tr.display_midi_notes = drum;
    tr.dont_let_ring = false;
    tr.ui_muted = gt.mute;
    tr.ui_solo = gt.solo;

    let ch = gp.channels.get(gt.channel_index);
    let prog = gt
        .midi_program_gpif
        .or_else(|| ch.map(|c| c.instrument))
        .unwrap_or(if drum { 0 } else { kind.default_program() as i32 })
        .clamp(0, 127) as u8;
    tr.clean_program = prog;
    tr.muted_program = prog;

    if let Some(c) = ch {
        tr.volume = gp_level_to_midi(c.volume, is_legacy);
        tr.pan = gp_level_to_midi(c.balance, is_legacy);
        tr.chorus = gp_level_to_midi(c.chorus, is_legacy);
        tr.reverb = gp_level_to_midi(c.reverb, is_legacy);
        tr.midi_bank = c.bank.min(127);
    }
    tr.midi_channel_cfg = if drum { 9 } else { -1 };

    let transpose_total = gt
        .transpose_chromatic
        .saturating_add(gt.transpose_octave.saturating_mul(12));
    tr.transpose_half_steps = transpose_total.clamp(-64, 64) as i8;

    let name = gt.name.trim();
    if !name.is_empty() {
        tr.ext_title = Some(name.to_string());
    }
    tr.ext_color = format_gp_color_opt(gt.color);
    if gt.offset > 0 {
        tr.capo = Some(gt.offset.min(24) as u8);
    }

    let mut gp_str_to_ls: HashMap<i8, usize> = HashMap::new();
    let mut open_midis = [0i16; 8];
    let max_strings = tr.string_count as usize;

    if drum {
        // Rabit drum tracks have open_string_midi(ls) == 0 on every row, so fret == GM drum key.
        for (idx, &(gp_num, _)) in gt.strings.iter().enumerate() {
            gp_str_to_ls.insert(gp_num, idx.min(max_strings.saturating_sub(1)));
        }
    } else if !gt.strings.is_empty() {
        // GP3–5 store strings high->low; GP6–8 store low->high.
        // Sorting ascending by open MIDI pitch always maps ls=0 to the lowest string in Rabit.
        let mut sorted: Vec<(i8, i8)> = gt.strings.clone();
        sorted.sort_by_key(|&(_, pitch)| pitch);
        if sorted.len() > 8 {
            warnings.push(format!(
                "Track \"{}\": has {} strings; Rabit supports at most 8 (keeping the lowest 8).",
                if name.is_empty() { "Untitled" } else { name },
                sorted.len()
            ));
            sorted.truncate(8);
        }
        tr.string_count = sorted.len().clamp(1, 8) as u8;
        tr.tuning = [0; 8];
        for (ls, (gp_num, open_midi)) in sorted.into_iter().enumerate() {
            let base = OPEN_STRING_TO_MIDI_NOTE[ls];
            let offset = (open_midi as i16 - base).clamp(-128, 127) as i8;
            tr.tuning[ls] = offset;
            open_midis[ls] = open_midi as i16;
            gp_str_to_ls.insert(gp_num, ls);
        }
    } else {
        for ls in 0..max_strings {
            open_midis[ls] = OPEN_STRING_TO_MIDI_NOTE[ls] + tr.tuning[ls] as i16;
        }
    }

    (tr, gp_str_to_ls, open_midis, drum)
}

fn push_track_fx(tr: &mut Track, space: usize, id: u16, value: u16) {
    let entry = tr.track_effects.entry(space).or_default();
    if let Some(existing) = entry.iter_mut().find(|e| e.id == id) {
        existing.value = value;
    } else {
        entry.push(TrackEffectChange { id, value });
    }
}

fn apply_mix_table_change(
    mtc: &MixTableChange,
    tr: &mut Track,
    track_idx: usize,
    track_space: usize,
    abs_tick: u32,
    is_legacy: bool,
    tempo_events: &mut BTreeMap<u32, u16>,
) {
    if let Some(ref item) = mtc.instrument {
        let prog = (item.value & 0x7F) as u16;
        push_track_fx(tr, track_space, track_fx::INSTRUMENT, prog);
    }
    if let Some(ref item) = mtc.volume {
        push_track_fx(
            tr,
            track_space,
            track_fx::VOLUME,
            gp_u8_level_to_midi(item.value, is_legacy) as u16,
        );
    }
    if let Some(ref item) = mtc.balance {
        push_track_fx(
            tr,
            track_space,
            track_fx::PAN,
            gp_u8_level_to_midi(item.value, is_legacy) as u16,
        );
    }
    if let Some(ref item) = mtc.chorus {
        push_track_fx(
            tr,
            track_space,
            track_fx::CHORUS,
            gp_u8_level_to_midi(item.value, is_legacy) as u16,
        );
    }
    if let Some(ref item) = mtc.reverb {
        push_track_fx(
            tr,
            track_space,
            track_fx::REVERB,
            gp_u8_level_to_midi(item.value, is_legacy) as u16,
        );
    }
    if let Some(ref item) = mtc.tempo {
        let bpm = (item.value as u16).clamp(30, 500);
        if track_idx == 0 || !tempo_events.contains_key(&abs_tick) {
            tempo_events.insert(abs_tick, bpm);
        }
    }
}

fn find_best_free_string(
    sp: &TrackSpace,
    max_strings: usize,
    open_midis: &[i16; 8],
    preferred_ls: usize,
    target_midi: i16,
) -> Option<(usize, u8)> {
    if sp.notes[preferred_ls] == 0 {
        let fret = (target_midi - open_midis[preferred_ls]).clamp(0, 127) as u8;
        return Some((preferred_ls, fret));
    }
    let mut best: Option<(usize, u8)> = None;
    for ls in 0..max_strings {
        if sp.notes[ls] != 0 {
            continue;
        }
        let fret = target_midi - open_midis[ls];
        if (0..=24).contains(&fret) {
            let f = fret as u8;
            if best.is_none_or(|(_, best_f)| f < best_f) {
                best = Some((ls, f));
            }
        }
    }
    best
}

fn has_same_midi_at_space(
    sp: &TrackSpace,
    max_strings: usize,
    open_midis: &[i16; 8],
    target_midi: i16,
) -> bool {
    for ls in 0..max_strings {
        let n = sp.notes[ls];
        if n >= 0x80 {
            let midi = open_midis[ls] + (n - 0x80) as i16;
            if midi == target_midi {
                return true;
            }
        }
    }
    false
}

fn record_slot_tick(slot_offsets: &mut [Vec<u32>], total_ticks: u32, t: u32) {
    if t >= total_ticks {
        return;
    }
    let p = (t / GP_SIXTEENTH_TICKS) as usize;
    if p < slot_offsets.len() {
        let rem = t - (p as u32) * GP_SIXTEENTH_TICKS;
        if rem > 2 && GP_SIXTEENTH_TICKS.saturating_sub(rem) > 2 {
            slot_offsets[p].push(rem);
        }
    }
}

fn convert_gp_song(gp: &GpSong, fmt: GpFormat) -> (Song, Vec<String>) {
    let mut warnings = Vec::new();
    let is_legacy = fmt.is_legacy_binary();

    let track_count = gp.tracks.len().min(MAX_RABIT_TRACKS);
    if gp.tracks.len() > MAX_RABIT_TRACKS {
        warnings.push(format!(
            "Song has {} tracks; Rabit supports at most {MAX_RABIT_TRACKS}. Skipped the last {} track(s).",
            gp.tracks.len(),
            gp.tracks.len() - MAX_RABIT_TRACKS
        ));
    }

    let measure_count = gp
        .measure_headers
        .len()
        .max(
            gp.tracks
                .iter()
                .take(track_count)
                .map(|t| t.measures.len())
                .max()
                .unwrap_or(0),
        )
        .max(1);

    // Pass 1: compute exact measure start ticks and plain-space count (240 GP ticks = 1 plain space).
    let mut bar_start_plain: Vec<usize> = Vec::with_capacity(measure_count);
    let mut bar_start_tick: Vec<u32> = Vec::with_capacity(measure_count);
    let mut bar_len_ticks: Vec<u32> = Vec::with_capacity(measure_count);
    let mut cursor_plain = 0usize;
    let mut cursor_tick = 0u32;

    for m_idx in 0..measure_count {
        let len_ticks = gp
            .measure_headers
            .get(m_idx)
            .map_or(GP_QUARTER_TICKS * 4, measure_length_ticks);
        let plain_in_bar =
            ((len_ticks + GP_SIXTEENTH_TICKS / 2) / GP_SIXTEENTH_TICKS).max(1) as usize;
        bar_start_plain.push(cursor_plain);
        bar_start_tick.push(cursor_tick);
        bar_len_ticks.push(len_ticks);
        cursor_plain += plain_in_bar;
        cursor_tick = cursor_tick.saturating_add(plain_in_bar as u32 * GP_SIXTEENTH_TICKS);
    }

    let total_plain = cursor_plain.max(1);
    let total_ticks = cursor_tick.max(GP_SIXTEENTH_TICKS);

    // Build bar lines, sections, and collect header + mix-table tempo changes.
    let mut bar_lines = BTreeMap::new();
    let mut sections = Vec::new();
    let mut tempo_events: BTreeMap<u32, u16> = BTreeMap::new();
    let initial_tempo = if gp.tempo > 0 {
        (gp.tempo as u16).clamp(30, 500)
    } else {
        gp.measure_headers
            .first()
            .map(|h| h.tempo)
            .filter(|&t| t > 0)
            .map_or(120, |t| (t as u16).clamp(30, 500))
    };
    let mut prev_header_tempo = initial_tempo as i32;

    for m_idx in 0..measure_count {
        let start_plain = bar_start_plain[m_idx];
        let mut bl = BarLine::default();
        if let Some(h) = gp.measure_headers.get(m_idx) {
            bl.is_double_bar = h.double_bar;
            bl.is_open_repeat = h.repeat_open;
            if h.repeat_close > 0 {
                bl.is_close_repeat = true;
                bl.repeat_count = (h.repeat_close as u8).clamp(1, 99);
            }
            if let Some(ref marker) = h.marker {
                let title = marker.title.trim();
                if !title.is_empty() {
                    sections.push(SongSection {
                        space: start_plain,
                        name: title.to_string(),
                        color: format_gp_color_opt(marker.color),
                    });
                }
            }
            if h.tempo > 0 && h.tempo != prev_header_tempo {
                let bpm = (h.tempo as u16).clamp(30, 500);
                if m_idx > 0 {
                    tempo_events.insert(bar_start_tick[m_idx], bpm);
                }
                prev_header_tempo = h.tempo;
            }
        }
        bar_lines.insert(start_plain, bl);
    }
    bar_lines.insert(total_plain, BarLine::default());

    // Pre-scan mix-table tempo changes across all tracks so track 0's grid covers them accurately.
    for (t_idx, gt) in gp.tracks.iter().take(track_count).enumerate() {
        for (m_idx, measure) in gt.measures.iter().enumerate() {
            if m_idx >= measure_count {
                break;
            }
            let bar_t = bar_start_tick[m_idx];
            let bar_limit = bar_t.saturating_add(bar_len_ticks[m_idx]);
            for voice in &measure.voices {
                let mut offset_ticks = 0u32;
                for beat in &voice.beats {
                    let dur_t = duration_ticks(&beat.duration);
                    if let Some(ref mtc) = beat.effect.mix_table_change {
                        if let Some(ref item) = mtc.tempo {
                            let abs_t = bar_t.saturating_add(offset_ticks).min(bar_limit);
                            let bpm = (item.value as u16).clamp(30, 500);
                            if t_idx == 0 || !tempo_events.contains_key(&abs_t) {
                                tempo_events.insert(abs_t, bpm);
                            }
                        }
                    }
                    offset_ticks = offset_ticks.saturating_add(dur_t);
                }
            }
        }
    }

    // Pass 2: convert each track with its OWN minimal ATR grid, tie chains, stop markers,
    // pitch bend curves (`track_fx::PITCH_BEND`), vibrato (`track_fx::MODULATION`), and cleanup.
    let mut tracks = Vec::with_capacity(track_count.max(1));
    let mut quantized_slots = 0usize;
    let mut note_collisions = 0usize;
    let mut unmapped_palm_mutes = 0usize;
    let mut unmapped_trills = 0usize;
    let mut unmapped_graces = 0usize;
    let mut drum_tracks_all_zero = Vec::new();
    let mut has_any_alternate_endings = false;
    let mut has_any_directions = false;

    for h in &gp.measure_headers {
        if h.repeat_alternative != 0 {
            has_any_alternate_endings = true;
        }
        if !h.directions.is_empty() {
            has_any_directions = true;
        }
    }

    for (t_idx, gt) in gp.tracks.iter().take(track_count).enumerate() {
        let drum = is_drum_track(gp, gt);

        // Compute per-track slot offsets ONLY from this track's own beats, stops, bends, and FX.
        let mut slot_offsets: Vec<Vec<u32>> = vec![Vec::new(); total_plain];
        if t_idx == 0 {
            for &abs_t in tempo_events.keys() {
                record_slot_tick(&mut slot_offsets, total_ticks, abs_t);
            }
        }
        for (m_idx, measure) in gt.measures.iter().enumerate() {
            if m_idx >= measure_count {
                break;
            }
            let b_start = bar_start_tick[m_idx];
            let bar_limit = b_start.saturating_add(bar_len_ticks[m_idx]);
            for voice in &measure.voices {
                let mut offset_ticks = 0u32;
                for beat in &voice.beats {
                    let dur_t = duration_ticks(&beat.duration);
                    let abs_t = b_start.saturating_add(offset_ticks).min(bar_limit);
                    if beat.effect.mix_table_change.is_some()
                        || beat.effect.stroke.direction != BeatStrokeDirection::None
                    {
                        record_slot_tick(&mut slot_offsets, total_ticks, abs_t);
                    }
                    if let Some(ref trem) = beat.effect.tremolo_bar {
                        for (bt, _) in collect_bend_points_ticks(trem, abs_t, dur_t) {
                            record_slot_tick(&mut slot_offsets, total_ticks, bt);
                        }
                    }
                    if beat.status != BeatStatus::Empty && !beat.notes.is_empty() {
                        record_slot_tick(&mut slot_offsets, total_ticks, abs_t);
                        if !drum {
                            for note in &beat.notes {
                                let pct = note_duration_percent(note.duration_percent);
                                let mut eff_dur =
                                    ((dur_t as f64) * pct).round().max(1.0) as u32;
                                if note.effect.staccato {
                                    eff_dur = (eff_dur / 2).max(1);
                                }
                                if !note.effect.let_ring && !gt.settings.auto_let_ring {
                                    record_slot_tick(
                                        &mut slot_offsets,
                                        total_ticks,
                                        abs_t.saturating_add(eff_dur),
                                    );
                                }
                                if let Some(ref bend) = note.effect.bend {
                                    for (bt, _) in collect_bend_points_ticks(bend, abs_t, eff_dur) {
                                        record_slot_tick(&mut slot_offsets, total_ticks, bt);
                                    }
                                }
                            }
                        }
                    }
                    offset_ticks = offset_ticks.saturating_add(dur_t);
                }
            }
        }

        let (grid, tr_quant) = TrackTimeGrid::from_slot_offsets(&slot_offsets);
        quantized_slots += tr_quant;

        let (mut tr, gp_str_to_ls, open_midis, _) = convert_track_setup(
            gp,
            gt,
            grid.total_track_spaces,
            &grid.space_atrs,
            (t_idx + 1) as u64,
            is_legacy,
            &mut warnings,
        );
        let max_strings = tr.string_count as usize;
        let auto_let_ring = gt.settings.auto_let_ring;
        let mut drum_note_count = 0usize;
        let mut drum_nonzero_count = 0usize;

        let max_voices = gt
            .measures
            .iter()
            .take(measure_count)
            .map(|m| m.voices.len())
            .max()
            .unwrap_or(0);

        let mut pending_stops: Vec<(usize, usize, usize)> = Vec::new(); // (ls, start_space, stop_space)
        let mut pitch_bend_events: BTreeMap<usize, i16> = BTreeMap::new();
        let mut mod_events: BTreeMap<usize, u16> = BTreeMap::new();

        for v_idx in 0..max_voices {
            let mut active_chains: HashMap<i8, PendingNoteChain> = HashMap::new();

            for m_idx in 0..measure_count {
                let Some(measure) = gt.measures.get(m_idx) else {
                    continue;
                };
                let Some(voice) = measure.voices.get(v_idx) else {
                    continue;
                };
                let bar_t = bar_start_tick[m_idx];
                let bar_limit = bar_t.saturating_add(bar_len_ticks[m_idx]);
                let mut offset_ticks = 0u32;

                for beat in &voice.beats {
                    let dur_t = duration_ticks(&beat.duration);
                    let abs_tick = bar_t.saturating_add(offset_ticks).min(bar_limit);
                    let abs_space = grid.tick_to_track_space(abs_tick);

                    if v_idx == 0 {
                        match beat.effect.stroke.direction {
                            BeatStrokeDirection::Down => {
                                push_track_fx(&mut tr, abs_space, track_fx::STROKE_DOWN, 1);
                            }
                            BeatStrokeDirection::Up => {
                                push_track_fx(&mut tr, abs_space, track_fx::STROKE_UP, 1);
                            }
                            BeatStrokeDirection::None => {}
                        }
                    }

                    if let Some(ref mtc) = beat.effect.mix_table_change {
                        apply_mix_table_change(
                            mtc,
                            &mut tr,
                            t_idx,
                            abs_space,
                            abs_tick,
                            is_legacy,
                            &mut tempo_events,
                        );
                    }

                    // Beat-level tremolo bar (maps to PITCH_BEND)
                    if !drum && v_idx == 0 {
                        if let Some(ref trem) = beat.effect.tremolo_bar {
                            for (bt, cents) in collect_bend_points_ticks(trem, abs_tick, dur_t) {
                                pitch_bend_events.insert(grid.tick_to_track_space(bt), cents);
                            }
                        }
                    }

                    if beat.status != BeatStatus::Rest && beat.status != BeatStatus::Empty {
                        let mut beat_has_bend = beat.effect.tremolo_bar.is_some();
                        let mut beat_mod_level: u16 = if beat.effect.vibrato {
                            MOD_VIBRATO_WIDE
                        } else {
                            0
                        };
                        let mut beat_max_end_tick = abs_tick;
                        let mut beat_is_all_ties = true;

                        for note in &beat.notes {
                            if note.kind == NoteType::Rest {
                                continue;
                            }

                            let pct = note_duration_percent(note.duration_percent);
                            let mut eff_dur = ((dur_t as f64) * pct).round().max(1.0) as u32;
                            if note.effect.staccato {
                                eff_dur = (eff_dur / 2).max(1);
                            }
                            let end_abs_tick = abs_tick.saturating_add(eff_dur);
                            beat_max_end_tick = beat_max_end_tick.max(end_abs_tick);

                            if note.effect.vibrato && beat_mod_level < MOD_VIBRATO_NORMAL {
                                beat_mod_level = MOD_VIBRATO_NORMAL;
                            }

                            // Pitch bend curve (note bends take priority over neutral reset)
                            if !drum {
                                if let Some(ref bend) = note.effect.bend {
                                    let pts = collect_bend_points_ticks(bend, abs_tick, eff_dur);
                                    if !pts.is_empty() {
                                        beat_has_bend = true;
                                        for (bt, cents) in pts {
                                            pitch_bend_events
                                                .insert(grid.tick_to_track_space(bt), cents);
                                        }
                                    }
                                }
                            }

                            // Tie continuation: extend active chain instead of re-striking
                            if note.kind == NoteType::Tie {
                                if let Some(chain) = active_chains.get_mut(&note.string) {
                                    chain.end_abs_tick = end_abs_tick;
                                    chain.let_ring |= note.effect.let_ring;
                                }
                                continue;
                            }
                            beat_is_all_ties = false;

                            // Flush any previous ringing chain on the same GP string
                            if let Some(prev) = active_chains.remove(&note.string) {
                                if !drum && !prev.let_ring {
                                    let stop_sp = grid.tick_to_track_space(prev.end_abs_tick);
                                    if stop_sp > prev.start_space && stop_sp < abs_space {
                                        pending_stops.push((prev.ls, prev.start_space, stop_sp));
                                    }
                                }
                            }

                            let mut pref_ls = gp_str_to_ls
                                .get(&note.string)
                                .copied()
                                .unwrap_or_else(|| {
                                    let idx = (note.string.max(1) - 1) as usize;
                                    idx.min(max_strings.saturating_sub(1))
                                });
                            if pref_ls >= max_strings {
                                pref_ls = max_strings.saturating_sub(1);
                            }

                            if note.kind == NoteType::Dead {
                                if let Some(sp) = tr.spaces.get_mut(abs_space) {
                                    if sp.notes[pref_ls] == 0 {
                                        sp.notes[pref_ls] = MUTED_STRING;
                                    }
                                }
                                continue;
                            }

                            let raw_val = note.value.clamp(0, 127) as u8;
                            if drum {
                                drum_note_count += 1;
                                if raw_val > 0 {
                                    drum_nonzero_count += 1;
                                }
                                if let Some(sp) = tr.spaces.get_mut(abs_space) {
                                    let encoded = 0x80u8.saturating_add(raw_val);
                                    if sp.notes[pref_ls] == encoded {
                                        // duplicate drum hit on same space
                                    } else if sp.notes[pref_ls] == 0 {
                                        sp.notes[pref_ls] = encoded;
                                    } else if let Some(free_ls) =
                                        (0..max_strings).find(|&s| sp.notes[s] == 0)
                                    {
                                        sp.notes[free_ls] = encoded;
                                    } else {
                                        note_collisions += 1;
                                    }
                                }
                            } else {
                                let target_midi = open_midis[pref_ls] + raw_val as i16;
                                let placed = tr.spaces.get_mut(abs_space).and_then(|sp| {
                                    if has_same_midi_at_space(
                                        sp,
                                        max_strings,
                                        &open_midis,
                                        target_midi,
                                    ) {
                                        return Some(None); // Unison duplicate, skip silently
                                    }
                                    let (ls, fret) = find_best_free_string(
                                        sp,
                                        max_strings,
                                        &open_midis,
                                        pref_ls,
                                        target_midi,
                                    )?;
                                    sp.notes[ls] = 0x80u8.saturating_add(fret.min(127));
                                    let eff_code = map_note_effect(
                                        note,
                                        beat.effect.vibrato,
                                        &beat.effect.slap_effect,
                                    );
                                    if eff_code != 0 {
                                        sp.effects[ls] = eff_code;
                                    }
                                    Some(Some(ls))
                                });

                                match placed {
                                    Some(Some(ls)) => {
                                        active_chains.insert(
                                            note.string,
                                            PendingNoteChain {
                                                ls,
                                                start_space: abs_space,
                                                end_abs_tick,
                                                let_ring: note.effect.let_ring || auto_let_ring,
                                            },
                                        );
                                    }
                                    Some(None) => {}
                                    None => {
                                        note_collisions += 1;
                                    }
                                }
                            }

                            if note.effect.palm_mute {
                                unmapped_palm_mutes += 1;
                            }
                            if note.effect.trill.is_some() {
                                unmapped_trills += 1;
                            }
                            if note.effect.grace.is_some() {
                                unmapped_graces += 1;
                            }
                        }

                        // Record neutral pitch-bend reset marker at the start of non-bent, non-tied beats
                        // (filtered down below so we only emit resets when bend was actually active).
                        if !drum && v_idx == 0 && !beat_has_bend && !beat_is_all_ties {
                            pitch_bend_events.entry(abs_space).or_insert(0);
                        }
                        if !drum && v_idx == 0 {
                            if beat_mod_level > 0 {
                                let entry = mod_events.entry(abs_space).or_insert(0);
                                *entry = (*entry).max(beat_mod_level);
                                let end_sp = grid.tick_to_track_space(beat_max_end_tick);
                                if end_sp > abs_space {
                                    mod_events.entry(end_sp).or_insert(0);
                                }
                            } else if !beat_is_all_ties {
                                mod_events.entry(abs_space).or_insert(0);
                            }
                        }
                    } else if !drum && v_idx == 0 && beat.status == BeatStatus::Rest {
                        // Reset active pitch bend / modulation when entering a rest
                        pitch_bend_events.entry(abs_space).or_insert(0);
                        mod_events.entry(abs_space).or_insert(0);
                    }

                    offset_ticks = offset_ticks.saturating_add(dur_t);
                }
            }

            // Flush any remaining active chains at end of song/voice
            if !drum {
                for chain in active_chains.into_values() {
                    if !chain.let_ring {
                        let stop_sp = grid
                            .tick_to_track_space(chain.end_abs_tick)
                            .min(grid.total_track_spaces.saturating_sub(1));
                        if stop_sp > chain.start_space {
                            pending_stops.push((chain.ls, chain.start_space, stop_sp));
                        }
                    }
                }
            }
        }

        // Emit deduplicated PITCH_BEND transitions (only changes from the previous state)
        if !drum {
            let mut cur_bend: i16 = 0;
            for (sp_idx, cents) in pitch_bend_events {
                if cents != cur_bend {
                    push_track_fx(&mut tr, sp_idx, track_fx::PITCH_BEND, cents as u16);
                    cur_bend = cents;
                }
            }
            let mut cur_mod: u16 = 0;
            for (sp_idx, level) in mod_events {
                if level != cur_mod {
                    push_track_fx(&mut tr, sp_idx, track_fx::MODULATION, level.min(127));
                    cur_mod = level;
                }
            }
        }

        // Apply STOPPED_STRING (0x12) only where no newer note occurred on that string in the span.
        if !drum {
            for (ls, start_space, stop_space) in pending_stops {
                if ls >= max_strings || stop_space >= tr.spaces.len() || stop_space <= start_space {
                    continue;
                }
                let clear_until_stop = ((start_space + 1)..=stop_space)
                    .all(|sp_idx| tr.spaces[sp_idx].notes[ls] == 0);
                if clear_until_stop {
                    tr.spaces[stop_space].notes[ls] = STOPPED_STRING;
                }
            }
        }

        // Apply global tempo changes onto track 0 BEFORE collapsing unused ATR slots.
        if t_idx == 0 {
            for (&abs_tick, &bpm) in &tempo_events {
                let sp_idx = grid.tick_to_track_space(abs_tick);
                push_track_fx(&mut tr, sp_idx, track_fx::TEMPO, bpm);
            }
        }

        // Collapse any subdivided plain slot whose extra sub-slots stayed empty.
        collapse_empty_atr_slots(&mut tr, &grid);

        if drum && drum_note_count > 0 && drum_nonzero_count == 0 && !is_legacy {
            let label = tr
                .ext_title
                .clone()
                .unwrap_or_else(|| format!("Track {}", t_idx + 1));
            drum_tracks_all_zero.push(label);
        }

        tracks.push(tr);
    }

    if tracks.is_empty() {
        let mut fallback = Track::new(InstrumentKind::Guitar6, total_plain, 1);
        for (&abs_tick, &bpm) in &tempo_events {
            let sp_idx = (abs_tick / GP_SIXTEENTH_TICKS) as usize;
            let sp_idx = sp_idx.min(total_plain.saturating_sub(1));
            push_track_fx(&mut fallback, sp_idx, track_fx::TEMPO, bpm);
        }
        tracks.push(fallback);
    }

    // Metadata
    let mut metadata = Metadata::default();
    metadata.title = gp.name.trim().to_string();
    metadata.artist = gp.artist.trim().to_string();
    metadata.album = gp.album.trim().to_string();
    metadata.transcribed_by = [gp.transcriber.trim(), gp.author.trim(), gp.writer.trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();

    let mut comment_parts: Vec<String> = Vec::new();
    for part in [
        gp.subtitle.trim(),
        gp.words.trim(),
        gp.instructions.trim(),
        gp.comments.trim(),
    ] {
        if !part.is_empty() {
            comment_parts.push(part.to_string());
        }
    }
    for n in &gp.notice {
        let t = n.trim();
        if !t.is_empty() {
            comment_parts.push(t.to_string());
        }
    }
    metadata.comment = comment_parts.join("\n");
    if !gp.copyright.trim().is_empty() {
        metadata.ext_meta.copyright = gp.copyright.trim().to_string();
    }
    if !gp.date.trim().is_empty() {
        metadata.ext_meta.year = gp.date.trim().to_string();
    }

    // Summary warnings for any lossy conversions
    if quantized_slots > 0 {
        warnings.push(format!(
            "{quantized_slots} 16th-note slot(s) had tuplets finer than 32nd-triplets and were snapped to the closest ATR sub-slot."
        ));
    }
    if note_collisions > 0 {
        warnings.push(format!(
            "{note_collisions} overlapping multi-voice note(s) exceeded available free strings and could not be placed."
        ));
    }
    if !drum_tracks_all_zero.is_empty() {
        warnings.push(format!(
            "Drum track(s) [{}] imported with key 0: guitarpro 0.6.3 does not yet decode GP6–8 drum Element/Variation MIDI mappings.",
            drum_tracks_all_zero.join(", ")
        ));
    }
    if has_any_alternate_endings {
        warnings.push(
            "Alternate repeat endings (voltas) are not supported in Rabit and were skipped."
                .to_string(),
        );
    }
    if has_any_directions {
        warnings.push(
            "Navigation directions (D.C., D.S., Coda, Fine) are not supported in Rabit and were skipped."
                .to_string(),
        );
    }

    let mut unmapped_fx = Vec::new();
    if unmapped_palm_mutes > 0 {
        unmapped_fx.push(format!("{unmapped_palm_mutes} palm mute"));
    }
    if unmapped_trills > 0 {
        unmapped_fx.push(format!("{unmapped_trills} trill"));
    }
    if unmapped_graces > 0 {
        unmapped_fx.push(format!("{unmapped_graces} grace"));
    }
    if !unmapped_fx.is_empty() {
        warnings.push(format!(
            "Unmapped Guitar Pro note articulations (no TabIt/Rabit string effect equivalent): {}.",
            unmapped_fx.join(", ")
        ));
    }

    let song = Song {
        version_number: 0x72,
        initial_tempo,
        metadata,
        bar_lines,
        plain_space_count: total_plain,
        tracks,
        sections,
        ext_integrity_status: crate::rbt_ext::IntegrityStatus::None,
        ext_warnings: Vec::new(),
        ext_schema_version: crate::rbt_ext::SCHEMA_VERSION,
        ext_unknown_top: serde_json::Map::new(),
    };

    (song, warnings)
}
