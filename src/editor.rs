use crate::model::{
    track_fx, AtrRatio, BarLine, InstrumentKind, Song, Track, TrackEffectChange, TrackSpace,
    CHORD_TEMPLATES, MUTED_STRING, SCALE_TEMPLATES,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayWhileEditingMode {
    Off,
    CurrentTrack,
    AllTracks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorPos {
    pub track_idx: usize,
    pub space_idx: usize,
    /// -1 = top blank line text, 0..str_count-1 = visual string (0 = highest pitch string), str_count = bottom text
    pub visual_string: isize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    pub track_idx: usize,
    pub start_space: usize,
    pub end_space: usize,
}

#[derive(Clone, Debug)]
pub struct ClipboardTrackSlice {
    pub spaces: Vec<TrackSpace>,
    pub track_effects: BTreeMap<usize, Vec<TrackEffectChange>>,
}

#[derive(Clone, Debug)]
pub struct ClipboardData {
    pub all_tracks: bool,
    pub slices: Vec<ClipboardTrackSlice>,
}

pub struct EditorState {
    pub song: Song,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub undo_stack: Vec<Song>,
    pub redo_stack: Vec<Song>,
    pub cursor: CursorPos,
    pub selection_anchor: Option<(usize, usize)>,
    pub selection: Option<SelectionRange>,
    pub select_all_tracks: bool,
    pub clipboard: Option<ClipboardData>,
    pub digit_session: Option<(usize, usize, isize)>,
    pub last_track_fx_id: Option<u16>,
    pub play_while_editing: PlayWhileEditingMode,
    pub ignore_repeats_on_playback: bool,
    pub status_notice: Option<String>,
    next_uid: u64,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorState {
    pub fn new() -> Self {
        let song = Song::blank(16, 8);
        let next_uid = song.tracks.iter().map(|t| t.uid).max().unwrap_or(0) + 1;
        Self {
            song,
            file_path: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cursor: CursorPos {
                track_idx: 0,
                space_idx: 0,
                visual_string: 2,
            },
            selection_anchor: None,
            selection: None,
            select_all_tracks: false,
            clipboard: None,
            digit_session: None,
            last_track_fx_id: Some(track_fx::VOLUME),
            play_while_editing: PlayWhileEditingMode::CurrentTrack,
            ignore_repeats_on_playback: false,
            status_notice: None,
            next_uid,
        }
    }

    pub fn has_copyable_content(&self) -> bool {
        if self.selection.is_some() {
            return true;
        }
        let Some(tr) = self.current_track() else {
            return false;
        };
        let Some(sp) = tr.spaces.get(self.cursor.space_idx) else {
            return false;
        };
        sp.notes.iter().any(|&n| n != 0)
            || sp.effects.iter().any(|&e| e != 0)
            || sp.top_text.is_some()
            || sp.bottom_text.is_some()
            || tr.track_effects.contains_key(&self.cursor.space_idx)
    }

    pub fn has_valid_clipboard(&self) -> bool {
        self.clipboard
            .as_ref()
            .is_some_and(|c| !c.slices.is_empty() && c.slices.iter().any(|s| !s.spaces.is_empty()))
    }

    pub fn visual_to_logical(tr: &Track, visual_string: isize) -> usize {
        let count = tr.string_count as isize;
        let clamped = visual_string.clamp(0, (count - 1).max(0));
        ((count - 1) - clamped) as usize
    }

    pub fn logical_to_visual(tr: &Track, logical_string: usize) -> isize {
        (tr.string_count as isize - 1) - (logical_string as isize)
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.song.tracks.get(self.cursor.track_idx)
    }

    pub fn current_track_mut(&mut self) -> Option<&mut Track> {
        self.song.tracks.get_mut(self.cursor.track_idx)
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(self.song.clone());
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status_notice = Some("Nothing to undo.".to_string());
            return false;
        };
        self.redo_stack.push(self.song.clone());
        self.song = prev;
        self.clamp_cursor();
        self.selection = None;
        self.selection_anchor = None;
        self.digit_session = None;
        self.dirty = true;
        self.status_notice = Some("Undid last edit.".to_string());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status_notice = Some("Nothing to redo.".to_string());
            return false;
        };
        self.undo_stack.push(self.song.clone());
        self.song = next;
        self.clamp_cursor();
        self.selection = None;
        self.selection_anchor = None;
        self.digit_session = None;
        self.dirty = true;
        self.status_notice = Some("Redid edit.".to_string());
        true
    }

    pub fn load_song(&mut self, song: Song, path: Option<PathBuf>) {
        self.song = song;
        self.file_path = path;
        self.dirty = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.next_uid = self.song.tracks.iter().map(|t| t.uid).max().unwrap_or(0) + 1;
        self.cursor = CursorPos {
            track_idx: 0,
            space_idx: 0,
            visual_string: 0,
        };
        self.selection = None;
        self.selection_anchor = None;
        self.digit_session = None;
        self.clamp_cursor();
    }

    pub fn new_blank_song(&mut self, spaces_per_bar: usize, num_bars: usize, tempo: u16) {
        let mut s = Song::blank(spaces_per_bar.clamp(4, 64), num_bars.clamp(1, 256));
        s.initial_tempo = tempo.clamp(30, 500);
        self.load_song(s, None);
        self.status_notice = Some("Created new song.".to_string());
    }

    pub fn clamp_cursor(&mut self) {
        if self.song.tracks.is_empty() {
            self.cursor = CursorPos {
                track_idx: 0,
                space_idx: 0,
                visual_string: 0,
            };
            return;
        }
        self.cursor.track_idx = self.cursor.track_idx.min(self.song.tracks.len() - 1);
        let tr = &self.song.tracks[self.cursor.track_idx];
        let max_sp = tr.spaces.len().saturating_sub(1);
        self.cursor.space_idx = self.cursor.space_idx.min(max_sp);
        let min_v = if tr.show_top_line_text { -1 } else { 0 };
        let max_v = if tr.show_bottom_line_text {
            tr.string_count as isize
        } else {
            (tr.string_count as isize - 1).max(0)
        };
        self.cursor.visual_string = self.cursor.visual_string.clamp(min_v, max_v);
    }

    pub fn set_cursor(&mut self, track_idx: usize, space_idx: usize, visual_string: isize) {
        self.cursor = CursorPos {
            track_idx,
            space_idx,
            visual_string,
        };
        self.clamp_cursor();
        self.digit_session = None;
    }

    pub fn move_cursor_spaces(&mut self, delta: isize, extend_selection: bool) {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return };
        let old_sp = self.cursor.space_idx;
        let max_sp = tr.spaces.len().saturating_sub(1) as isize;
        let next_sp = (old_sp as isize + delta).clamp(0, max_sp) as usize;
        if extend_selection {
            let anchor = self.selection_anchor.unwrap_or((self.cursor.track_idx, old_sp));
            self.selection_anchor = Some(anchor);
            self.selection = Some(SelectionRange {
                track_idx: self.cursor.track_idx,
                start_space: anchor.1.min(next_sp),
                end_space: anchor.1.max(next_sp),
            });
        } else {
            self.selection = None;
            self.selection_anchor = None;
        }
        self.cursor.space_idx = next_sp;
        self.digit_session = None;
    }

    pub fn move_cursor_string(&mut self, delta: isize) {
        self.cursor.visual_string += delta;
        self.clamp_cursor();
        self.digit_session = None;
    }

    pub fn move_cursor_bar(&mut self, delta: isize, extend_selection: bool) {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return };
        let cur_plain = tr.track_space_to_plain(self.cursor.space_idx);
        let bars = self.song.sorted_bar_starts();
        if bars.is_empty() {
            return;
        }
        let cur_bar_idx = bars.iter().rposition(|&b| b <= cur_plain).unwrap_or(0);
        let next_bar_idx = if delta < 0 && cur_plain > bars[cur_bar_idx] {
            cur_bar_idx
        } else {
            (cur_bar_idx as isize + delta).clamp(0, bars.len() as isize - 1) as usize
        };
        let next_sp = tr.plain_to_track_space(bars[next_bar_idx]);
        let old_sp = self.cursor.space_idx;
        if extend_selection {
            let anchor = self.selection_anchor.unwrap_or((self.cursor.track_idx, old_sp));
            self.selection_anchor = Some(anchor);
            self.selection = Some(SelectionRange {
                track_idx: self.cursor.track_idx,
                start_space: anchor.1.min(next_sp),
                end_space: anchor.1.max(next_sp),
            });
        } else {
            self.selection = None;
            self.selection_anchor = None;
        }
        self.cursor.space_idx = next_sp;
        self.digit_session = None;
    }

    pub fn begin_drag_selection(&mut self, track_idx: usize, space_idx: usize, visual_string: isize) {
        self.cursor = CursorPos {
            track_idx,
            space_idx,
            visual_string,
        };
        self.clamp_cursor();
        let tr = self.cursor.track_idx;
        let sp = self.cursor.space_idx;
        self.selection_anchor = Some((tr, sp));
        self.select_all_tracks = false;
        self.selection = Some(SelectionRange {
            track_idx: tr,
            start_space: sp,
            end_space: sp,
        });
        self.digit_session = None;
    }

    pub fn update_drag_selection(&mut self, space_idx: usize, all_tracks: bool) {
        let Some((anchor_tr, anchor_sp)) = self.selection_anchor else { return };
        if anchor_tr != self.cursor.track_idx {
            return;
        }
        let max_sp = self.song.tracks[anchor_tr].spaces.len().saturating_sub(1);
        let clamped = space_idx.min(max_sp);
        self.cursor.space_idx = clamped;
        self.select_all_tracks = all_tracks;
        self.selection = Some(SelectionRange {
            track_idx: anchor_tr,
            start_space: anchor_sp.min(clamped),
            end_space: anchor_sp.max(clamped),
        });
    }

    pub fn enter_fret_digit(&mut self, digit: u8) -> bool {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        if self.cursor.visual_string < 0 || self.cursor.visual_string >= tr.string_count as isize {
            return false;
        }
        let logical = Self::visual_to_logical(tr, self.cursor.visual_string);
        let max_fret = tr.highest_note.clamp(1, 99);
        let cell_key = (self.cursor.track_idx, self.cursor.space_idx, self.cursor.visual_string);
        let cur_val = tr.spaces[self.cursor.space_idx].notes[logical];
        let existing_fret = if cur_val >= 0x80 {
            Some(cur_val - 0x80)
        } else {
            None
        };

        let next_fret = if self.digit_session == Some(cell_key) {
            if let Some(prev) = existing_fret {
                if prev > 0 && prev < 10 {
                    let combined = prev * 10 + digit;
                    if combined <= max_fret {
                        combined
                    } else {
                        digit
                    }
                } else {
                    digit
                }
            } else {
                digit
            }
        } else {
            digit
        };

        if next_fret > max_fret {
            self.status_notice = Some(format!(
                "Fret {next_fret} exceeds track highest note ({max_fret})."
            ));
            return false;
        }

        self.push_undo();
        self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx].notes[logical] =
            0x80 + next_fret;
        self.digit_session = Some(cell_key);
        true
    }

    pub fn enter_muted_or_stopped(&mut self, code: u8) -> bool {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        if self.cursor.visual_string < 0 || self.cursor.visual_string >= tr.string_count as isize {
            return false;
        }
        let logical = Self::visual_to_logical(tr, self.cursor.visual_string);
        self.push_undo();
        self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx].notes[logical] = code;
        self.digit_session = None;
        code == MUTED_STRING
    }

    pub fn enter_text_char(&mut self, ch: char) -> bool {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        let b = ch as u32;
        if !(32..=126).contains(&b) {
            return false;
        }
        let ascii = b as u8;
        if self.cursor.visual_string == -1 && tr.show_top_line_text {
            self.push_undo();
            let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
            tr_mut.spaces[self.cursor.space_idx].top_text = Some(ascii);
            self.move_cursor_spaces(1, false);
            return true;
        }
        if self.cursor.visual_string == tr.string_count as isize && tr.show_bottom_line_text {
            self.push_undo();
            let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
            tr_mut.spaces[self.cursor.space_idx].bottom_text = Some(ascii);
            self.move_cursor_spaces(1, false);
            return true;
        }
        false
    }

    pub fn clear_at_cursor_or_selection(&mut self, is_backspace: bool) {
        if let Some(sel) = self.selection {
            self.push_undo();
            let tracks_to_clear: Vec<usize> = if self.select_all_tracks {
                (0..self.song.tracks.len()).collect()
            } else {
                vec![sel.track_idx]
            };
            let anchor_tr = &self.song.tracks[sel.track_idx];
            let p_start = anchor_tr.track_space_to_plain(sel.start_space);
            let p_end = anchor_tr.track_space_to_plain(sel.end_space);
            for ti in tracks_to_clear {
                let Some(tr) = self.song.tracks.get_mut(ti) else { continue };
                let s0 = if ti == sel.track_idx {
                    sel.start_space
                } else {
                    tr.plain_to_track_space(p_start)
                };
                let s1 = if ti == sel.track_idx {
                    sel.end_space
                } else {
                    tr.plain_to_track_space(p_end)
                }
                .min(tr.spaces.len().saturating_sub(1));
                for sp in s0..=s1 {
                    tr.spaces[sp].notes = [0; 8];
                    tr.spaces[sp].effects = [0; 8];
                    tr.spaces[sp].top_text = None;
                    tr.spaces[sp].bottom_text = None;
                    tr.track_effects.remove(&sp);
                }
            }
            self.selection = None;
            self.selection_anchor = None;
            return;
        }

        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return };
        if self.cursor.visual_string == -1 {
            if is_backspace && self.cursor.space_idx > 0 {
                self.move_cursor_spaces(-1, false);
            }
            self.push_undo();
            self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx].top_text = None;
            return;
        }
        if self.cursor.visual_string == tr.string_count as isize {
            if is_backspace && self.cursor.space_idx > 0 {
                self.move_cursor_spaces(-1, false);
            }
            self.push_undo();
            self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx].bottom_text = None;
            return;
        }

        let logical = Self::visual_to_logical(tr, self.cursor.visual_string);
        self.push_undo();
        let sp = &mut self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx];
        if sp.effects[logical] != 0 && sp.notes[logical] != 0 && is_backspace {
            sp.effects[logical] = 0;
        } else {
            sp.notes[logical] = 0;
            sp.effects[logical] = 0;
        }
        self.digit_session = None;
    }

    pub fn clear_track_effects_at_cursor_or_selection(&mut self) {
        if let Some(sel) = self.selection {
            let tracks_to_clear: Vec<usize> = if self.select_all_tracks {
                (0..self.song.tracks.len()).collect()
            } else {
                vec![sel.track_idx]
            };
            let Some(anchor_tr) = self.song.tracks.get(sel.track_idx) else { return };
            let p_start = anchor_tr.track_space_to_plain(sel.start_space);
            let p_end = anchor_tr.track_space_to_plain(sel.end_space);

            let mut any_fx = false;
            for &ti in &tracks_to_clear {
                let Some(tr) = self.song.tracks.get(ti) else { continue };
                let s0 = if ti == sel.track_idx { sel.start_space } else { tr.plain_to_track_space(p_start) };
                let s1 = if ti == sel.track_idx { sel.end_space } else { tr.plain_to_track_space(p_end) }
                    .min(tr.spaces.len().saturating_sub(1));
                if (s0..=s1).any(|sp| tr.track_effects.contains_key(&sp)) {
                    any_fx = true;
                    break;
                }
            }
            if !any_fx {
                self.status_notice = Some("No track effects in selection.".to_string());
                return;
            }
            self.push_undo();
            for ti in tracks_to_clear {
                let Some(tr) = self.song.tracks.get_mut(ti) else { continue };
                let s0 = if ti == sel.track_idx { sel.start_space } else { tr.plain_to_track_space(p_start) };
                let s1 = if ti == sel.track_idx { sel.end_space } else { tr.plain_to_track_space(p_end) }
                    .min(tr.spaces.len().saturating_sub(1));
                for sp in s0..=s1 {
                    tr.track_effects.remove(&sp);
                }
            }
            self.status_notice = Some("Cleared track effects in selection.".to_string());
            return;
        }

        let ti = self.cursor.track_idx;
        let sp = self.cursor.space_idx;
        if self
            .song
            .tracks
            .get(ti)
            .is_some_and(|t| t.track_effects.contains_key(&sp))
        {
            self.push_undo();
            self.song.tracks[ti].track_effects.remove(&sp);
            self.status_notice = Some("Cleared track effects at cursor.".to_string());
        } else {
            self.status_notice = Some("No track effects at cursor.".to_string());
        }
    }

    pub fn toggle_string_effect(&mut self, code: u8) {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return };
        if self.cursor.visual_string < 0 || self.cursor.visual_string >= tr.string_count as isize {
            return;
        }
        let logical = Self::visual_to_logical(tr, self.cursor.visual_string);
        self.push_undo();
        let cell = &mut self.song.tracks[self.cursor.track_idx].spaces[self.cursor.space_idx].effects[logical];
        *cell = if *cell == code { 0 } else { code };
    }

    /// Pitch-preserving vertical move across adjacent strings (aborts if out-of-range or occupied).
    pub fn move_note_vertical(&mut self, visual_dir: isize) -> bool {
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        if self.cursor.visual_string < 0 || self.cursor.visual_string >= tr.string_count as isize {
            return false;
        }
        let target_v = self.cursor.visual_string + visual_dir;
        if target_v < 0 || target_v >= tr.string_count as isize {
            return false;
        }
        let sp_idx = self.cursor.space_idx;
        if sp_idx >= tr.spaces.len() {
            return false;
        }
        let src_l = Self::visual_to_logical(tr, self.cursor.visual_string);
        let dst_l = Self::visual_to_logical(tr, target_v);
        let src_note = tr.spaces[sp_idx].notes[src_l];
        if src_note == 0 {
            return false;
        }
        if tr.spaces[sp_idx].notes[dst_l] != 0 {
            self.status_notice = Some("Target string already has a note at this space.".to_string());
            return false;
        }

        let new_note = if src_note >= 0x80 {
            let old_fret = (src_note - 0x80) as i16;
            let new_fret = if tr.is_drum {
                old_fret
            } else {
                tr.open_string_midi(src_l) + old_fret - tr.open_string_midi(dst_l)
            };
            if new_fret < 0 || new_fret > tr.highest_note as i16 {
                self.status_notice = Some(format!(
                    "Cannot move note to adjacent string (fret {new_fret} out of 0..={}).",
                    tr.highest_note
                ));
                return false;
            }
            0x80 + new_fret as u8
        } else {
            src_note
        };

        self.push_undo();
        let sp = &mut self.song.tracks[self.cursor.track_idx].spaces[sp_idx];
        let src_eff = sp.effects[src_l];
        sp.notes[src_l] = 0;
        sp.effects[src_l] = 0;
        sp.notes[dst_l] = new_note;
        sp.effects[dst_l] = src_eff;
        self.cursor.visual_string = target_v;
        self.digit_session = None;
        true
    }

    pub fn shift_notes(&mut self, all_tracks: bool, dir: isize) {
        if dir == 0 {
            return;
        }
        let indices: Vec<usize> = if all_tracks {
            (0..self.song.tracks.len()).collect()
        } else {
            vec![self.cursor.track_idx]
        };
        let anchor_sp = self.cursor.space_idx;
        let anchor_plain = self
            .song
            .tracks
            .get(self.cursor.track_idx)
            .map_or(0, |t| t.track_space_to_plain(anchor_sp));

        self.push_undo();
        for ti in indices {
            let Some(tr) = self.song.tracks.get_mut(ti) else { continue };
            let start = if ti == self.cursor.track_idx {
                anchor_sp
            } else {
                tr.plain_to_track_space(anchor_plain)
            };
            let len = tr.spaces.len();
            if start >= len {
                continue;
            }
            if dir > 0 {
                // Shift right: duplicate blank at start, pop end
                tr.spaces.insert(start, TrackSpace::default());
                tr.spaces.pop();
                let mut new_fx = BTreeMap::new();
                for (sp, list) in tr.track_effects.iter() {
                    if *sp < start {
                        new_fx.insert(*sp, list.clone());
                    } else if *sp + 1 < len {
                        new_fx.insert(*sp + 1, list.clone());
                    }
                }
                tr.track_effects = new_fx;
            } else if start + 1 < len {
                tr.spaces.remove(start);
                tr.spaces.push(TrackSpace::default());
                let mut new_fx = BTreeMap::new();
                for (sp, list) in tr.track_effects.iter() {
                    if *sp < start {
                        new_fx.insert(*sp, list.clone());
                    } else if *sp > start {
                        new_fx.insert(*sp - 1, list.clone());
                    }
                }
                tr.track_effects = new_fx;
            }
        }
    }

    pub fn shift_bar_lines(&mut self, dir: isize) {
        if dir == 0 {
            return;
        }
        let Some(tr) = self.current_track() else { return };
        let plain = tr.track_space_to_plain(self.cursor.space_idx);
        self.push_undo();
        let max_sp = self.song.plain_space_count;
        let mut next_bars = BTreeMap::new();
        for (&pos, &bl) in &self.song.bar_lines {
            if pos == 0 || pos == max_sp {
                next_bars.insert(pos, bl);
            } else if pos >= plain {
                let moved = (pos as isize + dir).clamp(1, (max_sp.saturating_sub(1)) as isize) as usize;
                next_bars.insert(moved, bl);
            } else {
                next_bars.insert(pos, bl);
            }
        }
        self.song.bar_lines = next_bars;
    }

    pub fn copy(&mut self, cut: bool) {
        let anchor_ti = self
            .selection
            .map_or(self.cursor.track_idx, |sel| sel.track_idx);
        let Some(anchor_tr) = self.song.tracks.get(anchor_ti) else { return };
        let (s0, s1) = if let Some(sel) = self.selection {
            (
                sel.start_space,
                sel.end_space.min(anchor_tr.spaces.len().saturating_sub(1)),
            )
        } else {
            (self.cursor.space_idx, self.cursor.space_idx)
        };
        let p_start = anchor_tr.track_space_to_plain(s0);
        let p_end = anchor_tr.track_space_to_plain(s1);
        let all_tracks = self.select_all_tracks;

        let track_indices: Vec<usize> = if all_tracks {
            (0..self.song.tracks.len()).collect()
        } else {
            vec![anchor_ti]
        };

        let mut slices = Vec::with_capacity(track_indices.len());
        let mut ranges = Vec::with_capacity(track_indices.len());
        for &ti in &track_indices {
            let tr = &self.song.tracks[ti];
            let ts0 = if ti == anchor_ti {
                s0
            } else {
                tr.plain_to_track_space(p_start)
            };
            let ts1 = if ti == anchor_ti {
                s1
            } else {
                tr.plain_to_track_space(p_end)
            }
            .min(tr.spaces.len().saturating_sub(1));

            let (spaces, fx) = if ts0 <= ts1 && ts1 < tr.spaces.len() {
                let sp_vec = tr.spaces[ts0..=ts1].to_vec();
                let mut fx_map = BTreeMap::new();
                for sp in ts0..=ts1 {
                    if let Some(list) = tr.track_effects.get(&sp) {
                        fx_map.insert(sp - ts0, list.clone());
                    }
                }
                (sp_vec, fx_map)
            } else {
                (Vec::new(), BTreeMap::new())
            };
            ranges.push((ti, ts0, ts1));
            slices.push(ClipboardTrackSlice {
                spaces,
                track_effects: fx,
            });
        }

        let count = slices.first().map_or(0, |s| s.spaces.len());
        self.clipboard = Some(ClipboardData { all_tracks, slices });

        if cut {
            self.push_undo();
            for (ti, ts0, ts1) in ranges {
                let tr_mut = &mut self.song.tracks[ti];
                if ts0 <= ts1 && ts1 < tr_mut.spaces.len() {
                    for sp in ts0..=ts1 {
                        tr_mut.spaces[sp].notes = [0; 8];
                        tr_mut.spaces[sp].effects = [0; 8];
                        tr_mut.spaces[sp].top_text = None;
                        tr_mut.spaces[sp].bottom_text = None;
                        tr_mut.track_effects.remove(&sp);
                    }
                }
            }
            self.status_notice = Some(if all_tracks {
                format!("Cut {count} space(s) across all tracks.")
            } else {
                format!("Cut {count} space(s).")
            });
        } else {
            self.status_notice = Some(if all_tracks {
                format!("Copied {count} space(s) across all tracks.")
            } else {
                format!("Copied {count} space(s).")
            });
        }
    }

    pub fn paste(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            self.status_notice = Some("Clipboard is empty.".to_string());
            return;
        };
        if clip.slices.is_empty() {
            return;
        }
        let Some(cur_tr) = self.current_track() else { return };
        let cursor_plain = cur_tr.track_space_to_plain(self.cursor.space_idx);
        let anchor_ti = self.cursor.track_idx;

        self.push_undo();
        if clip.all_tracks {
            let mut pasted_cols = 0usize;
            for (ti, slice) in clip.slices.iter().enumerate() {
                let Some(tr) = self.song.tracks.get_mut(ti) else { break };
                let tr_len = tr.spaces.len();
                let start = if ti == anchor_ti {
                    self.cursor.space_idx
                } else {
                    tr.plain_to_track_space(cursor_plain)
                };
                pasted_cols = pasted_cols.max(slice.spaces.len());
                for (i, sp_data) in slice.spaces.iter().enumerate() {
                    let dst = start + i;
                    if dst >= tr_len {
                        break;
                    }
                    tr.spaces[dst].notes = sp_data.notes;
                    tr.spaces[dst].effects = sp_data.effects;
                    tr.spaces[dst].top_text = sp_data.top_text;
                    tr.spaces[dst].bottom_text = sp_data.bottom_text;
                    if let Some(effs) = slice.track_effects.get(&i) {
                        tr.track_effects.insert(dst, effs.clone());
                    } else {
                        tr.track_effects.remove(&dst);
                    }
                }
            }
            self.status_notice = Some(format!("Pasted {pasted_cols} space(s) across all tracks."));
        } else {
            let slice = &clip.slices[0];
            let tr = &mut self.song.tracks[anchor_ti];
            let tr_len = tr.spaces.len();
            let start = self.cursor.space_idx;
            for (i, sp_data) in slice.spaces.iter().enumerate() {
                let dst = start + i;
                if dst >= tr_len {
                    break;
                }
                tr.spaces[dst].notes = sp_data.notes;
                tr.spaces[dst].effects = sp_data.effects;
                tr.spaces[dst].top_text = sp_data.top_text;
                tr.spaces[dst].bottom_text = sp_data.bottom_text;
                if let Some(effs) = slice.track_effects.get(&i) {
                    tr.track_effects.insert(dst, effs.clone());
                } else {
                    tr.track_effects.remove(&dst);
                }
            }
            self.status_notice = Some(format!("Pasted {} space(s).", slice.spaces.len()));
        }
    }

    pub fn current_bar_plain_bounds(&self) -> (usize, usize) {
        let cur_plain = self
            .current_track()
            .map_or(0, |t| t.track_space_to_plain(self.cursor.space_idx));
        let bars = self.song.sorted_bar_starts();
        let idx = bars.iter().rposition(|&b| b <= cur_plain).unwrap_or(0);
        let start = bars.get(idx).copied().unwrap_or(0);
        let end = bars
            .get(idx + 1)
            .copied()
            .unwrap_or(self.song.plain_space_count);
        (start, end.max(start + 1))
    }

    /// Duplicates the bar at the cursor across all tracks immediately after the current bar.
    pub fn duplicate_current_bar(&mut self) {
        let (bar_start, bar_end) = self.current_bar_plain_bounds();
        let bar_len = bar_end - bar_start;
        self.push_undo();

        // Shift bar lines at or after bar_end forward by bar_len, preserving bars inside [bar_start, bar_end)
        let mut next_bars = BTreeMap::new();
        for (&pos, &bl) in &self.song.bar_lines {
            if pos <= bar_end {
                next_bars.insert(pos, bl);
            } else {
                next_bars.insert(pos + bar_len, bl);
            }
        }
        // Insert new closing bar line for duplicated bar
        next_bars.entry(bar_end + bar_len).or_insert_with(BarLine::default);
        self.song.bar_lines = next_bars;
        self.song.plain_space_count += bar_len;

        for tr in &mut self.song.tracks {
            let s0 = tr.plain_to_track_space(bar_start);
            let s1 = tr.plain_to_track_space(bar_end).min(tr.spaces.len());
            if s1 <= s0 {
                continue;
            }
            let slice = tr.spaces[s0..s1].to_vec();
            let slice_len = slice.len();
            tr.spaces.splice(s1..s1, slice);

            let mut updated_fx = BTreeMap::new();
            for (&sp, effs) in &tr.track_effects {
                if sp < s1 {
                    updated_fx.insert(sp, effs.clone());
                    if sp >= s0 {
                        updated_fx.insert(sp + slice_len, effs.clone());
                    }
                } else {
                    updated_fx.insert(sp + slice_len, effs.clone());
                }
            }
            tr.track_effects = updated_fx;
        }
        self.status_notice = Some(format!("Duplicated {bar_len}-space bar."));
    }

    /// Copies the current bar's contents and overwrites the next bar on the active track.
    pub fn paste_bar_into_next(&mut self) {
        let (bar_start, bar_end) = self.current_bar_plain_bounds();
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return };
        let s0 = tr.plain_to_track_space(bar_start);
        let s1 = tr.plain_to_track_space(bar_end).min(tr.spaces.len());
        if s1 <= s0 {
            return;
        }
        let len = s1 - s0;
        let dst0 = s1;
        if dst0 >= tr.spaces.len() {
            self.status_notice = Some("No following bar to paste into — try Duplicate Bar instead.".to_string());
            return;
        }
        self.push_undo();
        let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
        let src_spaces = tr_mut.spaces[s0..s1].to_vec();
        let mut copied_fx = Vec::new();
        for offset in 0..len {
            if dst0 + offset >= tr_mut.spaces.len() {
                break;
            }
            tr_mut.spaces[dst0 + offset] = src_spaces[offset].clone();
            if let Some(effs) = tr_mut.track_effects.get(&(s0 + offset)) {
                copied_fx.push((dst0 + offset, effs.clone()));
            } else {
                tr_mut.track_effects.remove(&(dst0 + offset));
            }
        }
        for (dst, effs) in copied_fx {
            tr_mut.track_effects.insert(dst, effs);
        }
        self.cursor.space_idx = dst0;
        self.status_notice = Some("Copied current bar into next bar.".to_string());
    }

    pub fn insert_chord(&mut self, root_fret: u8, template_idx: usize, start_visual_str: usize) -> bool {
        let Some(tpl) = CHORD_TEMPLATES.get(template_idx) else { return false };
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        if tr.is_drum {
            self.status_notice = Some("Chord helper is not applicable to drum tracks.".to_string());
            return false;
        }
        let str_count = tr.string_count as usize;
        if start_visual_str >= str_count {
            return false;
        }
        let root_logical = Self::visual_to_logical(tr, start_visual_str as isize);
        let root_midi = tr.open_string_midi(root_logical) + root_fret as i16;
        let max_fret = tr.highest_note as i16;

        // Place chord tones upward visually (from start_visual_str toward string 0 = higher pitch strings)
        self.push_undo();
        let sp = self.cursor.space_idx;
        let mut placed = 0usize;
        for (idx, &interval) in tpl.intervals.iter().enumerate() {
            let target_v = start_visual_str as isize - idx as isize;
            if target_v < 0 {
                break;
            }
            let target_l = Self::visual_to_logical(&self.song.tracks[self.cursor.track_idx], target_v);
            let desired_midi = root_midi + interval;
            let open_midi = self.song.tracks[self.cursor.track_idx].open_string_midi(target_l);
            let mut fret = desired_midi - open_midi;
            while fret < 0 {
                fret += 12;
            }
            while fret > max_fret && fret >= 12 {
                fret -= 12;
            }
            if fret >= 0 && fret <= max_fret {
                self.song.tracks[self.cursor.track_idx].spaces[sp].notes[target_l] = 0x80 + fret as u8;
                placed += 1;
            }
        }
        self.status_notice = Some(format!("Inserted {} chord ({placed} notes).", tpl.name));
        placed > 0
    }

    pub fn insert_scale(&mut self, root_fret: u8, template_idx: usize, step_spaces: usize) -> bool {
        let Some(tpl) = SCALE_TEMPLATES.get(template_idx) else { return false };
        let Some(tr) = self.song.tracks.get(self.cursor.track_idx) else { return false };
        if tr.is_drum {
            self.status_notice = Some("Scale helper is not applicable to drum tracks.".to_string());
            return false;
        }
        let start_v = self.cursor.visual_string.clamp(0, tr.string_count as isize - 1);
        let root_l = Self::visual_to_logical(tr, start_v);
        let root_midi = tr.open_string_midi(root_l) + root_fret as i16;
        let step = step_spaces.clamp(1, 8);
        let max_fret = tr.highest_note as i16;

        self.push_undo();
        let start_sp = self.cursor.space_idx;
        let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
        let mut placed = 0usize;
        for (i, &interval) in tpl.intervals.iter().enumerate() {
            let sp = start_sp + i * step;
            if sp >= tr_mut.spaces.len() {
                break;
            }
            let target_midi = root_midi + interval;
            // Pick best string keeping fret near root_fret (within [root_fret - 2 .. root_fret + 5])
            let mut best: Option<(usize, i16, i16)> = None;
            for ls in 0..(tr_mut.string_count as usize) {
                let fret = target_midi - tr_mut.open_string_midi(ls);
                if fret >= 0 && fret <= max_fret {
                    let dist = (fret - root_fret as i16).abs();
                    if best.is_none_or(|b| dist < b.2) {
                        best = Some((ls, fret, dist));
                    }
                }
            }
            if let Some((ls, fret, _)) = best {
                tr_mut.spaces[sp].notes[ls] = 0x80 + fret as u8;
                placed += 1;
            }
        }
        self.status_notice = Some(format!("Inserted {} scale ({placed} notes).", tpl.name));
        placed > 0
    }

    pub fn toggle_barline_at_cursor(&mut self) {
        let Some(tr) = self.current_track() else { return };
        let plain = tr.track_space_to_plain(self.cursor.space_idx);
        if plain == 0 || plain >= self.song.plain_space_count {
            return;
        }
        self.push_undo();
        if self.song.bar_lines.contains_key(&plain) {
            self.song.bar_lines.remove(&plain);
        } else {
            self.song.bar_lines.insert(plain, BarLine::default());
        }
    }

    pub fn toggle_staff_break(&mut self) {
        let Some(tr) = self.current_track() else { return };
        let plain = tr.track_space_to_plain(self.cursor.space_idx);
        self.push_undo();
        let entry = self.song.bar_lines.entry(plain).or_default();
        entry.is_double_bar = !entry.is_double_bar;
    }

    pub fn toggle_open_repeat(&mut self) {
        let Some(tr) = self.current_track() else { return };
        let plain = tr.track_space_to_plain(self.cursor.space_idx);
        self.push_undo();
        let entry = self.song.bar_lines.entry(plain).or_default();
        entry.is_open_repeat = !entry.is_open_repeat;
    }

    pub fn set_close_repeat(&mut self, repeat_count: Option<u8>) {
        let Some(tr) = self.current_track() else { return };
        let plain = tr.track_space_to_plain(self.cursor.space_idx);
        if plain == 0 {
            return;
        }
        self.push_undo();
        let entry = self.song.bar_lines.entry(plain).or_default();
        if let Some(count) = repeat_count {
            entry.is_close_repeat = true;
            entry.repeat_count = count.clamp(1, 32);
        } else {
            entry.is_close_repeat = false;
            entry.repeat_count = 1;
        }
    }

    pub fn apply_atr(&mut self, den: u8, num: u8, fallback_plain_len: usize) {
        if den <= 1 && num <= 1 {
            self.remove_atr();
            return;
        }
        let Some(tr) = self.current_track() else { return };
        let positions = tr.space_plain_positions();
        let (start_plain, end_plain) = if let Some(sel) = self.selection {
            let s = sel.start_space.min(positions.len().saturating_sub(1));
            let e = sel.end_space.min(positions.len().saturating_sub(1));
            let sp = (positions[s].0 + 1e-6).floor() as usize;
            let ep = (positions[e].0 + positions[e].1 - 1e-6).ceil() as usize;
            (sp, ep.max(sp + 1))
        } else {
            let sp = tr.track_space_to_plain(self.cursor.space_idx);
            (sp, sp + fallback_plain_len.max(1))
        };
        let end_plain = end_plain.min(self.song.plain_space_count);
        let plain_span = end_plain.saturating_sub(start_plain);
        if plain_span == 0 {
            return;
        }

        let start_idx = positions
            .iter()
            .position(|&(p, _)| p + 1e-6 >= start_plain as f64)
            .unwrap_or(tr.spaces.len());
        let end_idx = positions
            .iter()
            .position(|&(p, _)| p + 1e-6 >= end_plain as f64)
            .unwrap_or(tr.spaces.len());
        if end_idx <= start_idx {
            return;
        }

        let d = den.max(1) as usize;
        let n = num.max(1) as usize;
        let target_count = ((plain_span * n + d / 2) / d).max(1);
        let ratio = AtrRatio {
            den: den.max(1),
            num: num.max(1),
        };

        self.push_undo();
        let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
        let mut new_spaces = Vec::with_capacity(target_count);
        for k in 0..target_count {
            let mut sp = if start_idx + k < end_idx {
                tr_mut.spaces[start_idx + k].clone()
            } else {
                TrackSpace::default()
            };
            sp.atr = Some(ratio);
            new_spaces.push(sp);
        }

        let old_len = end_idx - start_idx;
        let delta = target_count as isize - old_len as isize;
        tr_mut.spaces.splice(start_idx..end_idx, new_spaces);

        if delta != 0 {
            let mut next_fx = BTreeMap::new();
            for (&sp, effs) in &tr_mut.track_effects {
                if sp < start_idx {
                    next_fx.insert(sp, effs.clone());
                } else if sp >= end_idx {
                    let moved = (sp as isize + delta).max(0) as usize;
                    next_fx.insert(moved, effs.clone());
                } else if (sp - start_idx) < target_count {
                    next_fx.insert(sp, effs.clone());
                }
            }
            tr_mut.track_effects = next_fx;
        }

        self.selection = None;
        self.selection_anchor = None;
        self.cursor.space_idx = start_idx;
        self.clamp_cursor();
        self.status_notice = Some(format!(
            "Applied {den}/{num} ATR ({target_count} spaces across {plain_span} plain)."
        ));
    }

    pub fn remove_atr(&mut self) {
        let Some(tr) = self.current_track() else { return };
        let cur = self.cursor.space_idx;
        if cur >= tr.spaces.len()
            || !tr.spaces[cur].atr.is_some_and(|a| !a.is_normal())
        {
            self.status_notice = Some("Cursor is not inside an Alternate-Time Region.".to_string());
            return;
        }

        let mut s = cur;
        while s > 0 && tr.spaces[s - 1].atr.is_some_and(|a| !a.is_normal()) {
            s -= 1;
        }
        let mut e = cur;
        while e + 1 < tr.spaces.len() && tr.spaces[e + 1].atr.is_some_and(|a| !a.is_normal()) {
            e += 1;
        }

        let mut plain_span = 0.0f64;
        for k in s..=e {
            plain_span += tr.spaces[k].atr.map_or(1.0, |a| a.factor());
        }
        let restored_count = (plain_span.round() as usize).max(1);
        let old_len = e - s + 1;
        let delta = restored_count as isize - old_len as isize;

        self.push_undo();
        let tr_mut = &mut self.song.tracks[self.cursor.track_idx];
        let mut restored = Vec::with_capacity(restored_count);
        for k in 0..restored_count {
            let mut sp = if s + k <= e {
                tr_mut.spaces[s + k].clone()
            } else {
                TrackSpace::default()
            };
            sp.atr = None;
            restored.push(sp);
        }
        tr_mut.spaces.splice(s..=e, restored);

        if delta != 0 {
            let mut next_fx = BTreeMap::new();
            for (&sp, effs) in &tr_mut.track_effects {
                if sp < s {
                    next_fx.insert(sp, effs.clone());
                } else if sp > e {
                    let moved = (sp as isize + delta).max(0) as usize;
                    next_fx.insert(moved, effs.clone());
                } else if (sp - s) < restored_count {
                    next_fx.insert(sp, effs.clone());
                }
            }
            tr_mut.track_effects = next_fx;
        }

        self.selection = None;
        self.selection_anchor = None;
        self.cursor.space_idx = s;
        self.clamp_cursor();
        self.status_notice = Some(format!("Restored {restored_count} normal space(s)."));
    }

    pub fn insert_configured_track(&mut self, mut tr: Track) {
        self.push_undo();
        let space_count = self
            .song
            .tracks
            .first()
            .map_or(self.song.plain_space_count, |t| t.spaces.len());
        let uid = self.next_uid;
        self.next_uid += 1;
        tr.uid = uid;
        tr.spaces.resize(space_count, TrackSpace::default());
        self.song.tracks.push(tr);
        self.cursor.track_idx = self.song.tracks.len() - 1;
        self.clamp_cursor();
        self.status_notice = Some(format!("Added Track {}.", self.song.tracks.len()));
    }

    pub fn delete_track(&mut self, idx: usize) {
        if self.song.tracks.len() <= 1 || idx >= self.song.tracks.len() {
            return;
        }
        self.push_undo();
        self.song.tracks.remove(idx);
        self.clamp_cursor();
    }

    pub fn move_track(&mut self, idx: usize, dir: isize) {
        let target = idx as isize + dir;
        if target < 0 || target >= self.song.tracks.len() as isize {
            return;
        }
        self.push_undo();
        self.song.tracks.swap(idx, target as usize);
        if self.cursor.track_idx == idx {
            self.cursor.track_idx = target as usize;
        } else if self.cursor.track_idx == target as usize {
            self.cursor.track_idx = idx;
        }
    }

    pub fn add_bars(&mut self, num_bars: usize, spaces_per_bar: usize, at_end: bool) {
        let bars_n = num_bars.clamp(1, 128);
        let spb = spaces_per_bar.clamp(4, 64);
        let added_plain = bars_n * spb;
        self.push_undo();
        if at_end {
            let old_end = self.song.plain_space_count;
            for b in 0..=bars_n {
                self.song.bar_lines.entry(old_end + b * spb).or_default();
            }
            self.song.plain_space_count += added_plain;
            for tr in &mut self.song.tracks {
                tr.spaces.resize(tr.spaces.len() + added_plain, TrackSpace::default());
            }
        } else {
            let (cur_bar_start, _) = self.current_bar_plain_bounds();
            let mut next_bars = BTreeMap::new();
            for (&pos, &bl) in &self.song.bar_lines {
                if pos < cur_bar_start {
                    next_bars.insert(pos, bl);
                } else {
                    next_bars.insert(pos + added_plain, bl);
                }
            }
            for b in 0..bars_n {
                next_bars.entry(cur_bar_start + b * spb).or_default();
            }
            self.song.bar_lines = next_bars;
            self.song.plain_space_count += added_plain;
            for tr in &mut self.song.tracks {
                let s0 = tr.plain_to_track_space(cur_bar_start);
                tr.spaces.splice(s0..s0, vec![TrackSpace::default(); added_plain]);
                let mut next_fx = BTreeMap::new();
                for (&sp, effs) in &tr.track_effects {
                    if sp < s0 {
                        next_fx.insert(sp, effs.clone());
                    } else {
                        next_fx.insert(sp + added_plain, effs.clone());
                    }
                }
                tr.track_effects = next_fx;
            }
        }
    }

    pub fn recreate_bar_lines(&mut self, spaces_per_bar: usize) {
        let spb = spaces_per_bar.clamp(4, 64);
        self.push_undo();
        self.song.bar_lines.clear();
        let mut p = 0usize;
        while p <= self.song.plain_space_count {
            self.song.bar_lines.insert(p, BarLine::default());
            p += spb;
        }
        self.song
            .bar_lines
            .entry(self.song.plain_space_count)
            .or_default();
    }

    pub fn add_or_update_track_effect(&mut self, fx: TrackEffectChange) {
        let sp = self.cursor.space_idx;
        let ti = self.cursor.track_idx;
        if ti >= self.song.tracks.len() {
            return;
        }
        self.push_undo();
        self.last_track_fx_id = Some(fx.id);
        let list = self.song.tracks[ti].track_effects.entry(sp).or_default();
        if let Some(existing) = list.iter_mut().find(|e| e.id == fx.id) {
            existing.value = fx.value;
        } else {
            list.push(fx);
        }
    }

    pub fn set_track_effects_at(&mut self, ti: usize, sp: usize, effects: Vec<TrackEffectChange>) {
        if ti >= self.song.tracks.len() || sp >= self.song.tracks[ti].spaces.len() {
            return;
        }
        self.push_undo();
        if let Some(first) = effects.first() {
            self.last_track_fx_id = Some(first.id);
        }
        let map = &mut self.song.tracks[ti].track_effects;
        if effects.is_empty() {
            map.remove(&sp);
        } else {
            map.insert(sp, effects);
        }
    }
}

#[allow(dead_code)]
pub fn create_showcase_song() -> Song {
    let mut song = Song::blank(16, 4);
    song.initial_tempo = 128;
    song.metadata.title = "Midnight Skyline".to_string();
    song.metadata.artist = "Rabit Showcase".to_string();
    song.metadata.album = "Modern Tablature".to_string();
    song.metadata.transcribed_by = "Rabit Studio".to_string();
    song.metadata.comment =
        "Demonstrates soft notes (85% vel), inline phrasing (5h6p5), track effects (V/T/R/+), and repeats."
            .to_string();

    if let Some(bl) = song.bar_lines.get_mut(&0) {
        bl.is_open_repeat = true;
    }
    if let Some(bl) = song.bar_lines.get_mut(&32) {
        bl.is_double_bar = true;
        bl.is_close_repeat = true;
        bl.repeat_count = 2;
    }

    // Track 1: Clean Electric Guitar
    {
        let tr = &mut song.tracks[0];
        tr.clean_program = 27;
        tr.volume = 104;
        tr.reverb = 40;
        tr.pan = 48;
        tr.show_top_line_text = true;
        tr.show_bottom_line_text = true;

        let riff: &[(usize, usize, u8, u8)] = &[
            // Bar 1
            (0, 0, 0, 0),
            (2, 1, 2, 0),
            (4, 2, 2, 0),
            (6, 3, 0, 0x28),
            (8, 2, 5, 0),
            (9, 2, 6, 0x68), // h
            (10, 2, 5, 0x70), // p
            (12, 1, 2, 0),
            (14, 0, 0, 0x28),
            // Bar 2
            (16, 1, 3, 0),
            (18, 2, 5, 0),
            (20, 3, 5, 0),
            (22, 4, 5, 0x28),
            (24, 4, 7, 0x2F), // /
            (26, 4, 8, 0x7E), // ~
            (28, 3, 5, 0),
            // Bar 3
            (32, 0, 3, 0),
            (34, 1, 5, 0),
            (36, 2, 5, 0),
            (38, 3, 4, 0),
            (40, 4, 5, 0),
            (42, 3, 4, 0x28),
            (44, 2, 5, 0),
            // Bar 4
            (48, 0, 5, 0),
            (50, 1, 7, 0),
            (52, 2, 7, 0),
            (54, 3, 5, 0),
            (56, 3, 7, 0x62), // bend
            (60, 0, 0, 0),
        ];
        for &(sp, ls, fret, eff) in riff {
            tr.spaces[sp].notes[ls] = 0x80 + fret;
            tr.spaces[sp].effects[ls] = eff;
        }
        for (i, ch) in "Intro Riff".bytes().enumerate() {
            tr.spaces[i].top_text = Some(ch);
        }
        for (i, ch) in "let ring".bytes().enumerate() {
            tr.spaces[32 + i].bottom_text = Some(ch);
        }
        tr.track_effects.insert(
            0,
            vec![
                TrackEffectChange { id: track_fx::VOLUME, value: 108 },
                TrackEffectChange { id: track_fx::REVERB, value: 48 },
            ],
        );
        tr.track_effects.insert(
            32,
            vec![TrackEffectChange { id: track_fx::TEMPO, value: 136 }],
        );
        tr.track_effects.insert(
            48,
            vec![TrackEffectChange { id: track_fx::VOLUME, value: 118 }],
        );
    }

    // Track 2: Fingered Bass
    let mut bass = Track::new(InstrumentKind::Bass4, 64, 2);
    bass.clean_program = 33;
    bass.volume = 110;
    bass.pan = 64;
    for bar in 0..4 {
        let base = bar * 16;
        let root = [0u8, 3, 3, 5][bar];
        bass.spaces[base].notes[0] = 0x80 + root;
        bass.spaces[base + 4].notes[0] = 0x80 + root;
        bass.spaces[base + 6].notes[0] = 0x80 + root;
        bass.spaces[base + 6].effects[0] = 0x28;
        bass.spaces[base + 8].notes[1] = 0x80 + root + 2;
        bass.spaces[base + 12].notes[0] = 0x80 + root;
    }
    song.tracks.push(bass);

    // Track 3: Drums
    let mut drums = Track::new(InstrumentKind::Drums6, 64, 3);
    for bar in 0..4 {
        let base = bar * 16;
        for q in 0..4 {
            let sp = base + q * 4;
            drums.spaces[sp].notes[2] = 0x80 + 42; // Closed Hi-Hat
            drums.spaces[sp + 2].notes[2] = 0x80 + 42;
            drums.spaces[sp + 2].effects[2] = 0x28;
            if q == 0 || q == 2 {
                drums.spaces[sp].notes[0] = 0x80 + 36; // Kick
            } else {
                drums.spaces[sp].notes[1] = 0x80 + 38; // Snare
            }
        }
    }
    song.tracks.push(drums);

    song
}
