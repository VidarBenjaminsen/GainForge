//! Custom drawing for waveforms, meters, sliders, and transport marks.

use gpui::{
    canvas, fill, font, point, px, quad, rgb, size, App, BorderStyle, Bounds, DispatchPhase, Hitbox,
    HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, Pixels, ScrollEvent, SharedString, Styled, TextAlign,
    TextRun, Window,
};

use crate::app::TrimEdge;
use crate::model::{fmt_clock, fmt_clock_precise};
use crate::theme;

pub fn waveform(
    peaks: Vec<f32>,
    playhead: f32,
    duration: f32,
    accent: u32,
    on_press: impl Fn(f32, &mut Window, &mut App) + 'static,
    on_drag: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            paint_grid(bounds, 0.0, duration, window);
            paint_columns(
                bounds, &peaks, playhead, duration, 0.0, duration, false, accent, None, window,
            );
            paint_playhead(bounds, playhead, 0.0, duration, accent, window);
            bind_wave_mouse(
                bounds,
                hitbox,
                0.0,
                duration,
                on_press,
                on_drag,
                |_, _, _, _, _| {},
                window,
                cx,
            );
        },
    )
    .size_full()
}

pub fn session_wave(
    peaks: Vec<f32>,
    playhead: f32,
    duration: f32,
    view_start: f32,
    view_span: f32,
    view_peaks: bool,
    accent: u32,
    on_press: impl Fn(f32, &mut Window, &mut App) + 'static,
    on_drag: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
    on_scroll: impl Fn(f32, f32, f32, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    gpui::div()
        .size_full()
        .flex()
        .flex_col()
        .child(time_ruler(view_start, view_span))
        .child(
            gpui::div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .child(gpui::div().flex_1().min_w(px(0.0)).child(wave_canvas(
                    peaks, playhead, duration, view_start, view_span, view_peaks, accent, on_press,
                    on_drag, on_scroll,
                )))
                .child(db_scale()),
        )
}

fn wave_canvas(
    peaks: Vec<f32>,
    playhead: f32,
    duration: f32,
    view_start: f32,
    view_span: f32,
    view_peaks: bool,
    accent: u32,
    on_press: impl Fn(f32, &mut Window, &mut App) + 'static,
    on_drag: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
    on_scroll: impl Fn(f32, f32, f32, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            paint_grid(bounds, view_start, view_span, window);
            paint_columns(
                bounds,
                &peaks,
                playhead,
                duration,
                view_start,
                view_span,
                view_peaks,
                accent,
                None,
                window,
            );
            paint_playhead(bounds, playhead, view_start, view_span, accent, window);
            bind_wave_mouse(
                bounds, hitbox, view_start, view_span, on_press, on_drag, on_scroll, window, cx,
            );
        },
    )
    .size_full()
}

pub fn edit_waveform(
    peaks: Vec<f32>,
    playhead: f32,
    duration: f32,
    start: f32,
    end: f32,
    view_start: f32,
    view_span: f32,
    view_peaks: bool,
    accent: u32,
    on_press: impl Fn(f32, Option<TrimEdge>, &mut Window, &mut App) + 'static,
    on_drag: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
    on_release: impl Fn(&mut Window, &mut App) + 'static,
    on_scroll: impl Fn(f32, f32, f32, &mut Window, &mut App) + Clone + 'static,
    on_pan_press: impl Fn(f32, &mut Window, &mut App) + 'static,
    on_pan_drag: impl Fn(f32, f32, &mut Window, &mut App) + Clone + 'static,
    on_pan_release: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    gpui::div()
        .size_full()
        .flex()
        .flex_col()
        .child(time_ruler(view_start, view_span))
        .child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| {
                    paint_grid(bounds, view_start, view_span, window);
                    paint_columns(
                        bounds,
                        &peaks,
                        playhead,
                        duration,
                        view_start,
                        view_span,
                        view_peaks,
                        accent,
                        Some((start, end)),
                        window,
                    );
                    paint_trim_shade(bounds, start, end, view_start, view_span, window);
                    paint_handle(bounds, start, view_start, view_span, accent, "Start", window, cx);
                    paint_handle(bounds, end, view_start, view_span, accent, "End", window, cx);
                    paint_playhead(bounds, playhead, view_start, view_span, theme::TEXT, window);
                    paint_playhead_time(bounds, playhead, view_start, view_span, window, cx);
                    window.on_mouse_event({
                        let hitbox = hitbox.clone();
                        move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                                if event.button == MouseButton::Left {
                                    let seconds = time_at(bounds, event.position.x, view_start, view_span);
                                    on_press(seconds, None, window, cx);
                                } else if event.button == MouseButton::Right {
                                    on_pan_press(event.position.x.as_f32(), window, cx);
                                }
                            }
                        }
                    });
                    window.on_mouse_event({
                        let on_drag = on_drag.clone();
                        let on_pan_drag = on_pan_drag.clone();
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            if event.dragging() {
                                on_drag(
                                    time_at(bounds, event.position.x, view_start, view_span),
                                    window,
                                    cx,
                                );
                            } else if event.pressed_button == Some(MouseButton::Right) {
                                on_pan_drag(
                                    event.position.x.as_f32(),
                                    bounds.size.width.as_f32(),
                                    window,
                                    cx,
                                );
                            }
                        }
                    });
                    window.on_mouse_event({
                        move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                if event.button == MouseButton::Right {
                                    on_pan_release(window, cx);
                                } else {
                                    on_release(window, cx);
                                }
                            }
                        }
                    });
                    window.on_mouse_event({
                        let hitbox = hitbox.clone();
                        move |event: &ScrollEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                                let delta = event.delta.pixel_delta(px(20.0));
                                let zoom = if event.modifiers.shift {
                                    0.0
                                } else {
                                    delta.y.as_f32() / 20.0
                                };
                                let pan = if event.modifiers.shift
                                    || delta.x.as_f32().abs() > delta.y.as_f32().abs()
                                {
                                    let axis = if delta.x.as_f32().abs() > 0.01 {
                                        delta.x.as_f32()
                                    } else {
                                        delta.y.as_f32()
                                    };
                                    -axis / 20.0
                                } else {
                                    0.0
                                };
                                on_scroll(
                                    time_at(bounds, event.position.x, view_start, view_span),
                                    zoom,
                                    pan,
                                    window,
                                    cx,
                                );
                            }
                        }
                    });
                },
            )
            .flex_1()
            .min_h(px(0.0)),
        )
}

pub fn meter(level: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(rounded(bounds, 3.0, 0x121a24));
            let level = level.clamp(0.0, 1.0);
            if level <= 0.002 {
                return;
            }
            let filled = Bounds::new(
                bounds.origin,
                size(bounds.size.width * level, bounds.size.height),
            );
            window.paint_quad(rounded(filled, 3.0, theme::GREEN));
            let amber_at = bounds.origin.x + bounds.size.width * 0.72;
            if filled.origin.x + filled.size.width > amber_at {
                let right = (filled.origin.x + filled.size.width)
                    .min(bounds.origin.x + bounds.size.width * 0.9);
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(amber_at, bounds.origin.y),
                        point(right, bounds.origin.y + bounds.size.height),
                    ),
                    rgb(theme::AMBER),
                ));
            }
            let red_at = bounds.origin.x + bounds.size.width * 0.9;
            if filled.origin.x + filled.size.width > red_at {
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(red_at, bounds.origin.y),
                        point(
                            filled.origin.x + filled.size.width,
                            bounds.origin.y + bounds.size.height,
                        ),
                    ),
                    rgb(theme::RED),
                ));
            }
        },
    )
    .w_full()
    .h(px(8.0))
}

pub fn meter_scale() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            for (i, label) in ["-30", "-18", "-12", "-6", "0"].iter().enumerate() {
                let x = bounds.origin.x + bounds.size.width * i as f32 / 4.0;
                let align = if i == 0 {
                    TextAlign::Left
                } else if i == 4 {
                    TextAlign::Right
                } else {
                    TextAlign::Center
                };
                paint_label(
                    window,
                    cx,
                    point(x, bounds.origin.y),
                    *label,
                    10.0,
                    theme::DIM,
                    align,
                    Some(px(28.0)),
                );
            }
        },
    )
    .w_full()
    .h(px(14.0))
}

pub fn slider(
    value: f32,
    min: f32,
    max: f32,
    accent: u32,
    on_change: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(slider_bounds(bounds), HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let knob = px(14.0);
            let inset = knob / 2.0;
            let track = Bounds::new(
                point(
                    bounds.origin.x + inset,
                    bounds.origin.y + bounds.size.height / 2.0 - px(2.0),
                ),
                size((bounds.size.width - knob).max(px(1.0)), px(4.0)),
            );
            window.paint_quad(rounded(track, 2.0, 0x242e3c));
            let t = ((value - min) / (max - min).max(0.0001)).clamp(0.0, 1.0);
            let filled = Bounds::new(track.origin, size(track.size.width * t, track.size.height));
            window.paint_quad(rounded(filled, 2.0, accent));
            let knob_at = point(track.origin.x + track.size.width * t, track.origin.y + px(2.0));
            window.paint_quad(rounded(
                Bounds::centered_at(knob_at, size(knob, knob)),
                7.0,
                accent,
            ));
            window.paint_quad(rounded(
                Bounds::centered_at(knob_at, size(px(10.0), px(10.0))),
                5.0,
                0xffffff,
            ));

            let apply = {
                let on_change = on_change.clone();
                move |x: Pixels, window: &mut Window, cx: &mut App| {
                    let t = fraction(track, x);
                    on_change(min + (max - min) * t, window, cx);
                }
            };
            window.on_mouse_event({
                let apply = apply.clone();
                let hitbox = hitbox.clone();
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        apply(event.position.x, window, cx);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.dragging() && hitbox.is_hovered(window) {
                    apply(event.position.x, window, cx);
                }
            });
        },
    )
    .w_full()
    .h(px(22.0))
}

pub fn play_badge(playing: bool, fill_color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.paint_quad(rounded(bounds, 10.0, fill_color));
            let center = bounds.center();
            if playing {
                let w = bounds.size.width * 0.12;
                let h = bounds.size.height * 0.38;
                let gap = bounds.size.width * 0.12;
                for dir in [-1.0, 1.0] {
                    window.paint_quad(rounded(
                        Bounds::centered_at(
                            point(center.x + gap * dir, center.y),
                            size(w, h),
                        ),
                        2.0,
                        0xffffff,
                    ));
                }
            } else {
                paint_triangle(
                    window,
                    point(center.x + bounds.size.width * 0.04, center.y),
                    bounds.size.width * 0.34,
                    bounds.size.height * 0.38,
                );
            }
        },
    )
    .size_full()
}

pub fn transport_record(active: bool, pulse: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let ring = if active { theme::RED } else { 0x5a242a };
            paint_circle_stroke(
                window,
                center,
                px(30.0 + pulse),
                if active { 2.4 } else { 1.6 },
                ring,
            );
            if active {
                window.paint_quad(rounded(
                    Bounds::centered_at(center, size(px(32.0), px(32.0))),
                    16.0,
                    theme::RED,
                ));
                window.paint_quad(rounded(
                    Bounds::centered_at(center, size(px(14.0), px(14.0))),
                    2.0,
                    0xffffff,
                ));
                return;
            }
            window.paint_quad(rounded(
                Bounds::centered_at(center, size(px(32.0), px(32.0))),
                16.0,
                theme::RED,
            ));
        },
    )
    .size_full()
}

pub fn transport_play(show_play: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            paint_circle_stroke(window, center, px(26.0), 1.5, 0x464e5c);
            if show_play {
                paint_triangle(window, point(center.x + px(1.5), center.y), px(12.0), px(14.0));
                return;
            }
            for dir in [-1.0, 1.0] {
                window.paint_quad(rounded(
                    Bounds::centered_at(point(center.x + px(4.5 * dir), center.y), size(px(4.0), px(14.0))),
                    1.0,
                    0xffffff,
                ));
            }
        },
    )
    .size_full()
}

pub fn toggle(on: bool, on_color: u32, on_click: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let fill_color = if on { on_color } else { 0x3a4250 };
            window.paint_quad(rounded(bounds, bounds.size.height.as_f32() / 2.0, fill_color));
            let knob = bounds.size.height - px(6.0);
            let x = if on {
                bounds.origin.x + bounds.size.width - px(3.0) - knob
            } else {
                bounds.origin.x + px(3.0)
            };
            window.paint_quad(rounded(
                Bounds::new(point(x, bounds.origin.y + px(3.0)), size(knob, knob)),
                knob.as_f32() / 2.0,
                0xffffff,
            ));
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered(window)
                {
                    on_click(window, cx);
                }
            });
        },
    )
    .w(px(42.0))
    .h(px(24.0))
}

fn time_ruler(view_start: f32, view_span: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let view_span = view_span.max(0.001);
            let view_end = view_start + view_span;
            let step = time_step(view_span);
            let mut ticks = vec![view_start];
            let mut t = (view_start / step).ceil() * step;
            if (t - view_start).abs() < step * 0.15 {
                t += step;
            }
            let mut guard = 0;
            while t < view_end - step * 0.15 && guard < 48 {
                ticks.push(t);
                t += step;
                guard += 1;
            }
            if (view_end - ticks[ticks.len() - 1]).abs() > step * 0.15 {
                ticks.push(view_end);
            }
            for (index, tick) in ticks.iter().copied().enumerate() {
                let x = bounds.origin.x
                    + ((tick - view_start) / view_span).clamp(0.0, 1.0) * bounds.size.width;
                let align = if index == 0 {
                    TextAlign::Left
                } else if index + 1 == ticks.len() {
                    TextAlign::Right
                } else {
                    TextAlign::Center
                };
                paint_label(
                    window,
                    cx,
                    point(x, bounds.origin.y + px(6.0)),
                    fmt_tick(tick, step),
                    11.0,
                    theme::DIM,
                    align,
                    Some(px(48.0)),
                );
            }
        },
    )
    .w_full()
    .h(px(26.0))
}

fn db_scale() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            for (i, db) in [0, -6, -12, -18, -24, -30, -36].iter().enumerate() {
                let y = bounds.origin.y + bounds.size.height * i as f32 / 6.0;
                let label = if *db == 0 {
                    "+0 dB".to_string()
                } else {
                    format!("{db} dB")
                };
                paint_label(
                    window,
                    cx,
                    point(bounds.origin.x + px(6.0), y - px(6.0)),
                    label,
                    10.5,
                    theme::DIM,
                    TextAlign::Left,
                    None,
                );
            }
        },
    )
    .w(px(52.0))
    .h_full()
}

fn bind_wave_mouse(
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    view_start: f32,
    view_span: f32,
    on_press: impl Fn(f32, &mut Window, &mut App) + 'static,
    on_drag: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
    on_scroll: impl Fn(f32, f32, f32, &mut Window, &mut App) + Clone + 'static,
    window: &mut Window,
    _cx: &mut App,
) {
    window.on_mouse_event({
        let hitbox = hitbox.clone();
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && hitbox.is_hovered(window)
            {
                on_press(time_at(bounds, event.position.x, view_start, view_span), window, cx);
            }
        }
    });
    window.on_mouse_event({
        let hitbox = hitbox.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && event.dragging() && hitbox.is_hovered(window) {
                on_drag(time_at(bounds, event.position.x, view_start, view_span), window, cx);
            }
        }
    });
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
            let delta = event.delta.pixel_delta(px(20.0));
            let zoom = if event.modifiers.shift {
                0.0
            } else {
                delta.y.as_f32() / 20.0
            };
            let pan = if event.modifiers.shift || delta.x.as_f32().abs() > delta.y.as_f32().abs() {
                let axis = if delta.x.as_f32().abs() > 0.01 {
                    delta.x.as_f32()
                } else {
                    delta.y.as_f32()
                };
                -axis / 20.0
            } else {
                0.0
            };
            on_scroll(
                time_at(bounds, event.position.x, view_start, view_span),
                zoom,
                pan,
                window,
                cx,
            );
        }
    });
}

fn paint_grid(bounds: Bounds<Pixels>, view_start: f32, view_span: f32, window: &mut Window) {
    let view_span = view_span.max(0.001);
    for i in 0..=6 {
        let y = bounds.origin.y + bounds.size.height * i as f32 / 6.0;
        stroke_line(
            window,
            point(bounds.origin.x, y),
            point(bounds.origin.x + bounds.size.width, y),
            theme::GRID,
        );
    }
    let step = time_step(view_span);
    let mut t = (view_start / step).ceil() * step;
    let end = view_start + view_span;
    let mut guard = 0;
    while t <= end + step * 0.25 && guard < 48 {
        let x = bounds.origin.x + ((t - view_start) / view_span) * bounds.size.width;
        if x >= bounds.origin.x && x <= bounds.origin.x + bounds.size.width {
            stroke_line(
                window,
                point(x, bounds.origin.y),
                point(x, bounds.origin.y + bounds.size.height),
                theme::GRID,
            );
        }
        t += step;
        guard += 1;
    }
}

fn paint_columns(
    bounds: Bounds<Pixels>,
    peaks: &[f32],
    playhead: f32,
    duration: f32,
    view_start: f32,
    view_span: f32,
    view_peaks: bool,
    accent: u32,
    trim: Option<(f32, f32)>,
    window: &mut Window,
) {
    let duration = duration.max(0.001);
    let view_span = view_span.max(0.001);
    let mid = bounds.origin.y + bounds.size.height / 2.0;
    let amp = bounds.size.height * 0.46;
    let columns = (bounds.size.width.as_f32().ceil() as usize).clamp(1, 2400);
    if peaks.is_empty() {
        stroke_line(
            window,
            point(bounds.origin.x, mid),
            point(bounds.origin.x + bounds.size.width, mid),
            theme::GRID,
        );
        return;
    }
    for col in 0..columns {
        let t0 = col as f32 / columns as f32;
        let t1 = (col + 1) as f32 / columns as f32;
        let sec0 = view_start + t0 * view_span;
        let sec1 = view_start + t1 * view_span;
        let (i0, i1) = if view_peaks {
            let i0 = ((t0 * peaks.len() as f32) as usize).min(peaks.len().saturating_sub(1));
            let i1 = ((t1 * peaks.len() as f32) as usize).clamp(i0 + 1, peaks.len());
            (i0, i1)
        } else {
            let i0 = ((sec0 / duration * peaks.len() as f32) as usize).min(peaks.len().saturating_sub(1));
            let i1 = ((sec1 / duration * peaks.len() as f32) as usize).clamp(i0 + 1, peaks.len());
            (i0, i1)
        };
        let peak = peaks[i0..i1].iter().copied().fold(0.0f32, f32::max);
        let x0 = bounds.origin.x + bounds.size.width * t0;
        let h = px((peak.clamp(0.0, 1.25) * amp.as_f32()).max(0.6));
        let outside = trim.is_some_and(|(start, end)| sec0 < start || sec0 > end);
        let color = if outside {
            theme::DIM
        } else if trim.is_some() {
            accent
        } else if sec0 < playhead {
            accent
        } else {
            theme::WAVE_FUTURE
        };
        window.paint_quad(fill(
            Bounds::new(
                point(x0, mid - h),
                size(bounds.size.width / columns as f32 + px(0.4), h * 2.0),
            ),
            rgb(color),
        ));
    }
}

fn paint_playhead(
    bounds: Bounds<Pixels>,
    playhead: f32,
    view_start: f32,
    view_span: f32,
    accent: u32,
    window: &mut Window,
) {
    let t = (playhead - view_start) / view_span.max(0.001);
    if !(0.0..=1.0).contains(&t) {
        return;
    }
    let x = bounds.origin.x + bounds.size.width * t;
    stroke_line(
        window,
        point(x, bounds.origin.y),
        point(x, bounds.origin.y + bounds.size.height),
        accent,
    );
    window.paint_quad(rounded(
        Bounds::centered_at(point(x, bounds.origin.y), size(px(10.0), px(10.0))),
        5.0,
        accent,
    ));
}

fn paint_trim_shade(
    bounds: Bounds<Pixels>,
    start: f32,
    end: f32,
    view_start: f32,
    view_span: f32,
    window: &mut Window,
) {
    let view_span = view_span.max(0.001);
    let left = ((start - view_start) / view_span).clamp(0.0, 1.0);
    let right = ((end - view_start) / view_span).clamp(0.0, 1.0);
    if left > 0.0 {
        window.paint_quad(fill(
            Bounds::new(
                bounds.origin,
                size(bounds.size.width * left, bounds.size.height),
            ),
            gpui::rgba(0x060d15aa),
        ));
    }
    if right < 1.0 {
        window.paint_quad(fill(
            Bounds::new(
                point(bounds.origin.x + bounds.size.width * right, bounds.origin.y),
                size(bounds.size.width * (1.0 - right), bounds.size.height),
            ),
            gpui::rgba(0x060d15aa),
        ));
    }
}

fn paint_handle(
    bounds: Bounds<Pixels>,
    seconds: f32,
    view_start: f32,
    view_span: f32,
    accent: u32,
    label: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let t = (seconds - view_start) / view_span.max(0.001);
    if !(0.0..=1.0).contains(&t) {
        return;
    }
    let x = bounds.origin.x + bounds.size.width * t;
    window.paint_quad(fill(
        Bounds::new(
            point(x - px(3.0), bounds.origin.y),
            size(px(6.0), bounds.size.height),
        ),
        rgb(accent),
    ));
    let pill_w = px(56.0);
    let pill_x = (x - pill_w / 2.0)
        .max(bounds.origin.x)
        .min(bounds.origin.x + bounds.size.width - pill_w);
    window.paint_quad(rounded(
        Bounds::new(
            point(pill_x, bounds.origin.y + px(6.0)),
            size(pill_w, px(32.0)),
        ),
        5.0,
        accent,
    ));
    paint_label(
        window,
        cx,
        point(pill_x + pill_w / 2.0, bounds.origin.y + px(8.0)),
        label,
        11.0,
        0x10151c,
        TextAlign::Center,
        Some(pill_w),
    );
    paint_label(
        window,
        cx,
        point(pill_x + pill_w / 2.0, bounds.origin.y + px(21.0)),
        fmt_clock_precise(seconds),
        10.0,
        0x10151c,
        TextAlign::Center,
        Some(pill_w),
    );
}

fn paint_playhead_time(
    bounds: Bounds<Pixels>,
    playhead: f32,
    view_start: f32,
    view_span: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let t = (playhead - view_start) / view_span.max(0.001);
    if !(0.0..=1.0).contains(&t) {
        return;
    }
    let x = bounds.origin.x + bounds.size.width * t;
    let label = fmt_clock_precise(playhead);
    let width = px(52.0);
    let chip_x = (x - width / 2.0)
        .max(bounds.origin.x)
        .min(bounds.origin.x + bounds.size.width - width);
    window.paint_quad(rounded(
        Bounds::new(
            point(chip_x, bounds.origin.y + bounds.size.height - px(22.0)),
            size(width, px(18.0)),
        ),
        4.0,
        0x10151c,
    ));
    paint_label(
        window,
        cx,
        point(chip_x + width / 2.0, bounds.origin.y + bounds.size.height - px(20.0)),
        label,
        11.0,
        theme::TEXT,
        TextAlign::Center,
        Some(width),
    );
}

fn paint_triangle(window: &mut Window, center: gpui::Point<Pixels>, width: Pixels, height: Pixels) {
    let mut path = PathBuilder::fill();
    path.move_to(point(center.x - width * 0.42, center.y - height * 0.5));
    path.line_to(point(center.x + width * 0.5, center.y));
    path.line_to(point(center.x - width * 0.42, center.y + height * 0.5));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(0xffffff));
    }
}

fn paint_circle_stroke(
    window: &mut Window,
    center: gpui::Point<Pixels>,
    radius: Pixels,
    width: f32,
    color: u32,
) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(center.x + radius, center.y));
    path.arc_to(point(radius, radius), px(0.0), true, true, point(center.x - radius, center.y));
    path.arc_to(point(radius, radius), px(0.0), true, true, point(center.x + radius, center.y));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

fn stroke_line(window: &mut Window, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>, color: u32) {
    let mut path = PathBuilder::stroke(px(1.0));
    path.move_to(from);
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

fn rounded(bounds: Bounds<Pixels>, radius: f32, color: u32) -> gpui::PaintQuad {
    quad(
        bounds,
        px(radius),
        rgb(color),
        px(0.0),
        rgb(color),
        BorderStyle::default(),
    )
}

fn paint_label(
    window: &mut Window,
    cx: &mut App,
    origin: gpui::Point<Pixels>,
    text: impl Into<SharedString>,
    size: f32,
    color: u32,
    align: TextAlign,
    width: Option<Pixels>,
) {
    let text: SharedString = text.into();
    let run = TextRun {
        len: text.len(),
        font: font("Segoe UI"),
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text, px(size), &[run], None);
    let origin = match align {
        TextAlign::Center => point(origin.x - width.unwrap_or(px(0.0)) / 2.0, origin.y),
        TextAlign::Right => point(origin.x - width.unwrap_or(px(0.0)), origin.y),
        _ => origin,
    };
    let _ = line.paint(origin, px(size + 4.0), align, width, window, cx);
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

fn time_at(bounds: Bounds<Pixels>, x: Pixels, view_start: f32, view_span: f32) -> f32 {
    view_start + fraction(bounds, x) * view_span.max(0.001)
}

fn fraction(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    ((x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0)
}

fn slider_bounds(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(bounds.origin.x, bounds.origin.y - px(6.0)),
        size(bounds.size.width, bounds.size.height + px(12.0)),
    )
}
