//! Track list, session waveform, transport, stems, and the edit view.

use gpui::{
    div, prelude::*, px, rgb, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};

use super::icons::{self, icon};
use super::paint;
use super::Studio;
use crate::app::{Audition, Center, Confirm, RecState};
use crate::model::{fmt_clock_precise, fmt_mmss};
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
                                            "Suggestions appear while recording"
                                        } else {
                                            "Record a take to capture songs"
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .id("export-tracks")
                                .w(px(28.0))
                                .h(px(28.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|studio, _, _, cx| {
                                    studio.app.export_all_tracks();
                                    cx.notify();
                                }))
                                .child(icon(icons::EXPORT, 16.0, theme::TEXT)),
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
                    let subtitle = track.subtitle.clone();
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
                .child(div().flex_1())
                .when(
                    matches!(
                        studio.app.center,
                        Center::Track(_) | Center::Stems(_) | Center::Edit(_)
                    ),
                    |el| {
                        let id = match studio.app.center {
                            Center::Track(id) | Center::Stems(id) | Center::Edit(id) => id,
                            Center::Session => 0,
                        };
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(header_icon(
                                    "track-edit",
                                    icons::SLIDERS,
                                    theme::TEXT,
                                    cx,
                                    move |studio, _, cx| {
                                        studio.app.show_edit(id);
                                        cx.notify();
                                    },
                                ))
                                .child(header_icon(
                                    "track-rename",
                                    icons::PENCIL,
                                    theme::TEXT,
                                    cx,
                                    move |studio, _, cx| {
                                        studio.app.begin_rename_track(id);
                                        cx.notify();
                                    },
                                ))
                                .child(header_icon(
                                    "track-export",
                                    icons::EXPORT,
                                    theme::TEXT,
                                    cx,
                                    move |studio, window, cx| {
                                        studio.prompt_export_track(window, id, cx);
                                        cx.notify();
                                    },
                                ))
                                .child(header_icon(
                                    "track-delete",
                                    icons::TRASH,
                                    theme::RED,
                                    cx,
                                    move |studio, _, cx| {
                                        studio.app.confirm = Some(Confirm::DeleteTrack(id));
                                        cx.notify();
                                    },
                                )),
                        )
                    },
                ),
        )
        .when(!matches!(studio.app.center, Center::Edit(_)), |el| {
            el.child(
                div()
                    .text_sm()
                    .text_color(rgb(theme::MUTED))
                    .child(super::status_line(&studio.app)),
            )
        })
        .child(div().flex_1().min_h(px(0.0)).child(center_body(studio, accent, cx)))
        .child(transport(studio, cx))
}

fn center_body(studio: &mut Studio, accent: u32, cx: &mut Context<Studio>) -> gpui::AnyElement {
    match studio.app.center {
        Center::Stems(id) => stems(studio, id, accent, cx).into_any_element(),
        Center::Edit(id) => edit(studio, id, accent, cx).into_any_element(),
        Center::Track(_) => wave(studio, accent, cx).into_any_element(),
        Center::Session
            if matches!(
                studio.app.rec_state,
                RecState::Recording | RecState::Paused | RecState::Saving
            ) || !studio.app.project().session_peaks.is_empty() =>
        {
            wave(studio, accent, cx).into_any_element()
        }
        Center::Session => empty_tracks(studio).into_any_element(),
    }
}

fn empty_tracks(studio: &Studio) -> impl IntoElement {
    let recording = matches!(studio.app.rec_state, RecState::Recording | RecState::Paused);
    let message = if studio.app.adding_here() {
        "Adding recording…"
    } else if recording {
        "Recording… songs appear in the track list as they are found."
    } else {
        "No songs yet. Record a take, or open Recordings to hear a full session."
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(div().text_color(rgb(theme::MUTED)).child(message))
}

fn wave(studio: &mut Studio, accent: u32, cx: &mut Context<Studio>) -> gpui::AnyElement {
    let (peaks, duration, playhead) = match studio.app.center {
        Center::Track(id) | Center::Stems(id) => studio
            .app
            .project()
            .track(id)
            .map(|track| (track.peaks.clone(), track.duration.max(0.1), track.playhead))
            .unwrap_or_else(|| (Vec::new(), 1.0, 0.0)),
        Center::Session => (
            studio.app.project().session_peaks.clone(),
            studio.app.project().session_seconds.max(0.1),
            studio.app.project().session_playhead,
        ),
        _ => (Vec::new(), 1.0, 0.0),
    };
    let (view_start, view_span) = studio.app.wave_window(duration);
    let detail = studio
        .app
        .zoom_wave_peaks(view_start, view_span, duration, peaks.len());
    let view_peaks = detail.is_some();
    let peaks = detail.unwrap_or(peaks);
    let entity = cx.entity();
    div()
        .size_full()
        .child(paint::session_wave(
            peaks,
            playhead,
            duration,
            view_start,
            view_span,
            view_peaks,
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
    let detail = studio
        .app
        .zoom_wave_peaks(view_start, view_span, duration, peaks.len());
    let view_peaks = detail.is_some();
    let peaks = detail.unwrap_or(peaks);
    let entity = cx.entity();
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(time_chip("Playhead", playhead, accent))
                .child(time_chip("Start", start, accent))
                .child(time_chip("End", end, accent))
                .child(time_chip("Kept", (end - start).max(0.0), theme::MUTED))
                .child(div().flex_1())
                .child(edit_action(
                    "edit-split",
                    "Split",
                    accent,
                    true,
                    cx,
                    move |studio, cx| {
                        studio.app.split_track_at(id, studio.app.edit_playhead);
                        cx.notify();
                    },
                ))
                .child(edit_action(
                    "edit-split-gaps",
                    "Split gaps",
                    accent,
                    false,
                    cx,
                    move |studio, cx| {
                        studio.app.split_track_on_gaps(id);
                        cx.notify();
                    },
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::MUTED))
                .child("Park the playhead on the break, then Split. Split gaps cuts every quiet break in this track."),
        )
        .child(div().flex_1().min_h(px(0.0)).child(paint::edit_waveform(
            peaks,
            playhead,
            duration,
            start,
            end,
            view_start,
            view_span,
            view_peaks,
            accent,
            super::bind_edit_press(cx, id),
            super::bind(cx, move |studio, seconds| {
                studio.app.drag_edit_gesture(id, seconds);
            }),
            super::bind_unit(cx, move |studio| {
                studio.app.end_edit_gesture(id);
            }),
            move |anchor, zoom, pan, _, cx| {
                entity.update(cx, |studio, cx| {
                    if pan.abs() > 0.001 {
                        let span = edit_window(studio.app.edit_view, duration).1;
                        pan_edit(studio, duration, pan * span * 0.12);
                    } else if zoom.abs() > 0.001 {
                        let factor = if zoom > 0.0 {
                            0.82f32.powf(zoom)
                        } else {
                            1.22f32.powf(-zoom)
                        };
                        zoom_edit_at(studio, duration, factor, anchor);
                    }
                    cx.notify();
                });
            },
            super::bind(cx, |studio, x| studio.app.begin_edit_pan(x)),
            {
                let entity = cx.entity();
                move |x, width, _, cx| {
                    entity.update(cx, |studio, cx| {
                        studio.app.drag_edit_pan(x, width, duration);
                        cx.notify();
                    });
                }
            },
            super::bind_unit(cx, |studio| studio.app.end_edit_pan()),
        )))
        .into_any_element()
}

fn edit_action(
    id: &'static str,
    label: &'static str,
    accent: u32,
    primary: bool,
    cx: &mut Context<Studio>,
    on_click: impl Fn(&mut Studio, &mut Context<Studio>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .when(primary, |el| el.bg(rgb(accent)))
        .when(!primary, |el| {
            el.border_1().border_color(rgb(theme::STROKE))
        })
        .on_click(cx.listener(move |studio, _, _, cx| {
            on_click(studio, cx);
        }))
        .child(label)
}

fn time_chip(label: &'static str, seconds: f32, color: u32) -> impl IntoElement {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(theme::PANEL_HI))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .flex()
        .items_center()
        .gap_2()
        .child(div().text_xs().text_color(rgb(theme::MUTED)).child(label))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(fmt_clock_precise(seconds)),
        )
}

fn transport(studio: &Studio, cx: &mut Context<Studio>) -> impl IntoElement {
    let editing = matches!(studio.app.center, Center::Edit(_));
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
    let accent = crate::theme::accent_u32(studio.app.settings.accent);
    div()
        .h(px(78.0))
        .flex()
        .items_center()
        .justify_center()
        .gap_4()
        .when(!editing, |el| {
            el.child(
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
        })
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
        .when(editing, |el| {
            el.child(
                div()
                    .id("edit-save")
                    .w(px(54.0))
                    .h(px(54.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(theme::STROKE))
                    .bg(rgb(theme::PANEL_HI))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(|studio, _, _, cx| {
                        if let Center::Edit(id) = studio.app.center {
                            studio.app.finish_edit(id);
                        }
                        cx.notify();
                    }))
                    .child(icon(icons::FLOPPY_DISK, 26.0, accent)),
            )
        })
        .when(!editing, |el| {
            el.child(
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
        })
}

fn header_icon(
    id: &'static str,
    glyph: &'static str,
    color: u32,
    cx: &mut Context<Studio>,
    on_click: impl Fn(&mut Studio, &mut gpui::Window, &mut Context<Studio>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(36.0))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme::HOVER)))
        .on_click(cx.listener(move |studio, _, window, cx| on_click(studio, window, cx)))
        .child(icon(glyph, 18.0, color))
}

fn edit_window(view: (f32, f32), duration: f32) -> (f32, f32) {
    if view.1 <= 0.05 {
        (0.0, duration.max(0.1))
    } else {
        (view.0.clamp(0.0, duration), view.1.clamp(0.4, duration.max(0.4)))
    }
}

fn zoom_edit_at(studio: &mut Studio, duration: f32, factor: f32, anchor: f32) {
    let (start, span) = edit_window(studio.app.edit_view, duration);
    let anchor = anchor.clamp(start, start + span);
    let next = (span * factor).clamp(0.4, duration.max(0.4));
    let next_start = (anchor - (anchor - start) * (next / span.max(0.001))).clamp(0.0, (duration - next).max(0.0));
    studio.app.edit_view = if (next - duration).abs() < 0.05 {
        (0.0, 0.0)
    } else {
        (next_start, next)
    };
}

fn pan_edit(studio: &mut Studio, duration: f32, delta: f32) {
    let (start, span) = edit_window(studio.app.edit_view, duration);
    if span >= duration - 0.05 {
        return;
    }
    let next = (start + delta).clamp(0.0, (duration - span).max(0.0));
    studio.app.edit_view = (next, span);
}
