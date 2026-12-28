//! Track list, session waveform, transport, stems, and the edit view.

use gpui::{
    div, prelude::*, px, rgb, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};

use super::icons::{self, icon};
use super::paint;
use super::Studio;
use crate::app::{Audition, Center, RecState};
use crate::model::fmt_mmss;
use crate::theme;

pub fn page(studio: &mut Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    if !studio.app.tab_open() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child("No session open"))
                    .child(
                        div()
                            .text_color(rgb(theme::MUTED))
                            .child("Open one from Sessions, or press + to start a new one."),
                    ),
            )
            .into_any_element();
    }
    div()
        .size_full()
        .p_3()
        .flex()
        .gap_3()
        .child(track_list(studio, accent, cx))
        .child(main_panel(studio, accent, cx))
        .into_any_element()
}

fn track_list(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let recording = matches!(studio.app.rec_state, RecState::Recording | RecState::Paused);
    let adding = studio.app.adding_here();
    let tracks = studio.app.project().tracks.clone();
    div()
        .w(px(360.0))
        .p_3()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .child(
                    div()
                        .child(div().text_lg().font_weight(FontWeight::BOLD).child("Live Tracks"))
                        .child(
                            div()
                                .mt_1()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(8.0))
                                        .h(px(8.0))
                                        .rounded_full()
                                        .bg(rgb(if recording { accent } else { theme::DIM })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::MUTED))
                                        .child(if adding {
                                            "Adding recording"
                                        } else if recording {
                                            "Adding live to project"
                                        } else {
                                            "Record a take to capture songs"
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("add-track")
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .on_click(cx.listener(|studio, _, window, cx| {
                            studio.prompt_add_track(window, cx);
                            cx.notify();
                        }))
                        .child(icon(icons::PLUS, 16.0, theme::TEXT))
                        .child(div().text_sm().child("Add Track")),
                ),
        )
        .child(
            div()
                .id("track-scroll")
                .mt_2()
                .flex_1()
                .overflow_y_scroll()
                .when(adding, |el| el.child(skeleton_tracks(studio.app.time)))
                .children(tracks.into_iter().map(|track| {
                    let selected = studio.app.selected == Some(track.id);
                    let playing = studio.app.engine.is_playing()
                        && matches!(studio.app.audition, Audition::Track(id) | Audition::Stems(id) if id == track.id);
                    let subtitle = if track.live {
                        format!("{} · live", track.subtitle)
                    } else {
                        track.subtitle.clone()
                    };
                    div()
                        .id(SharedString::from(format!("track-{}", track.id)))
                        .h(px(66.0))
                        .px_2()
                        .rounded_xl()
                        .cursor_pointer()
                        .when(selected, |el| el.bg(rgb(theme::SELECTED)))
                        .hover(|style| style.bg(rgb(theme::HOVER)))
                        .flex()
                        .items_center()
                        .gap_2()
                        .on_click(cx.listener({
                            let id = track.id;
                            move |studio, event: &gpui::ClickEvent, _, cx| {
                                if event.click_count() >= 2 {
                                    studio.app.show_stems(id);
                                } else {
                                    studio.app.select_track(id);
                                }
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener({
                                let id = track.id;
                                move |studio, event: &gpui::MouseDownEvent, _, cx| {
                                    studio.app.selected = Some(id);
                                    studio.app.open_track_menu(
                                        id,
                                        (event.position.x.as_f32(), event.position.y.as_f32()),
                                    );
                                    cx.notify();
                                }
                            }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("play-{}", track.id)))
                                .w(px(42.0))
                                .h(px(42.0))
                                .cursor_pointer()
                                .on_click(cx.listener({
                                    let id = track.id;
                                    move |studio, _, _, cx| {
                                        cx.stop_propagation();
                                        if studio.app.engine.is_playing()
                                            && matches!(studio.app.audition, Audition::Track(current) if current == id)
                                        {
                                            studio.app.toggle_playback();
                                        } else {
                                            studio.app.play_track(id, 0.0);
                                        }
                                        cx.notify();
                                    }
                                }))
                                .child(paint::play_badge(
                                    playing,
                                    if playing { accent } else { 0x202a3a },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(div().font_weight(FontWeight::BOLD).child(track.name.clone()))
                                .child(div().text_xs().text_color(rgb(theme::MUTED)).child(subtitle)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::MUTED))
                                .child(fmt_mmss(track.duration)),
                        )
                        .child(
                            div()
                                .w(px(9.0))
                                .h(px(9.0))
                                .rounded_full()
                                .bg(rgb(if track.ready { theme::GREEN } else { theme::AMBER })),
                        )
                })),
        )
        .child(
            div()
                .mt_2()
                .text_xs()
                .text_color(rgb(theme::MUTED))
                .child(if adding {
                    "Finding songs…".to_string()
                } else {
                    crate::app::track_total_label(studio.app.project())
                }),
        )
}

fn skeleton_tracks(time: f64) -> impl IntoElement {
    let fill = theme::skeleton(time);
    div().flex().flex_col().children((0..6).map(move |index| {
        let title_w = 108.0 + (index % 3) as f32 * 28.0;
        div()
            .h(px(66.0))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(42.0))
                    .h(px(42.0))
                    .rounded_full()
                    .bg(rgb(fill)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .h(px(12.0))
                            .w(px(title_w))
                            .rounded_md()
                            .bg(rgb(fill)),
                    )
                    .child(
                        div()
                            .h(px(8.0))
                            .w(px(72.0))
                            .rounded_md()
                            .bg(rgb(fill)),
                    ),
            )
            .child(
                div()
                    .h(px(10.0))
                    .w(px(36.0))
                    .rounded_md()
                    .bg(rgb(fill)),
            )
    }))
}

fn skeleton_wave(time: f64) -> impl IntoElement {
    let fill = theme::skeleton(time);
    let heights = [
        28.0, 46.0, 70.0, 38.0, 88.0, 54.0, 32.0, 76.0, 44.0, 62.0, 90.0, 36.0, 58.0, 80.0, 40.0,
        68.0, 50.0, 84.0, 30.0, 72.0, 48.0, 64.0, 86.0, 34.0, 74.0, 42.0, 60.0, 92.0,
    ];
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .children(heights.into_iter().enumerate().map(move |(index, height)| {
            let wobble = ((time * 3.0 + index as f64 * 0.35).sin() * 10.0) as f32;
            div()
                .w(px(7.0))
                .h(px((height + wobble).max(14.0)))
                .rounded_sm()
                .bg(rgb(fill))
        }))
}

fn main_panel(studio: &mut Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let title = match studio.app.center {
        Center::Session => format!("Project: {}", studio.app.project().name),
        Center::Edit(id) => studio
            .app
            .project()
            .track(id)
            .map(|track| format!("Edit {}", track.name))
            .unwrap_or_else(|| studio.app.project().name.clone()),
        Center::Track(id) | Center::Stems(id) => studio
            .app
            .project()
            .track(id)
            .map(|track| track.name.clone())
            .unwrap_or_else(|| studio.app.project().name.clone()),
    };
    div()
        .flex_1()
        .p_4()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_lg().font_weight(FontWeight::BOLD).child(title))
                .child(
                    div()
                        .id("project-menu")
                        .cursor_pointer()
                        .on_click(cx.listener(|studio, event: &gpui::ClickEvent, _, cx| {
                            let pos = event.position();
                            studio.app.open_popup(
                                crate::app::Popup::Project,
                                (pos.x.as_f32(), pos.y.as_f32()),
                            );
                            cx.notify();
                        }))
                        .child(icon(icons::CARET_DOWN, 14.0, theme::MUTED)),
                )
                .when(!matches!(studio.app.center, Center::Session), |el| {
                    el.child(
                        div()
                            .id("back-session")
                            .cursor_pointer()
                            .text_color(rgb(accent))
                            .on_click(cx.listener(|studio, _, _, cx| {
                                studio.app.show_session();
                                cx.notify();
                            }))
                            .child("Session"),
                    )
                })
                .child(div().flex_1())
                .when(
                    matches!(studio.app.center, Center::Session | Center::Track(_)),
                    |el| {
                        el.child(button("wave-zoom-out", "−", cx, |studio, cx| {
                            let duration = studio.app.wave_duration();
                            let playhead = studio.app.wave_playhead();
                            studio.app.zoom_wave(duration, 1.45, playhead);
                            cx.notify();
                        }))
                        .child(button("wave-zoom-in", "+", cx, |studio, cx| {
                            let duration = studio.app.wave_duration();
                            let playhead = studio.app.wave_playhead();
                            studio.app.zoom_wave(duration, 0.7, playhead);
                            cx.notify();
                        }))
                        .child(button("wave-fit", "Fit", cx, |studio, cx| {
                            studio.app.fit_wave();
                            cx.notify();
                        }))
                    },
                ),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(super::status_line(&studio.app)),
        )
        .child(div().flex_1().min_h(px(0.0)).child(center_body(studio, accent, cx)))
        .child(transport(studio, cx))
}

fn center_body(studio: &mut Studio, accent: u32, cx: &mut Context<Studio>) -> gpui::AnyElement {
    match studio.app.center {
        Center::Stems(id) => stems(studio, id, accent, cx).into_any_element(),
        Center::Edit(id) => edit(studio, id, accent, cx).into_any_element(),
        _ => wave(studio, accent, cx).into_any_element(),
    }
}

fn wave(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> gpui::AnyElement {
    if studio.app.adding_here() && matches!(studio.app.center, Center::Session) {
        return skeleton_wave(studio.app.time).into_any_element();
    }
    let (peaks, duration, playhead) = match studio.app.center {
        Center::Track(id) | Center::Stems(id) => studio
            .app
            .project()
            .track(id)
            .map(|track| (track.peaks.clone(), track.duration.max(0.1), track.playhead))
            .unwrap_or_else(|| (Vec::new(), 1.0, 0.0)),
        _ => (
            studio.app.project().session_peaks.clone(),
            studio.app.project().session_seconds.max(0.1),
            studio.app.project().session_playhead,
        ),
    };
    let (view_start, view_span) = studio.app.wave_window(duration);
    let entity = cx.entity();
    div()
        .size_full()
        .child(paint::session_wave(
            peaks,
            playhead,
            duration,
            view_start,
            view_span,
            accent,
            super::bind(cx, |studio, seconds| studio.app.audition_view_at(seconds)),
            super::bind(cx, |studio, seconds| studio.app.seek_view(seconds)),
            move |anchor, zoom, pan, _, cx| {
                entity.update(cx, |studio, cx| {
                    let duration = studio.app.wave_duration();
                    if pan.abs() > 0.001 {
                        let span = studio.app.wave_window(duration).1;
                        studio.app.pan_wave(duration, pan * span * 0.12);
                    } else if zoom.abs() > 0.001 {
                        let factor = if zoom > 0.0 {
                            0.82f32.powf(zoom)
                        } else {
                            1.22f32.powf(-zoom)
                        };
                        studio.app.zoom_wave(duration, factor, anchor);
                    }
                    cx.notify();
                });
            },
        ))
        .into_any_element()
}

fn stems(studio: &Studio, id: u64, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let track = studio.app.project().track(id).cloned();
    let Some(track) = track else {
        return div().child("Track missing").into_any_element();
    };
    let busy = studio.app.separating == Some(id);
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::MUTED))
                        .child("Drums follow attacks, bass keeps the low notes, and vocals stay centered."),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id("separate")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(accent))
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    studio.app.separate(id);
                                    cx.notify();
                                }))
                                .child(if busy { "Working…" } else { "Separate" }),
                        )
                        .child(
                            div()
                                .id("export-stems")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(theme::STROKE))
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, window, cx| {
                                    studio.prompt_export_stems(window, id, cx);
                                    cx.notify();
                                }))
                                .child("Export"),
                        ),
                ),
        )
        .children(track.stems.as_ref().map(|stems| {
            crate::analyze::STEM_LABELS
                .iter()
                .enumerate()
                .map(|(index, label)| {
                    let mute = stems.mute[index];
                    let solo = stems.solo[index];
                    let gain = stems.gain[index];
                    div()
                        .flex_1()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(theme::ROW))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(64.0)).font_weight(FontWeight::BOLD).child(*label))
                        .child(div().flex_1().h(px(48.0)).child(paint::waveform(
                            stems.peaks[index].clone(),
                            track.playhead,
                            stems.duration.max(0.1),
                            accent,
                            super::bind(cx, move |studio, seconds| studio.app.play_stems(id, seconds)),
                            super::bind(cx, move |studio, seconds| studio.app.play_stems(id, seconds)),
                        )))
                        .child(
                            div()
                                .id(SharedString::from(format!("mute-{id}-{index}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(rgb(if mute { theme::RED } else { 0x1c2432 }))
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    if let Some(stems) = studio
                                        .app
                                        .project_mut()
                                        .track_mut(id)
                                        .and_then(|track| track.stems.as_mut())
                                    {
                                        stems.mute[index] = !stems.mute[index];
                                        studio.app.dirty = true;
                                    }
                                    cx.notify();
                                }))
                                .child("M"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("solo-{id}-{index}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .bg(rgb(if solo { theme::AMBER } else { 0x1c2432 }))
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    if let Some(stems) = studio
                                        .app
                                        .project_mut()
                                        .track_mut(id)
                                        .and_then(|track| track.stems.as_mut())
                                    {
                                        stems.solo[index] = !stems.solo[index];
                                        studio.app.dirty = true;
                                    }
                                    cx.notify();
                                }))
                                .child("S"),
                        )
                        .child(div().w(px(112.0)).child(paint::slider(
                            gain,
                            0.0,
                            1.5,
                            accent,
                            super::bind(cx, move |studio, value| {
                                if let Some(stems) = studio
                                    .app
                                    .project_mut()
                                    .track_mut(id)
                                    .and_then(|track| track.stems.as_mut())
                                {
                                    stems.gain[index] = value;
                                    studio.app.dirty = true;
                                }
                            }),
                        )))
                })
                .collect::<Vec<_>>()
        }).unwrap_or_default())
        .when(track.stems.is_none(), |el| {
            el.child(format!("Separate {} into vocals, bass, guitar, and drums.", track.name))
        })
        .into_any_element()
}

fn edit(studio: &mut Studio, id: u64, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let Some((peaks, duration, start, end)) = studio.app.edit_span(id) else {
        return div()
            .child("This track has no recording to edit.")
            .into_any_element();
    };
    let (view_start, view_span) = edit_window(studio.app.edit_view, duration);
    let playhead = studio.app.edit_playhead;
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .gap_2()
                .child(button("edit-zoom-out", "−", cx, move |studio, cx| {
                    zoom_edit(studio, duration, 1.45);
                    cx.notify();
                }))
                .child(button("edit-zoom-in", "+", cx, move |studio, cx| {
                    zoom_edit(studio, duration, 0.7);
                    cx.notify();
                }))
                .child(button("edit-track", "Track", cx, move |studio, cx| {
                    let pad = ((end - start) * 0.12).max(0.4);
                    let view_start = (start - pad).max(0.0);
                    let view_end = (end + pad).min(duration);
                    studio.app.edit_view = (view_start, (view_end - view_start).max(0.4));
                    cx.notify();
                }))
                .child(button("edit-all", "All", cx, move |studio, cx| {
                    studio.app.edit_view = (0.0, 0.0);
                    cx.notify();
                }))
                .child(button("edit-gaps", "Split at gaps", cx, move |studio, cx| {
                    studio.app.split_track_on_gaps(id);
                    cx.notify();
                }))
                .child(button("edit-here", "Split here", cx, move |studio, cx| {
                    studio.app.split_track_at(id, studio.app.edit_playhead);
                    cx.notify();
                }))
                .child(button("edit-done", "Done", cx, move |studio, cx| {
                    studio.app.selected = Some(id);
                    studio.app.center = Center::Track(id);
                    studio.app.trim = None;
                    cx.notify();
                })),
        )
        .child(div().flex_1().child(paint::edit_waveform(
            peaks,
            playhead,
            duration,
            start,
            end,
            view_start,
            view_span,
            accent,
            {
                let entity_press = super::bind_edit_press(cx, id);
                entity_press
            },
            super::bind(cx, move |studio, seconds| {
                if let Some((trim_id, edge)) = studio.app.trim {
                    if trim_id == id {
                        studio.app.set_track_edge(id, edge, seconds);
                        return;
                    }
                }
                studio.app.seek_edit(id, seconds);
            }),
            super::bind_unit(cx, move |studio| {
                if studio.app.trim.is_some() {
                    studio.app.trim = None;
                    studio.app.refit_playback(id);
                }
            }),
        )))
        .into_any_element()
}

fn transport(studio: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let recording = matches!(
        studio.app.rec_state,
        RecState::Recording | RecState::Paused
    );
    let playing = studio.app.engine.is_playing();
    let pulse = if matches!(studio.app.rec_state, RecState::Recording) {
        (studio.app.time as f32 * 3.2).sin().abs() * 1.4
    } else {
        0.0
    };
    let listen_on = studio.app.settings.listen_while_recording;
    div()
        .h(px(78.0))
        .flex()
        .items_center()
        .justify_center()
        .gap_4()
        .child(
            div()
                .id("record")
                .w(px(64.0))
                .h(px(64.0))
                .cursor_pointer()
                .on_click(cx.listener(|studio, _, _, cx| {
                    studio.app.toggle_record();
                    cx.notify();
                }))
                .child(paint::transport_record(recording, pulse)),
        )
        .child(
            div()
                .id("play")
                .w(px(54.0))
                .h(px(54.0))
                .cursor_pointer()
                .on_click(cx.listener(|studio, _, _, cx| {
                    studio.app.toggle_playback();
                    cx.notify();
                }))
                .child(paint::transport_play(!playing)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child("Listen while recording"),
                )
                .child(paint::toggle(
                    listen_on,
                    theme::GREEN,
                    super::bind_unit(cx, |studio| {
                        studio.app.settings.listen_while_recording =
                            !studio.app.settings.listen_while_recording;
                        studio.app.dirty = true;
                    }),
                )),
        )
}

fn button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<Studio>,
    on_click: impl Fn(&mut Studio, &mut Context<Studio>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme::STROKE))
        .cursor_pointer()
        .on_click(cx.listener(move |studio, _, _, cx| on_click(studio, cx)))
        .child(label)
}

fn edit_window(view: (f32, f32), duration: f32) -> (f32, f32) {
    if view.1 <= 0.05 {
        (0.0, duration.max(0.1))
    } else {
        (view.0.clamp(0.0, duration), view.1.clamp(0.4, duration.max(0.4)))
    }
}

fn zoom_edit(studio: &mut Studio, duration: f32, factor: f32) {
    let (start, span) = edit_window(studio.app.edit_view, duration);
    let anchor = studio.app.edit_playhead.clamp(start, start + span);
    let next = (span * factor).clamp(0.4, duration.max(0.4));
    let next_start = (anchor - (anchor - start) * (next / span.max(0.001))).clamp(0.0, (duration - next).max(0.0));
    studio.app.edit_view = if (next - duration).abs() < 0.05 {
        (0.0, 0.0)
    } else {
        (next_start, next)
    };
}
