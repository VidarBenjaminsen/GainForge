//! Recordings, sessions, effects, settings, and the modal dialogs.

use std::path::PathBuf;

use egui::{
    Align2, Color32, CornerRadius, Margin, Rect, ScrollArea, Stroke, TextEdit, Ui, UiBuilder, pos2,
    vec2,
};

use crate::app::{Audition, Confirm, GainApp, Popup, Rename, RenameTarget};
use crate::model::{fmt_mmss, Nav};
use crate::theme;

use super::widgets;

pub fn show(app: &mut GainApp, ui: &mut Ui, rect: Rect) {
    match app.nav {
        Nav::Recordings => recordings(app, ui, rect),
        Nav::Sessions => sessions(app, ui, rect),
        Nav::Effects => effects(app, ui, rect),
        Nav::Hotkeys => hotkeys(app, ui, rect),
        Nav::Settings => settings(app, ui, rect),
        Nav::Tracks => {}
    }
}

fn page_title(ui: &Ui, rect: &mut Rect, title: &str, subtitle: &str) {
    widgets::text(ui, rect.left_top() + vec2(8.0, 8.0), Align2::LEFT_TOP, title, 22.0, true, theme::TEXT);
    widgets::text(
        ui,
        rect.left_top() + vec2(8.0, 36.0),
        Align2::LEFT_TOP,
        subtitle,
        13.0,
        false,
        theme::MUTED,
    );
    *rect = Rect::from_min_max(pos2(rect.left(), rect.top() + 68.0), rect.max);
}

fn recordings(app: &mut GainApp, ui: &mut Ui, mut rect: Rect) {
    widgets::card(ui.painter(), rect.shrink(12.0), 14, theme::PANEL);
    rect = rect.shrink(28.0);
    page_title(ui, &mut rect, "Recordings", "Every take is kept, including the parts between songs.");
    if app.tab_open() {
        let add = Rect::from_min_size(pos2(rect.right() - 156.0, rect.top() - 52.0), vec2(148.0, 32.0));
        if widgets::click(ui, "add-recording", add).clicked() {
            app.add_recording();
        }
        ui.painter().rect_filled(add, CornerRadius::same(8), theme::accent(app.settings.accent));
        widgets::text(ui, add.center(), Align2::CENTER_CENTER, "Add recording", 13.0, true, Color32::WHITE);
    }
    if !app.tab_open() {
        widgets::text(ui, rect.left_top() + vec2(8.0, 12.0), Align2::LEFT_TOP, "Open a session to see its recordings.", 14.0, false, theme::MUTED);
        return;
    }
    let rows: Vec<(u64, String, f32, f32, usize, usize, Vec<f32>, PathBuf)> = app
        .project()
        .recordings
        .iter()
        .map(|rec| {
            let seconds = rec.frames as f32 / rec.sample_rate.max(1) as f32;
            (
                rec.id,
                rec.name.clone(),
                seconds,
                rec.playhead,
                rec.kept,
                rec.skipped,
                rec.peaks.clone(),
                rec.path.clone(),
            )
        })
        .collect();
    if rows.is_empty() {
        widgets::text(ui, rect.left_top() + vec2(8.0, 12.0), Align2::LEFT_TOP, "No recordings in this project yet.", 14.0, false, theme::MUTED);
        return;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("recordings"));
    ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
        for (id, name, seconds, playhead, kept, skipped, peaks, path) in &rows {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), egui::Sense::hover());
            ui.painter().rect_filled(area.shrink2(vec2(0.0, 4.0)), CornerRadius::same(10), Color32::from_rgb(8, 14, 22));
            widgets::text(ui, area.left_top() + vec2(16.0, 18.0), Align2::LEFT_CENTER, name, 15.0, true, theme::TEXT);
            widgets::text(
                ui,
                area.left_top() + vec2(16.0, 40.0),
                Align2::LEFT_CENTER,
                format!("{}   ·   {kept} kept   ·   {skipped} skipped", fmt_mmss(*seconds)),
                12.0,
                false,
                theme::MUTED,
            );
            let wave = Rect::from_min_max(pos2(area.left() + 220.0, area.top() + 16.0), pos2(area.right() - 250.0, area.bottom() - 16.0));
            widgets::waveform(ui, wave, peaks, *playhead, seconds.max(0.1), theme::accent(app.settings.accent));
            let hit = widgets::click(ui, ("rec-wave", *id), wave);
            if let Some(pos) = hit.interact_pointer_pos() {
                if hit.clicked() || hit.dragged() {
                    let t = ((pos.x - wave.left()) / wave.width()).clamp(0.0, 1.0);
                    app.seek_recording(*id, t * seconds);
                }
            }
            let play = Rect::from_min_size(pos2(area.right() - 232.0, area.center().y - 14.0), vec2(64.0, 28.0));
            let open = Rect::from_min_size(pos2(area.right() - 160.0, area.center().y - 14.0), vec2(64.0, 28.0));
            let delete = Rect::from_min_size(pos2(area.right() - 88.0, area.center().y - 14.0), vec2(72.0, 28.0));
            if widgets::click(ui, ("rec-play", *id), play).clicked() {
                app.toggle_recording_playback(*id);
            }
            let playing = app.engine.is_playing() && app.audition == Audition::Recording(*id);
            if widgets::click(ui, ("rec-open", *id), open).clicked() {
                app.reveal(path);
            }
            if widgets::click(ui, ("rec-del", *id), delete).clicked() {
                app.confirm = Some(Confirm::DeleteRecording(*id));
            }
            pill(ui, play, if playing { "Pause" } else { "Play" });
            pill(ui, open, "Folder");
            pill(ui, delete, "Delete");
        }
    });
}

fn sessions(app: &mut GainApp, ui: &mut Ui, mut rect: Rect) {
    widgets::card(ui.painter(), rect.shrink(12.0), 14, theme::PANEL);
    rect = rect.shrink(28.0);
    page_title(ui, &mut rect, "Sessions", "Close a tab to hide a session. Delete removes the session and its files.");
    let add = Rect::from_min_size(pos2(rect.right() - 140.0, rect.top() - 52.0), vec2(132.0, 32.0));
    if widgets::click(ui, "new-session", add).clicked() {
        app.add_project();
    }
    ui.painter().rect_filled(add, CornerRadius::same(8), theme::accent(app.settings.accent));
    widgets::text(ui, add.center(), Align2::CENTER_CENTER, "New session", 13.0, true, Color32::WHITE);

    let shown = app.tab_open();
    let active = app.active;
    let cards: Vec<(usize, String, usize, f32)> = app
        .projects
        .iter()
        .enumerate()
        .map(|(i, project)| (i, project.name.clone(), project.tracks.len(), project.total_seconds()))
        .collect();
    for (index, name, count, seconds) in cards {
        let card = Rect::from_min_size(pos2(rect.left(), rect.top()), vec2(rect.width(), 72.0));
        rect.min.y += 80.0;
        let fill = if shown && index == active {
            Color32::from_rgb(34, 30, 56)
        } else {
            Color32::from_rgb(8, 14, 22)
        };
        ui.painter().rect_filled(card, CornerRadius::same(10), fill);
        widgets::text(ui, card.left_center() + vec2(18.0, -10.0), Align2::LEFT_CENTER, &name, 16.0, true, theme::TEXT);
        widgets::text(
            ui,
            card.left_center() + vec2(18.0, 12.0),
            Align2::LEFT_CENTER,
            format!("{count} tracks · {}", fmt_mmss(seconds)),
            12.5,
            false,
            theme::MUTED,
        );
        let rename = Rect::from_center_size(pos2(card.right() - 78.0, card.center().y), vec2(36.0, 36.0));
        let delete = Rect::from_center_size(pos2(card.right() - 36.0, card.center().y), vec2(36.0, 36.0));
        let card_hit = widgets::click(ui, ("sess-card", index), card);
        let rename_hit = widgets::click(ui, ("sess-rename", index), rename);
        let delete_hit = widgets::click(ui, ("sess-del", index), delete);
        if rename_hit.clicked() {
            app.begin_rename_project(index);
        } else if delete_hit.clicked() {
            app.delete_project(index);
        } else if card_hit.clicked() {
            app.open_session(index);
            if app.active == index {
                app.nav = Nav::Tracks;
            }
        }
        widgets::pencil(ui, rename, if rename_hit.hovered() { theme::TEXT } else { theme::MUTED });
        widgets::icon(
            ui,
            delete.center(),
            egui_phosphor::regular::TRASH,
            16.0,
            if delete_hit.hovered() { theme::RED } else { theme::MUTED },
        );
    }
}

fn effects(app: &mut GainApp, ui: &mut Ui, mut rect: Rect) {
    widgets::card(ui.painter(), rect.shrink(12.0), 14, theme::PANEL);
    rect = rect.shrink(28.0);
    page_title(
        ui,
        &mut rect,
        "Effects",
        "Monitor and playback levels. Playback ducks while a take is recording.",
    );
    let accent = theme::accent(app.settings.accent);
    let mut monitor = app.settings.monitor_gain;
    let mut playback = app.settings.playback_gain;
    let mut highpass = app.settings.highpass_hz;
    let mut compress = app.settings.compressor;
    let monitor_label = format!("{:.0}%", monitor * 100.0);
    let playback_label = format!("{:.0}%", playback * 100.0);
    let highpass_label = format!("{highpass:.0} Hz");
    let compress_label = format!("{:.0}%", compress * 100.0);
    slider_row(ui, &mut rect, "Monitor", "How loud you hear the input while recording.", &mut monitor, 0.0, 1.5, &monitor_label, "fx-mon", accent);
    slider_row(ui, &mut rect, "Playback", "Level of tracks and the session.", &mut playback, 0.0, 1.5, &playback_label, "fx-play", accent);
    slider_row(ui, &mut rect, "High-pass", "Cuts rumble on the way to the speakers.", &mut highpass, 20.0, 200.0, &highpass_label, "fx-hp", accent);
    slider_row(ui, &mut rect, "Compressor", "Tames peaks on the monitor and playback.", &mut compress, 0.0, 1.0, &compress_label, "fx-comp", accent);
    if (monitor - app.settings.monitor_gain).abs() > f32::EPSILON
        || (playback - app.settings.playback_gain).abs() > f32::EPSILON
        || (highpass - app.settings.highpass_hz).abs() > f32::EPSILON
        || (compress - app.settings.compressor).abs() > f32::EPSILON
    {
        app.settings.monitor_gain = monitor;
        app.settings.playback_gain = playback;
        app.settings.highpass_hz = highpass;
        app.settings.compressor = compress;
        app.dirty = true;
    }
}

fn settings(app: &mut GainApp, ui: &mut Ui, mut rect: Rect) {
    widgets::card(ui.painter(), rect.shrink(12.0), 14, theme::PANEL);
    rect = rect.shrink(28.0);
    page_title(ui, &mut rect, "Settings", "Accent, song detection, and where projects are stored.");
    widgets::text(ui, rect.left_top(), Align2::LEFT_TOP, "Accent", 14.0, true, theme::TEXT);
    let mut x = rect.left();
    let y = rect.top() + 28.0;
    for (i, (name, rgb)) in theme::PRESETS.iter().enumerate() {
        let swatch = Rect::from_min_size(pos2(x, y), vec2(28.0, 28.0));
        if widgets::click(ui, ("accent", i), swatch).clicked() {
            app.set_accent(*rgb);
        }
        ui.painter().circle_filled(swatch.center(), 12.0, theme::accent(*rgb));
        if app.settings.accent == *rgb {
            ui.painter().circle_stroke(swatch.center(), 15.0, Stroke::new(1.5, Color32::WHITE));
        }
        widgets::text(ui, pos2(swatch.center().x, swatch.bottom() + 12.0), Align2::CENTER_TOP, *name, 10.0, false, theme::DIM);
        x += 78.0;
    }
    rect.min.y = y + 52.0;
    let mut hue = theme::rgb_hue(app.settings.accent);
    let hue_rect = Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), vec2(rect.width().min(420.0), 22.0));
    if widgets::slider(ui, "hue", hue_rect, &mut hue, 0.0, 1.0, theme::accent(app.settings.accent)) {
        app.set_accent(theme::hsv_to_rgb(hue, 0.55, 0.72));
    }
    rect.min.y += 44.0;

    let mut min_song = app.settings.min_song_secs;
    let mut gap = app.settings.gap_secs.max(5.0);
    let min_label = format!("{min_song:.0} s");
    let gap_label = format!("{gap:.1} s");
    let accent = theme::accent(app.settings.accent);
    slider_row(ui, &mut rect, "Minimum song", "Shorter bursts are dropped unless they are the only thing in the take.", &mut min_song, 3.0, 30.0, &min_label, "min-song", accent);
    slider_row(
        ui,
        &mut rect,
        "Gap between songs",
        "A stop shorter than this stays in the song. Songs played straight through stay one track.",
        &mut gap,
        5.0,
        12.0,
        &gap_label,
        "gap",
        accent,
    );
    if (min_song - app.settings.min_song_secs).abs() > 0.05 || (gap - app.settings.gap_secs).abs() > 0.05 {
        app.settings.min_song_secs = min_song;
        app.settings.gap_secs = gap;
        app.dirty = true;
    }

    widgets::text(ui, rect.left_top(), Align2::LEFT_TOP, "Sessions folder", 14.0, true, theme::TEXT);
    widgets::text(ui, rect.left_top() + vec2(0.0, 24.0), Align2::LEFT_TOP, app.data_dir.display().to_string(), 12.0, false, theme::MUTED);
    let open = Rect::from_min_size(rect.left_top() + vec2(0.0, 48.0), vec2(110.0, 28.0));
    if widgets::click(ui, "open-data", open).clicked() {
        app.reveal(&app.data_dir);
    }
    pill(ui, open, "Open folder");
}

fn hotkeys(app: &mut GainApp, ui: &mut Ui, mut rect: Rect) {
    widgets::card(ui.painter(), rect.shrink(12.0), 14, theme::PANEL);
    rect = rect.shrink(28.0);
    let subtitle = if app.capturing_hotkey.is_some() {
        "Press the new key. Esc cancels."
    } else {
        "Click a shortcut, then press the new key. These work unless a text field is focused."
    };
    page_title(ui, &mut rect, "Hotkeys", subtitle);

    if let Some(action) = app.capturing_hotkey {
        let pressed = ui.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        if let Some((key, modifiers)) = pressed {
            if key == egui::Key::Escape {
                app.capturing_hotkey = None;
            } else if let Some(hotkey) = crate::model::Hotkey::from_press(key, modifiers) {
                app.assign_hotkey(action, hotkey);
            }
        }
    }

    let accent = theme::accent(app.settings.accent);
    for action in crate::model::HotkeyAction::ALL {
        let row = Rect::from_min_size(pos2(rect.left(), rect.top()), vec2(rect.width().min(560.0), 44.0));
        rect.min.y += 52.0;
        ui.painter().rect_filled(row, CornerRadius::same(10), Color32::from_rgb(8, 14, 22));
        let listening = app.capturing_hotkey == Some(action);
        let key = if listening {
            "Press a key".to_string()
        } else {
            app.settings.hotkeys.get(action).label()
        };
        let key_w = (key.len() as f32 * 8.0 + 28.0).clamp(88.0, 180.0);
        let key_rect = Rect::from_min_size(row.left_center() + vec2(16.0, -14.0), vec2(key_w, 28.0));
        if widgets::click(ui, ("hotkey", action.label()), key_rect).clicked() {
            app.capturing_hotkey = if listening { None } else { Some(action) };
        }
        let fill = if listening { accent } else { Color32::from_rgb(28, 36, 50) };
        ui.painter().rect_filled(key_rect, CornerRadius::same(8), fill);
        let key_color = if listening { Color32::WHITE } else { theme::TEXT };
        widgets::text(ui, key_rect.center(), Align2::CENTER_CENTER, key, 13.0, true, key_color);
        widgets::text(
            ui,
            row.left_center() + vec2(key_w + 32.0, 0.0),
            Align2::LEFT_CENTER,
            action.label(),
            14.0,
            false,
            theme::TEXT,
        );
    }

    let reset = Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0), vec2(132.0, 32.0));
    if widgets::click(ui, "reset-hotkeys", reset).clicked() {
        app.reset_hotkeys();
    }
    ui.painter().rect_stroke(reset, CornerRadius::same(8), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    widgets::text(ui, reset.center(), Align2::CENTER_CENTER, "Reset hotkeys", 13.0, false, theme::TEXT);
}

fn slider_row(ui: &mut Ui, rect: &mut Rect, title: &str, hint: &str, value: &mut f32, min: f32, max: f32, readout: &str, id: &str, accent: Color32) {
    widgets::text(ui, rect.left_top(), Align2::LEFT_TOP, title, 14.0, true, theme::TEXT);
    widgets::text(ui, rect.right_top(), Align2::RIGHT_TOP, readout, 13.0, false, theme::MUTED);
    widgets::text(ui, rect.left_top() + vec2(0.0, 20.0), Align2::LEFT_TOP, hint, 12.0, false, theme::DIM);
    let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 42.0), vec2(rect.width().min(460.0), 22.0));
    widgets::slider(ui, id, bar, value, min, max, accent);
    rect.min.y += 78.0;
}

fn pill(ui: &Ui, rect: Rect, label: &str) {
    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    widgets::text(ui, rect.center(), Align2::CENTER_CENTER, label, 12.0, false, theme::TEXT);
}

pub fn overlay(app: &mut GainApp, ui: &mut Ui) {
    let full = ui.max_rect();
    if app.confirm.is_some() || app.rename.is_some() {
        let blocker = ui.interact(full, egui::Id::new("modal-blocker"), egui::Sense::click());
        ui.painter().rect_filled(full, CornerRadius::same(0), Color32::from_black_alpha(150));
        if app.rename.is_some() {
            rename_card(app, ui, full);
        } else if app.confirm.is_some() {
            confirm_card(app, ui, full);
        }
        if blocker.clicked() && app.confirm.is_none() && app.rename.is_some() {
            app.rename = None;
        }
    }
    if let Some((message, _)) = app.toast.clone() {
        let width = (message.len() as f32 * 7.2).clamp(220.0, 560.0);
        let toast = Rect::from_center_size(pos2(full.center().x, full.bottom() - 150.0), vec2(width, 40.0));
        ui.painter().rect_filled(toast, CornerRadius::same(10), Color32::from_rgb(28, 36, 50));
        ui.painter().rect_stroke(toast, CornerRadius::same(10), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
        widgets::text(ui, toast.center(), Align2::CENTER_CENTER, message, 13.0, false, theme::TEXT);
    }
}

pub fn track_menu(app: &mut GainApp, ui: &mut Ui) {
    let Some(Popup::Track(id)) = app.popup else {
        return;
    };
    let Some(pos) = app.popup_pos else {
        return;
    };
    let Some((name, subtitle)) = app.project().track(id).map(|track| (track.name.clone(), track.subtitle.clone())) else {
        app.popup = None;
        app.popup_pos = None;
        return;
    };
    let items = [
        (egui_phosphor::regular::SLIDERS, "Edit", theme::TEXT),
        (egui_phosphor::regular::PENCIL_SIMPLE, "Rename", theme::TEXT),
        (egui_phosphor::regular::WAVEFORM, "Export WAV", theme::TEXT),
        (egui_phosphor::regular::TRASH, "Delete", theme::RED),
    ];
    let size = vec2(188.0, items.len() as f32 * 34.0 + 12.0);
    let bounds = ui.max_rect().shrink(8.0);
    let origin = pos2(
        pos.x.min(bounds.right() - size.x).max(bounds.left()),
        pos.y.min(bounds.bottom() - size.y).max(bounds.top()),
    );
    let panel = Rect::from_min_size(origin, size);
    let _swallow = ui.interact(panel, egui::Id::new("track-menu"), egui::Sense::click());
    ui.painter().rect_filled(panel, CornerRadius::same(10), Color32::from_rgb(22, 30, 44));
    ui.painter().rect_stroke(panel, CornerRadius::same(10), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    let mut chosen = None;
    for (index, (icon, label, color)) in items.iter().enumerate() {
        let row = Rect::from_min_size(panel.min + vec2(6.0, 6.0 + index as f32 * 34.0), vec2(panel.width() - 12.0, 32.0));
        let response = ui.interact(row, egui::Id::new(("track-menu-item", id, index)), egui::Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(row, CornerRadius::same(6), Color32::from_rgb(36, 46, 64));
        }
        widgets::icon(ui, row.left_center() + vec2(16.0, 0.0), icon, 16.0, *color);
        widgets::text(ui, row.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, label, 13.0, false, *color);
        widgets::hand(ui, &response);
        if response.clicked() {
            chosen = Some(index);
        }
    }
    if let Some(index) = chosen {
        app.popup = None;
        app.popup_pos = None;
        match index {
            0 => app.show_edit(id),
            1 => {
                app.rename = Some(Rename {
                    target: RenameTarget::Track(id),
                    name,
                    subtitle,
                });
            }
            2 => app.export_track(id),
            _ => app.confirm = Some(Confirm::DeleteTrack(id)),
        }
        return;
    }
    let click = ui.input(|input| {
        let pressed = input.pointer.primary_clicked() || input.pointer.secondary_clicked();
        pressed.then(|| input.pointer.interact_pos()).flatten()
    });
    if let Some(at) = click {
        if !app.popup_just_opened && !panel.contains(at) {
            app.popup = None;
            app.popup_pos = None;
        }
    }
}

fn confirm_card(app: &mut GainApp, ui: &mut Ui, full: Rect) {
    let card = Rect::from_center_size(full.center(), vec2(380.0, 160.0));
    let _swallow = ui.interact(card, egui::Id::new("confirm-card"), egui::Sense::click());
    widgets::card(ui.painter(), card, 14, theme::PANEL_HI);
    let message = match app.confirm {
        Some(Confirm::DeleteProject(_)) => "Delete this project and its files?",
        Some(Confirm::DeleteTrack(_)) => "Remove this track from the project?",
        Some(Confirm::DeleteRecording(_)) => "Delete this recording and the tracks cut from it?",
        None => "",
    };
    widgets::text(ui, card.center() + vec2(0.0, -28.0), Align2::CENTER_CENTER, message, 14.0, false, theme::TEXT);
    let cancel = Rect::from_center_size(card.center() + vec2(-70.0, 28.0), vec2(100.0, 32.0));
    let ok = Rect::from_center_size(card.center() + vec2(70.0, 28.0), vec2(100.0, 32.0));
    if widgets::click(ui, "confirm-no", cancel).clicked() {
        app.confirm = None;
    }
    if widgets::click(ui, "confirm-yes", ok).clicked() {
        app.confirm_pending();
    }
    pill(ui, cancel, "Cancel");
    ui.painter().rect_filled(ok, CornerRadius::same(8), theme::RED);
    widgets::text(ui, ok.center(), Align2::CENTER_CENTER, "Delete", 13.0, true, Color32::WHITE);
}

fn rename_card(app: &mut GainApp, ui: &mut Ui, full: Rect) {
    let card = Rect::from_center_size(full.center(), vec2(420.0, 210.0));
    let _swallow = ui.interact(card, egui::Id::new("rename-card"), egui::Sense::click());
    widgets::card(ui.painter(), card, 14, theme::PANEL_HI);
    let track = matches!(app.rename.as_ref().map(|r| r.target), Some(RenameTarget::Track(_)));
    widgets::text(ui, card.left_top() + vec2(20.0, 28.0), Align2::LEFT_CENTER, if track { "Rename track" } else { "Rename project" }, 16.0, true, theme::TEXT);
    let accent = theme::accent(app.settings.accent);
    if let Some(rename) = app.rename.as_mut() {
        let name_rect = Rect::from_min_size(card.left_top() + vec2(20.0, 52.0), vec2(card.width() - 40.0, 34.0));
        let mut name_ui = ui.new_child(UiBuilder::new().max_rect(name_rect).id_salt("rename-name"));
        TextEdit::singleline(&mut rename.name)
            .desired_width(name_rect.width())
            .margin(Margin::symmetric(8, 8))
            .show(&mut name_ui);
        if track {
            let sub_rect = Rect::from_min_size(card.left_top() + vec2(20.0, 96.0), vec2(card.width() - 40.0, 34.0));
            let mut sub_ui = ui.new_child(UiBuilder::new().max_rect(sub_rect).id_salt("rename-sub"));
            TextEdit::singleline(&mut rename.subtitle)
                .desired_width(sub_rect.width())
                .hint_text("Instrument - player")
                .margin(Margin::symmetric(8, 8))
                .show(&mut sub_ui);
        }
    }
    let cancel = Rect::from_min_size(pos2(card.right() - 210.0, card.bottom() - 48.0), vec2(90.0, 30.0));
    let save = Rect::from_min_size(pos2(card.right() - 110.0, card.bottom() - 48.0), vec2(90.0, 30.0));
    let cancel_hit = widgets::click(ui, "rename-cancel", cancel);
    let save_hit = widgets::click(ui, "rename-save", save);
    pill(ui, cancel, "Cancel");
    ui.painter().rect_filled(save, CornerRadius::same(8), accent);
    widgets::text(ui, save.center(), Align2::CENTER_CENTER, "Save", 13.0, true, Color32::WHITE);
    if cancel_hit.clicked() {
        app.rename = None;
    } else if save_hit.clicked() {
        app.commit_rename();
    }
}

pub fn popup(app: &mut GainApp, ui: &mut Ui, anchor: Rect, above: bool) {
    let Some(kind) = app.popup else {
        return;
    };
    let accent = theme::accent(app.settings.accent);
    let (labels, selected) = match kind {
        Popup::Input => menu_devices(&app.inputs, &app.input_name),
        Popup::Output => menu_devices(&app.outputs, &app.output_name),
        Popup::Buffer => (
            vec!["64 samples", "128 samples", "256 samples", "512 samples", "1024 samples", "2048 samples"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            match app.settings.buffer_size {
                64 => 0,
                128 => 1,
                256 => 2,
                512 => 3,
                1024 => 4,
                2048 => 5,
                _ => 2,
            },
        ),
        Popup::Add => (
            vec!["Import audio".into(), "Start recording".into()],
            usize::MAX,
        ),
        Popup::Project => (
            vec![
                "Show session".into(),
                "Rename project".into(),
                "Open folder".into(),
                "Export all tracks".into(),
            ],
            usize::MAX,
        ),
        Popup::Track(_) => (Vec::new(), usize::MAX),
    };
    let rows = labels.len().max(1);
    let width = labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(16) as f32
        * 7.4
        + 28.0;
    let width = width.clamp(240.0, 460.0);
    let height = (rows as f32 * 32.0 + 12.0).min(280.0);
    let x = anchor.left().min(ui.max_rect().right() - width - 8.0).max(8.0);
    let y = if above {
        (anchor.top() - height - 8.0).max(8.0)
    } else {
        anchor.bottom() + 6.0
    };
    let panel = Rect::from_min_size(pos2(x, y), vec2(width, height));
    let _swallow = ui.interact(panel, egui::Id::new("popup-panel"), egui::Sense::click());
    ui.painter().rect_filled(panel, CornerRadius::same(10), Color32::from_rgb(22, 30, 44));
    ui.painter().rect_stroke(panel, CornerRadius::same(10), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    let mut child = ui.new_child(UiBuilder::new().max_rect(panel.shrink(6.0)).id_salt("popup-scroll"));
    let mut chosen = None;
    ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
        for (index, label) in labels.iter().enumerate() {
            let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(row, CornerRadius::same(6), Color32::from_rgb(36, 46, 64));
            }
            let color = if index == selected { accent } else { theme::TEXT };
            widgets::text(ui, row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, label, 13.0, false, color);
            widgets::hand(ui, &response);
            if response.clicked() {
                chosen = Some(index);
            }
        }
    });
    if let Some(index) = chosen {
        apply_popup(app, kind, index, &labels);
    }
    let click = ui.input(|input| input.pointer.primary_clicked().then(|| input.pointer.interact_pos()).flatten());
    if let Some(pos) = click {
        if !app.popup_just_opened && !panel.contains(pos) && !anchor.contains(pos) {
            app.popup = None;
        }
    }
}

fn menu_devices(devices: &[String], current: &str) -> (Vec<String>, usize) {
    let mut labels = vec!["System default".into()];
    labels.extend(devices.iter().cloned());
    let selected = devices
        .iter()
        .position(|name| name == current)
        .map(|i| i + 1)
        .unwrap_or(0);
    (labels, selected)
}

fn apply_popup(app: &mut GainApp, kind: Popup, index: usize, labels: &[String]) {
    app.popup = None;
    match kind {
        Popup::Input => {
            let name = if index == 0 { String::new() } else { labels.get(index).cloned().unwrap_or_default() };
            app.choose_input(name);
        }
        Popup::Output => {
            let name = if index == 0 { String::new() } else { labels.get(index).cloned().unwrap_or_default() };
            app.choose_output(name);
        }
        Popup::Buffer => {
            let size = [64, 128, 256, 512, 1024, 2048][index.min(5)];
            app.set_buffer(size);
        }
        Popup::Add => {
            if index == 0 {
                app.import_audio();
            } else {
                app.toggle_record();
            }
        }
        Popup::Project => match index {
            0 => app.show_session(),
            1 => {
                let name = app.project().name.clone();
                app.rename = Some(Rename {
                    target: RenameTarget::Project,
                    name,
                    subtitle: String::new(),
                });
            }
            2 => {
                let path = crate::persist::project_dir(&app.data_dir, &app.project().id);
                app.reveal(&path);
            }
            _ => app.export_all_tracks(),
        },
        Popup::Track(_) => {}
    }
}
