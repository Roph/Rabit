// Temporary allow until MIDI import & cross-track paste UI are wired in.
#![allow(dead_code)]

// midi2tab.rs
// Standalone MIDI-to-tablature and cross-track note-retargeting module
// built on `midly` and `crate::tbt`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

use crate::model::{
    BarLine, InstrumentKind, Metadata, Song, Track, TrackSpace, GM_INSTRUMENTS, MUTED_STRING,
    OPEN_STRING_TO_MIDI_NOTE,
};
use crate::tbt::write_tbt_file;

// ============================================================================
// Tunable Boundaries & Safety Limits (edit here as needed)
// ============================================================================

/// Clamp range for user-supplied transposition in semitones.
pub const MAX_TRANSPOSE_SEMITONES: i32 = 36;

/// Maximum chord candidate shapes kept per time group before DP optimization.
pub const MAX_SHAPE_CANDIDATES: usize = 96;

/// Default maximum number of grouped note events emitted.
pub const DEFAULT_MAX_EVENTS: usize = 2_000;

/// Hard upper cap on event groups to prevent excessive memory/CPU on huge files.
pub const HARD_MAX_EVENTS: usize = 100_000;

/// Hard upper cap on bars enumerated in Flow Mode to guard against huge/bad ticks.
pub const MAX_FLOW_BARS: usize = 200_000;

/// Maximum bars packed onto a single Flow Mode staff line.
pub const FLOW_MAX_BARS_PER_LINE: usize = 4;

/// Approximate character width budget per Flow Mode staff line.
pub const FLOW_MAX_LINE_WIDTH: usize = 180;

/// Minimum and maximum events per staff when Flow Mode is disabled.
pub const MIN_EVENTS_PER_STAFF: usize = 4;
pub const MAX_EVENTS_PER_STAFF: usize = 40;

/// Default fret bounds if not overridden.
pub const DEFAULT_MIN_FRET: i32 = 0;
pub const DEFAULT_MAX_FRET: i32 = 24;

/// Matches `tbt.rs` space resolution (192 ticks/beat, 48 ticks/space = 4 spaces/beat).
pub const TBT_TICKS_PER_BEAT: f64 = 192.0;
pub const TBT_TICKS_PER_SPACE: f64 = 48.0;

/// Maximum string slots supported in `.tbt` tracks (`v0x6b+`).
pub const MAX_TBT_STRINGS: usize = 8;

/// Maximum `.tbt` fret offset before `0x80 + fret` exceeds `u8::MAX` (`0xFF`).
pub const MAX_TBT_FRET: i32 = 127;

// ============================================================================
// Public Status Codes, Types & Entry Points
// ============================================================================

/// Numeric status codes returned to the host app:
/// - `0` (`Success`): All notes converted cleanly within fret bounds.
/// - `1` (`OutOfFretBounds`): Notes converted, but at least one note fell outside `[min_fret, max_fret]`
///   or needed fret clamping.
/// - `2` (`PartialDiscarded`): Too many simultaneous notes for the available strings; lowest-pitched
///   notes were discarded first to prioritize higher pitches.
/// - `3` (`HardFail`): Conversion could not complete; see `status_message` for details.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConversionStatus {
    Success = 0,
    OutOfFretBounds = 1,
    PartialDiscarded = 2,
    HardFail = 3,
}

impl ConversionStatus {
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Combines two statuses by taking the higher severity (`0 < 1 < 2 < 3`).
    pub fn escalate(&mut self, other: Self) {
        if (other as u8) > (*self as u8) {
            *self = other;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteSpelling {
    Sharp,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    AllPositions,
    PositionPasses,
    Lowest,
    Unique,
}

/// Specifies which MIDI tracks from the source file are included.
/// When multiple tracks are selected, they are emitted in their selection/MIDI order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackSelection {
    All,
    Single(usize),
    Include(Vec<usize>),
    Exclude(Vec<usize>),
}

impl TrackSelection {
    fn includes(&self, track_index: usize) -> bool {
        match self {
            Self::All => true,
            Self::Single(idx) => track_index == *idx,
            Self::Include(list) => list.contains(&track_index),
            Self::Exclude(list) => !list.contains(&track_index),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Ascii,
    TbtFile,
}

/// Defines the string count and open-string MIDI pitch (ordered low -> high)
/// for a target instrument or track.
/// Examples:
/// - 4-string ukulele (G4 C4 E4 A4): `[67, 60, 64, 69]`
/// - 6-string standard guitar (E2 A2 D3 G3 B3 E4): `[40, 45, 50, 55, 59, 64]`
/// - 6-string drop D guitar (D2 A2 D3 G3 B3 E4): `[38, 45, 50, 55, 59, 64]`
/// - 4-string bass (E1 A1 D2 G2): `[28, 33, 38, 43]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInstrumentConfig {
    /// Ordered from lowest-pitched string (`index 0`) to highest-pitched string.
    pub open_notes_low_to_high: Vec<i32>,
    pub instrument_kind: Option<InstrumentKind>,
    pub is_drum: Option<bool>,
}

impl TrackInstrumentConfig {
    pub fn from_midi_notes(open_notes_low_to_high: &[i32]) -> Self {
        Self {
            open_notes_low_to_high: open_notes_low_to_high.to_vec(),
            instrument_kind: None,
            is_drum: None,
        }
    }

    pub fn string_count(&self) -> usize {
        self.open_notes_low_to_high.len()
    }

    pub fn to_tuning_strings(&self) -> Vec<TuningString> {
        self.open_notes_low_to_high
            .iter()
            .enumerate()
            .map(|(low_index, &open_note)| TuningString {
                low_index,
                open_note,
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversionPayload {
    AsciiTab(String),
    TbtBytes(Vec<u8>),
    None,
}

/// Result returned by `convert_smf_to_tab` containing both the numeric status code
/// (`status.code()` -> `0..=3`), an optional human/developer message, and the payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionResult {
    pub status: ConversionStatus,
    pub status_message: Option<String>,
    pub payload: ConversionPayload,
}

impl ConversionResult {
    pub fn status_code(&self) -> u8 {
        self.status.code()
    }

    fn hard_fail(msg: impl Into<String>) -> Self {
        Self {
            status: ConversionStatus::HardFail,
            status_message: Some(msg.into()),
            payload: ConversionPayload::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TuningString {
    /// 0 = lowest-pitched string, `len - 1` = highest-pitched string.
    pub low_index: usize,
    pub open_note: i32,
}

impl TuningString {
    pub fn from_midi_notes(notes: &[i32]) -> Vec<Self> {
        notes
            .iter()
            .enumerate()
            .map(|(low_index, &open_note)| Self {
                low_index,
                open_note,
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct TabOptions {
    /// Default instrument tuning (ordered lowest-pitched string -> highest-pitched string).
    /// Used for ASCII output and as fallback when a MIDI track has no explicit entry in
    /// `per_track_instruments`.
    pub tuning: Vec<TuningString>,
    /// Optional per-source-MIDI-track instrument definitions keyed by source MIDI track index.
    /// Example: When converting tracks `[1, 2, 4]`, each can have its own string count and tuning,
    /// and the resulting .tbt will contain 3 tracks in that exact order (`1->1, 2->2, 4->3`).
    pub per_track_instruments: HashMap<usize, TrackInstrumentConfig>,
    pub min_fret: i32,
    pub max_fret: i32,
    pub target_fret: Option<i32>,
    pub preferred_string: Option<usize>,
    pub transpose: i32,
    /// Select All, a single track, a specific ordered list of tracks, or exclude tracks.
    pub tracks: TrackSelection,
    pub event_start: usize,
    pub event_end: Option<usize>,
    pub note_low: i32,
    pub note_high: i32,
    pub excluded_notes: HashSet<i32>,
    pub group_tolerance_ticks: u32,
    pub collapse_repeats: bool,
    pub include_unplayable: bool,
    pub open_in_all_bands: bool,
    pub include_percussion: bool,
    pub flow_mode: bool,
    pub flow_grid_denom: u32,
    pub events_per_staff: usize,
    pub max_events: usize,
    pub position_starts: Vec<i32>,
    pub position_width: i32,
    pub output_mode: OutputMode,
    pub output_format: OutputFormat,
    pub spelling: NoteSpelling,
    pub source_name: Option<String>,
    pub song_title: Option<String>,
    pub song_artist: Option<String>,
}

impl Default for TabOptions {
    fn default() -> Self {
        Self {
            // Standard 6-string guitar low -> high: E2(40), A2(45), D3(50), G3(55), B3(59), E4(64)
            tuning: TuningString::from_midi_notes(&[40, 45, 50, 55, 59, 64]),
            per_track_instruments: HashMap::new(),
            min_fret: DEFAULT_MIN_FRET,
            max_fret: DEFAULT_MAX_FRET,
            target_fret: None,
            preferred_string: None,
            transpose: 0,
            tracks: TrackSelection::All,
            event_start: 0,
            event_end: None,
            note_low: 0,
            note_high: 127,
            excluded_notes: HashSet::new(),
            group_tolerance_ticks: 0,
            collapse_repeats: false,
            include_unplayable: true,
            open_in_all_bands: true,
            include_percussion: false,
            flow_mode: true,
            flow_grid_denom: 16,
            events_per_staff: 16,
            max_events: DEFAULT_MAX_EVENTS,
            position_starts: vec![0, 5, 9, 12, 17],
            position_width: 5,
            output_mode: OutputMode::AllPositions,
            output_format: OutputFormat::Ascii,
            spelling: NoteSpelling::Sharp,
            source_name: None,
            song_title: None,
            song_artist: None,
        }
    }
}

/// A single placed note on a target instrument's string/fret grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedFretNote {
    /// Target string index (`0` = lowest-pitched string on target instrument).
    pub string_index: usize,
    /// Fret number on that string (`0` = open string).
    pub fret: i32,
    /// Resulting MIDI pitch that will sound on this string & fret.
    pub sounding_midi_note: i32,
}

/// Result of retargeting a set of simultaneous notes onto a target instrument
/// (e.g., when copying/pasting notes from one track to another with a different
/// string count or tuning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetargetResult {
    pub status: ConversionStatus,
    pub status_message: Option<String>,
    /// Notes successfully mapped onto strings of the target instrument.
    pub placed: Vec<PlacedFretNote>,
    /// MIDI pitches that could not fit even after priority pruning (lowest pitches dropped first).
    pub discarded_notes: Vec<i32>,
}

/// Primary entry point: converts selected tracks of a `midly::Smf` into either
/// ASCII tablature text or an ephemeral `.tbt` binary buffer, returning a
/// `ConversionResult` with status code `0..=3`.
pub fn convert_smf_to_tab(smf: &Smf<'_>, opts: &TabOptions) -> ConversionResult {
    if opts.tuning.is_empty() && opts.per_track_instruments.is_empty() {
        return ConversionResult::hard_fail("Tuning must contain at least one string.");
    }
    if opts.min_fret > opts.max_fret {
        return ConversionResult::hard_fail(format!(
            "Invalid fret range: min_fret ({}) > max_fret ({}).",
            opts.min_fret, opts.max_fret
        ));
    }

    let ppq = match smf.header.timing {
        Timing::Metrical(ticks_per_beat) => u32::from(u16::from(ticks_per_beat)).max(1),
        Timing::Timecode(_, _) => {
            return ConversionResult::hard_fail(
                "SMPTE timecode MIDI is not supported; use metrical (PPQ) MIDI.",
            );
        }
    };

    let extracted = extract_midi_data(smf);
    let transpose = opts
        .transpose
        .clamp(-MAX_TRANSPOSE_SEMITONES, MAX_TRANSPOSE_SEMITONES);
    let target_fret = opts
        .target_fret
        .map(|tf| tf.clamp(opts.min_fret, opts.max_fret));

    let mut status = ConversionStatus::Success;
    let mut notes_list: Vec<String> = Vec::new();

    match opts.output_format {
        OutputFormat::Ascii => {
            if opts.tuning.is_empty() {
                return ConversionResult::hard_fail(
                    "Default tuning is empty for ASCII tab output.",
                );
            }
            let events = select_events(&extracted.notes, opts, transpose, None);
            let max_events = opts.max_events.clamp(1, HARD_MAX_EVENTS);
            let groups = group_events(&events, opts, max_events);

            // Check whether any notes fall outside playable string/fret bounds.
            check_groups_fret_bounds(&groups, &opts.tuning, opts.min_fret, opts.max_fret, &mut status, &mut notes_list);

            let mode_body = match opts.output_mode {
                OutputMode::AllPositions => all_positions_output(&groups, &extracted, ppq, opts),
                OutputMode::PositionPasses => {
                    match position_passes_output(&groups, &extracted, ppq, opts) {
                        Ok(s) => s,
                        Err(msg) => return ConversionResult::hard_fail(msg),
                    }
                }
                OutputMode::Lowest => lowest_output(&groups, &extracted, ppq, opts, target_fret),
                OutputMode::Unique => unique_output(&groups, opts),
            };

            let mut out = String::new();
            out.push_str(&render_header(
                opts,
                target_fret,
                transpose,
                groups.len(),
                events.len(),
            ));
            out.push_str(&all_notes_mapping_output(&events, opts));
            out.push('\n');
            out.push_str(&sequential_lowest_fret_output(
                &events,
                &extracted,
                ppq,
                opts,
                target_fret.unwrap_or(0),
            ));
            out.push('\n');
            out.push_str(&mode_body);

            let message = if notes_list.is_empty() {
                None
            } else {
                Some(notes_list.join("; "))
            };

            ConversionResult {
                status,
                status_message: message,
                payload: ConversionPayload::AsciiTab(out),
            }
        }
        OutputFormat::TbtFile => {
            match build_ephemeral_tbt(
                &extracted,
                ppq,
                opts,
                target_fret.unwrap_or(0),
                transpose,
                &mut status,
                &mut notes_list,
            ) {
                Ok(bytes) => {
                    let message = if notes_list.is_empty() {
                        None
                    } else {
                        Some(notes_list.join("; "))
                    };
                    ConversionResult {
                        status,
                        status_message: message,
                        payload: ConversionPayload::TbtBytes(bytes),
                    }
                }
                Err(msg) => ConversionResult::hard_fail(msg),
            }
        }
    }
}

/// Converts a slice of MIDI note pitches (e.g., a chord or step being copied/pasted from
/// another track or instrument) onto `target_instrument` within `[min_fret, max_fret]`.
///
/// Key behaviors:
/// 1. **Same sounding pitch across different tunings/string counts:** For a note `n` and
///    string with open MIDI note `open_note`, `fret = n - open_note` produces the exact same
///    sounding MIDI pitch `open_note + fret`.
/// 2. **High-note priority on overflow:** If there are more simultaneous notes than strings
///    (or fewer playable string slots), lowest-pitched notes are dropped first so higher
///    melody/lead notes are retained.
/// 3. **Wide fret stretches allowed:** We do NOT reject a placement just because frets on
///    different strings are far apart; the user can refine awkward stretches in the editor.
pub fn retarget_notes_for_track(
    notes: &[i32],
    target_instrument: &TrackInstrumentConfig,
    min_fret: i32,
    max_fret: i32,
    target_fret: Option<i32>,
) -> RetargetResult {
    if target_instrument.open_notes_low_to_high.is_empty() {
        return RetargetResult {
            status: ConversionStatus::HardFail,
            status_message: Some("Target instrument has 0 strings.".to_string()),
            placed: Vec::new(),
            discarded_notes: notes.to_vec(),
        };
    }
    if min_fret > max_fret {
        return RetargetResult {
            status: ConversionStatus::HardFail,
            status_message: Some(format!(
                "Invalid fret range: min_fret ({min_fret}) > max_fret ({max_fret})."
            )),
            placed: Vec::new(),
            discarded_notes: notes.to_vec(),
        };
    }

    let tuning = target_instrument.to_tuning_strings();
    let str_count = tuning.len().min(MAX_TBT_STRINGS);
    let tf = target_fret.unwrap_or(min_fret).clamp(min_fret, max_fret);

    // Deduplicate while keeping track of pitches.
    let mut unique_notes: Vec<i32> = notes.to_vec();
    unique_notes.sort_unstable();
    unique_notes.dedup();

    let mut status = ConversionStatus::Success;
    let mut reasons: Vec<String> = Vec::new();
    let mut discarded: Vec<i32> = Vec::new();

    // Separate notes that have at least one valid fret position in `[min_fret, max_fret]`
    // from notes that are out of range on all strings of the target instrument.
    let mut playable_notes: Vec<i32> = Vec::new();
    for &n in &unique_notes {
        let pos = positions_for(n, &tuning[..str_count], min_fret, max_fret);
        if pos.is_empty() {
            status.escalate(ConversionStatus::OutOfFretBounds);
            discarded.push(n);
        } else {
            playable_notes.push(n);
        }
    }

    if !discarded.is_empty() && status == ConversionStatus::OutOfFretBounds {
        reasons.push(format!(
            "Notes outside fret bounds [{min_fret}..={max_fret}] on target tuning: {:?}",
            discarded
        ));
    }

    // If there are more playable pitches than available strings, drop the lowest-pitched
    // notes first so higher-pitched notes are preserved.
    if playable_notes.len() > str_count {
        // `playable_notes` is sorted ascending (lowest first).
        let drop_count = playable_notes.len() - str_count;
        let dropped_low: Vec<i32> = playable_notes.drain(..drop_count).collect();
        discarded.extend(dropped_low.iter().copied());
        status.escalate(ConversionStatus::PartialDiscarded);
        reasons.push(format!(
            "Too many simultaneous notes ({}) for {} strings; dropped lowest notes {:?} to keep higher pitches.",
            playable_notes.len() + drop_count,
            str_count,
            dropped_low
        ));
    }

    // Use `shape_candidates` (which intentionally keeps wide spans rather than discarding
    // awkward stretches, and prefers minimal missing notes + proximity to `tf`).
    let candidates = shape_candidates(&playable_notes, &tuning[..str_count], min_fret, max_fret, tf, None);
    let mut placed = Vec::new();

    if let Some(best) = candidates.first() {
        let mut assigned_notes: HashSet<i32> = HashSet::new();
        for (&low_idx, &fret) in &best.chosen {
            if low_idx < str_count {
                let open_note = tuning[low_idx].open_note;
                let sounding = open_note + fret;
                assigned_notes.insert(sounding);
                placed.push(PlacedFretNote {
                    string_index: low_idx,
                    fret,
                    sounding_midi_note: sounding,
                });
            }
        }
        placed.sort_by_key(|p| p.string_index);

        for &n in &playable_notes {
            if !assigned_notes.contains(&n) {
                discarded.push(n);
                status.escalate(ConversionStatus::PartialDiscarded);
                reasons.push(format!(
                    "Could not assign non-overlapping string for MIDI note {n}."
                ));
            }
        }
    } else if !playable_notes.is_empty() {
        discarded.extend(playable_notes);
        status.escalate(ConversionStatus::PartialDiscarded);
        reasons.push("No valid string shape found for notes.".to_string());
    }

    let status_message = if reasons.is_empty() {
        None
    } else {
        Some(reasons.join(" | "))
    };

    RetargetResult {
        status,
        status_message,
        placed,
        discarded_notes: discarded,
    }
}

// ============================================================================
// Ephemeral .TBT Builder (Per Selected MIDI Track in Order)
// ============================================================================

/// Resolves the `TrackInstrumentConfig` for a given source MIDI track index.
/// Falls back to `opts.tuning` if no per-track instrument was specified.
fn instrument_for_track(opts: &TabOptions, midi_track_idx: usize) -> TrackInstrumentConfig {
    if let Some(cfg) = opts.per_track_instruments.get(&midi_track_idx) {
        if !cfg.open_notes_low_to_high.is_empty() {
            return cfg.clone();
        }
    }
    TrackInstrumentConfig {
        open_notes_low_to_high: opts.tuning.iter().map(|s| s.open_note).collect(),
        instrument_kind: None,
        is_drum: None,
    }
}

/// Determines the ordered list of source MIDI track indices to convert.
/// Preserves the explicit order in `TrackSelection::Include(list)`, or ascending
/// MIDI track index order for `All` / `Single` / `Exclude`.
fn ordered_selected_tracks(extracted: &ExtractedMidi, selection: &TrackSelection) -> Vec<usize> {
    match selection {
        TrackSelection::Single(idx) => vec![*idx],
        TrackSelection::Include(list) => {
            // Preserve the caller's requested track order (`1, 2, 4` -> `1->1, 2->2, 4->3`),
            // deduplicating while keeping first occurrence.
            let mut seen = HashSet::new();
            let mut ordered = Vec::new();
            for &idx in list {
                if seen.insert(idx) {
                    ordered.push(idx);
                }
            }
            ordered
        }
        TrackSelection::All | TrackSelection::Exclude(_) => {
            let mut ids: Vec<usize> = extracted
                .notes
                .iter()
                .map(|n| n.track_index)
                .filter(|&ti| selection.includes(ti))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        }
    }
}

/// Builds a single ephemeral `.tbt` file containing all selected MIDI tracks in order.
/// Each track uses its own string count and tuning (e.g., 4-string ukulele, 6-string
/// standard, drop D, or bass) and maps MIDI note pitches onto matching string/fret
/// positions so the resulting `.tbt` plays the intended pitches.
fn build_ephemeral_tbt(
    extracted: &ExtractedMidi,
    ppq: u32,
    opts: &TabOptions,
    target_fret: i32,
    transpose: i32,
    status: &mut ConversionStatus,
    notes_list: &mut Vec<String>,
) -> Result<Vec<u8>, String> {
    let max_events = opts.max_events.clamp(1, HARD_MAX_EVENTS);
    let selected_track_ids = ordered_selected_tracks(extracted, &opts.tracks);

    if selected_track_ids.is_empty() {
        return Err("No MIDI tracks matched the current TrackSelection.".to_string());
    }

    let mut per_track_groups: Vec<(usize, Vec<NoteGroup>)> =
        Vec::with_capacity(selected_track_ids.len());
    let mut max_tick: u32 = 0;

    for &ti in &selected_track_ids {
        let evs = select_events(&extracted.notes, opts, transpose, Some(ti));
        let grps = group_events(&evs, opts, max_events);
        for g in &grps {
            if g.tick > max_tick {
                max_tick = g.tick;
            }
        }
        per_track_groups.push((ti, grps));
    }

    // Compute total `.tbt` spaces (48 TBT ticks per space; 192 TBT ticks per beat).
    let total_spaces = if max_tick == 0 && per_track_groups.iter().all(|(_, g)| g.is_empty()) {
        16usize
    } else {
        let approx_tbt_ticks = ((max_tick as f64) * (TBT_TICKS_PER_BEAT / (ppq as f64))).ceil();
        ((approx_tbt_ticks / TBT_TICKS_PER_SPACE) as usize + 16).min(MAX_FLOW_BARS * 16)
    };

    // Place default bar lines every 16 spaces (4 beats at 4 spaces/beat).
    let mut bar_lines: BTreeMap<usize, BarLine> = BTreeMap::new();
    bar_lines.insert(0, BarLine::default());
    let spaces_per_bar = 16usize;
    let mut sp_cursor = spaces_per_bar;
    while sp_cursor < total_spaces {
        bar_lines.insert(sp_cursor, BarLine::default());
        sp_cursor += spaces_per_bar;
    }

    let mut tbt_tracks: Vec<Track> = Vec::with_capacity(per_track_groups.len());

    // Iterate in exact selected track order so output `.tbt` track index `idx + 1`
    // corresponds 1-to-1 with the `idx`-th selected MIDI track.
    for (out_idx, (midi_track_idx, groups)) in per_track_groups.into_iter().enumerate() {
        let inst_cfg = instrument_for_track(opts, midi_track_idx);
        let tuning = inst_cfg.to_tuning_strings();
        let str_count = tuning.len().clamp(1, MAX_TBT_STRINGS);

        // `.tbt` stores per-string tuning offsets relative to `OPEN_STRING_TO_MIDI_NOTE[s]`.
        // When `export_midi_bytes` runs in `tbt.rs`, sounding note is:
        // `(on as i16) - 0x80 + tuning[s] + OPEN_STRING_TO_MIDI_NOTE[s]`.
        // Since `on = 0x80 + fret`, setting `tuning[s] = open_note - OPEN_STRING_TO_MIDI_NOTE[s]`
        // guarantees `open_note + fret` is reproduced accurately.
        let mut tuning_offsets = [0i8; MAX_TBT_STRINGS];
        for s in 0..str_count {
            let open_midi = tuning[s].open_note;
            let base_default = OPEN_STRING_TO_MIDI_NOTE[s] as i32;
            tuning_offsets[s] = (open_midi - base_default).clamp(-128, 127) as i8;
        }

        let mut spaces = vec![
            TrackSpace {
                notes: [0u8; MAX_TBT_STRINGS],
                effects: [0u8; MAX_TBT_STRINGS],
                top_text: None,
                bottom_text: None,
                atr: None,
            };
            total_spaces
        ];

        // Sequence-level DP across this track's note groups. Note that `shape_candidates`
        // intentionally allows wide fret stretches rather than rejecting awkward hand spans,
        // letting the user edit positions later in the app.
        let placements = arrange_playable_sequence_with_tuning(
            &groups,
            &tuning[..str_count],
            opts.min_fret,
            opts.max_fret,
            target_fret,
            opts.preferred_string,
        );

        for (gi, g) in groups.iter().enumerate() {
            let tbt_tick = (g.tick as f64) * (TBT_TICKS_PER_BEAT / (ppq as f64));
            let space_idx =
                ((tbt_tick / TBT_TICKS_PER_SPACE).round() as usize).min(total_spaces - 1);
            let cand = &placements[gi];

            // Track out-of-bounds pitches on this track's tuning.
            for &note_pitch in &g.notes {
                let valid_pos = positions_for(note_pitch, &tuning[..str_count], opts.min_fret, opts.max_fret);
                if valid_pos.is_empty() {
                    status.escalate(ConversionStatus::OutOfFretBounds);
                }
            }

            // If a group has more distinct pitches than strings, drop lowest-pitched notes
            // first so higher-pitched notes win string slots.
            let mut prioritized_notes = g.notes.clone();
            prioritized_notes.sort_unstable();
            prioritized_notes.dedup();
            if prioritized_notes.len() > str_count {
                let drop_n = prioritized_notes.len() - str_count;
                let dropped: Vec<i32> = prioritized_notes.drain(..drop_n).collect();
                status.escalate(ConversionStatus::PartialDiscarded);
                notes_list.push(format!(
                    "Track {} (TBT track {}): dropped lowest notes {:?} at tick {} (exceeded {} strings)",
                    midi_track_idx + 1,
                    out_idx + 1,
                    dropped,
                    g.tick,
                    str_count
                ));
            }

            let mut any_placed = false;
            for (&low_idx, &fret) in &cand.chosen {
                if low_idx < str_count {
                    if fret < 0 || fret > MAX_TBT_FRET {
                        status.escalate(ConversionStatus::OutOfFretBounds);
                    }
                    let clamped_fret = fret.clamp(0, MAX_TBT_FRET) as u8;
                    // In `.tbt` format, fretted/open attacks are encoded as `0x80 + fret`.
                    spaces[space_idx].notes[low_idx] = 0x80 | clamped_fret;
                    any_placed = true;
                }
            }

            if cand.assigned < prioritized_notes.len() {
                status.escalate(ConversionStatus::PartialDiscarded);
                if !any_placed && opts.include_unplayable {
                    spaces[space_idx].notes[0] = MUTED_STRING;
                }
            }
        }

        let program = extracted
            .track_programs
            .get(&midi_track_idx)
            .copied()
            .unwrap_or(24)
            & 0x7F;
        let is_drum = inst_cfg
            .is_drum
            .unwrap_or_else(|| extracted.drum_tracks.contains(&midi_track_idx) && !opts.include_percussion);

        let instrument_kind = inst_cfg.instrument_kind.unwrap_or_else(|| {
            if is_drum {
                InstrumentKind::Drums6
            } else {
                match str_count {
                    4 => InstrumentKind::Bass4,
                    5 => InstrumentKind::Bass5,
                    7 => InstrumentKind::Guitar7,
                    _ => InstrumentKind::Guitar6,
                }
            }
        });

        let _ = GM_INSTRUMENTS;

        tbt_tracks.push(Track {
            uid: (out_idx as u64) + 1,
            string_count: str_count as u8,
            instrument_kind,
            dont_let_ring: false,
            clean_program: program,
            muted_program: program,
            volume: 100,
            modulation: 0,
            pitch_bend: 0,
            transpose_half_steps: 0,
            midi_bank: 0,
            reverb: 0,
            chorus: 0,
            pan: 64,
            highest_note: opts.max_fret.clamp(1, 127) as u8,
            display_midi_notes: false,
            midi_channel_cfg: -1,
            show_top_line_text: false,
            show_bottom_line_text: false,
            tuning: tuning_offsets,
            is_drum,
            spaces,
            track_effects: BTreeMap::new(),
            ui_muted: false,
            ui_solo: false,
        });
    }

    let initial_tempo = extracted
        .initial_mpqn
        .map(|mpqn| ((60_000_000.0_f64 / (mpqn.max(1) as f64)).round() as u16).clamp(30, 500))
        .unwrap_or(120);

    let title = opts
        .song_title
        .clone()
        .or_else(|| opts.source_name.clone())
        .unwrap_or_else(|| "MIDI Import".to_string());
    let artist = opts.song_artist.clone().unwrap_or_default();

    let song = Song {
        version_number: 0x72,
        initial_tempo,
        metadata: Metadata {
            title,
            artist,
            album: String::new(),
            transcribed_by: "midi2tab".to_string(),
            comment: String::new(),
        },
        bar_lines,
        plain_space_count: total_spaces,
        tracks: tbt_tracks,
    };

    write_tbt_file(&song)
}

fn check_groups_fret_bounds(
    groups: &[NoteGroup],
    tuning: &[TuningString],
    min_fret: i32,
    max_fret: i32,
    status: &mut ConversionStatus,
    notes_list: &mut Vec<String>,
) {
    let mut out_of_range_count = 0usize;
    for g in groups {
        for &n in &g.notes {
            if positions_for(n, tuning, min_fret, max_fret).is_empty() {
                out_of_range_count += 1;
            }
        }
    }
    if out_of_range_count > 0 {
        status.escalate(ConversionStatus::OutOfFretBounds);
        notes_list.push(format!(
            "{out_of_range_count} note(s) outside fret range [{min_fret}..={max_fret}]"
        ));
    }
}

// ============================================================================
// Internal MIDI Extraction, Filtering & Grouping
// ============================================================================

#[derive(Debug, Clone)]
struct RawNoteEvent {
    tick: u32,
    note: i32,
    channel: u8,
    track_index: usize,
}

#[derive(Debug, Clone)]
struct TimeSigEvent {
    tick: u32,
    numerator: u32,
    denominator: u32,
}

struct ExtractedMidi {
    notes: Vec<RawNoteEvent>,
    time_signatures: Vec<TimeSigEvent>,
    track_programs: HashMap<usize, u8>,
    drum_tracks: HashSet<usize>,
    initial_mpqn: Option<u32>,
}

fn extract_midi_data(smf: &Smf<'_>) -> ExtractedMidi {
    let mut notes = Vec::new();
    let mut time_signatures = Vec::new();
    let mut track_programs = HashMap::new();
    let mut drum_tracks = HashSet::new();
    let mut initial_mpqn: Option<u32> = None;

    for (track_index, track) in smf.tracks.iter().enumerate() {
        let mut tick: u32 = 0;
        for event in track {
            tick = tick.saturating_add(u32::from(event.delta));
            match event.kind {
                TrackEventKind::Midi { channel, message } => {
                    let ch = u8::from(channel);
                    if ch == 9 {
                        drum_tracks.insert(track_index);
                    }
                    match message {
                        MidiMessage::NoteOn { key, vel } => {
                            if u8::from(vel) > 0 {
                                notes.push(RawNoteEvent {
                                    tick,
                                    note: i32::from(u8::from(key)),
                                    channel: ch,
                                    track_index,
                                });
                            }
                        }
                        MidiMessage::ProgramChange { program } => {
                            track_programs
                                .entry(track_index)
                                .or_insert(u8::from(program) & 0x7F);
                        }
                        _ => {}
                    }
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(num, denom_pow, _, _)) => {
                    let denominator = 1_u32.checked_shl(u32::from(denom_pow)).unwrap_or(4).max(1);
                    time_signatures.push(TimeSigEvent {
                        tick,
                        numerator: u32::from(num).max(1),
                        denominator,
                    });
                }
                TrackEventKind::Meta(MetaMessage::Tempo(mpqn)) => {
                    if initial_mpqn.is_none() {
                        initial_mpqn = Some(u32::from(mpqn));
                    }
                }
                _ => {}
            }
        }
    }

    time_signatures.sort_by_key(|ts| ts.tick);
    ExtractedMidi {
        notes,
        time_signatures,
        track_programs,
        drum_tracks,
        initial_mpqn,
    }
}

fn select_events(
    raw_notes: &[RawNoteEvent],
    opts: &TabOptions,
    transpose: i32,
    forced_track: Option<usize>,
) -> Vec<RawNoteEvent> {
    let mut events: Vec<RawNoteEvent> = raw_notes
        .iter()
        .filter(|e| match forced_track {
            Some(ti) => e.track_index == ti,
            None => opts.tracks.includes(e.track_index),
        })
        .filter(|e| opts.include_percussion || e.channel != 9)
        .filter(|e| !opts.excluded_notes.contains(&e.note))
        .map(|e| RawNoteEvent {
            tick: e.tick,
            note: e.note + transpose,
            channel: e.channel,
            track_index: e.track_index,
        })
        .filter(|e| e.note >= opts.note_low && e.note <= opts.note_high)
        .collect();

    events.sort_by(|a, b| {
        a.tick
            .cmp(&b.tick)
            .then_with(|| a.track_index.cmp(&b.track_index))
            .then_with(|| a.note.cmp(&b.note))
    });

    let start = opts.event_start.min(events.len());
    let end = opts.event_end.unwrap_or(events.len()).min(events.len());
    if start < end {
        events[start..end].to_vec()
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone)]
struct NoteGroup {
    tick: u32,
    notes: Vec<i32>,
}

fn group_events(events: &[RawNoteEvent], opts: &TabOptions, max_events: usize) -> Vec<NoteGroup> {
    let tolerance = opts.group_tolerance_ticks;
    let mut buckets: Vec<(u32, Vec<i32>)> = Vec::new();

    for e in events {
        match buckets.last_mut() {
            Some((anchor_tick, notes)) if e.tick.saturating_sub(*anchor_tick) <= tolerance => {
                notes.push(e.note);
            }
            _ => {
                buckets.push((e.tick, vec![e.note]));
            }
        }
    }

    let mut normalized: Vec<NoteGroup> = Vec::with_capacity(buckets.len());
    for (tick, mut notes) in buckets {
        notes.sort_unstable();
        notes.dedup();
        if opts.collapse_repeats {
            if let Some(prev) = normalized.last() {
                if prev.notes == notes {
                    continue;
                }
            }
        }
        normalized.push(NoteGroup { tick, notes });
        if normalized.len() >= max_events {
            break;
        }
    }

    normalized
}

// ============================================================================
// Fretboard Candidates & DP Sequence Solver
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct FretPos {
    low_index: usize,
    fret: i32,
}

fn positions_for(
    note: i32,
    tuning: &[TuningString],
    min_fret: i32,
    max_fret: i32,
) -> Vec<FretPos> {
    tuning
        .iter()
        .filter_map(|s| {
            let fret = note - s.open_note;
            if fret >= min_fret && fret <= max_fret {
                Some(FretPos {
                    low_index: s.low_index,
                    fret,
                })
            } else {
                None
            }
        })
        .collect()
}

#[derive(Debug, Clone)]
struct ShapeCandidate {
    chosen: HashMap<usize, i32>,
    assigned: usize,
    center: f64,
    shape_cost: f64,
}

/// Generates candidate non-overlapping string/fret shapes for a group of simultaneous notes.
/// When more distinct notes exist than available strings, lowest-pitched notes are pruned
/// first so higher-pitched notes retain string assignments. Wide fret spans are NOT
/// rejected—only mildly weighted—so unusual/stretchable placements remain available for editing.
fn shape_candidates(
    notes: &[i32],
    tuning: &[TuningString],
    min_fret: i32,
    max_fret: i32,
    target_fret: i32,
    preferred_string: Option<usize>,
) -> Vec<ShapeCandidate> {
    let mut ordered: Vec<i32> = notes.iter().copied().collect();
    ordered.sort_unstable();
    ordered.dedup();

    // Prioritize higher pitches when `ordered.len() > tuning.len()` by dropping the
    // lowest pitches first.
    if ordered.len() > tuning.len() {
        let drop_count = ordered.len() - tuning.len();
        ordered.drain(..drop_count);
    }

    let mut pos_counts: HashMap<i32, usize> = HashMap::with_capacity(ordered.len());
    let mut options: Vec<Vec<FretPos>> = Vec::with_capacity(ordered.len());
    for &n in &ordered {
        let p = positions_for(n, tuning, min_fret, max_fret);
        pos_counts.insert(n, p.len());
        options.push(p);
    }

    let mut indices: Vec<usize> = (0..ordered.len()).collect();
    indices.sort_by(|&a, &b| {
        let ca = pos_counts[&ordered[a]];
        let cb = pos_counts[&ordered[b]];
        ca.cmp(&cb).then_with(|| ordered[a].cmp(&ordered[b]))
    });
    let ordered_opts: Vec<Vec<FretPos>> = indices.into_iter().map(|i| options[i].clone()).collect();

    let mut raw: Vec<HashMap<usize, i32>> = Vec::new();
    let mut max_assigned: usize = 0;
    let mut current: HashMap<usize, i32> = HashMap::new();

    fn backtrack(
        step: usize,
        ordered_opts: &[Vec<FretPos>],
        used_mask: u64,
        current: &mut HashMap<usize, i32>,
        max_assigned: &mut usize,
        raw: &mut Vec<HashMap<usize, i32>>,
    ) {
        if step == ordered_opts.len() {
            let assigned = current.len();
            if assigned < *max_assigned {
                return;
            }
            if assigned > *max_assigned {
                *max_assigned = assigned;
                raw.clear();
            }
            raw.push(current.clone());
            return;
        }

        for p in &ordered_opts[step] {
            if p.low_index < 64 && (used_mask & (1_u64 << p.low_index)) != 0 {
                continue;
            }
            let next_mask = if p.low_index < 64 {
                used_mask | (1_u64 << p.low_index)
            } else {
                used_mask
            };
            current.insert(p.low_index, p.fret);
            backtrack(step + 1, ordered_opts, next_mask, current, max_assigned, raw);
            current.remove(&p.low_index);
        }

        backtrack(step + 1, ordered_opts, used_mask, current, max_assigned, raw);
    }

    backtrack(0, &ordered_opts, 0, &mut current, &mut max_assigned, &mut raw);

    let total_notes = ordered_opts.len();
    let mut scored: Vec<ShapeCandidate> = raw
        .into_iter()
        .map(|chosen| {
            let frets: Vec<i32> = chosen.values().copied().collect();
            let fretted: Vec<i32> = frets.iter().copied().filter(|&f| f > 0).collect();

            let (span, center) = if !fretted.is_empty() {
                let lo = *fretted.iter().min().unwrap_or(&0);
                let hi = *fretted.iter().max().unwrap_or(&0);
                let sum: i32 = fretted.iter().sum();
                ((hi - lo) as f64, sum as f64 / fretted.len() as f64)
            } else {
                (0.0, 0.0)
            };

            let hi_all = frets.iter().copied().max().unwrap_or(0);
            let assigned = chosen.len();
            let missing = total_notes.saturating_sub(assigned) as f64;
            let off_string = match preferred_string {
                Some(pref) => chosen.keys().filter(|&&k| k != pref).count() as f64,
                None => 0.0,
            };
            let target_pen: f64 = frets
                .iter()
                .map(|&f| ((f - target_fret).abs() as f64) * 0.2)
                .sum();

            let shape_cost = missing * 100_000.0
                + off_string * 1_000.0
                + span * 8.0
                + ((hi_all - target_fret).abs() as f64) * 2.0
                + target_pen;

            ShapeCandidate {
                chosen,
                assigned,
                center,
                shape_cost,
            }
        })
        .collect();

    scored.sort_by(|a, b| {
        a.shape_cost
            .partial_cmp(&b.shape_cost)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    scored.truncate(MAX_SHAPE_CANDIDATES);
    scored
}

fn arrange_playable_sequence_with_tuning(
    groups: &[NoteGroup],
    tuning: &[TuningString],
    min_fret: i32,
    max_fret: i32,
    target_fret: i32,
    preferred_string: Option<usize>,
) -> Vec<ShapeCandidate> {
    if groups.is_empty() {
        return Vec::new();
    }

    let candidates: Vec<Vec<ShapeCandidate>> = groups
        .iter()
        .map(|g| {
            shape_candidates(
                &g.notes,
                tuning,
                min_fret,
                max_fret,
                target_fret,
                preferred_string,
            )
        })
        .collect();

    let mut costs: Vec<Vec<f64>> = Vec::with_capacity(candidates.len());
    let mut parents: Vec<Vec<isize>> = Vec::with_capacity(candidates.len());

    costs.push(candidates[0].iter().map(|c| c.shape_cost).collect());
    parents.push(vec![-1; candidates[0].len()]);

    for i in 1..candidates.len() {
        let prev_cands = &candidates[i - 1];
        let cur_cands = &candidates[i];
        let prev_costs = &costs[i - 1];

        let mut cur_costs = Vec::with_capacity(cur_cands.len());
        let mut cur_parents = Vec::with_capacity(cur_cands.len());

        for cur in cur_cands {
            let mut best_val = f64::INFINITY;
            let mut best_parent: isize = 0;

            for (k, prev) in prev_cands.iter().enumerate() {
                let movement = (cur.center - prev.center).abs() * 4.0;
                let val = prev_costs[k] + movement + cur.shape_cost;
                if val < best_val {
                    best_val = val;
                    best_parent = k as isize;
                }
            }

            cur_costs.push(best_val);
            cur_parents.push(best_parent);
        }

        costs.push(cur_costs);
        parents.push(cur_parents);
    }

    let mut result = vec![
        ShapeCandidate {
            chosen: HashMap::new(),
            assigned: 0,
            center: 0.0,
            shape_cost: 0.0,
        };
        groups.len()
    ];

    let last_costs = &costs[costs.len() - 1];
    let mut idx = 0_usize;
    for (i, &val) in last_costs.iter().enumerate() {
        if val < last_costs[idx] {
            idx = i;
        }
    }

    for i in (0..groups.len()).rev() {
        result[i] = candidates[i][idx].clone();
        let p = parents[i][idx];
        idx = if p >= 0 { p as usize } else { 0 };
    }

    result
}

fn arrange_playable_sequence(
    groups: &[NoteGroup],
    opts: &TabOptions,
    target_fret: i32,
) -> Vec<ShapeCandidate> {
    arrange_playable_sequence_with_tuning(
        groups,
        &opts.tuning,
        opts.min_fret,
        opts.max_fret,
        target_fret,
        opts.preferred_string,
    )
}

fn best_assignment(
    notes: &[i32],
    opts: &TabOptions,
    band: Option<(i32, i32)>,
    target_fret: Option<i32>,
) -> (HashMap<usize, i32>, usize) {
    let open_in_bands = band.is_some() && opts.open_in_all_bands;
    let mut ordered: Vec<i32> = notes.to_vec();
    ordered.sort_by(|a, b| b.cmp(a));

    let options: Vec<Vec<FretPos>> = ordered
        .iter()
        .map(|&note| {
            positions_for(note, &opts.tuning, opts.min_fret, opts.max_fret)
                .into_iter()
                .filter(|p| match band {
                    None => true,
                    Some((b_start, b_end)) => {
                        (p.fret >= b_start && p.fret <= b_end) || (open_in_bands && p.fret == 0)
                    }
                })
                .collect()
        })
        .collect();

    let mut best_chosen: HashMap<usize, i32> = HashMap::new();
    let mut best_assigned: usize = 0;
    let mut best_score: f64 = f64::INFINITY;
    let mut current: HashMap<usize, i32> = HashMap::new();

    fn search(
        step: usize,
        options: &[Vec<FretPos>],
        used_mask: u64,
        current: &mut HashMap<usize, i32>,
        assigned: usize,
        score: f64,
        band: Option<(i32, i32)>,
        target_fret: Option<i32>,
        min_fret: i32,
        best_chosen: &mut HashMap<usize, i32>,
        best_assigned: &mut usize,
        best_score: &mut f64,
    ) {
        if step == options.len() {
            if assigned > *best_assigned
                || (assigned == *best_assigned && score < *best_score)
            {
                *best_assigned = assigned;
                *best_score = score;
                *best_chosen = current.clone();
            }
            return;
        }

        search(
            step + 1,
            options,
            used_mask,
            current,
            assigned,
            score + 1000.0,
            band,
            target_fret,
            min_fret,
            best_chosen,
            best_assigned,
            best_score,
        );

        let target = match band {
            None => target_fret.unwrap_or(min_fret) as f64,
            Some((b_start, b_end)) => (b_start + b_end) as f64 / 2.0,
        };

        for p in &options[step] {
            if p.low_index < 64 && (used_mask & (1_u64 << p.low_index)) != 0 {
                continue;
            }
            let next_mask = if p.low_index < 64 {
                used_mask | (1_u64 << p.low_index)
            } else {
                used_mask
            };
            current.insert(p.low_index, p.fret);
            search(
                step + 1,
                options,
                next_mask,
                current,
                assigned + 1,
                score + ((p.fret as f64) - target).abs(),
                band,
                target_fret,
                min_fret,
                best_chosen,
                best_assigned,
                best_score,
            );
            current.remove(&p.low_index);
        }
    }

    search(
        0,
        &options,
        0,
        &mut current,
        0,
        0.0,
        band,
        target_fret,
        opts.min_fret,
        &mut best_chosen,
        &mut best_assigned,
        &mut best_score,
    );

    (best_chosen, best_assigned)
}

// ============================================================================
// Formatting & ASCII Tab Output Renderers
// ============================================================================

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

fn pitch_class_name(midi_note: i32, spelling: NoteSpelling) -> &'static str {
    let idx = midi_note.rem_euclid(12) as usize;
    match spelling {
        NoteSpelling::Sharp => SHARPS[idx],
        NoteSpelling::Flat => FLATS[idx],
    }
}

fn note_name(midi_note: i32, spelling: NoteSpelling) -> String {
    let pc = pitch_class_name(midi_note, spelling);
    let octave = midi_note.div_euclid(12) - 1;
    format!("{pc}{octave}")
}

fn center_text(text: &str, width: usize, fill: char) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= width {
        return chars.into_iter().take(width).collect();
    }
    let left = (width - chars.len()) / 2;
    let right = width - chars.len() - left;
    let mut s = String::with_capacity(width);
    for _ in 0..left {
        s.push(fill);
    }
    for c in chars {
        s.push(c);
    }
    for _ in 0..right {
        s.push(fill);
    }
    s
}

fn fret_cell(text: &str, width: usize) -> String {
    center_text(text, width, '-')
}

fn event_label(group: &NoteGroup, spelling: NoteSpelling) -> String {
    group
        .notes
        .iter()
        .map(|&n| note_name(n, spelling))
        .collect::<Vec<_>>()
        .join("+")
}

fn musical_position(tick: u32, time_sigs: &[TimeSigEvent], ppq: u32) -> (u32, u32) {
    let ts = time_sigs
        .iter()
        .rev()
        .find(|x| x.tick <= tick)
        .cloned()
        .unwrap_or(TimeSigEvent {
            tick: 0,
            numerator: 4,
            denominator: 4,
        });

    let beat_ticks = (ppq as f64) * 4.0 / (ts.denominator as f64);
    let measure_ticks = (beat_ticks * (ts.numerator as f64)).max(1.0);
    let local = tick.saturating_sub(ts.tick) as f64;
    let bar = (local / measure_ticks).floor() as u32 + 1;
    let beat = ((local % measure_ticks) / beat_ticks).floor() as u32 + 1;
    (bar, beat)
}

struct BarSlice {
    start_tick: u32,
    cells: usize,
    bar: u32,
    slots: Vec<isize>,
}

fn bar_info_at(tick: u32, time_sigs: &[TimeSigEvent], ppq: u32) -> (u32, u32) {
    let ts = time_sigs
        .iter()
        .rev()
        .find(|x| x.tick <= tick)
        .cloned()
        .unwrap_or(TimeSigEvent {
            tick: 0,
            numerator: 4,
            denominator: 4,
        });

    let beat_ticks = (ppq as f64) * 4.0 / (ts.denominator as f64);
    let measure_ticks = (beat_ticks * (ts.numerator as f64)).round().max(1.0) as u32;
    let local = tick.saturating_sub(ts.tick);
    let bar_start = ts.tick.saturating_add((local / measure_ticks) * measure_ticks);
    (bar_start, measure_ticks)
}

fn render_header(
    opts: &TabOptions,
    target_fret: Option<i32>,
    transpose: i32,
    group_count: usize,
    event_count: usize,
) -> String {
    let mut s = String::new();
    s.push_str("# MIDI FRETBOARD TAB\n");
    if let Some(ref name) = opts.source_name {
        let _ = writeln!(s, "# File: {name}");
    }
    let track_label = match &opts.tracks {
        TrackSelection::All => "All note tracks".to_string(),
        TrackSelection::Single(i) => format!("Track {}", i + 1),
        TrackSelection::Include(list) => {
            let names: Vec<String> = list.iter().map(|i| format!("Track {}", i + 1)).collect();
            names.join(", ")
        }
        TrackSelection::Exclude(list) => {
            let names: Vec<String> = list.iter().map(|i| format!("Track {}", i + 1)).collect();
            format!("All except {}", names.join(", "))
        }
    };
    if transpose != 0 {
        let sign = if transpose > 0 { "+" } else { "" };
        let _ = writeln!(s, "# Track: {track_label} (transposed {sign}{transpose} semitones)");
    } else {
        let _ = writeln!(s, "# Track: {track_label}");
    }

    let tuning_str: Vec<String> = opts
        .tuning
        .iter()
        .map(|st| note_name(st.open_note, opts.spelling))
        .collect();
    let _ = writeln!(s, "# Tuning low -> high: {}", tuning_str.join("  "));

    match target_fret {
        Some(tf) if tf != 0 => {
            let _ = writeln!(
                s,
                "# Fret range: {}-{} (target fret {tf})",
                opts.min_fret, opts.max_fret
            );
        }
        _ => {
            let _ = writeln!(s, "# Fret range: {}-{}", opts.min_fret, opts.max_fret);
        }
    }

    let _ = writeln!(
        s,
        "# {event_count} note attacks -> {group_count} grouped events. Attack order only; durations are not transcribed.\n"
    );
    s
}

fn render_staff<F>(
    groups: &[NoteGroup],
    time_sigs: &[TimeSigEvent],
    ppq: u32,
    opts: &TabOptions,
    get_cells: &F,
    title: &str,
) -> String
where
    F: Fn(&NoteGroup, usize) -> HashMap<usize, String>,
{
    if groups.is_empty() {
        return format!("{title}\n(no events)\n");
    }

    let high_to_low: Vec<&TuningString> = opts.tuning.iter().rev().collect();
    let label_width = high_to_low
        .iter()
        .map(|s| note_name(s.open_note, opts.spelling).len())
        .max()
        .unwrap_or(2)
        + 1;

    struct EventCol {
        tick: u32,
        label: String,
        contents: Vec<String>,
        width: usize,
    }

    let cols: Vec<EventCol> = groups
        .iter()
        .enumerate()
        .map(|(idx, g)| {
            let map = get_cells(g, idx);
            let label = event_label(g, opts.spelling);
            let contents: Vec<String> = high_to_low
                .iter()
                .map(|s| map.get(&s.low_index).cloned().unwrap_or_default())
                .collect();
            let max_cell_len = contents.iter().map(|c| c.len()).max().unwrap_or(0);
            let width = 6.max(label.len() + 2).max(max_cell_len + 2);
            EventCol {
                tick: g.tick,
                label,
                contents,
                width,
            }
        })
        .collect();

    let mut out = String::new();
    let _ = writeln!(out, "{title}");

    for (row, st) in high_to_low.iter().enumerate() {
        let name = note_name(st.open_note, opts.spelling);
        let _ = write!(out, "{:>width$}|", name, width = label_width);
        for col in &cols {
            out.push_str(&fret_cell(&col.contents[row], col.width));
        }
        out.push_str("|\n");
    }

    out.push_str(&" ".repeat(label_width + 1));
    for col in &cols {
        out.push_str(&center_text(&col.label, col.width, ' '));
    }
    out.push('\n');

    out.push_str(&" ".repeat(label_width + 1));
    for col in &cols {
        let (bar, beat) = musical_position(col.tick, time_sigs, ppq);
        out.push_str(&center_text(&format!("{bar}:{beat}"), col.width, ' '));
    }
    out.push_str("\n\n");

    out
}

fn chunked_staff_output<F, T>(
    groups: &[NoteGroup],
    time_sigs: &[TimeSigEvent],
    ppq: u32,
    opts: &TabOptions,
    get_cells: F,
    title_for_chunk: T,
) -> String
where
    F: Fn(&NoteGroup, usize) -> HashMap<usize, String>,
    T: Fn(usize, usize) -> String,
{
    if opts.flow_mode {
        return flow_staff_output(groups, time_sigs, ppq, opts, get_cells, title_for_chunk);
    }

    let n = opts
        .events_per_staff
        .clamp(MIN_EVENTS_PER_STAFF, MAX_EVENTS_PER_STAFF);
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < groups.len() {
        let end = (i + n).min(groups.len());
        let chunk = &groups[i..end];
        let title = title_for_chunk(i, end);
        chunks.push(render_staff(
            chunk,
            time_sigs,
            ppq,
            opts,
            &|g, j| get_cells(g, i + j),
            &title,
        ));
        i += n;
    }
    chunks.join("\n")
}

fn flow_staff_output<F, T>(
    groups: &[NoteGroup],
    time_sigs: &[TimeSigEvent],
    ppq: u32,
    opts: &TabOptions,
    get_cells: F,
    title_for_chunk: T,
) -> String
where
    F: Fn(&NoteGroup, usize) -> HashMap<usize, String>,
    T: Fn(usize, usize) -> String,
{
    if groups.is_empty() {
        return format!("{}\n(no events)\n", title_for_chunk(0, 0));
    }

    let grid_den = opts.flow_grid_denom.clamp(1, 64);
    let cell_ticks = (((ppq as f64) * 4.0) / (grid_den as f64)).round().max(1.0) as u32;

    let high_to_low: Vec<&TuningString> = opts.tuning.iter().rev().collect();
    let label_width = high_to_low
        .iter()
        .map(|s| note_name(s.open_note, opts.spelling).len())
        .max()
        .unwrap_or(2)
        + 1;

    let group_maps: Vec<HashMap<usize, String>> = groups
        .iter()
        .enumerate()
        .map(|(gi, g)| get_cells(g, gi))
        .collect();

    let max_w = group_maps
        .iter()
        .flat_map(|m| m.values())
        .map(|v| v.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let cell_w = max_w + 1;

    let first_tick = groups[0].tick;
    let last_tick = groups[groups.len() - 1].tick;
    let (mut cur_tick, _) = bar_info_at(first_tick, time_sigs, ppq);
    let mut bars: Vec<BarSlice> = Vec::new();

    while cur_tick <= last_tick && bars.len() < MAX_FLOW_BARS {
        let (_, measure_ticks) = bar_info_at(cur_tick, time_sigs, ppq);
        let cells = ((measure_ticks as f64) / (cell_ticks as f64))
            .round()
            .max(1.0) as usize;
        let (bar_num, _) = musical_position(cur_tick, time_sigs, ppq);
        bars.push(BarSlice {
            start_tick: cur_tick,
            cells,
            bar: bar_num,
            slots: vec![-1; cells],
        });
        cur_tick = cur_tick.saturating_add(measure_ticks);
    }

    if bars.is_empty() {
        bars.push(BarSlice {
            start_tick: first_tick,
            cells: 1,
            bar: 1,
            slots: vec![-1],
        });
    }

    let mut bi: usize = 0;
    for (gi, g) in groups.iter().enumerate() {
        while bi + 1 < bars.len() && bars[bi + 1].start_tick <= g.tick {
            bi += 1;
        }
        let b = &mut bars[bi];
        let raw_cell = (((g.tick.saturating_sub(b.start_tick)) as f64) / (cell_ticks as f64))
            .round() as usize;
        let mut cell = raw_cell.min(b.cells.saturating_sub(1));
        while cell < b.cells && b.slots[cell] != -1 {
            cell += 1;
        }
        let target_slot = cell.min(b.cells.saturating_sub(1));
        b.slots[target_slot] = gi as isize;
    }

    let mut lines: Vec<Vec<BarSlice>> = Vec::new();
    let mut cur_line: Vec<BarSlice> = Vec::new();
    let mut cur_width: usize = 0;

    for b in bars {
        let bw = b.cells * cell_w + 1;
        if !cur_line.is_empty()
            && (cur_line.len() >= FLOW_MAX_BARS_PER_LINE || cur_width + bw > FLOW_MAX_LINE_WIDTH)
        {
            lines.push(cur_line);
            cur_line = Vec::new();
            cur_width = 0;
        }
        cur_width += bw;
        cur_line.push(b);
    }
    if !cur_line.is_empty() {
        lines.push(cur_line);
    }

    let mut out = String::new();
    for ln in lines {
        let mut first_gi: Option<usize> = None;
        let mut last_gi: usize = 0;
        for b in &ln {
            for &slot in &b.slots {
                if slot >= 0 {
                    let gi = slot as usize;
                    first_gi = Some(first_gi.map_or(gi, |f| f.min(gi)));
                    last_gi = last_gi.max(gi);
                }
            }
        }
        let title = match first_gi {
            Some(f) => title_for_chunk(f, last_gi + 1),
            None => title_for_chunk(0, 0),
        };
        let _ = writeln!(out, "{title}");

        let mut ruler = String::new();
        ruler.push_str(&" ".repeat(label_width + 1));
        for b in &ln {
            let bar_str = b.bar.to_string();
            let span = b.cells * cell_w;
            ruler.push_str(&bar_str);
            if span > bar_str.len() {
                ruler.push_str(&" ".repeat(span - bar_str.len()));
            }
            ruler.push(' ');
        }
        let _ = writeln!(out, "{}", ruler.trim_end());

        for st in &high_to_low {
            let name = note_name(st.open_note, opts.spelling);
            let _ = write!(out, "{:>width$}|", name, width = label_width);
            for b in &ln {
                for &slot in &b.slots {
                    let cell_txt = if slot >= 0 {
                        group_maps[slot as usize]
                            .get(&st.low_index)
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    out.push_str(&fret_cell(&cell_txt, cell_w));
                }
                out.push('|');
            }
            out.push('\n');
        }
        out.push('\n');
    }

    out
}

fn all_notes_mapping_output(events: &[RawNoteEvent], opts: &TabOptions) -> String {
    let pitch_classes: HashSet<i32> = events.iter().map(|e| e.note.rem_euclid(12)).collect();
    let high_to_low: Vec<&TuningString> = opts.tuning.iter().rev().collect();
    let label_width = high_to_low
        .iter()
        .map(|s| pitch_class_name(s.open_note, opts.spelling).len())
        .max()
        .unwrap_or(1);
    let cell_width = 4.max(opts.max_fret.to_string().len() + 2);

    let mut lines = vec![
        "ALL NOTES MAPPING — combined MIDI pitch classes across the fretboard".to_string()
    ];
    for st in high_to_low {
        let mut line = format!(
            "{:>width$}-|",
            pitch_class_name(st.open_note, opts.spelling),
            width = label_width
        );
        for fret in opts.min_fret..=opts.max_fret {
            let pc = (st.open_note + fret).rem_euclid(12);
            if pitch_classes.contains(&pc) {
                line.push_str(&center_text(&fret.to_string(), cell_width, '-'));
            } else {
                line.push_str(&"-".repeat(cell_width));
            }
        }
        line.push('|');
        lines.push(line);
    }
    lines.push(String::new());
    lines.join("\n")
}

fn sequential_lowest_fret_output(
    events: &[RawNoteEvent],
    midi: &ExtractedMidi,
    ppq: u32,
    opts: &TabOptions,
    target_fret: i32,
) -> String {
    let mut groups: Vec<NoteGroup> = Vec::new();
    for e in events {
        match groups.last_mut() {
            Some(last) if last.tick == e.tick => {
                if !last.notes.contains(&e.note) {
                    last.notes.push(e.note);
                }
            }
            _ => {
                groups.push(NoteGroup {
                    tick: e.tick,
                    notes: vec![e.note],
                });
            }
        }
    }

    let assignments = arrange_playable_sequence(&groups, opts, target_fret);
    chunked_staff_output(
        &groups,
        &midi.time_signatures,
        ppq,
        opts,
        |g, index| {
            let assignment = &assignments[index];
            let mut map: HashMap<usize, String> = assignment
                .chosen
                .iter()
                .map(|(&k, &v)| (k, v.to_string()))
                .collect();
            if opts.include_unplayable && assignment.assigned < g.notes.len() {
                if let Some(unused) = opts.tuning.iter().find(|s| !map.contains_key(&s.low_index)) {
                    map.insert(unused.low_index, "x".to_string());
                }
            }
            map
        },
        |a, b| {
            format!(
                "SEQUENTIAL PLAYABLE TAB — time positions {}-{}\nExact MIDI pitches in chronological order; simultaneous notes form compact vertical shapes.",
                a + 1,
                b
            )
        },
    )
}

fn all_positions_output(
    groups: &[NoteGroup],
    midi: &ExtractedMidi,
    ppq: u32,
    opts: &TabOptions,
) -> String {
    chunked_staff_output(
        groups,
        &midi.time_signatures,
        ppq,
        opts,
        |g, _| {
            let mut map: HashMap<usize, String> = HashMap::new();
            for s in &opts.tuning {
                let frets: Vec<String> = g
                    .notes
                    .iter()
                    .filter_map(|&n| {
                        let f = n - s.open_note;
                        if f >= opts.min_fret && f <= opts.max_fret {
                            Some(f.to_string())
                        } else {
                            None
                        }
                    })
                    .collect();
                if !frets.is_empty() {
                    map.insert(s.low_index, frets.join("/"));
                }
            }
            if opts.include_unplayable && map.is_empty() {
                if let Some(first) = opts.tuning.first() {
                    map.insert(first.low_index, "x".to_string());
                }
            }
            map
        },
        |a, b| {
            format!(
                "ALL PLAYABLE POSITIONS — events {}-{}\nVertical repeats are alternate locations for the same MIDI pitch, not a chord.",
                a + 1,
                b
            )
        },
    )
}

fn lowest_output(
    groups: &[NoteGroup],
    midi: &ExtractedMidi,
    ppq: u32,
    opts: &TabOptions,
    target_fret: Option<i32>,
) -> String {
    let label_prefix = match target_fret {
        Some(tf) if tf != 0 => format!("FRET-{tf} CANDIDATE"),
        _ => "LOW-FRET CANDIDATE".to_string(),
    };

    chunked_staff_output(
        groups,
        &midi.time_signatures,
        ppq,
        opts,
        |g, _| {
            let (chosen, assigned) = best_assignment(&g.notes, opts, None, target_fret);
            let mut map: HashMap<usize, String> = chosen
                .into_iter()
                .map(|(k, v)| (k, v.to_string()))
                .collect();
            if opts.include_unplayable && assigned < g.notes.len() && map.is_empty() {
                if let Some(first) = opts.tuning.first() {
                    map.insert(first.low_index, "x".to_string());
                }
            }
            map
        },
        |a, b| {
            format!(
                "{label_prefix} — events {}-{}\nOne possible location per pitch; not optimized for performance.",
                a + 1,
                b
            )
        },
    )
}

fn position_passes_output(
    groups: &[NoteGroup],
    midi: &ExtractedMidi,
    ppq: u32,
    opts: &TabOptions,
) -> Result<String, String> {
    let mut starts: Vec<i32> = opts
        .position_starts
        .iter()
        .map(|&s| s.max(0))
        .collect();
    starts.sort_unstable();
    starts.dedup();

    if starts.is_empty() {
        return Err("Enter at least one fret-position start.".to_string());
    }

    let width = opts.position_width.clamp(1, 12);
    let open_note = if opts.open_in_all_bands {
        ", plus open strings"
    } else {
        ""
    };

    let mut sections = Vec::new();
    for start in starts {
        let end = opts.max_fret.min(start + width - 1);
        if end < opts.min_fret || start > opts.max_fret {
            continue;
        }
        let actual_start = start.max(opts.min_fret);
        let pos_name = if actual_start == 0 {
            "OPEN / LOW".to_string()
        } else {
            format!("{actual_start}th-FRET")
        };

        sections.push(chunked_staff_output(
            groups,
            &midi.time_signatures,
            ppq,
            opts,
            |g, _| {
                let (chosen, assigned) =
                    best_assignment(&g.notes, opts, Some((actual_start, end)), None);
                let mut map: HashMap<usize, String> = chosen
                    .into_iter()
                    .map(|(k, v)| (k, v.to_string()))
                    .collect();
                if opts.include_unplayable && assigned < g.notes.len() && map.is_empty() {
                    if let Some(first) = opts.tuning.first() {
                        map.insert(first.low_index, "x".to_string());
                    }
                }
                map
            },
            |a, b| {
                let band_extra = if actual_start == 0 { "" } else { open_note };
                format!(
                    "{pos_name} POSITION ({actual_start}-{end}) — events {}-{}\nOnly locations inside this fret band{band_extra} are shown; x means none fit.",
                    a + 1,
                    b
                )
            },
        ));
    }

    Ok(sections.join("\n"))
}

fn unique_output(groups: &[NoteGroup], opts: &TabOptions) -> String {
    let mut notes: Vec<i32> = groups.iter().flat_map(|g| g.notes.iter().copied()).collect();
    notes.sort_unstable();
    notes.dedup();

    let mut lines = vec!["UNIQUE-NOTE FRETBOARD INDEX".to_string()];
    for n in notes {
        let pos = positions_for(n, &opts.tuning, opts.min_fret, opts.max_fret);
        if pos.is_empty() && !opts.include_unplayable {
            continue;
        }
        let rhs = if pos.is_empty() {
            "OUT OF RANGE".to_string()
        } else {
            pos.into_iter()
                .rev()
                .map(|p| {
                    let open_midi = opts.tuning[p.low_index].open_note;
                    format!("{}:{}", note_name(open_midi, opts.spelling), p.fret)
                })
                .collect::<Vec<_>>()
                .join("   ")
        };
        lines.push(format!("{:<5} {rhs}", note_name(n, opts.spelling)));
    }
    lines.push(String::new());
    lines.join("\n")
}