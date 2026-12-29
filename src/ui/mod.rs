//! GPUI window: chrome, pages, and the studio entity that owns app state.

mod chrome;
mod icons;
mod pages;
mod paint;
mod tracks;

use std::borrow::Cow;
use std::time::{Duration, Instant};

use gpui::{
    div, px, rgb, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, Styled, TaskExt,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gpui_platform::application;

use crate::app::{GainApp, RecState, TrimEdge};
use crate::model::Nav;
use crate::theme;

pub fn run() {
    application().run(|cx: &mut App| {
        load_fonts(cx);
        let bounds = Bounds::centered(None, gpui::size(px(1440.0), px(860.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("GainForge".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                app_id: Some("com.GainForge.GainForge".into()),
                window_min_size: Some(gpui::size(px(1100.0), px(680.0))),
                focus: true,
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Studio::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn load_fonts(cx: &mut App) {
    let mut fonts: Vec<Cow<'static, [u8]>> =
        vec![Cow::Borrowed(include_bytes!("../../assets/Phosphor.ttf"))];
    #[cfg(windows)]
    {
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts.push(Cow::Owned(bytes));
        }
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf") {
            fonts.push(Cow::Owned(bytes));
        }
    }
    let _ = cx.text_system().add_fonts(fonts);
}

pub struct Studio {
    pub app: GainApp,
    focus: FocusHandle,
    started: Instant,
    dialog_open: bool,
}

impl Studio {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let started = Instant::now();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(33))
                .await;
            let keep = this
                .update(cx, |studio, cx| {
                    studio.app.poll(studio.started.elapsed().as_secs_f64());
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        })
        .detach();
        Self {
            app: GainApp::new(),
            focus,
            started,
            dialog_open: false,
        }
    }

    fn typing(&self) -> bool {
        self.app.rename.is_some() || self.app.capturing_hotkey.is_some()
    }
}

impl Focusable for Studio {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(windows)]
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            if let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw() {
                self.app.sync_tray(windows::Win32::Foundation::HWND(
                    win.hwnd.get() as *mut std::ffi::c_void,
                ));
            }
        }

        let accent = theme::accent_u32(self.app.settings.accent);
        div()
            .id("studio")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|studio, event: &KeyDownEvent, _, cx| {
                studio.on_key(event, cx);
            }))
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .font_family("Segoe UI")
            .child(chrome::title(self, accent, cx))
            .child(chrome::notice(self, accent, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .child(chrome::nav(self, accent, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .overflow_hidden()
                                    .flex()
                                    .flex_col()
                                    .child(if self.app.nav == Nav::Tracks {
                                        tracks::page(self, accent, cx).into_any_element()
                                    } else {
                                        pages::page(self, accent, cx).into_any_element()
                                    }),
                            )
                            .child(chrome::devices(self, accent, cx)),
                    ),
            )
            .children(pages::overlays(self, accent, window, cx))
    }
}

impl Studio {
    pub fn prompt_add_recording(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.app.adding_recording.is_some() {
            self.app.toast("A recording is already being added.");
            return;
        }
        self.prompt_audio(window, cx, "Add recording", |studio, path| {
            studio.app.add_recording(path);
        });
    }

    pub fn prompt_add_track(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.prompt_audio(window, cx, "Add track", |studio, path| {
            studio.app.import_audio(path);
        });
    }

    pub fn prompt_export_track(&mut self, window: &Window, id: u64, cx: &mut Context<Self>) {
        let Some(file_name) = self.app.export_track_name(id) else {
            return;
        };
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let dialog = crate::dialog::save_audio_dialog(
            window,
            file_name,
            self.app.settings.export_format == crate::model::ExportFormat::Mp3,
        );
        cx.spawn_in(window, async move |this, cx| {
            let picked = dialog.save_file().await;
            this.update(cx, |studio, cx| {
                studio.dialog_open = false;
                if let Some(file) = picked {
                    studio.app.export_track(id, file.path().to_path_buf());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn prompt_data_folder(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let dialog = crate::dialog::folder_dialog(window, "Save GainForge data");
        cx.spawn_in(window, async move |this, cx| {
            let picked = dialog.pick_folder().await;
            this.update(cx, |studio, cx| {
                studio.dialog_open = false;
                if let Some(folder) = picked {
                    studio.app.change_data_dir(folder.path().to_path_buf());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn prompt_export_stems(&mut self, window: &Window, id: u64, cx: &mut Context<Self>) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let dialog = crate::dialog::folder_dialog(window, "Export stems");
        cx.spawn_in(window, async move |this, cx| {
            let picked = dialog.pick_folder().await;
            this.update(cx, |studio, cx| {
                studio.dialog_open = false;
                if let Some(folder) = picked {
                    studio.app.export_stems(id, folder.path().to_path_buf());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn prompt_audio(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        title: &'static str,
        apply: fn(&mut Studio, std::path::PathBuf),
    ) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let dialog = crate::dialog::audio_dialog(window, title);
        cx.spawn_in(window, async move |this, cx| {
            let picked = dialog.pick_file().await;
            this.update(cx, |studio, cx| {
                studio.dialog_open = false;
                if let Some(file) = picked {
                    apply(studio, file.path().to_path_buf());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.is_held {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if let Some(rename) = self.app.rename.as_mut() {
            match key {
                "escape" | "Escape" => self.app.rename = None,
                "enter" | "Enter" => self.app.commit_rename(),
                "tab" | "Tab" if matches!(rename.target, crate::app::RenameTarget::Track(_)) => {
                    rename.edit_subtitle = !rename.edit_subtitle;
                }
                "backspace" | "Backspace" => {
                    if rename.edit_subtitle {
                        rename.subtitle.pop();
                    } else {
                        rename.name.pop();
                    }
                }
                _ => {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !mods.control && !mods.platform {
                            if rename.edit_subtitle {
                                rename.subtitle.push_str(ch);
                            } else {
                                rename.name.push_str(ch);
                            }
                        }
                    }
                }
            }
            cx.notify();
            return;
        }
        self.app.handle_key(
            key,
            mods.control || mods.platform,
            mods.alt,
            mods.shift,
            self.typing(),
        );
        cx.notify();
    }
}

pub fn bind(
    cx: &mut Context<Studio>,
    f: impl Fn(&mut Studio, f32) + Clone + 'static,
) -> impl Fn(f32, &mut Window, &mut App) + Clone + 'static {
    let entity = cx.entity();
    move |value, _, cx| {
        update_studio(&entity, cx, |studio| f(studio, value));
    }
}

pub fn bind_unit(
    cx: &mut Context<Studio>,
    f: impl Fn(&mut Studio) + Clone + 'static,
) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let entity = cx.entity();
    move |_, cx| {
        update_studio(&entity, cx, |studio| f(studio));
    }
}

pub fn bind_edit_press(
    cx: &mut Context<Studio>,
    _id: u64,
) -> impl Fn(f32, Option<TrimEdge>, &mut Window, &mut App) + 'static {
    let entity = cx.entity();
    move |seconds, _edge, _, cx| {
        update_studio(&entity, cx, |studio| {
            studio.app.begin_edit_gesture(seconds);
        });
    }
}

fn update_studio(entity: &Entity<Studio>, cx: &mut App, f: impl FnOnce(&mut Studio)) {
    entity.update(cx, |studio, cx| {
        f(studio);
        cx.notify();
    });
}

pub fn status_line(app: &GainApp) -> String {
    if app.adding_here() {
        return "Adding recording…".into();
    }
    match app.rec_state {
        RecState::Recording => format!("Recording…   {}", crate::model::fmt_hms(app.record_clock())),
        RecState::Paused => format!("Paused   {}", crate::model::fmt_hms(app.record_clock())),
        RecState::Saving => "Saving…".into(),
        RecState::Idle if app.engine.is_playing() => "Playing".into(),
        RecState::Idle => "Ready".into(),
    }
}
