//! Title bar, navigation rail, and device strip.

use gpui::{
    div, prelude::*, px, rgb, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, WindowControlArea,
};

use super::icons::{self, icon};
use super::paint;
use super::Studio;
use crate::model::Nav;
use crate::theme;

pub fn title(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let tabs: Vec<(usize, String, bool)> = studio
        .app
        .settings
        .open_tabs
        .iter()
        .filter_map(|id| {
            studio
                .app
                .projects
                .iter()
                .enumerate()
                .find(|(_, project)| &project.id == id)
                .map(|(index, project)| (index, project.name.clone(), index == studio.app.active))
        })
        .collect();
    div()
        .h(px(50.0))
        .pl_3()
        .flex()
        .items_center()
        .gap_3()
        .border_b_1()
        .border_color(rgb(theme::STROKE))
        .child(icon(icons::WAVEFORM, 20.0, accent))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(16.0))
                .child("GainForge"),
        )
        .child(
            div()
                .px_2()
                .h(px(20.0))
                .rounded_full()
                .bg(rgb(0x1c2432))
                .flex()
                .items_center()
                .text_xs()
                .text_color(rgb(theme::MUTED))
                .child(concat!("v", env!("CARGO_PKG_VERSION"))),
        )
        .children(tabs.into_iter().map(|(index, name, active)| {
            div()
                .id(SharedString::from(format!("tab-{index}")))
                .h_full()
                .px_2()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_1()
                .when(active, |el| el.border_b_2().border_color(rgb(accent)))
                .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                .when(active, |el| el.font_weight(FontWeight::BOLD))
                .on_click(cx.listener(move |studio, _, _, cx| {
                    studio.app.select_project(index);
                    cx.notify();
                }))
                .child(name)
                .child(
                    div()
                        .id(SharedString::from(format!("tab-rename-{index}")))
                        .px_1()
                        .cursor_pointer()
                        .on_click(cx.listener(move |studio, _, window, cx| {
                            cx.stop_propagation();
                            studio.app.begin_rename_project(index);
                            cx.notify();
                            let _ = window;
                        }))
                        .child(icon(icons::PENCIL, 15.0, theme::DIM)),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("tab-close-{index}")))
                        .px_1()
                        .cursor_pointer()
                        .on_click(cx.listener(move |studio, _, _, cx| {
                            cx.stop_propagation();
                            studio.app.close_tab(index);
                            cx.notify();
                        }))
                        .child(icon(icons::X, 13.0, theme::DIM)),
                )
        }))
        .child(
            div()
                .id("new-project")
                .w(px(28.0))
                .h(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(|studio, _, _, cx| {
                    studio.app.add_project();
                    cx.notify();
                }))
                .child(icon(icons::PLUS, 16.0, theme::MUTED)),
        )
        .child(
            div()
                .id("title-drag")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .on_click(|event: &gpui::ClickEvent, window, _| {
                    if event.click_count() >= 2 {
                        window.zoom_window();
                    }
                }),
        )
        .child(window_button("win-min", icons::MINUS, WindowControlArea::Min, |window| {
            window.minimize_window();
        }))
        .child(window_button("win-max", icons::SQUARE, WindowControlArea::Max, |window| {
            window.zoom_window();
        }))
        .child(window_button("win-close", icons::X, WindowControlArea::Close, |window| {
            window.remove_window();
        }))
}

pub fn notice(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let toast = studio.app.toast.as_ref().map(|(text, _)| text.clone());
    let update = match &studio.app.update {
        crate::app::UpdateStatus::Available { version, .. } => {
            Some(format!("GainForge {version} is available."))
        }
        crate::app::UpdateStatus::Downloading { version } => {
            Some(format!("Downloading GainForge {version}…"))
        }
        _ => None,
    };
    let available = matches!(
        studio.app.update,
        crate::app::UpdateStatus::Available { .. }
    );
    let message = toast.clone().or(update);
    div().when_some(message, |el, message| {
        el.child(
            div()
                .id("notice-bar")
                .h(px(34.0))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(rgb(theme::STROKE))
                .bg(rgb(theme::PANEL_HI))
                .when(available, |el| {
                    el.cursor_pointer().on_click(cx.listener(|studio, _, _, cx| {
                        studio.app.update_now();
                        cx.notify();
                    }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_sm()
                        .text_color(rgb(if available { accent } else { theme::TEXT }))
                        .child(message),
                )
                .when(available, |el| {
                    el.child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(accent))
                            .child("Update now"),
                    )
                }),
        )
    })
}

pub fn nav(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    div()
        .w(px(84.0))
        .flex()
        .flex_col()
        .pt_3()
        .border_r_1()
        .border_color(rgb(theme::STROKE))
        .children(Nav::ALL.into_iter().map(|nav| {
            let selected = studio.app.nav == nav;
            let color = if selected { accent } else { theme::MUTED };
            div()
                .id(nav.label())
                .h(px(72.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(theme::TEXT)))
                .text_color(rgb(color))
                .on_click(cx.listener(move |studio, _, _, cx| {
                    studio.app.nav = nav;
                    if nav == Nav::Settings {
                        studio.app.settings_tab = crate::app::SettingsTab::General;
                    }
                    studio.app.close_popup();
                    cx.notify();
                }))
                .child(icon(icons::nav_glyph(nav), 22.0, color))
                .child(
                    div()
                        .text_size(px(11.0))
                        .when(selected, |el| el.font_weight(FontWeight::BOLD))
                        .child(nav.label()),
                )
        }))
}

pub fn devices(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let latency = studio.app.latency_ms();
    let opened = studio.app.engine.buffer_size();
    let samples = if opened == 0 {
        studio.app.settings.buffer_size
    } else {
        opened
    };
    div()
        .flex_shrink_0()
        .p_3()
        .flex()
        .gap_3()
        .overflow_hidden()
        .border_t_1()
        .border_color(rgb(theme::STROKE))
        .child(device_card(
            "Input Device",
            studio.app.input_name.clone(),
            studio.app.meter_in,
            true,
            accent,
            cx,
        ))
        .child(device_card(
            "Output Device",
            studio.app.output_name.clone(),
            studio.app.meter_out,
            false,
            accent,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .px_4()
                .py_3()
                .rounded_xl()
                .bg(rgb(theme::PANEL))
                .border_1()
                .border_color(rgb(theme::STROKE))
                .flex()
                .flex_col()
                .child(div().text_xs().text_color(rgb(theme::MUTED)).child("Buffer Size"))
                .child(
                    div()
                        .id("buffer")
                        .mt_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .on_click(cx.listener(|studio, event: &gpui::ClickEvent, _, cx| {
                            let pos = event.position();
                            studio.app.open_popup(
                                crate::app::Popup::Buffer,
                                (pos.x.as_f32(), pos.y.as_f32()),
                            );
                            cx.notify();
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{samples} samples")),
                        )
                        .child(icon(icons::CARET_DOWN, 14.0, theme::MUTED)),
                )
                .child(
                    div()
                        .mt_auto()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(9.0))
                                .h(px(9.0))
                                .rounded_full()
                                .bg(rgb(theme::GREEN)),
                        )
                        .child(div().text_sm().child(
                            if studio.app.engine.output_rate() == 0
                                && studio.app.engine.input_rate() == 0
                            {
                                "Latency: —".to_string()
                            } else {
                                format!("Latency: {latency:.1} ms")
                            },
                        )),
                ),
        )
}

fn device_card(
    title: &'static str,
    name: String,
    meters: [f32; 2],
    input: bool,
    accent: u32,
    cx: &mut Context<Studio>,
) -> impl IntoElement {
    let shown = if name.chars().count() > 28 {
        format!("{}…", name.chars().take(26).collect::<String>())
    } else {
        name.clone()
    };
    let volume = if input {
        None
    } else {
        Some(crate::audio::system_volume(&name).unwrap_or(1.0))
    };
    div()
        .flex_1()
        .px_4()
        .py_3()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(div().text_xs().text_color(rgb(theme::MUTED)).child(title))
                        .child(
                            div()
                                .mt_1()
                                .font_weight(FontWeight::BOLD)
                                .child(shown),
                        ),
                )
                .child(
                    div()
                        .w(px(188.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(meter_row("L", meters[0]))
                        .child(meter_row("R", meters[1]))
                        .child(div().pl(px(14.0)).child(paint::meter_scale())),
                ),
        )
        .child(
            div()
                .mt_auto()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id(if input { "in-change" } else { "out-change" })
                        .px_3()
                        .h(px(26.0))
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(theme::STROKE))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |studio, event: &gpui::ClickEvent, _, cx| {
                            let pos = event.position();
                            studio.app.open_popup(
                                if input {
                                    crate::app::Popup::Input
                                } else {
                                    crate::app::Popup::Output
                                },
                                (pos.x.as_f32(), pos.y.as_f32()),
                            );
                            cx.notify();
                        }))
                        .child("Change"),
                )
                .when_some(volume, |el, gain| {
                    let device = name.clone();
                    el.child(div().flex_1().child(paint::slider(
                        gain,
                        0.0,
                        1.0,
                        accent,
                        super::bind(cx, move |studio, value| {
                            if let Err(err) = crate::audio::set_system_volume(&device, value) {
                                studio.app.toast(err);
                            }
                        }),
                    )))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme::MUTED))
                            .child(format!("{:.0}%", gain * 100.0)),
                    )
                }),
        )
}

fn meter_row(channel: &'static str, level: f32) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .w(px(10.0))
                .text_size(px(10.0))
                .text_color(rgb(theme::DIM))
                .child(channel),
        )
        .child(div().flex_1().child(paint::meter(level)))
}

fn window_button(
    id: &'static str,
    glyph: &'static str,
    area: WindowControlArea,
    action: impl Fn(&mut gpui::Window) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(area)
        .hover(|style| style.bg(rgb(if id == "win-close" { theme::RED } else { 0x202a3a })))
        .on_click(move |_, window, _| action(window))
        .child(icon(glyph, 14.0, theme::TEXT))
}
