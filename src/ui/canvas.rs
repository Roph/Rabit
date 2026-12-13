use crate::editor::{CursorPos, EditorState, SelectionRange};
use crate::midi::PlaybackShared;
use crate::model::{Song, Track, MUTED_STRING, STOPPED_STRING};
use crate::theme::{AppOptions, ThemeColors};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Debug)]
pub enum CanvasAction {
    None,
    PreviewSpace,
    OpenTrackEffects,
    OpenTrackProperties(usize),
}

struct TrackLayout {
    track_idx: usize,
    y_top: f32,
    y_bottom: f32,
    string_ys: Vec<f32>,
    top_text_y: Option<f32>,
    bottom_text_y: Option<f32>,
    fx_y: f32,
}

pub fn render_tab_canvas(
    ui: &mut Ui,
    editor: &mut EditorState,
    options: &AppOptions,
    playback: PlaybackShared,
    scroll_to_cursor: &mut bool,
) -> CanvasAction {
    let colors = options.active_colors();
    let zoom = options.zoom.clamp(0.6, 2.2);
    let col_w = 22.0 * zoom;
    let row_h = 15.0 * zoom;
    let ruler_h = 26.0 * zoom;
    let gutter_w = 64.0 * zoom;
    let track_header_h = 18.0 * zoom;
    let fx_row_h = 16.0 * zoom;
    let track_gap = 10.0 * zoom;

    let normal_font = (options.fonts.normal_size * zoom).clamp(8.0, 28.0);
    let small_font = (options.fonts.small_size * zoom).clamp(7.0, 22.0);

    let bg_color = ThemeColors::c(colors.background);
    let line_color = ThemeColors::c(colors.lines);
    let bar_color = ThemeColors::c(colors.bar_lines);
    let tuning_color = ThemeColors::c(colors.tuning_text);
    let num_color = ThemeColors::c(colors.numbers);
    let eff_color = ThemeColors::c(colors.effects);
    let fx_color = ThemeColors::c(colors.track_effects);
    let text_line_color = ThemeColors::c(colors.blank_line_text);
    let hi_color = ThemeColors::c(colors.note_highlight);
    let accent_color = ThemeColors::c(colors.accent);
    let chrome_surface = ThemeColors::c(colors.chrome_surface);
    let chrome_border = ThemeColors::c(colors.chrome_border);

    let mut action = CanvasAction::None;

    // Precompute track vertical layout
    let mut layouts = Vec::with_capacity(editor.song.tracks.len());
    let mut cur_y = ruler_h + 6.0 * zoom;
    for (ti, tr) in editor.song.tracks.iter().enumerate() {
        let y_top = cur_y;
        cur_y += track_header_h;
        let top_text_y = if tr.show_top_line_text {
            let y = cur_y + row_h * 0.5;
            cur_y += row_h;
            Some(y)
        } else {
            None
        };
        let mut string_ys = Vec::with_capacity(tr.string_count as usize);
        for _ in 0..(tr.string_count as usize) {
            string_ys.push(cur_y + row_h * 0.5);
            cur_y += row_h;
        }
        let bottom_text_y = if tr.show_bottom_line_text {
            let y = cur_y + row_h * 0.5;
            cur_y += row_h;
            Some(y)
        } else {
            None
        };
        let fx_y = cur_y + fx_row_h * 0.5;
        cur_y += fx_row_h;
        let y_bottom = cur_y;
        layouts.push(TrackLayout {
            track_idx: ti,
            y_top,
            y_bottom,
            string_ys,
            top_text_y,
            bottom_text_y,
            fx_y,
        });
        cur_y += track_gap;
    }

    let content_cols = editor.song.plain_space_count.max(16) + 2;
    let total_w = gutter_w + (content_cols as f32) * col_w;
    let total_h = cur_y.max(ui.available_height());

    let mut scroll_area = egui::ScrollArea::both()
        .id_salt("rabit_tab_scroll")
        .auto_shrink([false, false]);

    if *scroll_to_cursor {
        if let Some(tr) = editor.song.tracks.get(editor.cursor.track_idx) {
            let plain = tr.track_space_to_plain(editor.cursor.space_idx);
            let target_x = if options.scroll_bar_at_a_time {
                let (b0, _) = editor.current_bar_plain_bounds();
                (b0 as f32 * col_w - 24.0 * zoom).max(0.0)
            } else {
                (plain as f32 * col_w - ui.available_width() * 0.35).max(0.0)
            };
            scroll_area = scroll_area.horizontal_scroll_offset(target_x);
        }
        *scroll_to_cursor = false;
    }

    scroll_area.show(ui, |ui| {
        let (alloc_rect, response) =
            ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click_and_drag());
        let clip = ui.clip_rect();
        let origin = alloc_rect.min;
        let painter = ui.painter_at(clip);

        // Background
        painter.rect_filled(clip, CornerRadius::ZERO, bg_color);

        // Horizontal scroll offset
        let scroll_x = (clip.left() - origin.x).max(0.0);
        let grid_origin_x = origin.x + gutter_w;
        let vis_start_col = ((scroll_x - col_w * 2.0).max(0.0) / col_w).floor() as usize;
        let vis_end_col =
            (((scroll_x + clip.width()).max(0.0) / col_w).ceil() as usize + 2).min(editor.song.plain_space_count);

        // 1. Selection & Active-Track Band Highlights
        if let Some(sel) = editor.selection {
            draw_selection_overlay(
                &painter,
                &editor.song,
                &layouts,
                sel,
                editor.select_all_tracks,
                grid_origin_x,
                origin.y,
                col_w,
                row_h,
                ThemeColors::ca(colors.accent, 52),
                ThemeColors::ca(colors.accent, 140),
            );
        }

        // 2. Track Rows (string lines, notes, text, effects)
        for tl in &layouts {
            let Some(tr) = editor.song.tracks.get(tl.track_idx) else { continue };
            let is_active_track = tl.track_idx == editor.cursor.track_idx;
            let track_rect = Rect::from_min_max(
                Pos2::new(clip.left() + gutter_w, origin.y + tl.y_top),
                Pos2::new(clip.right(), origin.y + tl.y_bottom),
            );
            if !clip.intersects(track_rect) {
                continue;
            }

            if is_active_track {
                painter.rect_filled(
                    track_rect,
                    CornerRadius::ZERO,
                    ThemeColors::ca(colors.accent, 14),
                );
            }

            // Track mini header strip (right of gutter, subtle inline info)
            let hdr_y = origin.y + tl.y_top + track_header_h * 0.5;
            let ch_map = editor.song.compute_midi_channel_map();
            let ch_disp = ch_map.get(tl.track_idx).copied().unwrap_or(0) + 1;
            let instr_name = crate::model::GM_INSTRUMENTS
                .get(tr.clean_program as usize)
                .copied()
                .unwrap_or("Instrument");
            let hdr_text = format!(
                "Track {} · {} · Ch {} · Vol {}{}{}",
                tl.track_idx + 1,
                if tr.is_drum { "Drum Kit" } else { instr_name },
                ch_disp,
                tr.volume,
                if tr.ui_muted { " [MUTED]" } else { "" },
                if tr.ui_solo { " [SOLO]" } else { "" },
            );
            painter.text(
                Pos2::new((clip.left() + gutter_w + 8.0 * zoom).max(grid_origin_x + 4.0), hdr_y),
                Align2::LEFT_CENTER,
                hdr_text,
                FontId::proportional(small_font),
                if is_active_track { tuning_color } else { ThemeColors::ca(colors.tuning_text, 155) },
            );

            // String horizontal lines
            let line_x0 = (clip.left() + gutter_w).max(grid_origin_x);
            let line_x1 = (grid_origin_x + editor.song.plain_space_count as f32 * col_w).min(clip.right());
            for &sy in &tl.string_ys {
                let y = origin.y + sy;
                painter.line_segment(
                    [Pos2::new(line_x0, y), Pos2::new(line_x1, y)],
                    Stroke::new(1.0, line_color),
                );
            }

            // Subtle beat subdivision lines
            for plain_sp in vis_start_col..vis_end_col {
                if plain_sp % 4 == 0 && !editor.song.bar_lines.contains_key(&plain_sp) {
                    let x = grid_origin_x + plain_sp as f32 * col_w;
                    let top_y = origin.y + tl.string_ys.first().copied().unwrap_or(tl.y_top);
                    let bot_y = origin.y + tl.string_ys.last().copied().unwrap_or(tl.y_bottom);
                    painter.line_segment(
                        [Pos2::new(x, top_y), Pos2::new(x, bot_y)],
                        Stroke::new(1.0, ThemeColors::ca(colors.lines, 85)),
                    );
                }
            }

            // Bar lines & repeats for this track
            let staff_top = origin.y + tl.string_ys.first().copied().unwrap_or(tl.y_top);
            let staff_bot = origin.y + tl.string_ys.last().copied().unwrap_or(tl.y_bottom);
            for (&pos, &bl) in &editor.song.bar_lines {
                if pos + 1 < vis_start_col || pos > vis_end_col + 1 {
                    continue;
                }
                let x = grid_origin_x + pos as f32 * col_w;
                if bl.is_double_bar {
                    painter.line_segment(
                        [Pos2::new(x - 2.0, staff_top), Pos2::new(x - 2.0, staff_bot)],
                        Stroke::new(1.6, bar_color),
                    );
                    painter.line_segment(
                        [Pos2::new(x + 2.0, staff_top), Pos2::new(x + 2.0, staff_bot)],
                        Stroke::new(1.6, bar_color),
                    );
                } else {
                    painter.line_segment(
                        [Pos2::new(x, staff_top), Pos2::new(x, staff_bot)],
                        Stroke::new(1.5, bar_color),
                    );
                }
                if bl.is_open_repeat {
                    let mid = (staff_top + staff_bot) * 0.5;
                    painter.line_segment(
                        [Pos2::new(x + 3.0, staff_top), Pos2::new(x + 3.0, staff_bot)],
                        Stroke::new(2.2, accent_color),
                    );
                    painter.circle_filled(Pos2::new(x + 8.0, mid - 5.0 * zoom), 2.2 * zoom, accent_color);
                    painter.circle_filled(Pos2::new(x + 8.0, mid + 5.0 * zoom), 2.2 * zoom, accent_color);
                }
                if bl.is_close_repeat {
                    let mid = (staff_top + staff_bot) * 0.5;
                    painter.line_segment(
                        [Pos2::new(x - 3.0, staff_top), Pos2::new(x - 3.0, staff_bot)],
                        Stroke::new(2.2, accent_color),
                    );
                    painter.circle_filled(Pos2::new(x - 8.0, mid - 5.0 * zoom), 2.2 * zoom, accent_color);
                    painter.circle_filled(Pos2::new(x - 8.0, mid + 5.0 * zoom), 2.2 * zoom, accent_color);
                    painter.text(
                        Pos2::new(x - 4.0, staff_top - 8.0 * zoom),
                        Align2::RIGHT_CENTER,
                        format!("x{}", bl.repeat_count),
                        FontId::monospace(small_font),
                        accent_color,
                    );
                }
            }

            // Playback moving bar & highlight plain position
            if playback.is_playing && options.display_moving_bar_during_playback {
                let px = grid_origin_x + playback.current_plain_space as f32 * col_w + col_w * 0.5;
                if px >= clip.left() && px <= clip.right() {
                    painter.line_segment(
                        [Pos2::new(px, origin.y + tl.y_top), Pos2::new(px, origin.y + tl.y_bottom)],
                        Stroke::new(2.0, Color32::from_rgba_unmultiplied(56, 217, 192, 200)),
                    );
                }
            }

            // Visible spaces (mapped via plain index so ATR spaces show cleanly)
            let plain_map = tr.build_plain_to_track_index();
            for plain_sp in vis_start_col..vis_end_col {
                let Some(sp_list) = plain_map.get(&plain_sp) else { continue };
                let sub_count = sp_list.len().max(1);
                for (sub_i, &sp_idx) in sp_list.iter().enumerate() {
                    let Some(space) = tr.spaces.get(sp_idx) else { continue };
                    let sub_w = col_w / (sub_count as f32);
                    let cell_x = grid_origin_x + (plain_sp as f32) * col_w + (sub_i as f32) * sub_w + sub_w * 0.5;

                    // ATR top marker if non-normal
                    if let Some(atr) = space.atr {
                        if !atr.is_normal() && sub_i == 0 {
                            painter.text(
                                Pos2::new(cell_x, origin.y + tl.y_top + track_header_h - 4.0),
                                Align2::CENTER_BOTTOM,
                                format!("{}/{}", atr.den, atr.num),
                                FontId::monospace((small_font * 0.85).max(7.0)),
                                fx_color,
                            );
                        }
                    }

                    // Top text line
                    if let (Some(ty), Some(ch_b)) = (tl.top_text_y, space.top_text) {
                        let ch = ch_b as char;
                        painter.text(
                            Pos2::new(cell_x, origin.y + ty),
                            Align2::CENTER_CENTER,
                            ch.to_string(),
                            FontId::monospace(small_font),
                            text_line_color,
                        );
                    }

                    // Bottom text line
                    if let (Some(by), Some(ch_b)) = (tl.bottom_text_y, space.bottom_text) {
                        let ch = ch_b as char;
                        painter.text(
                            Pos2::new(cell_x, origin.y + by),
                            Align2::CENTER_CENTER,
                            ch.to_string(),
                            FontId::monospace(small_font),
                            text_line_color,
                        );
                    }

                    let is_playing_col = playback.is_playing
                        && options.highlight_notes_during_playback
                        && playback.current_plain_space == plain_sp;

                    // Strings
                    for vs in 0..(tr.string_count as usize) {
                        let ls = EditorState::visual_to_logical(tr, vs as isize);
                        let note = space.notes[ls];
                        let eff = space.effects[ls];
                        if note == 0 && eff == 0 {
                            continue;
                        }
                        let cy = origin.y + tl.string_ys[vs];

                        let (label, color) = if note == MUTED_STRING {
                            ("x".to_string(), num_color)
                        } else if note == STOPPED_STRING {
                            ("*".to_string(), num_color)
                        } else if note >= 0x80 {
                            let fret = note - 0x80;
                            if eff == 0x28 {
                                (format!("({fret})"), eff_color)
                            } else if (32..=126).contains(&eff) {
                                (format!("{fret}{}", eff as char), num_color)
                            } else {
                                (fret.to_string(), num_color)
                            }
                        } else if (32..=126).contains(&eff) {
                            ((eff as char).to_string(), eff_color)
                        } else {
                            continue;
                        };

                        let badge_w = (label.len() as f32 * (normal_font * 0.62) + 4.0).max(12.0 * zoom);
                        let badge_rect = Rect::from_center_size(
                            Pos2::new(cell_x, cy),
                            Vec2::new(badge_w, row_h - 2.0),
                        );

                        if is_playing_col {
                            painter.rect_filled(badge_rect, CornerRadius::same(3), hi_color);
                        } else if !options.draw_numbers_transparently {
                            painter.rect_filled(badge_rect, CornerRadius::same(2), bg_color);
                        }

                        painter.text(
                            Pos2::new(cell_x, cy),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::monospace(normal_font),
                            color,
                        );
                    }

                    // Track effects row below staff
                    if let Some(effs) = tr.track_effects.get(&sp_idx) {
                        if !effs.is_empty() {
                            let sym = if effs.len() > 1 {
                                '+'
                            } else {
                                effs[0].letter()
                            };
                            let fx_center = Pos2::new(cell_x, origin.y + tl.fx_y);
                            let fx_rect = Rect::from_center_size(
                                fx_center,
                                Vec2::new(14.0 * zoom, fx_row_h - 2.0),
                            );
                            painter.rect_filled(
                                fx_rect,
                                CornerRadius::same(2),
                                ThemeColors::ca(colors.track_effects, 36),
                            );
                            painter.text(
                                fx_center,
                                Align2::CENTER_CENTER,
                                sym.to_string(),
                                FontId::monospace(small_font),
                                fx_color,
                            );

                            // Hover tooltip
                            let tip = effs
                                .iter()
                                .map(|e| e.describe())
                                .collect::<Vec<_>>()
                                .join("\n");
                            ui.interact(
                                fx_rect.expand(3.0),
                                egui::Id::new(("fx_tip", tl.track_idx, sp_idx)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(tip);
                        }
                    }
                }
            }
        }

        // 3. Editing Cursor Box
        let show_cursor = !(playback.is_playing && options.hide_cursor_while_playing);
        if show_cursor {
            if let Some(tl) = layouts.get(editor.cursor.track_idx) {
                if let Some(tr) = editor.song.tracks.get(editor.cursor.track_idx) {
                    let plain = tr.track_space_to_plain(editor.cursor.space_idx);
                    let cx = grid_origin_x + (plain as f32) * col_w + col_w * 0.5;
                    let cy = if editor.cursor.visual_string == -1 {
                        tl.top_text_y.map(|y| origin.y + y)
                    } else if editor.cursor.visual_string == tr.string_count as isize {
                        tl.bottom_text_y.map(|y| origin.y + y)
                    } else {
                        tl.string_ys
                            .get(editor.cursor.visual_string.max(0) as usize)
                            .map(|y| origin.y + y)
                    };
                    if let Some(y) = cy {
                        let cursor_rect = Rect::from_center_size(
                            Pos2::new(cx, y),
                            Vec2::new((col_w - 2.0).max(14.0), row_h),
                        );
                        painter.rect_filled(
                            cursor_rect,
                            CornerRadius::same(2),
                            ThemeColors::ca(colors.accent, 44),
                        );
                        painter.rect_stroke(
                            cursor_rect,
                            CornerRadius::same(2),
                            Stroke::new(1.5, accent_color),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
        }

        // 4. Sticky Top Bar-Number Ruler
        let ruler_rect = Rect::from_min_max(
            Pos2::new(clip.left(), clip.top()),
            Pos2::new(clip.right(), clip.top() + ruler_h),
        );
        painter.rect_filled(ruler_rect, CornerRadius::ZERO, chrome_surface);
        painter.line_segment(
            [
                Pos2::new(clip.left(), ruler_rect.bottom()),
                Pos2::new(clip.right(), ruler_rect.bottom()),
            ],
            Stroke::new(1.0, chrome_border),
        );
        let bars = editor.song.sorted_bar_starts();
        for (b_idx, &b_start) in bars.iter().enumerate() {
            if b_start + 16 < vis_start_col || b_start > vis_end_col + 4 {
                continue;
            }
            let x = grid_origin_x + b_start as f32 * col_w;
            if x < clip.left() + gutter_w - 8.0 {
                continue;
            }
            painter.line_segment(
                [
                    Pos2::new(x, ruler_rect.top() + 4.0),
                    Pos2::new(x, ruler_rect.bottom()),
                ],
                Stroke::new(1.2, bar_color),
            );
            painter.text(
                Pos2::new(x + 4.0, ruler_rect.center().y),
                Align2::LEFT_CENTER,
                format!("{}", b_idx + 1),
                FontId::monospace(small_font),
                tuning_color,
            );
        }

        // 5. Sticky Left Tuning Gutter (if always_keep_tuning_visible or scrolled near left)
        let gutter_x = if options.always_keep_tuning_visible {
            clip.left()
        } else {
            origin.x
        };
        let gutter_rect = Rect::from_min_max(
            Pos2::new(gutter_x, clip.top() + ruler_h),
            Pos2::new(gutter_x + gutter_w, clip.bottom()),
        );
        let mut clicked_mute_solo = false;
        let mut select_track_click: Option<usize> = None;

        if clip.intersects(gutter_rect) {
            painter.rect_filled(gutter_rect, CornerRadius::ZERO, bg_color);
            painter.line_segment(
                [
                    Pos2::new(gutter_rect.right(), gutter_rect.top()),
                    Pos2::new(gutter_rect.right(), gutter_rect.bottom()),
                ],
                Stroke::new(1.2, bar_color),
            );

            let pointer_click = if response.clicked() {
                response.interact_pointer_pos()
            } else {
                None
            };

            for tl in &layouts {
                let Some(tr) = editor.song.tracks.get_mut(tl.track_idx) else { continue };
                let is_active = tl.track_idx == editor.cursor.track_idx;
                let hy = origin.y + tl.y_top + track_header_h * 0.5;
                if hy >= ruler_rect.bottom() && hy <= clip.bottom() {
                    // Track badge + M / S buttons
                    painter.text(
                        Pos2::new(gutter_x + 6.0, hy),
                        Align2::LEFT_CENTER,
                        format!("T{}", tl.track_idx + 1),
                        FontId::monospace(small_font),
                        if is_active { accent_color } else { tuning_color },
                    );
                    let m_rect = Rect::from_center_size(
                        Pos2::new(gutter_x + gutter_w - 28.0 * zoom, hy),
                        Vec2::new(15.0 * zoom, 13.0 * zoom),
                    );
                    let s_rect = Rect::from_center_size(
                        Pos2::new(gutter_x + gutter_w - 11.0 * zoom, hy),
                        Vec2::new(15.0 * zoom, 13.0 * zoom),
                    );
                    painter.rect_filled(
                        m_rect,
                        CornerRadius::same(2),
                        if tr.ui_muted {
                            Color32::from_rgb(185, 65, 65)
                        } else {
                            chrome_surface
                        },
                    );
                    painter.text(
                        m_rect.center(),
                        Align2::CENTER_CENTER,
                        "M",
                        FontId::monospace((small_font * 0.88).max(7.0)),
                        Color32::WHITE,
                    );

                    painter.rect_filled(
                        s_rect,
                        CornerRadius::same(2),
                        if tr.ui_solo {
                            Color32::from_rgb(200, 145, 35)
                        } else {
                            chrome_surface
                        },
                    );
                    painter.text(
                        s_rect.center(),
                        Align2::CENTER_CENTER,
                        "S",
                        FontId::monospace((small_font * 0.88).max(7.0)),
                        Color32::WHITE,
                    );

                    if let Some(p) = pointer_click {
                        if m_rect.expand(2.0).contains(p) {
                            tr.ui_muted = !tr.ui_muted;
                            clicked_mute_solo = true;
                        } else if s_rect.expand(2.0).contains(p) {
                            tr.ui_solo = !tr.ui_solo;
                            clicked_mute_solo = true;
                        } else if p.x <= gutter_rect.right()
                            && p.y >= origin.y + tl.y_top
                            && p.y <= origin.y + tl.y_bottom
                        {
                            select_track_click = Some(tl.track_idx);
                            clicked_mute_solo = true;
                        }
                    }
                }

                for vs in 0..(tr.string_count as usize) {
                    let sy = origin.y + tl.string_ys[vs];
                    if sy < ruler_rect.bottom() || sy > clip.bottom() {
                        continue;
                    }
                    let ls = EditorState::visual_to_logical(tr, vs as isize);
                    let lbl = tr.string_label(ls);
                    painter.text(
                        Pos2::new(gutter_x + gutter_w * 0.5, sy),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::monospace(normal_font),
                        tuning_color,
                    );
                }
            }

            // Corner box (top-left of ruler over gutter)
            let corner_rect = Rect::from_min_size(clip.left_top(), Vec2::new(gutter_w, ruler_h));
            painter.rect_filled(corner_rect, CornerRadius::ZERO, chrome_surface);
            painter.line_segment(
                [corner_rect.right_top(), corner_rect.right_bottom()],
                Stroke::new(1.0, chrome_border),
            );
            painter.line_segment(
                [corner_rect.left_bottom(), corner_rect.right_bottom()],
                Stroke::new(1.0, chrome_border),
            );
            painter.text(
                corner_rect.center(),
                Align2::CENTER_CENTER,
                "BAR",
                FontId::monospace((small_font * 0.9).max(7.0)),
                tuning_color,
            );
        }

        if let Some(ti) = select_track_click {
            editor.set_cursor(ti, editor.cursor.space_idx, 0);
        }

        // 6. Grid Mouse Interaction (Click, Shift+Click, Drag Selection, Double-Click)
        if !clicked_mute_solo {
            if response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    if let Some((ti, sp, vs)) = hit_test_grid(
                        pos,
                        &editor.song,
                        &layouts,
                        origin,
                        grid_origin_x,
                        col_w,
                        row_h,
                        gutter_rect.right(),
                    ) {
                        if vs >= -1 {
                            editor.begin_drag_selection(ti, sp, vs);
                        }
                    }
                }
            } else if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    if let Some((_, sp, _)) = hit_test_grid(
                        pos,
                        &editor.song,
                        &layouts,
                        origin,
                        grid_origin_x,
                        col_w,
                        row_h,
                        gutter_rect.right(),
                    ) {
                        editor.update_drag_selection(sp);
                    }
                }
            } else if response.double_clicked() {
                if let Some(pos) = response.interact_pointer_pos() {
                    if let Some((ti, sp, vs)) = hit_test_grid(
                        pos,
                        &editor.song,
                        &layouts,
                        origin,
                        grid_origin_x,
                        col_w,
                        row_h,
                        gutter_rect.right(),
                    ) {
                        if vs == -99 {
                            editor.set_cursor(ti, sp, 0);
                            action = CanvasAction::OpenTrackEffects;
                        } else {
                            editor.set_cursor(ti, sp, vs.max(0));
                            action = CanvasAction::OpenTrackProperties(ti);
                        }
                    }
                }
            } else if response.clicked() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    if let Some((ti, sp, vs)) = hit_test_grid(
                        pos,
                        &editor.song,
                        &layouts,
                        origin,
                        grid_origin_x,
                        col_w,
                        row_h,
                        gutter_rect.right(),
                    ) {
                        if vs == -99 {
                            editor.set_cursor(ti, sp, 0);
                            action = CanvasAction::OpenTrackEffects;
                        } else if shift && ti == editor.cursor.track_idx {
                            let anchor = editor
                                .selection_anchor
                                .unwrap_or((editor.cursor.track_idx, editor.cursor.space_idx));
                            editor.selection_anchor = Some(anchor);
                            editor.selection = Some(SelectionRange {
                                track_idx: ti,
                                start_space: anchor.1.min(sp),
                                end_space: anchor.1.max(sp),
                            });
                            editor.set_cursor(ti, sp, vs);
                        } else {
                            editor.selection = None;
                            editor.selection_anchor = Some((ti, sp));
                            editor.set_cursor(ti, sp, vs);
                            action = CanvasAction::PreviewSpace;
                        }
                    }
                }
            }
        }
    });

    action
}

#[allow(clippy::too_many_arguments)]
fn draw_selection_overlay(
    painter: &egui::Painter,
    song: &Song,
    layouts: &[TrackLayout],
    sel: SelectionRange,
    all_tracks: bool,
    grid_origin_x: f32,
    origin_y: f32,
    col_w: f32,
    row_h: f32,
    fill: Color32,
    border: Color32,
) {
    let Some(anchor_tr) = song.tracks.get(sel.track_idx) else { return };
    let p0 = anchor_tr.track_space_to_plain(sel.start_space);
    let p1 = anchor_tr.track_space_to_plain(sel.end_space);
    let x0 = grid_origin_x + p0 as f32 * col_w;
    let x1 = grid_origin_x + (p1 + 1) as f32 * col_w;

    for tl in layouts {
        if !all_tracks && tl.track_idx != sel.track_idx {
            continue;
        }
        let top = origin_y + tl.string_ys.first().copied().unwrap_or(tl.y_top) - row_h * 0.5;
        let bot = origin_y + tl.string_ys.last().copied().unwrap_or(tl.y_bottom) + row_h * 0.5;
        let rect = Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x1, bot));
        painter.rect_filled(rect, CornerRadius::same(2), fill);
        painter.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, border), StrokeKind::Inside);
    }
}

/// Returns `(track_idx, space_idx, visual_string)` where `visual_string == -99` means track effects row.
#[allow(clippy::too_many_arguments)]
fn hit_test_grid(
    pos: Pos2,
    song: &Song,
    layouts: &[TrackLayout],
    origin: Pos2,
    grid_origin_x: f32,
    col_w: f32,
    row_h: f32,
    gutter_right: f32,
) -> Option<(usize, usize, isize)> {
    if pos.x < gutter_right {
        return None;
    }
    let plain_sp = ((pos.x - grid_origin_x) / col_w)
        .floor()
        .max(0.0) as usize;
    let rel_y = pos.y - origin.y;

    for tl in layouts {
        if rel_y < tl.y_top || rel_y > tl.y_bottom {
            continue;
        }
        let tr = &song.tracks[tl.track_idx];
        let sp = tr
            .plain_to_track_space(plain_sp)
            .min(tr.spaces.len().saturating_sub(1));

        if (rel_y - tl.fx_y).abs() <= row_h * 0.6 {
            return Some((tl.track_idx, sp, -99));
        }
        if let Some(ty) = tl.top_text_y {
            if (rel_y - ty).abs() <= row_h * 0.5 {
                return Some((tl.track_idx, sp, -1));
            }
        }
        if let Some(by) = tl.bottom_text_y {
            if (rel_y - by).abs() <= row_h * 0.5 {
                return Some((tl.track_idx, sp, tr.string_count as isize));
            }
        }
        let mut best_vs = 0isize;
        let mut best_dist = f32::MAX;
        for (vs, &sy) in tl.string_ys.iter().enumerate() {
            let d = (rel_y - sy).abs();
            if d < best_dist {
                best_dist = d;
                best_vs = vs as isize;
            }
        }
        return Some((tl.track_idx, sp, best_vs));
    }
    None
}
