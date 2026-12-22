//! GainForge window: title bar, navigation, device strip, and pages.

mod pages;
mod tracks;
mod widgets;

use egui::{
    Align2, Color32, CornerRadius, Id, PointerButton, Rect, Sense, Stroke, Ui, ViewportCommand,
    pos2, vec2,
};

use crate::app::{GainApp, Popup, RecState};
use crate::model::{fmt_mmss, Nav};
use crate::theme;

const TITLE_H: f32 = 50.0;
const NAV_W: f32 = 84.0;
const BOTTOM_H: f32 = 128.0;

struct Anchors {
    add: Rect,
    project: Rect,
    input: Rect,
    output: Rect,
    buffer: Rect,
}

pub fn render(app: &mut GainApp, ui: &mut Ui) {
    ui.style_mut().interaction.selectable_labels = false;
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, CornerRadius::same(0), theme::BG);
    let title = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + TITLE_H));
    let nav = Rect::from_min_max(pos2(rect.left(), title.bottom()), pos2(rect.left() + NAV_W, rect.bottom()));
    let bottom = Rect::from_min_max(pos2(nav.right(), rect.bottom() - BOTTOM_H), rect.max);
    let content = Rect::from_min_max(pos2(nav.right(), title.bottom()), pos2(rect.right(), bottom.top()));

    let mut anchors = Anchors {
        add: Rect::NOTHING,
        project: Rect::NOTHING,
        input: Rect::NOTHING,
        output: Rect::NOTHING,
        buffer: Rect::NOTHING,
    };
    paint_title(app, ui, title);
    paint_nav(app, ui, nav);
    paint_bottom(app, ui, bottom, &mut anchors);
    if app.nav == Nav::Tracks {
        let track = tracks::show(app, ui, content);
        anchors.add = track.add;
        anchors.project = track.project;
    } else {
        pages::show(app, ui, content);
    }
    paint_frame_lines(ui, rect, title.bottom(), nav.right());
    if let Some(popup) = app.popup {
        if matches!(popup, Popup::Track(_)) {
            pages::track_menu(app, ui);
        } else {
            let anchor = match popup {
                Popup::Add => anchors.add,
                Popup::Project => anchors.project,
                Popup::Input => anchors.input,
                Popup::Output => anchors.output,
                Popup::Buffer => anchors.buffer,
                Popup::Track(_) => Rect::NOTHING,
            };
            let above = matches!(popup, Popup::Input | Popup::Output | Popup::Buffer);
            if anchor.width() > 1.0 {
                pages::popup(app, ui, anchor, above);
            }
        }
    }
    pages::overlay(app, ui);
}

fn paint_frame_lines(ui: &Ui, rect: Rect, title_bottom: f32, nav_right: f32) {
    ui.painter().line_segment(
        [pos2(rect.left(), title_bottom), pos2(rect.right(), title_bottom)],
        Stroke::new(1.0, theme::STROKE),
    );
    ui.painter().line_segment(
        [pos2(nav_right, title_bottom), pos2(nav_right, rect.bottom())],
        Stroke::new(1.0, theme::STROKE),
    );
}

fn paint_title(app: &mut GainApp, ui: &mut Ui, rect: Rect) {
    let accent = theme::accent(app.settings.accent);
    ui.painter().rect_filled(rect, CornerRadius::same(0), theme::BG);
    let drag = ui.interact(rect, Id::new("title-drag"), Sense::click_and_drag());
    widgets::logo(ui, rect.left_center() + vec2(22.0, 0.0), accent);
    let title_at = rect.left_center() + vec2(46.0, 0.0);
    widgets::text(ui, title_at, Align2::LEFT_CENTER, "GainForge", 16.0, true, theme::TEXT);
    let title_w = ui
        .painter()
        .layout_no_wrap("GainForge".to_string(), theme::font(16.0, true), theme::TEXT)
        .size()
        .x;
    let badge = Rect::from_min_size(pos2(title_at.x + title_w + 16.0, rect.center().y - 10.0), vec2(58.0, 20.0));
    ui.painter().rect_filled(badge, CornerRadius::same(10), Color32::from_rgb(28, 36, 50));
    widgets::text(ui, badge.center(), Align2::CENTER_CENTER, "v1.2.0", 11.0, false, theme::MUTED);

    let buttons_w = 46.0 * 3.0;
    let tabs_right = rect.right() - buttons_w - 8.0;
    let mut x = badge.right() + 22.0;
    let tabs: Vec<(usize, String)> = app
        .settings
        .open_tabs
        .iter()
        .filter_map(|id| {
            app.projects
                .iter()
                .enumerate()
                .find(|(_, project)| &project.id == id)
                .map(|(index, project)| (index, project.name.clone()))
        })
        .collect();
    let active = app.active;
    for (index, name) in tabs {
        if x > tabs_right - 40.0 {
            break;
        }
        let label = name;
        let text_w = ui.painter().layout_no_wrap(label.clone(), theme::font(13.0, false), theme::TEXT).size().x;
        let tab = Rect::from_min_size(pos2(x, rect.top() + 10.0), vec2(text_w + 62.0, 30.0));
        let label_hit = Rect::from_min_size(tab.min, vec2(text_w + 14.0, tab.height()));
        let pencil = Rect::from_min_size(pos2(label_hit.right(), tab.top()), vec2(24.0, tab.height()));
        let close = Rect::from_min_size(pos2(pencil.right(), tab.top()), vec2(24.0, tab.height()));
        if widgets::click(ui, ("tab", index), label_hit).clicked() {
            app.select_project(index);
        }
        let pencil_hit = widgets::click(ui, ("tab-rename", index), pencil);
        if pencil_hit.clicked() {
            app.begin_rename_project(index);
        }
        let close_hit = widgets::click(ui, ("tab-x", index), close);
        if close_hit.clicked() {
            app.close_tab(index);
        }
        let color = if index == active { theme::TEXT } else { theme::MUTED };
        widgets::text(ui, tab.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, label, 13.0, index == active, color);
        let pencil_color = if pencil_hit.hovered() { theme::TEXT } else { theme::DIM };
        widgets::pencil(ui, pencil, pencil_color);
        let close_color = if close_hit.hovered() { theme::TEXT } else { theme::DIM };
        widgets::icon(ui, close.center(), egui_phosphor::regular::X, 13.0, close_color);
        if index == active {
            ui.painter().line_segment(
                [pos2(tab.left() + 8.0, rect.bottom() - 1.0), pos2(tab.right() - 8.0, rect.bottom() - 1.0)],
                Stroke::new(2.0, accent),
            );
        }
        x = tab.right() + 8.0;
    }
    let plus = Rect::from_center_size(pos2(x + 16.0, rect.center().y), vec2(28.0, 28.0));
    if plus.right() < tabs_right && widgets::click(ui, "new-project", plus).clicked() {
        app.add_project();
    }
    if plus.right() < tabs_right {
        widgets::icon(ui, plus.center(), egui_phosphor::regular::PLUS, 16.0, theme::MUTED);
    }

    for (i, kind) in [0u8, 1, 2].iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.right() - buttons_w + i as f32 * 46.0, rect.top()), vec2(46.0, rect.height()));
        let hit = widgets::click(ui, ("win", i), r);
        let hover = if *kind == 2 && hit.hovered() {
            theme::RED
        } else if hit.hovered() {
            Color32::from_rgb(32, 42, 58)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, CornerRadius::same(0), hover);
        widgets::window_glyph(ui, *kind, r, theme::TEXT);
        if hit.clicked() {
            match kind {
                0 => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                1 => {
                    let maxed = ui.input(|input| input.viewport().maximized.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maxed));
                }
                _ => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }
    if drag.double_clicked() {
        let maxed = ui.input(|input| input.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maxed));
    } else if drag.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn paint_nav(app: &mut GainApp, ui: &mut Ui, rect: Rect) {
    let accent = theme::accent(app.settings.accent);
    ui.painter().rect_filled(rect, CornerRadius::same(0), theme::BG);
    for (i, nav) in Nav::ALL.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left(), rect.top() + 12.0 + i as f32 * 72.0), vec2(rect.width(), 64.0));
        let hit = widgets::click(ui, ("nav", i), r);
        let selected = app.nav == *nav;
        let color = if selected { accent } else if hit.hovered() { theme::TEXT } else { theme::MUTED };
        widgets::nav_icon(ui, *nav, r.center() + vec2(0.0, -10.0), color);
        widgets::text(ui, r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, nav.label(), 11.0, selected, color);
        if hit.clicked() {
            app.nav = *nav;
            app.popup = None;
        }
    }
}

fn paint_bottom(app: &mut GainApp, ui: &mut Ui, rect: Rect, anchors: &mut Anchors) {
    ui.painter().rect_filled(rect, CornerRadius::same(0), theme::BG);
    ui.painter().line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, theme::STROKE));
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let gap = 10.0;
    let w = (inner.width() - gap * 2.0) / 3.0;
    let input = Rect::from_min_size(inner.min, vec2(w, inner.height()));
    let output = Rect::from_min_size(pos2(input.right() + gap, inner.top()), vec2(w, inner.height()));
    let buffer = Rect::from_min_size(pos2(output.right() + gap, inner.top()), vec2(w, inner.height()));
    let input_name = app.input_name.clone();
    let output_name = app.output_name.clone();
    let meter_in = app.meter_in;
    let meter_out = app.meter_out;
    device_card(app, ui, input, "Input Device", &input_name, meter_in, "in-change", &mut anchors.input);
    device_card(app, ui, output, "Output Device", &output_name, meter_out, "out-change", &mut anchors.output);
    widgets::card(ui.painter(), buffer, 12, theme::PANEL);
    widgets::text(ui, buffer.left_top() + vec2(16.0, 22.0), Align2::LEFT_CENTER, "Buffer Size", 12.0, false, theme::MUTED);
    let value = Rect::from_min_size(buffer.left_top() + vec2(16.0, 40.0), vec2(150.0, 28.0));
    if widgets::click(ui, "buffer", value).clicked() {
        app.open_popup(Popup::Buffer);
    }
    let opened = app.engine.buffer_size();
    let samples = if opened == 0 { app.settings.buffer_size } else { opened };
    widgets::text(
        ui,
        value.left_center(),
        Align2::LEFT_CENTER,
        format!("{samples} samples"),
        15.0,
        true,
        theme::TEXT,
    );
    widgets::icon(ui, value.right_center(), egui_phosphor::regular::CARET_DOWN, 14.0, theme::MUTED);
    anchors.buffer = value;
    let latency = if app.engine.output_rate() == 0 && app.engine.input_rate() == 0 {
        "Latency: —".to_string()
    } else {
        format!("Latency: {:.1} ms", app.latency_ms())
    };
    ui.painter().circle_filled(buffer.left_bottom() + vec2(22.0, -22.0), 4.5, theme::GREEN);
    widgets::text(ui, buffer.left_bottom() + vec2(34.0, -22.0), Align2::LEFT_CENTER, latency, 13.0, false, theme::TEXT);
    let _ = fmt_mmss(0.0);
}

fn device_card(app: &mut GainApp, ui: &mut Ui, rect: Rect, title: &str, name: &str, meters: [f32; 2], id: &str, anchor: &mut Rect) {
    widgets::card(ui.painter(), rect, 12, theme::PANEL);
    widgets::text(ui, rect.left_top() + vec2(16.0, 18.0), Align2::LEFT_CENTER, title, 12.0, false, theme::MUTED);
    let shown = if name.chars().count() > 28 {
        format!("{}…", name.chars().take(26).collect::<String>())
    } else {
        name.to_string()
    };
    widgets::text(ui, rect.left_top() + vec2(16.0, 40.0), Align2::LEFT_CENTER, shown, 14.5, true, theme::TEXT);
    let meter_w = (rect.width() * 0.42).clamp(120.0, 210.0);
    let meter = Rect::from_min_size(pos2(rect.right() - meter_w - 16.0, rect.top() + 28.0), vec2(meter_w, 8.0));
    widgets::meter(ui, meter, meters[0].max(meters[1]));
    widgets::meter(ui, meter.translate(vec2(0.0, 14.0)), meters[1]);
    for (i, db) in ["-30", "-18", "-12", "-6", "0"].iter().enumerate() {
        let x = meter.left() + meter.width() * i as f32 / 4.0;
        widgets::text(ui, pos2(x, meter.bottom() + 22.0), Align2::CENTER_CENTER, *db, 10.0, false, theme::DIM);
    }
    widgets::text(ui, meter.left_bottom() + vec2(8.0, 36.0), Align2::LEFT_CENTER, "L", 11.0, false, theme::DIM);
    widgets::text(ui, meter.right_bottom() + vec2(-8.0, 36.0), Align2::RIGHT_CENTER, "R", 11.0, false, theme::DIM);
    let change = Rect::from_min_size(rect.left_bottom() + vec2(16.0, -36.0), vec2(72.0, 26.0));
    if id.starts_with("out") {
        let mut gain = crate::audio::system_volume(name).unwrap_or(1.0);
        let slider = Rect::from_min_size(
            pos2(change.right() + 14.0, change.center().y - 9.0),
            vec2((meter.left() - change.right() - 64.0).max(80.0), 18.0),
        );
        if widgets::slider(ui, "output-volume", slider, &mut gain, 0.0, 1.0, theme::accent(app.settings.accent)) {
            if let Err(err) = crate::audio::set_system_volume(name, gain) {
                app.toast(err);
            }
        }
        widgets::text(
            ui,
            pos2(slider.right() + 8.0, slider.center().y),
            Align2::LEFT_CENTER,
            format!("{:.0}%", gain * 100.0),
            12.0,
            false,
            theme::MUTED,
        );
    }
    if widgets::click(ui, id, change).clicked() {
        app.open_popup(if id.starts_with("in") { Popup::Input } else { Popup::Output });
    }
    ui.painter().rect_stroke(change, CornerRadius::same(8), Stroke::new(1.0, theme::STROKE), egui::StrokeKind::Inside);
    widgets::text(ui, change.center(), Align2::CENTER_CENTER, "Change", 12.0, false, theme::TEXT);
    *anchor = change;
    let _ = RecState::Idle;
}
