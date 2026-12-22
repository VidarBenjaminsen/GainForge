//! Live track list, session waveform, transport, and stem lanes.

use egui::{Align2, Color32, CornerRadius, Id, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use crate::analyze;
use crate::app::{Audition, Center, GainApp, RecState, TrimEdge};
use crate::model::{self, fmt_clock, fmt_mmss};
use crate::theme;

use super::widgets;

const ROW_H: f32 = 66.0;

pub struct TrackAnchors {
    pub add: Rect,
    pub project: Rect,
}

struct Row {
    id: u64,
    name: String,
    subtitle: String,
    duration: f32,
    ready: bool,
    live: bool,
}

pub fn show(app: &mut GainApp, ui: &mut Ui, rect: Rect) -> TrackAnchors {
    if !app.tab_open() {
        let inner = rect.shrink(12.0);
        widgets::card(ui.painter(), inner, 14, theme::PANEL);
        widgets::text(ui, inner.center() + vec2(0.0, -16.0), Align2::CENTER_CENTER, "No session open", 22.0, true, theme::TEXT);
        widgets::text(
            ui,
            inner.center() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            "Open one from Sessions, or press + to start a new one.",
            14.0,
            false,
            theme::MUTED,
        );
        return TrackAnchors { add: Rect::NOTHING, project: Rect::NOTHING };
    }
    let pad = 12.0;
    let inner = rect.shrink(pad);
    let list_w = (inner.width() * 0.36).clamp(320.0, 470.0);
    let list = Rect::from_min_size(inner.min, vec2(list_w, inner.height()));
    let main = Rect::from_min_max(pos2(list.max.x + 12.0, inner.top()), inner.max);
    widgets::card(ui.painter(), list, 14, theme::PANEL);
    widgets::card(ui.painter(), main, 14, theme::PANEL);
    let add = paint_list(app, ui, list.shrink(14.0));
    let project = paint_main(app, ui, main.shrink(16.0));
    TrackAnchors { add, project }
}

fn paint_list(app: &mut GainApp, ui: &mut Ui, rect: Rect) -> Rect {
    let accent = theme::accent(app.settings.accent);
    widgets::text(ui, rect.left_top(), Align2::LEFT_TOP, "Live Tracks", 18.0, true, theme::TEXT);
    let recording = matches!(app.rec_state, RecState::Recording | RecState::Paused);
    let dot = if recording { accent } else { theme::DIM };
    ui.painter().circle_filled(rect.left_top() + vec2(4.0, 30.0), 4.0, dot);
    let hint = if recording {
        "Adding live to project"
    } else {
        "Record a take to capture songs"
    };
    widgets::text(
        ui,
        rect.left_top() + vec2(14.0, 30.0),
        Align2::LEFT_CENTER,
        hint,
        12.5,
        false,
        theme::MUTED,
    );
    let add = Rect::from_min_size(pos2(rect.right() - 108.0, rect.top() - 2.0), vec2(108.0, 30.0));
    if widgets::click(ui, "add-track", add).clicked() {
        app.open_popup(crate::app::Popup::Add);
    }
    widgets::text(ui, add.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, egui_phosphor::regular::PLUS, 16.0, false, theme::TEXT);
    widgets::text(ui, add.left_center() + vec2(24.0, 0.0), Align2::LEFT_CENTER, "Add Track", 13.0, false, theme::TEXT);

    let footer_h = 36.0;
    let rows = Rect::from_min_max(pos2(rect.left(), rect.top() + 48.0), pos2(rect.right(), rect.bottom() - footer_h));
    let snapshot: Vec<Row> = app
        .project()
        .tracks
        .iter()
        .map(|track| Row {
            id: track.id,
            name: track.name.clone(),
            subtitle: track.subtitle.clone(),
            duration: track.duration,
            ready: track.ready,
            live: track.live,
        })
        .collect();
    let selected = app.selected;
    let playing_id = match app.audition {
        Audition::Track(id) | Audition::Stems(id) if app.engine.is_playing() => Some(id),
        _ => None,
    };
    let mut child = ui.new_child(UiBuilder::new().max_rect(rows).id_salt("track-rows"));
    ScrollArea::vertical()
        .id_salt("track-scroll")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if snapshot.is_empty() {
                ui.add_space(24.0);
                ui.label("No tracks yet.");
                return;
            }
            for row in &snapshot {
                let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let is_selected = selected == Some(row.id);
                let fill = if is_selected {
                    Color32::from_rgb(34, 30, 56)
                } else if response.hovered() {
                    Color32::from_rgb(22, 30, 44)
                } else {
                    Color32::TRANSPARENT
                };
                if fill != Color32::TRANSPARENT {
                    ui.painter().rect_filled(area.shrink2(vec2(0.0, 2.0)), CornerRadius::same(12), fill);
                }
                let badge = Rect::from_center_size(area.left_center() + vec2(28.0, 0.0), vec2(42.0, 42.0));
                let playing = playing_id == Some(row.id);
                let badge_fill = if playing {
                    accent
                } else {
                    Color32::from_rgb(32, 42, 58)
                };
                widgets::play_badge(ui, badge, playing, badge_fill);
                widgets::text(ui, area.left_center() + vec2(60.0, -10.0), Align2::LEFT_CENTER, &row.name, 14.5, true, theme::TEXT);
                let sub = if row.live {
                    format!("{} · live", row.subtitle)
                } else {
                    row.subtitle.clone()
                };
                widgets::text(ui, area.left_center() + vec2(60.0, 10.0), Align2::LEFT_CENTER, sub, 12.0, false, theme::MUTED);
                widgets::text(
                    ui,
                    area.right_center() + vec2(-28.0, 0.0),
                    Align2::RIGHT_CENTER,
                    fmt_mmss(row.duration),
                    13.0,
                    false,
                    theme::MUTED,
                );
                let dot = if row.ready { theme::GREEN } else { theme::AMBER };
                ui.painter().circle_filled(area.right_center() + vec2(-12.0, 0.0), 4.5, dot);
                widgets::hand(ui, &response);
                if response.secondary_clicked() {
                    let pos = response
                        .interact_pointer_pos()
                        .or_else(|| ui.input(|input| input.pointer.interact_pos()));
                    if let Some(pos) = pos {
                        app.selected = Some(row.id);
                        app.open_track_menu(row.id, pos);
                    }
                } else if response.double_clicked() {
                    app.show_stems(row.id);
                } else if response.clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        if badge.contains(pos) {
                            if playing_id == Some(row.id) {
                                app.toggle_pause();
                            } else {
                                app.play_track(row.id, 0.0);
                            }
                        } else {
                            app.select_track(row.id);
                        }
                    }
                }
            }
        });

    let total = app.project().tracks.len();
    let label = format!("{total} tracks · {} total", fmt_mmss(app.project().total_seconds()));
    widgets::text(ui, pos2(rect.left(), rect.bottom() - 10.0), Align2::LEFT_CENTER, label, 12.5, false, theme::MUTED);
    add
}

fn paint_main(app: &mut GainApp, ui: &mut Ui, rect: Rect) -> Rect {
    let accent = theme::accent(app.settings.accent);
    let project_label = format!("Project: {}", app.project().name);
    let title = match app.center {
        Center::Session => project_label.clone(),
        Center::Edit(id) => app
            .project()
            .track(id)
            .map(|track| format!("Edit {}", track.name))
            .unwrap_or(project_label.clone()),
        Center::Track(id) | Center::Stems(id) => app
            .project()
            .track(id)
            .map(|track| track.name.clone())
            .unwrap_or(project_label.clone()),
    };
    let title_w = ui
        .painter()
        .layout_no_wrap(title.clone(), theme::font(16.0, true), theme::TEXT)
        .size()
        .x;
    widgets::text(ui, rect.left_top() + vec2(0.0, 10.0), Align2::LEFT_CENTER, title, 16.0, true, theme::TEXT);
    let chevron = Rect::from_center_size(rect.left_top() + vec2(title_w + 16.0, 10.0), vec2(22.0, 22.0));
    if widgets::click(ui, "project-menu", chevron).clicked() {
        app.open_popup(crate::app::Popup::Project);
    }
    widgets::icon(ui, chevron.center(), egui_phosphor::regular::CARET_DOWN, 14.0, theme::MUTED);

    if !matches!(app.center, Center::Session) {
        let back = Rect::from_min_size(pos2(chevron.right() + 8.0, rect.top() - 2.0), vec2(78.0, 24.0));
        if widgets::click(ui, "back-session", back).clicked() {
            app.show_session();
        }
        widgets::text(ui, back.center(), Align2::CENTER_CENTER, "Session", 12.0, false, accent);
    }

    if let Center::Edit(id) = app.center {
        let done = Rect::from_min_size(pos2(rect.right() - 124.0, rect.top() - 10.0), vec2(124.0, 38.0));
        let response = widgets::click(ui, "edit-done", done);
        if response.clicked() {
            app.selected = Some(id);
            app.center = Center::Track(id);
            app.trim = None;
        }
        let fill = if response.hovered() {
            Color32::from_rgb(
                accent.r().saturating_add(18),
                accent.g().saturating_add(18),
                accent.b().saturating_add(18),
            )
        } else {
            accent
        };
        ui.painter().rect_filled(done, CornerRadius::same(10), fill);
        widgets::text(ui, done.center(), Align2::CENTER_CENTER, "Done", 16.0, true, Color32::WHITE);
    }

    let status = status_line(app);
    let status_color = match app.rec_state {
        RecState::Recording => theme::RED,
        RecState::Paused => theme::AMBER,
        RecState::Saving => theme::AMBER,
        RecState::Idle if app.engine.is_playing() => accent,
        _ => theme::MUTED,
    };
    if matches!(app.rec_state, RecState::Recording) {
        ui.painter().circle_filled(rect.left_top() + vec2(5.0, 36.0), 4.5, theme::RED);
    }
    widgets::text(
        ui,
        rect.left_top() + vec2(16.0, 36.0),
        Align2::LEFT_CENTER,
        status,
        13.0,
        false,
        status_color,
    );

    let save_right = if matches!(app.center, Center::Edit(_)) {
        rect.right() - 140.0
    } else {
        rect.right()
    };
    let save = Rect::from_min_size(pos2(save_right - 132.0, rect.top() + 28.0), vec2(132.0, 24.0));
    if widgets::click(ui, "autosave", save).clicked() {
        app.settings.auto_save = !app.settings.auto_save;
        app.dirty = true;
    }
    let save_label = if app.settings.auto_save { "Auto-save: On" } else { "Auto-save: Off" };
    widgets::text(ui, save.left_center(), Align2::LEFT_CENTER, save_label, 12.5, false, theme::MUTED);
    if app.settings.auto_save {
        widgets::check(ui, save.right_center() + vec2(-8.0, 0.0), theme::GREEN);
    }

    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 56.0), rect.max);
    match app.center {
        Center::Stems(id) => paint_stems(app, ui, body, id, accent),
        Center::Edit(id) => paint_edit(app, ui, body, id, accent),
        _ => paint_wave(app, ui, body, accent),
    }
    chevron
}

fn status_line(app: &GainApp) -> String {
    match app.rec_state {
        RecState::Recording => format!("Recording…   {}", model::fmt_hms(app.record_clock())),
        RecState::Paused => format!("Paused   {}", model::fmt_hms(app.record_clock())),
        RecState::Saving => "Saving…".into(),
        RecState::Idle if app.engine.is_playing() => {
            let pos = match app.audition {
                Audition::Session => app.project().session_playhead,
                Audition::Edit(_) => app.edit_playhead,
                Audition::Track(id) | Audition::Stems(id) => {
                    app.project().track(id).map(|t| t.playhead).unwrap_or(0.0)
                }
                Audition::Recording(id) => app
                    .project()
                    .recordings
                    .iter()
                    .find(|r| r.id == id)
                    .map(|r| r.playhead)
                    .unwrap_or(0.0),
                Audition::None => 0.0,
            };
            format!("Playing   {}", fmt_clock(pos))
        }
        RecState::Idle => "Ready".into(),
    }
}

fn paint_edit(app: &mut GainApp, ui: &mut Ui, rect: Rect, id: u64, accent: Color32) {
    let Some((peaks, duration, mut start, mut end)) = app.edit_span(id) else {
        widgets::text(ui, rect.center(), Align2::CENTER_CENTER, "This track has no recording to edit.", 14.0, false, theme::MUTED);
        return;
    };
    let zoom_out = Rect::from_min_size(pos2(rect.left(), rect.top() - 4.0), vec2(32.0, 30.0));
    let zoom_in = Rect::from_min_size(pos2(zoom_out.right() + 6.0, rect.top() - 4.0), vec2(32.0, 30.0));
    let fit_track = Rect::from_min_size(pos2(zoom_in.right() + 6.0, rect.top() - 4.0), vec2(70.0, 30.0));
    let fit_all = Rect::from_min_size(pos2(fit_track.right() + 6.0, rect.top() - 4.0), vec2(52.0, 30.0));
    let split_here = Rect::from_min_size(pos2(rect.right() - 118.0, rect.top() - 4.0), vec2(118.0, 30.0));
    let split_gaps = Rect::from_min_size(pos2(split_here.left() - 8.0 - 124.0, rect.top() - 4.0), vec2(124.0, 30.0));
    if widgets::click(ui, "edit-zoom-out", zoom_out).clicked() {
        zoom_edit_view(app, duration, zoom_anchor(app, duration), 1.45);
    }
    if widgets::click(ui, "edit-zoom-in", zoom_in).clicked() {
        zoom_edit_view(app, duration, zoom_anchor(app, duration), 0.7);
    }
    if widgets::click(ui, "edit-fit-track", fit_track).clicked() {
        let (view_start, view_end) = frame_track(start, end, duration);
        store_edit_view(app, duration, view_start, view_end - view_start);
    }
    if widgets::click(ui, "edit-fit-all", fit_all).clicked() {
        app.edit_view = (0.0, 0.0);
    }
    if widgets::click(ui, "split-gaps", split_gaps).clicked() {
        app.split_track_on_gaps(id);
        return;
    }
    if widgets::click(ui, "split-here", split_here).clicked() {
        app.split_track_at(id, app.edit_playhead);
        return;
    }
    outline_button(ui, zoom_out, "");
    widgets::icon(ui, zoom_out.center(), egui_phosphor::regular::MINUS, 16.0, theme::TEXT);
    outline_button(ui, zoom_in, "");
    widgets::icon(ui, zoom_in.center(), egui_phosphor::regular::PLUS, 16.0, theme::TEXT);
    outline_button(ui, fit_track, "Track");
    outline_button(ui, fit_all, "All");
    outline_button(ui, split_gaps, "Split at gaps");
    ui.painter().rect_filled(split_here, CornerRadius::same(8), accent);
    widgets::text(ui, split_here.center(), Align2::CENTER_CENTER, "Split here", 13.0, true, Color32::WHITE);
    if fit_all.right() + 108.0 < split_gaps.left() {
        widgets::text(
            ui,
            pos2(fit_all.right() + 12.0, zoom_out.center().y),
            Align2::LEFT_CENTER,
            "Scroll to zoom",
            12.0,
            false,
            theme::MUTED,
        );
    }

    let transport_h = 78.0;
    let plot = Rect::from_min_max(pos2(rect.left(), rect.top() + 36.0), pos2(rect.right() - 52.0, rect.bottom() - transport_h));
    let wave = Rect::from_min_max(pos2(plot.left(), plot.top() + 22.0), pos2(plot.right(), plot.bottom() - 48.0));
    let bar = Rect::from_min_max(pos2(wave.left(), wave.bottom() + 22.0), pos2(wave.right(), wave.bottom() + 32.0));
    start = start.clamp(0.0, duration);
    end = end.clamp(start + 0.4, duration);

    let (scroll, shift, alt) = ui.input(|input| (input.smooth_scroll_delta, input.modifiers.shift, input.modifiers.alt));
    let hover = ui.input(|input| input.pointer.hover_pos());
    if scroll.x.abs() > 0.5 || scroll.y.abs() > 0.5 {
        if hover.is_some_and(|pos| wave.contains(pos)) {
            let (view_start, view_span) = edit_window(app.edit_view, duration);
            if shift || scroll.x.abs() > scroll.y.abs() {
                let delta = if scroll.x.abs() > scroll.y.abs() { scroll.x } else { scroll.y };
                store_edit_view(app, duration, view_start - delta / wave.width().max(1.0) * view_span, view_span);
            } else if let Some(pos) = hover {
                let anchor = time_at(pos.x, wave, view_start, view_span);
                zoom_edit_view(app, duration, anchor, (-scroll.y * 0.01).exp());
            }
        } else if hover.is_some_and(|pos| bar.contains(pos)) {
            let (view_start, view_span) = edit_window(app.edit_view, duration);
            store_edit_view(app, duration, view_start - scroll.y / 280.0 * view_span, view_span);
        }
    }

    let response = ui.interact(wave, Id::new(("edit-wave", id)), Sense::click_and_drag());
    if let Some(pos) = response.interact_pointer_pos() {
        let (view_start, view_span) = edit_window(app.edit_view, duration);
        let start_x = x_raw(start, wave, view_start, view_span);
        let end_x = x_raw(end, wave, view_start, view_span);
        let near_start = (pos.x - start_x).abs() <= 12.0;
        let near_end = (pos.x - end_x).abs() <= 12.0;
        let edge = if near_start && near_end {
            if (pos.x - start_x).abs() <= (pos.x - end_x).abs() {
                Some(TrimEdge::Start)
            } else {
                Some(TrimEdge::End)
            }
        } else if near_start {
            Some(TrimEdge::Start)
        } else if near_end {
            Some(TrimEdge::End)
        } else {
            None
        };
        if edge.is_some() || app.trim.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.drag_started() {
            if let Some(edge) = edge {
                app.trim = Some((id, edge));
            }
        }
        if let Some((trim_id, edge)) = app.trim {
            if trim_id == id && (response.dragged() || response.drag_started()) {
                nudge_edit_view(app, duration, wave, pos.x);
                let (view_start, view_span) = edit_window(app.edit_view, duration);
                app.set_track_edge(id, edge, time_at(pos.x, wave, view_start, view_span));
            }
        } else if response.dragged() && alt {
            let seconds = -response.drag_delta().x / wave.width().max(1.0) * view_span;
            store_edit_view(app, duration, view_start + seconds, view_span);
        } else if response.dragged() {
            app.seek_edit(id, time_at(pos.x, wave, view_start, view_span));
        } else if response.clicked() && edge.is_none() {
            app.play_edit(id, time_at(pos.x, wave, view_start, view_span));
        }
        if response.drag_stopped() {
            app.trim = None;
        }
    }

    if let Some((_, _, fresh_start, fresh_end)) = app.edit_span(id) {
        start = fresh_start;
        end = fresh_end;
    }
    start = start.clamp(0.0, duration);
    end = end.clamp(start, duration);
    let (view_start, view_span) = edit_window(app.edit_view, duration);
    let playhead = app.edit_playhead.clamp(0.0, duration);
    paint_times(
        ui,
        Rect::from_min_max(pos2(wave.left(), plot.top()), pos2(wave.right(), wave.top())),
        view_start,
        view_span,
    );
    paint_grid(ui, wave, view_start, view_span);
    paint_edit_wave(ui, wave, &peaks, start, end, playhead, duration, view_start, view_span, accent);
    paint_edge_at(ui, start, wave, view_start, view_span, accent);
    paint_edge_at(ui, end, wave, view_start, view_span, accent);
    paint_edge_label(ui, start, wave, view_start, view_span, accent);
    paint_edge_label(ui, end, wave, view_start, view_span, accent);
    paint_zoom_bar(ui, app, bar, duration, accent);
    paint_db(ui, Rect::from_min_max(pos2(wave.right() + 8.0, wave.top()), pos2(rect.right(), wave.bottom())));

    let transport = Rect::from_min_max(pos2(rect.left(), rect.bottom() - transport_h + 8.0), rect.max);
    paint_transport(app, ui, transport);
}

fn outline_button(ui: &Ui, rect: Rect, label: &str) {
    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    if !label.is_empty() {
        widgets::text(ui, rect.center(), Align2::CENTER_CENTER, label, 13.0, false, theme::TEXT);
    }
}

fn edit_window(view: (f32, f32), duration: f32) -> (f32, f32) {
    let duration = duration.max(0.001);
    if view.1 < 0.05 || view.1 >= duration - 0.01 {
        return (0.0, duration);
    }
    let span = view.1.clamp(0.25, duration);
    let start = view.0.clamp(0.0, (duration - span).max(0.0));
    (start, span)
}

fn store_edit_view(app: &mut GainApp, duration: f32, start: f32, span: f32) {
    let duration = duration.max(0.001);
    let span = span.clamp(0.25, duration);
    if span >= duration - 0.02 {
        app.edit_view = (0.0, 0.0);
        return;
    }
    app.edit_view = (start.clamp(0.0, (duration - span).max(0.0)), span);
}

fn zoom_edit_view(app: &mut GainApp, duration: f32, anchor: f32, factor: f32) {
    let (start, span) = edit_window(app.edit_view, duration);
    let new_span = (span * factor.clamp(0.25, 4.0)).clamp(0.25, duration.max(0.25));
    let frac = ((anchor - start) / span.max(0.001)).clamp(0.0, 1.0);
    store_edit_view(app, duration, anchor - frac * new_span, new_span);
}

fn zoom_anchor(app: &GainApp, duration: f32) -> f32 {
    let (start, span) = edit_window(app.edit_view, duration);
    let head = app.edit_playhead;
    if head >= start && head <= start + span {
        head
    } else {
        start + span * 0.5
    }
}

fn frame_track(start: f32, end: f32, duration: f32) -> (f32, f32) {
    let pad = ((end - start) * 0.18).clamp(0.75, 12.0);
    let view_start = (start - pad).max(0.0);
    let view_end = (end + pad).min(duration.max(view_start + 0.25));
    (view_start, view_end.max(view_start + 0.25))
}

fn nudge_edit_view(app: &mut GainApp, duration: f32, wave: Rect, x: f32) {
    let (start, span) = edit_window(app.edit_view, duration);
    let margin = 28.0;
    let shift = if x < wave.left() + margin {
        -span * 0.012
    } else if x > wave.right() - margin {
        span * 0.012
    } else {
        0.0
    };
    if shift != 0.0 {
        store_edit_view(app, duration, start + shift, span);
    }
}

fn time_at(x: f32, wave: Rect, view_start: f32, view_span: f32) -> f32 {
    let t = ((x - wave.left()) / wave.width().max(1.0)).clamp(0.0, 1.0);
    view_start + t * view_span
}

fn x_raw(seconds: f32, wave: Rect, view_start: f32, view_span: f32) -> f32 {
    wave.left() + (seconds - view_start) / view_span.max(0.001) * wave.width()
}

fn paint_zoom_bar(ui: &mut Ui, app: &mut GainApp, bar: Rect, duration: f32, accent: Color32) {
    let (view_start, view_span) = edit_window(app.edit_view, duration);
    let painter = ui.painter();
    painter.rect_filled(bar, CornerRadius::same(4), Color32::from_rgb(18, 26, 36));
    let thumb_w = (bar.width() * (view_span / duration.max(0.001))).clamp(18.0, bar.width());
    let max_start = (duration - view_span).max(0.0);
    let travel = (bar.width() - thumb_w).max(1.0);
    let thumb_x = if max_start <= 0.001 {
        bar.left()
    } else {
        bar.left() + (view_start / max_start) * travel
    };
    let thumb = Rect::from_min_size(pos2(thumb_x, bar.top()), vec2(thumb_w, bar.height()));
    painter.rect_filled(thumb, CornerRadius::same(4), accent);
    let response = ui.interact(bar, Id::new("edit-zoom-bar"), Sense::click_and_drag());
    if max_start > 0.001 && (response.dragged() || response.clicked()) {
        if let Some(pos) = response.interact_pointer_pos() {
            let rel = ((pos.x - bar.left() - thumb_w * 0.5) / travel).clamp(0.0, 1.0);
            store_edit_view(app, duration, rel * max_start, view_span);
        }
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
}

fn paint_edit_wave(
    ui: &Ui,
    rect: Rect,
    peaks: &[f32],
    start: f32,
    end: f32,
    playhead: f32,
    duration: f32,
    view_start: f32,
    view_span: f32,
    accent: Color32,
) {
    let painter = ui.painter();
    let duration = duration.max(0.001);
    let view_span = view_span.max(0.001);
    let mid = rect.center().y;
    let amp = rect.height() * 0.46;
    let columns = (rect.width().ceil() as usize).clamp(1, 2400);
    if peaks.is_empty() {
        return;
    }
    for col in 0..columns {
        let t0 = col as f32 / columns as f32;
        let seconds = view_start + t0 * view_span;
        let seconds_end = view_start + (t0 + 1.0 / columns as f32) * view_span;
        let i0 = ((seconds / duration * peaks.len() as f32) as usize).min(peaks.len().saturating_sub(1));
        let i1 = ((seconds_end / duration * peaks.len() as f32) as usize).clamp(i0 + 1, peaks.len());
        let mut peak = 0.0f32;
        for sample in &peaks[i0..i1] {
            peak = peak.max(*sample);
        }
        let x0 = rect.left() + col as f32 * rect.width() / columns as f32;
        let x1 = rect.left() + (col + 1) as f32 * rect.width() / columns as f32;
        let h = (peak.clamp(0.0, 1.25) * amp).max(0.6);
        let inside = seconds >= start && seconds <= end;
        let color = if inside { accent } else { Color32::from_rgb(72, 78, 90) };
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, mid - h), pos2((x1 + 0.35).min(rect.right()), mid + h)),
            CornerRadius::ZERO,
            color,
        );
    }
    let x = x_raw(playhead, rect, view_start, view_span);
    if x >= rect.left() && x <= rect.right() {
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, Color32::WHITE));
        painter.circle_filled(pos2(x, rect.top()), 5.0, Color32::WHITE);
    }
}

fn paint_edge_at(ui: &Ui, seconds: f32, rect: Rect, view_start: f32, view_span: f32, accent: Color32) {
    let x = x_raw(seconds, rect, view_start, view_span);
    if x < rect.left() - 1.0 || x > rect.right() + 1.0 {
        return;
    }
    paint_edge(ui, x.clamp(rect.left(), rect.right()), rect, accent);
}

fn paint_edge_label(ui: &Ui, seconds: f32, rect: Rect, view_start: f32, view_span: f32, accent: Color32) {
    let x = x_raw(seconds, rect, view_start, view_span);
    if x < rect.left() - 24.0 || x > rect.right() + 24.0 {
        return;
    }
    let x = x.clamp(rect.left() + 28.0, rect.right() - 28.0);
    widgets::text(ui, pos2(x, rect.bottom() + 11.0), Align2::CENTER_CENTER, fmt_tick(seconds, 0.01), 11.0, false, accent);
}

fn paint_edge(ui: &Ui, x: f32, rect: Rect, accent: Color32) {
    let painter = ui.painter();
    painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(2.0, Color32::WHITE));
    painter.circle_filled(pos2(x, rect.top() + 7.0), 6.5, accent);
    painter.circle_stroke(pos2(x, rect.top() + 7.0), 6.5, Stroke::new(2.0, Color32::WHITE));
}

fn paint_wave(app: &mut GainApp, ui: &mut Ui, rect: Rect, accent: Color32) {
    let (peaks, duration, playhead) = wave_source(app);
    let transport_h = 78.0;
    let ruler_h = 26.0;
    let plot = Rect::from_min_max(rect.min, pos2(rect.right() - 52.0, rect.bottom() - transport_h));
    let wave = Rect::from_min_max(pos2(plot.left(), plot.top() + ruler_h), pos2(plot.right(), plot.bottom() - 8.0));
    paint_times(
        ui,
        Rect::from_min_max(pos2(wave.left(), plot.top()), pos2(wave.right(), wave.top())),
        0.0,
        duration,
    );
    paint_grid(ui, wave, 0.0, duration);
    widgets::waveform(ui, wave, &peaks, playhead, duration, accent);
    paint_db(ui, Rect::from_min_max(pos2(wave.right() + 8.0, wave.top()), pos2(rect.right(), wave.bottom())));

    let response = ui.interact(wave, Id::new("waveform"), Sense::click_and_drag());
    if let Some(pos) = response.interact_pointer_pos() {
        let t = ((pos.x - wave.left()) / wave.width()).clamp(0.0, 1.0);
        let seconds = t * duration;
        if response.dragged() {
            app.seek_view(seconds);
        } else if response.clicked() {
            app.audition_view_at(seconds);
        }
    }

    let transport = Rect::from_min_max(pos2(rect.left(), rect.bottom() - transport_h + 8.0), rect.max);
    paint_transport(app, ui, transport);
}

fn wave_source(app: &GainApp) -> (Vec<f32>, f32, f32) {
    match app.center {
        Center::Track(id) | Center::Stems(id) => app
            .project()
            .track(id)
            .map(|track| (track.peaks.clone(), track.duration.max(0.1), track.playhead))
            .unwrap_or_else(|| (Vec::new(), 1.0, 0.0)),
        Center::Session | Center::Edit(_) => {
            let project = app.project();
            (
                project.session_peaks.clone(),
                project.session_seconds.max(0.1),
                project.session_playhead,
            )
        }
    }
}

fn paint_grid(ui: &Ui, rect: Rect, view_start: f32, view_span: f32) {
    let painter = ui.painter();
    let view_span = view_span.max(0.001);
    for i in 0..=6 {
        let y = (rect.top() + rect.height() * i as f32 / 6.0).round() + 0.5;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, theme::GRID),
        );
    }
    let step = time_step(view_span);
    let mut t = (view_start / step).ceil() * step;
    let end = view_start + view_span;
    let mut guard = 0;
    while t <= end + step * 0.25 && guard < 48 {
        let x = (rect.left() + ((t - view_start) / view_span) * rect.width()).round() + 0.5;
        if x >= rect.left() - 1.0 && x <= rect.right() + 1.0 {
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0, theme::GRID),
            );
        }
        t += step;
        guard += 1;
    }
}

fn paint_times(ui: &Ui, rect: Rect, view_start: f32, view_span: f32) {
    let view_span = view_span.max(0.001);
    let step = time_step(view_span);
    let mut t = (view_start / step).ceil() * step;
    let end = view_start + view_span;
    let mut guard = 0;
    while t <= end + step * 0.25 && guard < 48 {
        let x = rect.left() + ((t - view_start) / view_span).clamp(0.0, 1.0) * rect.width();
        let align = if x <= rect.left() + 10.0 {
            Align2::LEFT_CENTER
        } else if x >= rect.right() - 10.0 {
            Align2::RIGHT_CENTER
        } else {
            Align2::CENTER_CENTER
        };
        widgets::text(ui, pos2(x, rect.center().y), align, fmt_tick(t, step), 11.0, false, theme::DIM);
        t += step;
        guard += 1;
    }
}

fn fmt_tick(seconds: f32, step: f32) -> String {
    let seconds = seconds.max(0.0);
    if step >= 1.0 {
        return fmt_clock(seconds);
    }
    let mins = (seconds / 60.0) as u32;
    let rem = seconds - mins as f32 * 60.0;
    if step >= 0.1 {
        format!("{mins}:{rem:04.1}")
    } else {
        format!("{mins}:{rem:05.2}")
    }
}

fn time_step(duration: f32) -> f32 {
    let raw = duration / 8.0;
    for step in [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0] {
        if raw <= step {
            return step;
        }
    }
    600.0
}

fn paint_db(ui: &Ui, rect: Rect) {
    for (i, db) in [0, -6, -12, -18, -24, -30, -36].iter().enumerate() {
        let y = rect.top() + rect.height() * i as f32 / 6.0;
        let label = if *db == 0 { "+0 dB".into() } else { format!("{db} dB") };
        widgets::text(ui, pos2(rect.left(), y), Align2::LEFT_CENTER, label, 10.5, false, theme::DIM);
    }
}

fn paint_transport(app: &mut GainApp, ui: &mut Ui, rect: Rect) {
    let recording = matches!(app.rec_state, RecState::Recording);
    let cluster = 54.0 + 18.0 + 64.0 + 18.0 + 54.0 + 36.0 + 196.0;
    let origin = rect.center() - vec2(cluster * 0.5, 0.0);
    let stop = Rect::from_center_size(origin + vec2(27.0, 0.0), vec2(54.0, 54.0));
    let record = Rect::from_center_size(origin + vec2(54.0 + 18.0 + 32.0, 0.0), vec2(64.0, 64.0));
    let pause = Rect::from_center_size(origin + vec2(54.0 + 18.0 + 64.0 + 18.0 + 27.0, 0.0), vec2(54.0, 54.0));
    let listen = Rect::from_min_size(origin + vec2(54.0 + 18.0 + 64.0 + 18.0 + 54.0 + 28.0, -12.0), vec2(196.0, 28.0));
    if widgets::click(ui, "stop", stop).clicked() {
        app.stop_all();
    }
    widgets::transport_stop(ui, stop.center());
    let pulse = if recording {
        (app.time as f32 * 3.2).sin().abs() * 1.4
    } else {
        0.0
    };
    if widgets::click(ui, "record", record).clicked() {
        app.toggle_record();
    }
    widgets::transport_record(ui, record.center(), recording, pulse);
    if widgets::click(ui, "pause", pause).clicked() {
        app.toggle_pause();
    }
    let paused_now = matches!(app.rec_state, RecState::Paused);
    let playback_paused = app.rec_state == RecState::Idle
        && !app.engine.is_playing()
        && app.audition != Audition::None;
    widgets::transport_pause(ui, pause.center(), paused_now || playback_paused);
    widgets::text(ui, listen.left_center(), Align2::LEFT_CENTER, "Listen while recording", 13.0, false, theme::MUTED);
    let toggle = Rect::from_center_size(listen.right_center() + vec2(-16.0, 0.0), vec2(42.0, 24.0));
    if widgets::toggle(ui, "listen", toggle, app.settings.listen_while_recording, theme::GREEN) {
        app.settings.listen_while_recording = !app.settings.listen_while_recording;
        app.dirty = true;
    }
}

fn paint_stems(app: &mut GainApp, ui: &mut Ui, rect: Rect, id: u64, accent: Color32) {
    let info = app.project().track(id).map(|track| {
        (
            track.name.clone(),
            track.stems.clone(),
            track.duration,
            track.playhead,
            app.separating == Some(id),
        )
    });
    let Some((name, stems, duration, playhead, busy)) = info else {
        widgets::text(ui, rect.center(), Align2::CENTER_CENTER, "Track missing", 14.0, false, theme::MUTED);
        return;
    };
    widgets::text(
        ui,
        rect.left_top(),
        Align2::LEFT_TOP,
        "Drums are the attacks, bass the low notes, vocals the centered sustain. The recording stays intact.",
        12.0,
        false,
        theme::MUTED,
    );
    let separate = Rect::from_min_size(pos2(rect.right() - 250.0, rect.top() - 4.0), vec2(118.0, 30.0));
    let export = Rect::from_min_size(pos2(rect.right() - 122.0, rect.top() - 4.0), vec2(122.0, 30.0));
    if widgets::click(ui, "separate", separate).clicked() && !busy {
        app.separate(id);
    }
    ui.painter().rect_filled(separate, CornerRadius::same(8), accent);
    widgets::text(
        ui,
        separate.center(),
        Align2::CENTER_CENTER,
        if busy { "Working…" } else { "Separate" },
        13.0,
        true,
        Color32::WHITE,
    );
    if widgets::click(ui, "export-stems", export).clicked() {
        app.export_stems(id);
    }
    ui.painter().rect_stroke(export, CornerRadius::same(8), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    widgets::text(ui, export.center(), Align2::CENTER_CENTER, "Export", 13.0, false, theme::TEXT);

    let Some(mut stems) = stems else {
        widgets::text(
            ui,
            rect.center(),
            Align2::CENTER_CENTER,
            format!("Separate {name} into vocals, bass, guitar, and drums."),
            14.0,
            false,
            theme::TEXT,
        );
        return;
    };

    let top = rect.top() + 40.0;
    let lane_h = ((rect.height() - 48.0) / 4.0).max(52.0);
    let mut changed = false;
    for i in 0..4 {
        let lane = Rect::from_min_size(pos2(rect.left(), top + i as f32 * lane_h), vec2(rect.width(), lane_h - 6.0));
        ui.painter().rect_filled(lane, CornerRadius::same(8), Color32::from_rgb(8, 14, 22));
        widgets::text(
            ui,
            lane.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            analyze::STEM_LABELS[i],
            13.0,
            true,
            theme::TEXT,
        );
        let wave = Rect::from_min_max(pos2(lane.left() + 78.0, lane.top() + 8.0), pos2(lane.right() - 210.0, lane.bottom() - 8.0));
        widgets::waveform(ui, wave, &stems.peaks[i], playhead, stems.duration.max(duration).max(0.1), accent);
        let response = ui.interact(wave, Id::new(("stem-wave", i, id)), Sense::click());
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let t = ((pos.x - wave.left()) / wave.width()).clamp(0.0, 1.0);
                app.play_stems(id, t * stems.duration);
            }
        }
        let mute = Rect::from_min_size(pos2(lane.right() - 198.0, lane.center().y - 12.0), vec2(28.0, 24.0));
        let solo = Rect::from_min_size(pos2(lane.right() - 164.0, lane.center().y - 12.0), vec2(28.0, 24.0));
        if widgets::click(ui, ("mute", i, id), mute).clicked() {
            stems.mute[i] = !stems.mute[i];
            changed = true;
        }
        if widgets::click(ui, ("solo", i, id), solo).clicked() {
            stems.solo[i] = !stems.solo[i];
            changed = true;
        }
        let mute_fill = if stems.mute[i] { theme::RED } else { Color32::from_rgb(28, 36, 48) };
        let solo_fill = if stems.solo[i] { theme::AMBER } else { Color32::from_rgb(28, 36, 48) };
        ui.painter().rect_filled(mute, CornerRadius::same(6), mute_fill);
        ui.painter().rect_filled(solo, CornerRadius::same(6), solo_fill);
        widgets::text(ui, mute.center(), Align2::CENTER_CENTER, "M", 12.0, true, Color32::WHITE);
        widgets::text(ui, solo.center(), Align2::CENTER_CENTER, "S", 12.0, true, Color32::from_rgb(20, 16, 8));
        let slider = Rect::from_min_size(pos2(lane.right() - 124.0, lane.center().y - 10.0), vec2(112.0, 20.0));
        if widgets::slider(ui, ("gain", i, id), slider, &mut stems.gain[i], 0.0, 1.5, accent) {
            changed = true;
        }
    }
    if changed {
        if let Some(track) = app.project_mut().track_mut(id) {
            track.stems = Some(stems);
            app.dirty = true;
        }
    }
}
