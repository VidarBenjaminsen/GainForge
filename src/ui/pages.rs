//! Recordings, sessions, effects, hotkeys, settings, and overlays.

use gpui::{
    anchored, deferred, div, point, prelude::*, px, rgb, Anchor, Context, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::icons::{self, icon};
use super::paint;
use super::Studio;
use crate::app::{Audition, Confirm, Popup, SettingsTab};
use crate::model::{fmt_mmss, ExportFormat, HotkeyAction, Nav};
use crate::theme;

pub fn page(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    match studio.app.nav {
        Nav::Recordings => recordings(studio, accent, cx).into_any_element(),
        Nav::Sessions => sessions(studio, accent, cx).into_any_element(),
        Nav::Effects => effects(studio, accent, cx).into_any_element(),
        Nav::Settings => settings(studio, accent, cx).into_any_element(),
        Nav::Tracks => div().into_any_element(),
    }
}

fn card() -> gpui::Div {
    div()
        .flex_1()
        .min_h(px(0.0))
        .m_3()
        .p_4()
        .rounded_xl()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .overflow_hidden()
        .flex()
        .flex_col()
}

fn recordings(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let rows = studio.app.project().recordings.clone();
    card()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .child(div().text_2xl().child("Recordings"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::MUTED))
                                .child("Every take is kept, including the parts between songs. The plus icon makes a track from a take."),
                        ),
                )
                .when(studio.app.tab_open(), |el| {
                    el.child(
                        div()
                            .id("add-recording")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(accent))
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .on_click(cx.listener(|studio, _, window, cx| {
                                studio.prompt_add_recording(window, cx);
                                cx.notify();
                            }))
                            .child(icon(icons::PLUS, 14.0, theme::TEXT))
                            .child(if studio.app.adding_recording.is_some() {
                                "Adding…"
                            } else {
                                "Add recording"
                            }),
                    )
                }),
        )
        .child(if !studio.app.tab_open() {
            div()
                .mt_3()
                .text_color(rgb(theme::MUTED))
                .child("Open a session to see its recordings.")
                .into_any_element()
        } else if rows.is_empty() && !studio.app.adding_here() {
            div()
                .mt_3()
                .text_color(rgb(theme::MUTED))
                .child("No recordings in this project yet.")
                .into_any_element()
        } else {
            div()
                .id("recording-scroll")
                .mt_3()
                .flex_1()
                .overflow_y_scroll()
                .when(studio.app.adding_here(), |el| {
                    el.child(skeleton_recording(studio.app.time))
                })
                .children(rows.into_iter().map(|rec| {
                    let seconds = rec.frames as f32 / rec.sample_rate.max(1) as f32;
                    let playing = studio.app.engine.is_playing()
                        && studio.app.audition == Audition::Recording(rec.id);
                    let path = rec.path.clone();
                    div()
                        .mb_2()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(theme::ROW))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .id(SharedString::from(format!("rec-badge-{}", rec.id)))
                                .w(px(36.0))
                                .h(px(36.0))
                                .flex_shrink_0()
                                .cursor_pointer()
                                .on_click(cx.listener({
                                    let id = rec.id;
                                    move |studio, _, _, cx| {
                                        studio.app.toggle_recording_playback(id);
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
                                .w(px(180.0))
                                .flex_shrink_0()
                                .child(div().child(rec.name.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(theme::MUTED))
                                        .child(format!(
                                            "{}   ·   {} kept   ·   {} skipped",
                                            fmt_mmss(seconds),
                                            rec.kept,
                                            rec.skipped
                                        )),
                                ),
                        )
                        .child(div().flex_1().min_w(px(0.0)).h(px(48.0)).child(paint::waveform(
                            rec.peaks.clone(),
                            rec.playhead,
                            seconds.max(0.1),
                            accent,
                            super::bind(cx, {
                                let id = rec.id;
                                move |studio, seconds| studio.app.seek_recording(id, seconds)
                            }),
                            super::bind(cx, {
                                let id = rec.id;
                                move |studio, seconds| studio.app.seek_recording(id, seconds)
                            }),
                        )))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_shrink_0()
                                .child(icon_button(
                                    SharedString::from(format!("rec-play-{}", rec.id)),
                                    if playing { icons::PAUSE } else { icons::PLAY },
                                    theme::TEXT,
                                    cx,
                                    {
                                        let id = rec.id;
                                        move |studio, cx| {
                                            studio.app.toggle_recording_playback(id);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .child(icon_button(
                                    SharedString::from(format!("rec-track-{}", rec.id)),
                                    icons::PLUS,
                                    theme::TEXT,
                                    cx,
                                    {
                                        let id = rec.id;
                                        move |studio, cx| {
                                            studio.app.create_track_from_recording(id);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .child(icon_button(
                                    SharedString::from(format!("rec-open-{}", rec.id)),
                                    icons::FOLDER,
                                    theme::TEXT,
                                    cx,
                                    move |studio, cx| {
                                        studio.app.reveal(&path);
                                        cx.notify();
                                    },
                                ))
                                .child(icon_button(
                                    SharedString::from(format!("rec-del-{}", rec.id)),
                                    icons::TRASH,
                                    theme::MUTED,
                                    cx,
                                    {
                                        let id = rec.id;
                                        move |studio, cx| {
                                            studio.app.confirm = Some(Confirm::DeleteRecording(id));
                                            cx.notify();
                                        }
                                    },
                                )),
                        )
                }))
                .into_any_element()
        })
}

fn skeleton_recording(time: f64) -> impl IntoElement {
    let fill = theme::skeleton(time);
    div()
        .mb_2()
        .p_3()
        .rounded_lg()
        .bg(rgb(theme::ROW))
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(px(36.0))
                .h(px(36.0))
                .rounded_full()
                .bg(rgb(fill)),
        )
        .child(
            div()
                .w(px(180.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().h(px(12.0)).w(px(120.0)).rounded_md().bg(rgb(fill)))
                .child(div().h(px(8.0)).w(px(88.0)).rounded_md().bg(rgb(fill))),
        )
        .child(
            div()
                .flex_1()
                .h(px(48.0))
                .rounded_md()
                .bg(rgb(fill)),
        )
}

fn sessions(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let cards: Vec<_> = studio
        .app
        .projects
        .iter()
        .enumerate()
        .map(|(i, project)| (i, project.name.clone(), project.tracks.len(), project.total_seconds()))
        .collect();
    card()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .child(div().text_2xl().child("Sessions"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme::MUTED))
                                .child("Close a tab to hide a session. Delete removes the session and its files."),
                        ),
                )
                .child(
                    div()
                        .id("new-session")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(accent))
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .on_click(cx.listener(|studio, _, _, cx| {
                            studio.app.add_project();
                            cx.notify();
                        }))
                        .child(icon(icons::PLUS, 14.0, theme::TEXT))
                        .child("New session"),
                ),
        )
        .children(cards.into_iter().map(|(index, name, count, seconds)| {
            div()
                .id(SharedString::from(format!("session-{index}")))
                .mt_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(if studio.app.tab_open() && studio.app.active == index {
                    theme::SELECTED
                } else {
                    theme::ROW
                }))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_click(cx.listener(move |studio, _, _, cx| {
                    studio.app.open_session(index);
                    studio.app.nav = Nav::Tracks;
                    cx.notify();
                }))
                .child(
                    div()
                        .child(div().child(name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::MUTED))
                                .child(format!("{count} tracks · {}", fmt_mmss(seconds))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id(SharedString::from(format!("sess-export-{index}")))
                                .w(px(36.0))
                                .h(px(36.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    cx.stop_propagation();
                                    studio.app.export_project_tracks(index);
                                    cx.notify();
                                }))
                                .child(icon(icons::EXPORT, 16.0, theme::MUTED)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("sess-rename-{index}")))
                                .w(px(36.0))
                                .h(px(36.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    cx.stop_propagation();
                                    studio.app.begin_rename_project(index);
                                    cx.notify();
                                }))
                                .child(icon(icons::PENCIL, 16.0, theme::MUTED)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("sess-del-{index}")))
                                .w(px(36.0))
                                .h(px(36.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    cx.stop_propagation();
                                    studio.app.delete_project(index);
                                    cx.notify();
                                }))
                                .child(icon(icons::TRASH, 16.0, theme::MUTED)),
                        ),
                )
        }))
}

fn effects(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    card()
        .child(div().text_2xl().child("Effects"))
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child("Monitor and playback levels. Playback ducks while a take is recording."),
        )
        .child(slider_row(
            "Monitor",
            "How loud you hear the input while recording.",
            studio.app.settings.monitor_gain,
            0.0,
            1.5,
            format!("{:.0}%", studio.app.settings.monitor_gain * 100.0),
            accent,
            cx,
            |studio, value| studio.app.settings.monitor_gain = value,
        ))
        .child(slider_row(
            "Playback",
            "Level of tracks and the session.",
            studio.app.settings.playback_gain,
            0.0,
            1.5,
            format!("{:.0}%", studio.app.settings.playback_gain * 100.0),
            accent,
            cx,
            |studio, value| studio.app.settings.playback_gain = value,
        ))
        .child(slider_row(
            "High-pass",
            "Cuts rumble on the way to the speakers.",
            studio.app.settings.highpass_hz,
            20.0,
            200.0,
            format!("{:.0} Hz", studio.app.settings.highpass_hz),
            accent,
            cx,
            |studio, value| studio.app.settings.highpass_hz = value,
        ))
        .child(slider_row(
            "Compressor",
            "Tames peaks on the monitor and playback.",
            studio.app.settings.compressor,
            0.0,
            1.0,
            format!("{:.0}%", studio.app.settings.compressor * 100.0),
            accent,
            cx,
            |studio, value| studio.app.settings.compressor = value,
        ))
}

fn settings(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    card()
        .child(div().text_2xl().child("Settings"))
        .child(
            div()
                .mt_3()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .gap_4()
                .child(
                    div()
                        .w(px(180.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(settings_nav("General", SettingsTab::General, studio, accent, cx))
                        .child(settings_nav("Hotkeys", SettingsTab::Hotkeys, studio, accent, cx)),
                )
                .child(
                    div()
                        .id("settings-body")
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_y_scroll()
                        .child(if studio.app.settings_tab == SettingsTab::Hotkeys {
                            hotkeys(studio, accent, cx).into_any_element()
                        } else {
                            general_settings(studio, accent, cx).into_any_element()
                        }),
                ),
        )
}

fn settings_nav(
    label: &'static str,
    tab: SettingsTab,
    studio: &Studio,
    accent: u32,
    cx: &mut Context<Studio>,
) -> impl IntoElement {
    let active = studio.app.settings_tab == tab;
    div()
        .id(label)
        .h(px(40.0))
        .px_3()
        .rounded_lg()
        .cursor_pointer()
        .flex()
        .items_center()
        .when(active, |el| {
            el.bg(rgb(theme::SELECTED))
                .font_weight(FontWeight::BOLD)
                .border_l_2()
                .border_color(rgb(accent))
        })
        .when(!active, |el| el.hover(|style| style.bg(rgb(theme::HOVER))))
        .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
        .on_click(cx.listener(move |studio, _, _, cx| {
            studio.app.settings_tab = tab;
            if tab != SettingsTab::Hotkeys {
                studio.app.capturing_hotkey = None;
            }
            cx.notify();
        }))
        .child(label)
}

fn general_settings(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let hue = theme::rgb_hue(studio.app.settings.accent);
    let default_dir = crate::persist::install_data_dir();
    let using_default = studio
        .app
        .data_dir
        .to_string_lossy()
        .eq_ignore_ascii_case(&default_dir.to_string_lossy());
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            settings_section()
                .child(section_title("Accent"))
                .child(div().flex().gap_2().mt_2().children(theme::PRESETS.iter().map(|(name, rgb_accent)| {
                    let value = *rgb_accent;
                    div()
                        .id(*name)
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .bg(rgb(theme::accent_u32(value)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |studio, _, _, cx| {
                            studio.app.set_accent(value);
                            cx.notify();
                        }))
                        .when(studio.app.settings.accent == value, |el| {
                            el.border_2().border_color(rgb(0xffffff))
                        })
                })))
                .child(div().mt_3().w(px(420.0)).child(paint::slider(
                    hue,
                    0.0,
                    1.0,
                    accent,
                    super::bind(cx, |studio, value| {
                        studio.app.set_accent(theme::hsv_to_rgb(value, 0.55, 0.72));
                    }),
                ))),
        )
        .child(settings_section().child(slider_row(
            "Minimum song",
            "Shorter jams, talk, and quiet bursts are dropped unless they are the only thing in the take.",
            studio.app.settings.min_song_secs,
            8.0,
            120.0,
            format!("{:.0} s", studio.app.settings.min_song_secs),
            accent,
            cx,
            |studio, value| studio.app.settings.min_song_secs = value,
        )))
        .child(settings_section().child(slider_row(
            "Gap between songs",
            "A stop shorter than this stays in the song.",
            studio.app.settings.gap_secs.max(5.0),
            5.0,
            12.0,
            format!("{:.1} s", studio.app.settings.gap_secs.max(5.0)),
            accent,
            cx,
            |studio, value| studio.app.settings.gap_secs = value,
        )))
        .child(
            settings_section()
                .child(section_title("Export format"))
                .child(
                    div()
                        .mt_1()
                        .text_xs()
                        .text_color(rgb(theme::DIM))
                        .child("Tracks, sessions, and stems are written in this format."),
                )
                .child(
                    div()
                        .mt_2()
                        .flex()
                        .gap_2()
                        .child(export_format_choice(
                            ExportFormat::Mp3,
                            studio.app.settings.export_format,
                            accent,
                            cx,
                        ))
                        .child(export_format_choice(
                            ExportFormat::Wav,
                            studio.app.settings.export_format,
                            accent,
                            cx,
                        )),
                ),
        )
        .child(
            settings_section()
                .child(section_title("Where do you want to save data"))
                .child(
                    div()
                        .mt_1()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(studio.app.data_dir.display().to_string()),
                )
                .child(
                    div()
                        .mt_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("change-data")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(accent))
                                .cursor_pointer()
                                .on_click(cx.listener(|studio, _, window, cx| {
                                    studio.prompt_data_folder(window, cx);
                                    cx.notify();
                                }))
                                .child("Change folder"),
                        )
                        .child(
                            div()
                                .id("open-data")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(theme::ROW))
                                .border_1()
                                .border_color(rgb(theme::STROKE))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .on_click(cx.listener(|studio, _, _, cx| {
                                    studio.app.reveal(&studio.app.data_dir);
                                    cx.notify();
                                }))
                                .child(icon(icons::FOLDER_OPEN, 16.0, theme::TEXT))
                                .child("Open folder"),
                        )
                        .when(!using_default, |el| {
                            el.child(
                                div()
                                    .id("default-data")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(theme::ROW))
                                    .border_1()
                                    .border_color(rgb(theme::STROKE))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|studio, _, _, cx| {
                                        studio.app.change_data_dir(crate::persist::install_data_dir());
                                        cx.notify();
                                    }))
                                    .child("Use install folder"),
                            )
                        }),
                ),
        )
        .child(settings_section().child(update_settings(studio, accent, cx)))
}

fn settings_section() -> gpui::Div {
    div()
        .w_full()
        .max_w(px(560.0))
        .p_3()
        .rounded_lg()
        .bg(rgb(theme::PANEL_HI))
        .border_1()
        .border_color(rgb(theme::STROKE))
}

fn section_title(title: &'static str) -> gpui::Div {
    div().font_weight(FontWeight::BOLD).child(title)
}

fn update_settings(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    let status = match &studio.app.update {
        crate::app::UpdateStatus::Idle => "GainForge checks GitHub for a newer release.".to_string(),
        crate::app::UpdateStatus::Checking => "Checking GitHub for updates…".to_string(),
        crate::app::UpdateStatus::Current => {
            format!("GainForge {} is up to date.", crate::update::current_version())
        }
        crate::app::UpdateStatus::Available { version, .. } => {
            format!("GainForge {version} is available.")
        }
        crate::app::UpdateStatus::Downloading { version } => {
            format!("Downloading GainForge {version}…")
        }
        crate::app::UpdateStatus::Failed(err) => err.clone(),
    };
    let busy = matches!(
        studio.app.update,
        crate::app::UpdateStatus::Checking | crate::app::UpdateStatus::Downloading { .. }
    );
    let available = matches!(studio.app.update, crate::app::UpdateStatus::Available { .. });
    div()
        .child(section_title("Updates"))
        .child(
            div()
                .mt_1()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(format!(
                    "Current version {}",
                    crate::update::current_version()
                )),
        )
        .child(
            div()
                .mt_1()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(status),
        )
        .child(
            div()
                .mt_2()
                .flex()
                .gap_2()
                .child(
                    div()
                        .id("check-updates")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(if busy { theme::ROW } else { accent }))
                        .cursor_pointer()
                        .on_click(cx.listener(|studio, _, _, cx| {
                            studio.app.check_for_updates(true);
                            cx.notify();
                        }))
                        .child(if busy { "Working…" } else { "Check for updates" }),
                )
                .when(available, |el| {
                    el.child(
                        div()
                            .id("install-update")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(accent))
                            .cursor_pointer()
                            .on_click(cx.listener(|studio, _, _, cx| {
                                studio.app.request_update_install();
                                cx.notify();
                            }))
                            .child("Install update"),
                    )
                }),
        )
}

fn hotkeys(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    div()
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::MUTED))
                .child(if studio.app.capturing_hotkey.is_some() {
                    "Press the new key. Esc cancels."
                } else {
                    "Click a shortcut, then press the new key."
                }),
        )
        .children({
            let mut actions = HotkeyAction::ALL;
            actions.sort_by_key(|action| action.label());
            actions.into_iter().map(|action| {
                let listening = studio.app.capturing_hotkey == Some(action);
                let label = if listening {
                    "Press a key".to_string()
                } else {
                    studio.app.settings.hotkeys.get(action).label()
                };
                div()
                    .id(action.label())
                    .mt_2()
                    .p_2()
                    .rounded_lg()
                    .bg(rgb(theme::ROW))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(action.label())
                    .child(
                        div()
                            .id(SharedString::from(format!("hotkey-{}", action.label())))
                            .px_2()
                            .rounded_md()
                            .bg(rgb(if listening { accent } else { 0x1c2432 }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |studio, _, _, cx| {
                                studio.app.capturing_hotkey =
                                    if listening { None } else { Some(action) };
                                cx.notify();
                            }))
                            .child(label),
                    )
            })
        })
        .child(
            div()
                .id("reset-hotkeys")
                .mt_3()
                .cursor_pointer()
                .on_click(cx.listener(|studio, _, _, cx| {
                    studio.app.reset_hotkeys();
                    cx.notify();
                }))
                .child("Reset hotkeys"),
        )
}

fn export_format_choice(
    format: ExportFormat,
    current: ExportFormat,
    accent: u32,
    cx: &mut Context<Studio>,
) -> impl IntoElement {
    let active = format == current;
    div()
        .id(format.label())
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .when(active, |el| el.bg(rgb(accent)).text_color(rgb(theme::TEXT)))
        .when(!active, |el| {
            el.bg(rgb(theme::ROW))
                .text_color(rgb(theme::MUTED))
                .hover(|style| style.bg(rgb(theme::HOVER)))
        })
        .on_click(cx.listener(move |studio, _, _, cx| {
            studio.app.settings.export_format = format;
            studio.app.dirty = true;
            cx.notify();
        }))
        .child(format.label())
}

fn slider_row(
    title: &'static str,
    hint: &'static str,
    value: f32,
    min: f32,
    max: f32,
    readout: String,
    accent: u32,
    cx: &mut Context<Studio>,
    set: fn(&mut Studio, f32),
) -> impl IntoElement {
    div()
        .mt_3()
        .w_full()
        .max_w(px(560.0))
        .child(
            div()
                .flex()
                .justify_between()
                .gap_3()
                .child(div().font_weight(FontWeight::BOLD).child(title))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_sm()
                        .text_color(rgb(theme::MUTED))
                        .child(readout),
                ),
        )
        .child(div().text_xs().text_color(rgb(theme::DIM)).child(hint))
        .child(paint::slider(value, min, max, accent, super::bind(cx, move |studio, value| {
            set(studio, value);
            studio.app.dirty = true;
        })))
}

fn icon_button(
    id: SharedString,
    glyph: &'static str,
    color: u32,
    cx: &mut Context<Studio>,
    on_click: impl Fn(&mut Studio, &mut Context<Studio>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.0))
        .h(px(32.0))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme::HOVER)))
        .on_click(cx.listener(move |studio, _, _, cx| {
            cx.stop_propagation();
            on_click(studio, cx);
        }))
        .child(icon(glyph, 16.0, color))
}

pub fn overlays(
    studio: &Studio,
    accent: u32,
    window: &Window,
    cx: &mut Context<Studio>,
) -> Vec<gpui::AnyElement> {
    let mut layers = Vec::new();
    if let Some(popup) = studio.app.popup {
        layers.push(popup_layer(studio, popup, accent, window, cx).into_any_element());
    }
    if studio.app.rename.is_some() || studio.app.confirm.is_some() {
        layers.push(modal(studio, accent, cx).into_any_element());
    }
    if let Some((message, _)) = &studio.app.toast {
        layers.push(
            div()
                .absolute()
                .bottom(px(150.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(0x1c2432))
                        .child(message.clone()),
                )
                .into_any_element(),
        );
    }
    layers
}

fn popup_layer(
    studio: &Studio,
    popup: Popup,
    accent: u32,
    window: &Window,
    cx: &mut Context<Studio>,
) -> impl IntoElement {
    let labels: Vec<String> = match popup {
        Popup::Input => {
            let mut labels = vec!["System default".into()];
            labels.extend(studio.app.inputs.clone());
            labels
        }
        Popup::Output => {
            let mut labels = vec!["System default".into()];
            labels.extend(studio.app.outputs.clone());
            labels
        }
        Popup::Buffer => vec![
            "64 samples".into(),
            "128 samples".into(),
            "256 samples".into(),
            "512 samples".into(),
            "1024 samples".into(),
            "2048 samples".into(),
        ],
        Popup::Track(_) => vec!["Edit".into(), "Rename".into(), "Export".into(), "Delete".into()],
    };
    let track_icons = [
        (icons::SLIDERS, theme::TEXT),
        (icons::PENCIL, theme::TEXT),
        (icons::WAVEFORM, theme::TEXT),
        (icons::TRASH, theme::RED),
    ];
    let selected = selected_popup_index(studio, popup);
    let track_menu = matches!(popup, Popup::Track(_));
    let above = matches!(popup, Popup::Input | Popup::Output | Popup::Buffer);
    let (x, y) = studio.app.popup_pos.unwrap_or((24.0, 80.0));
    let longest = labels.iter().map(|label| label.chars().count()).max().unwrap_or(16);
    let width = if track_menu {
        200.0
    } else {
        (longest as f32 * 8.2 + 40.0).clamp(240.0, 560.0)
    };
    let row_h = if track_menu { 32.0 } else { 30.0 };
    let height = (labels.len() as f32 * row_h + 12.0).min(280.0);
    let view = window.viewport_size();
    let mut menu = anchored().snap_to_window_with_margin(px(8.0));
    menu = if track_menu {
        menu.position(point(px(x), px(y))).anchor(Anchor::TopLeft)
    } else if above {
        let strip_top = view.height.as_f32() - 128.0 - 8.0;
        menu.position(point(px(x.min(view.width.as_f32() - width - 8.0).max(8.0)), px(strip_top)))
            .anchor(Anchor::BottomLeft)
    } else {
        menu.position(point(px(x), px(y + 10.0))).anchor(Anchor::TopLeft)
    };
    let panel = div()
        .id("popup")
        .w(px(width))
        .max_h(px(height))
        .p_1()
        .rounded_lg()
        .bg(rgb(0x16202c))
        .border_1()
        .border_color(rgb(theme::STROKE))
        .overflow_y_scroll()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
            }),
        )
        .children(labels.into_iter().enumerate().map(|(index, label)| {
            let chosen = selected == Some(index);
            let (glyph, color) = if track_menu {
                track_icons[index.min(3)]
            } else if chosen {
                ("", accent)
            } else {
                ("", theme::TEXT)
            };
            div()
                .id(SharedString::from(format!("popup-{index}")))
                .h(px(row_h))
                .px_2()
                .rounded_md()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|style| style.bg(rgb(0x243046)))
                .text_color(rgb(color))
                .on_click(cx.listener(move |studio, _, window, cx| {
                    apply_popup(studio, popup, index, window, cx);
                    cx.notify();
                }))
                .when(track_menu, |el| el.child(icon(glyph, 16.0, color)))
                .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
        }));
    div()
        .id("popup-layer")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|studio, _, _, cx| {
                studio.app.close_popup();
                cx.notify();
            }),
        )
        .child(deferred(menu.child(panel)).with_priority(1))
}

fn selected_popup_index(studio: &Studio, popup: Popup) -> Option<usize> {
    match popup {
        Popup::Input => Some(device_index(
            &studio.app.inputs,
            &studio.app.settings.input_device,
        )),
        Popup::Output => Some(device_index(
            &studio.app.outputs,
            &studio.app.settings.output_device,
        )),
        Popup::Buffer => Some(match studio.app.settings.buffer_size {
            64 => 0,
            128 => 1,
            256 => 2,
            512 => 3,
            1024 => 4,
            2048 => 5,
            _ => 2,
        }),
        _ => None,
    }
}

fn device_index(devices: &[String], current: &str) -> usize {
    if current.is_empty() {
        0
    } else {
        devices
            .iter()
            .position(|device| device == current)
            .map(|index| index + 1)
            .unwrap_or(0)
    }
}

fn apply_popup(
    studio: &mut Studio,
    popup: Popup,
    index: usize,
    window: &Window,
    cx: &mut Context<Studio>,
) {
    match popup {
        Popup::Input => {
            let name = if index == 0 {
                String::new()
            } else {
                studio.app.inputs.get(index - 1).cloned().unwrap_or_default()
            };
            studio.app.choose_input(name);
        }
        Popup::Output => {
            let name = if index == 0 {
                String::new()
            } else {
                studio.app.outputs.get(index - 1).cloned().unwrap_or_default()
            };
            studio.app.choose_output(name);
        }
        Popup::Buffer => {
            let size = [64, 128, 256, 512, 1024, 2048][index.min(5)];
            studio.app.set_buffer(size);
        }
        Popup::Track(id) => match index {
            0 => studio.app.show_edit(id),
            1 => studio.app.begin_rename_track(id),
            2 => studio.prompt_export_track(window, id, cx),
            _ => studio.app.confirm = Some(Confirm::DeleteTrack(id)),
        },
    }
    studio.app.close_popup();
}

fn modal(studio: &Studio, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    if let Some(rename) = &studio.app.rename {
        let track = matches!(rename.target, crate::app::RenameTarget::Track(_));
        let name = rename.name.clone();
        let subtitle = rename.subtitle.clone();
        let edit_subtitle = rename.edit_subtitle;
        return div()
            .id("rename-modal")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000096))
            .child(
                div()
                    .w(px(420.0))
                    .p_4()
                    .rounded_xl()
                    .bg(rgb(theme::PANEL_HI))
                    .border_1()
                    .border_color(rgb(theme::STROKE))
                    .child(
                        div()
                            .text_lg()
                            .child(if track { "Rename track" } else { "Rename project" }),
                    )
                    .child(rename_field("rename-name", &name, !edit_subtitle, accent, cx, false))
                    .when(track, |el| {
                        el.child(rename_field(
                            "rename-subtitle",
                            &subtitle,
                            edit_subtitle,
                            accent,
                            cx,
                            true,
                        ))
                    })
                    .child(modal_actions(true, false, accent, cx)),
            )
            .into_any_element();
    }
    let installing = matches!(studio.app.confirm, Some(Confirm::InstallUpdate));
    let message = match &studio.app.confirm {
        Some(Confirm::DeleteProject(_)) => "Delete this project and its files?".to_string(),
        Some(Confirm::DeleteTrack(_)) => "Remove this track from the project?".to_string(),
        Some(Confirm::DeleteRecording(_)) => {
            "Delete this recording and the tracks cut from it?".to_string()
        }
        Some(Confirm::InstallUpdate) => match &studio.app.update {
            crate::app::UpdateStatus::Available { version, .. } => {
                format!("Install GainForge {version}? The app will close and the installer will start.")
            }
            _ => "Install the available update?".to_string(),
        },
        None => String::new(),
    };
    div()
        .id("confirm-modal")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000096))
        .child(
            div()
                .w(px(380.0))
                .p_4()
                .rounded_xl()
                .bg(rgb(theme::PANEL_HI))
                .border_1()
                .border_color(rgb(theme::STROKE))
                .child(div().w_full().text_center().child(message))
                .child(modal_actions(false, installing, accent, cx)),
        )
        .into_any_element()
}

fn rename_field(
    id: &'static str,
    value: &str,
    focused: bool,
    accent: u32,
    cx: &mut Context<Studio>,
    subtitle: bool,
) -> impl IntoElement {
    let hint = subtitle && value.is_empty();
    let shown = if hint && !focused {
        "Instrument - player".to_string()
    } else if focused {
        format!("{value}|")
    } else {
        value.to_string()
    };
    div()
        .id(id)
        .mt_3()
        .h(px(34.0))
        .px_2()
        .rounded_md()
        .bg(rgb(theme::ROW))
        .border_1()
        .border_color(rgb(if focused { accent } else { theme::STROKE }))
        .flex()
        .items_center()
        .cursor_pointer()
        .text_color(rgb(if hint && !focused {
            theme::MUTED
        } else {
            theme::TEXT
        }))
        .on_click(cx.listener(move |studio, _, _, cx| {
            if let Some(rename) = studio.app.rename.as_mut() {
                rename.edit_subtitle = subtitle;
            }
            cx.notify();
        }))
        .child(shown)
}

fn modal_actions(renaming: bool, installing: bool, accent: u32, cx: &mut Context<Studio>) -> impl IntoElement {
    div()
        .mt_4()
        .flex()
        .justify_end()
        .gap_2()
        .child(
            div()
                .id("modal-cancel")
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme::HOVER)))
                .on_click(cx.listener(|studio, _, _, cx| {
                    studio.app.confirm = None;
                    studio.app.rename = None;
                    cx.notify();
                }))
                .child("Cancel"),
        )
        .child(
            div()
                .id("modal-ok")
                .px_3()
                .py_1()
                .rounded_md()
                .bg(rgb(if renaming || installing { accent } else { theme::RED }))
                .cursor_pointer()
                .on_click(cx.listener(move |studio, _, _, cx| {
                    if studio.app.rename.is_some() {
                        studio.app.commit_rename();
                    } else {
                        studio.app.confirm_pending();
                    }
                    cx.notify();
                }))
                .child(if renaming {
                    "Save"
                } else if installing {
                    "Install"
                } else {
                    "Delete"
                }),
        )
}
