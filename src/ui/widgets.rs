//! Painted controls. egui widgets are reserved for text fields and scrolling.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::theme;

pub fn text(
    ui: &Ui,
    pos: Pos2,
    anchor: Align2,
    label: impl ToString,
    size: f32,
    bold: bool,
    color: Color32,
) -> Rect {
    ui.painter()
        .text(pos, anchor, label, theme::font(size, bold), color)
}

pub fn card(painter: &Painter, rect: Rect, radius: u8, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::same(radius), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, theme::STROKE),
        StrokeKind::Inside,
    );
}

pub fn hand(ui: &Ui, response: &Response) {
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

pub fn click(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, rect: Rect) -> Response {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    hand(ui, &response);
    response
}

pub fn play_badge(ui: &Ui, rect: Rect, playing: bool, fill: Color32) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    let center = rect.center();
    let mark = Color32::WHITE;
    if playing {
        let w = rect.width() * 0.12;
        let h = rect.height() * 0.38;
        let gap = rect.width() * 0.12;
        for dir in [-1.0, 1.0] {
            let r = Rect::from_center_size(center + vec2(dir * gap, 0.0), vec2(w, h));
            painter.rect_filled(r, CornerRadius::same(2), mark);
        }
    } else {
        let tri = Rect::from_center_size(center + vec2(rect.width() * 0.04, 0.0), vec2(rect.width() * 0.34, rect.height() * 0.38));
        painter.add(egui::Shape::rotated_triangle(
            tri,
            -std::f32::consts::TAU / 4.0,
            mark,
        ));
    }
}

pub fn meter(ui: &Ui, rect: Rect, level: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(18, 26, 36));
    let level = level.clamp(0.0, 1.0);
    if level <= 0.002 {
        return;
    }
    let fill = Rect::from_min_size(rect.min, vec2(rect.width() * level, rect.height()));
    painter.rect_filled(fill, CornerRadius::same(3), theme::GREEN);
    let amber_at = rect.left() + rect.width() * 0.72;
    if fill.right() > amber_at {
        painter.rect_filled(
            Rect::from_min_max(pos2(amber_at, rect.top()), pos2(fill.right().min(rect.left() + rect.width() * 0.9), rect.bottom())),
            CornerRadius::same(0),
            theme::AMBER,
        );
    }
    let red_at = rect.left() + rect.width() * 0.9;
    if fill.right() > red_at {
        painter.rect_filled(
            Rect::from_min_max(pos2(red_at, rect.top()), fill.right_top()),
            CornerRadius::same(0),
            theme::RED,
        );
    }
}

pub fn waveform(ui: &Ui, rect: Rect, peaks: &[f32], playhead: f32, duration: f32, accent: Color32) {
    let painter = ui.painter();
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let duration = duration.max(0.001);
    let mid = rect.center().y;
    let amp = rect.height() * 0.46;
    let columns = (rect.width().ceil() as usize).clamp(1, 2400);
    if peaks.is_empty() {
        painter.line_segment(
            [pos2(rect.left(), mid), pos2(rect.right(), mid)],
            Stroke::new(1.0, theme::GRID),
        );
    } else {
        for col in 0..columns {
            let t0 = col as f32 / columns as f32;
            let t1 = (col + 1) as f32 / columns as f32;
            let i0 = ((t0 * peaks.len() as f32) as usize).min(peaks.len().saturating_sub(1));
            let i1 = ((t1 * peaks.len() as f32) as usize).clamp(i0 + 1, peaks.len());
            let mut peak = 0.0f32;
            for sample in &peaks[i0..i1] {
                peak = peak.max(*sample);
            }
            let x0 = rect.left() + col as f32 * rect.width() / columns as f32;
            let x1 = rect.left() + (col + 1) as f32 * rect.width() / columns as f32;
            let h = (peak.clamp(0.0, 1.25) * amp).max(0.6);
            let color = if t0 * duration < playhead {
                accent
            } else {
                theme::WAVE_FUTURE
            };
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, mid - h), pos2((x1 + 0.35).min(rect.right()), mid + h)),
                CornerRadius::ZERO,
                color,
            );
        }
    }
    let x = rect.left() + (playhead / duration).clamp(0.0, 1.0) * rect.width();
    painter.line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.0, accent),
    );
    painter.circle_filled(pos2(x, rect.top()), 5.0, accent);
}

pub fn toggle(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, rect: Rect, on: bool, on_color: Color32) -> bool {
    let response = click(ui, id, rect);
    let painter = ui.painter();
    let fill = if on { on_color } else { Color32::from_rgb(58, 66, 80) };
    painter.rect_filled(rect, CornerRadius::same((rect.height() / 2.0) as u8), fill);
    let knob = rect.height() - 6.0;
    let x = if on {
        rect.right() - 3.0 - knob
    } else {
        rect.left() + 3.0
    };
    painter.circle_filled(pos2(x + knob * 0.5, rect.center().y), knob * 0.5, Color32::WHITE);
    response.clicked()
}

pub fn slider(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    rect: Rect,
    value: &mut f32,
    min: f32,
    max: f32,
    accent: Color32,
) -> bool {
    let response = ui.interact(rect, Id::new(id), Sense::click_and_drag());
    hand(ui, &response);
    let mut changed = false;
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            *value = min + (max - min) * t;
            changed = true;
        }
    }
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    painter.rect_filled(track, CornerRadius::same(2), Color32::from_rgb(36, 46, 60));
    let t = ((*value - min) / (max - min).max(0.0001)).clamp(0.0, 1.0);
    let filled = Rect::from_min_size(track.min, vec2(track.width() * t, track.height()));
    painter.rect_filled(filled, CornerRadius::same(2), accent);
    painter.circle_filled(pos2(track.left() + track.width() * t, track.center().y), 7.0, Color32::WHITE);
    painter.circle_stroke(
        pos2(track.left() + track.width() * t, track.center().y),
        7.0,
        Stroke::new(2.0, accent),
    );
    changed
}

pub fn icon(ui: &Ui, pos: Pos2, glyph: &str, size: f32, color: Color32) {
    text(ui, pos, Align2::CENTER_CENTER, glyph, size, false, color);
}

pub fn logo(ui: &Ui, origin: Pos2, accent: Color32) {
    icon(ui, origin, egui_phosphor::regular::WAVEFORM, 20.0, accent);
}

pub fn nav_icon(ui: &Ui, nav: crate::model::Nav, center: Pos2, color: Color32) {
    let glyph = match nav {
        crate::model::Nav::Tracks => egui_phosphor::regular::PLAYLIST,
        crate::model::Nav::Recordings => egui_phosphor::regular::MICROPHONE,
        crate::model::Nav::Sessions => egui_phosphor::regular::FOLDER,
        crate::model::Nav::Effects => egui_phosphor::regular::SLIDERS,
        crate::model::Nav::Hotkeys => egui_phosphor::regular::KEYBOARD,
        crate::model::Nav::Settings => egui_phosphor::regular::GEAR,
    };
    icon(ui, center, glyph, 22.0, color);
}

pub fn pencil(ui: &Ui, rect: Rect, color: Color32) {
    icon(ui, rect.center(), egui_phosphor::regular::PENCIL_SIMPLE, 15.0, color);
}

pub fn window_glyph(ui: &Ui, kind: u8, rect: Rect, color: Color32) {
    let glyph = match kind {
        0 => egui_phosphor::regular::MINUS,
        1 => egui_phosphor::regular::SQUARE,
        _ => egui_phosphor::regular::X,
    };
    icon(ui, rect.center(), glyph, 14.0, color);
}

pub fn check(ui: &Ui, center: Pos2, color: Color32) {
    let painter = ui.painter();
    painter.circle_filled(center, 8.0, color);
    painter.line_segment(
        [center + vec2(-3.5, 0.2), center + vec2(-1.0, 3.0)],
        Stroke::new(1.6, Color32::from_rgb(10, 24, 14)),
    );
    painter.line_segment(
        [center + vec2(-1.0, 3.0), center + vec2(4.0, -3.0)],
        Stroke::new(1.6, Color32::from_rgb(10, 24, 14)),
    );
}

pub fn transport_stop(ui: &Ui, center: Pos2) {
    let painter = ui.painter();
    painter.circle_stroke(center, 26.0, Stroke::new(1.5, Color32::from_rgb(70, 78, 92)));
    painter.rect_filled(
        Rect::from_center_size(center, Vec2::splat(14.0)),
        CornerRadius::same(2),
        Color32::WHITE,
    );
}

pub fn transport_record(ui: &Ui, center: Pos2, active: bool, pulse: f32) {
    let painter = ui.painter();
    let ring = if active { theme::RED } else { Color32::from_rgb(90, 36, 42) };
    painter.circle_stroke(center, 30.0 + pulse, Stroke::new(if active { 2.4 } else { 1.6 }, ring));
    painter.circle_filled(center, 16.0, theme::RED);
}

pub fn transport_pause(ui: &Ui, center: Pos2, show_play: bool) {
    let painter = ui.painter();
    painter.circle_stroke(center, 26.0, Stroke::new(1.5, Color32::from_rgb(70, 78, 92)));
    if show_play {
        let tri = Rect::from_center_size(center + vec2(1.5, 0.0), vec2(12.0, 14.0));
        painter.add(egui::Shape::rotated_triangle(
            tri,
            -std::f32::consts::TAU / 4.0,
            Color32::WHITE,
        ));
        return;
    }
    for dir in [-1.0, 1.0] {
        painter.rect_filled(
            Rect::from_center_size(center + vec2(dir * 4.5, 0.0), vec2(4.0, 14.0)),
            CornerRadius::same(1),
            Color32::WHITE,
        );
    }
}
