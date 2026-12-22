//! Application state: projects, transport, and the bridge to the audio engine.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use eframe::egui;

use crate::analyze::{self, PEAK_HOP};
use crate::audio::{self, Engine, FinishedTake, FxParams, PlayKind, PlaySpec};
use crate::demo::{self, DemoKind};
use crate::model::{
    self, fmt_mmss, Nav, Project, Recording, SessionSource, Settings, StemSet, Track, TrackSource,
};
use crate::persist;
use crate::theme;
use crate::wavio;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Center {
    Session,
    Track(u64),
    Stems(u64),
    Edit(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Audition {
    None,
    Session,
    Track(u64),
    Stems(u64),
    Recording(u64),
    Edit(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecState {
    Idle,
    Recording,
    Paused,
    Saving,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    Input,
    Output,
    Buffer,
    Add,
    Project,
    Track(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    DeleteProject(usize),
    DeleteTrack(u64),
    DeleteRecording(u64),
}

pub struct Rename {
    pub target: RenameTarget,
    pub name: String,
    pub subtitle: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenameTarget {
    Project,
    Track(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrimEdge {
    Start,
    End,
}

struct ClipScan {
    path: PathBuf,
    rate: u32,
    frames: u64,
    peaks: Vec<f32>,
}

struct AnalysisMsg {
    track_id: u64,
    musical: bool,
    tempo: Option<f32>,
    key: Option<String>,
}

struct StemMsg {
    track_id: u64,
    result: Result<analyze::Stems, String>,
}

pub struct GainApp {
    pub engine: Engine,
    pub settings: Settings,
    pub projects: Vec<Project>,
    pub active: usize,
    pub nav: Nav,
    pub selected: Option<u64>,
    pub center: Center,
    pub audition: Audition,
    pub popup: Option<Popup>,
    pub popup_just_opened: bool,
    pub popup_pos: Option<egui::Pos2>,
    pub toast: Option<(String, f64)>,
    pub confirm: Option<Confirm>,
    pub rename: Option<Rename>,
    pub data_dir: PathBuf,
    pub dirty: bool,
    pub save_accum: f32,
    pub time: f64,
    pub meter_in: [f32; 2],
    pub meter_out: [f32; 2],
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub input_name: String,
    pub output_name: String,
    pub rec_state: RecState,
    pub separating: Option<u64>,
    pub visuals_accent: [u8; 3],
    icon_accent: Option<[u8; 3]>,
    #[cfg(windows)]
    tray: Option<crate::tray::TrayLogo>,
    #[cfg(windows)]
    tray_failed: bool,
    live_token: u64,
    live_path: PathBuf,
    segment_timer: f32,
    last_time: f64,
    last_fx: FxParams,
    last_gains: [f32; 4],
    analysis_tx: Sender<AnalysisMsg>,
    analysis_rx: Receiver<AnalysisMsg>,
    stem_tx: Sender<StemMsg>,
    stem_rx: Receiver<StemMsg>,
    clip_scan: Option<ClipScan>,
    pub trim: Option<(u64, TrimEdge)>,
    pub edit_playhead: f32,
    /// Visible slice of the edit waveform, in seconds: origin and width. Width 0 shows the whole recording.
    pub edit_view: (f32, f32),
    pub capturing_hotkey: Option<crate::model::HotkeyAction>,
}

impl GainApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let (mut settings, projects, data_dir) = persist::load();
        let fresh_tabs = !settings.tabs_ready;
        if fresh_tabs {
            settings.open_tabs = projects.iter().map(|project| project.id.clone()).collect();
            settings.tabs_ready = true;
        } else {
            settings
                .open_tabs
                .retain(|id| projects.iter().any(|project| &project.id == id));
        }
        let active = settings
            .open_tabs
            .first()
            .and_then(|id| projects.iter().position(|project| &project.id == id))
            .unwrap_or(0);
        theme::install_visuals(&cc.egui_ctx, settings.accent);
        let engine = Engine::start();
        engine.set_buffer(settings.buffer_size);
        if !settings.input_device.is_empty() {
            engine.set_input(settings.input_device.clone());
        }
        if !settings.output_device.is_empty() {
            engine.set_output(settings.output_device.clone());
        }
        engine.set_fx(fx_from(&settings, 1.0));
        let (analysis_tx, analysis_rx) = mpsc::channel();
        let (stem_tx, stem_rx) = mpsc::channel();
        let selected = projects.get(active).and_then(|p| p.tracks.first().map(|t| t.id));
        Self {
            engine,
            visuals_accent: settings.accent,
            icon_accent: None,
            #[cfg(windows)]
            tray: None,
            #[cfg(windows)]
            tray_failed: false,
            settings,
            projects,
            active,
            nav: Nav::Tracks,
            selected,
            center: Center::Session,
            audition: Audition::None,
            popup: None,
            popup_just_opened: false,
            popup_pos: None,
            toast: None,
            confirm: None,
            rename: None,
            data_dir,
            dirty: fresh_tabs,
            save_accum: 0.0,
            time: 0.0,
            meter_in: [0.0, 0.0],
            meter_out: [0.0, 0.0],
            inputs: Vec::new(),
            outputs: Vec::new(),
            input_name: "No input device".into(),
            output_name: "No output device".into(),
            rec_state: RecState::Idle,
            separating: None,
            live_token: 0,
            live_path: PathBuf::new(),
            segment_timer: 0.0,
            last_time: 0.0,
            last_fx: FxParams::default(),
            last_gains: [1.0; 4],
            analysis_tx,
            analysis_rx,
            stem_tx,
            stem_rx,
            clip_scan: None,
            trim: None,
            edit_playhead: 0.0,
            edit_view: (0.0, 0.0),
            capturing_hotkey: None,
        }
    }

    pub fn tab_open(&self) -> bool {
        self.projects
            .get(self.active)
            .is_some_and(|project| self.settings.open_tabs.iter().any(|id| id == &project.id))
    }

    pub fn project(&self) -> &Project {
        &self.projects[self.active.min(self.projects.len().saturating_sub(1))]
    }

    pub fn project_mut(&mut self) -> &mut Project {
        let index = self.active.min(self.projects.len().saturating_sub(1));
        self.active = index;
        &mut self.projects[index]
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        let dt = (now - self.last_time).clamp(0.0, 0.1) as f32;
        self.last_time = now;
        self.time = now;
        if self.projects.is_empty() {
            self.active = 0;
        } else if self.active >= self.projects.len() {
            self.active = self.projects.len() - 1;
        }
        self.inputs = self.engine.inputs();
        self.outputs = self.engine.outputs();
        self.input_name = self.engine.input_name();
        self.output_name = self.engine.output_name();
        let meters = self.engine.meters();
        follow(&mut self.meter_in[0], meters[0]);
        follow(&mut self.meter_in[1], meters[1]);
        follow(&mut self.meter_out[0], meters[2]);
        follow(&mut self.meter_out[1], meters[3]);

        if let Some(err) = self.engine.take_error() {
            self.toast(err);
        }
        if let Some(done) = self.engine.poll_finished() {
            self.finish_take(done);
        }
        if !self.projects.is_empty()
            && (self.rec_state == RecState::Recording || self.rec_state == RecState::Paused)
        {
            let peaks = self.engine.take_peaks();
            let rate = self.engine.input_rate().max(1) as f32;
            let seconds = self.engine.recorded_frames() as f32 / rate;
            let follow_head = self.audition == Audition::Session && !self.engine.is_playing();
            let extend_len = self.engine.is_playing() && self.audition == Audition::Session;
            {
                let project = self.project_mut();
                if !peaks.is_empty() {
                    project.session_peaks.extend(peaks);
                }
                project.session_seconds = seconds;
                if follow_head {
                    project.session_playhead = seconds;
                }
            }
            if extend_len {
                self.engine.set_play_len(seconds + 60.0);
            }
        }
        if self.engine.is_playing() && !self.projects.is_empty() {
            let pos = self.engine.playhead();
            self.write_playhead(pos);
        }
        if self.rec_state == RecState::Recording && !self.projects.is_empty() {
            self.segment_timer += dt;
            if self.segment_timer > 0.45 {
                self.segment_timer = 0.0;
                self.refresh_live_segments();
            }
        }
        while let Ok(msg) = self.analysis_rx.try_recv() {
            self.apply_analysis(msg);
        }
        while let Ok(msg) = self.stem_rx.try_recv() {
            self.apply_stems(msg);
        }
        self.sync_fx();
        if let Some((_, until)) = self.toast {
            if now > until {
                self.toast = None;
            }
        }
        if self.settings.auto_save && self.dirty {
            self.save_accum += dt;
            if self.save_accum > 2.0 {
                self.persist();
            }
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.time + 3.8));
    }

    pub fn open_popup(&mut self, popup: Popup) {
        self.popup = if self.popup == Some(popup) { None } else { Some(popup) };
        self.popup_just_opened = true;
        self.popup_pos = None;
    }

    pub fn open_track_menu(&mut self, id: u64, pos: egui::Pos2) {
        let popup = Popup::Track(id);
        if self.popup == Some(popup) {
            self.popup = None;
            self.popup_pos = None;
            return;
        }
        self.popup = Some(popup);
        self.popup_pos = Some(pos);
        self.popup_just_opened = true;
    }

    pub fn latency_ms(&self) -> f32 {
        let rate = self.engine.output_rate().max(self.engine.input_rate());
        let buffer = self.engine.buffer_size();
        if rate == 0 || buffer == 0 {
            0.0
        } else {
            buffer as f32 / rate as f32 * 2000.0
        }
    }

    pub fn record_clock(&self) -> f32 {
        let rate = self.engine.input_rate().max(1) as f32;
        self.engine.recorded_frames() as f32 / rate
    }

    pub fn toggle_record(&mut self) {
        match self.rec_state {
            RecState::Recording | RecState::Paused => self.stop_all(),
            RecState::Saving => {}
            RecState::Idle => {
                if !self.tab_open() {
                    self.toast("Open a session before recording.");
                    return;
                }
                if self.engine.input_rate() == 0 {
                    self.toast("No input device is open.");
                    return;
                }
                let id = model::next_id();
                let path = persist::project_dir(&self.data_dir, &self.project().id)
                    .join("recordings")
                    .join(format!("take_{id}.wav"));
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                self.live_token = id;
                self.live_path = path.clone();
                {
                    let project = self.project_mut();
                    project.session_peaks.clear();
                    project.session_seconds = 0.0;
                    project.session_playhead = 0.0;
                    project.session = SessionSource::Empty;
                }
                self.center = Center::Session;
                self.audition = Audition::Session;
                self.engine.stop_play();
                self.engine.start_record(path);
                self.rec_state = RecState::Recording;
                self.dirty = true;
            }
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.rec_state {
            RecState::Recording => {
                self.engine.pause_record(true);
                self.rec_state = RecState::Paused;
            }
            RecState::Paused => {
                self.engine.pause_record(false);
                self.rec_state = RecState::Recording;
            }
            _ => {
                if self.engine.is_playing() {
                    self.engine.set_playing(false);
                } else if self.audition != Audition::None {
                    self.engine.set_playing(true);
                }
            }
        }
    }

    pub fn stop_all(&mut self) {
        let was_recording = matches!(self.rec_state, RecState::Recording | RecState::Paused);
        if was_recording {
            self.engine.stop_record();
            self.rec_state = RecState::Saving;
        }
        self.engine.stop_play();
        self.audition = Audition::None;
        self.write_playhead(0.0);
    }

    pub fn play_session_at(&mut self, seconds: f32) {
        if self.engine.is_recording() && !self.settings.listen_while_recording {
            self.toast("Turn on Listen while recording to audition during a take.");
            return;
        }
        let rate = self.engine.input_rate().max(48_000);
        let (at, built) = {
            let project = self.project();
            let at = seconds.clamp(0.0, project.session_seconds.max(0.0));
            let built = match &project.session {
                SessionSource::Demo { seed } => Ok(PlaySpec {
                    duration: project.session_seconds.max(0.1),
                    kind: PlayKind::Demo {
                        kind: DemoKind::Session,
                        seed: *seed,
                    },
                }),
                SessionSource::Take { recording_id } => {
                    match project.recordings.iter().find(|r| r.id == *recording_id) {
                        Some(rec) => Ok(PlaySpec {
                            duration: rec.frames as f32 / rec.sample_rate.max(1) as f32,
                            kind: PlayKind::File {
                                path: rec.path.clone(),
                                start_frame: 0,
                                end_frame: rec.frames,
                                rate: rec.sample_rate,
                            },
                        }),
                        None => Err("That take is missing."),
                    }
                }
                SessionSource::Empty => {
                    if matches!(self.rec_state, RecState::Recording | RecState::Paused) {
                        Ok(PlaySpec {
                            duration: 4.0 * 60.0 * 60.0,
                            kind: PlayKind::Live {
                                start_frame: 0,
                                rate,
                            },
                        })
                    } else {
                        Err("Nothing recorded in this session yet.")
                    }
                }
            };
            (at, built)
        };
        let spec = match built {
            Ok(spec) => spec,
            Err(message) => {
                self.toast(message);
                return;
            }
        };
        self.engine.play(spec, at);
        self.project_mut().session_playhead = at;
        self.center = Center::Session;
        self.audition = Audition::Session;
    }

    pub fn play_track(&mut self, id: u64, at: f32) {
        if self.engine.is_recording() && !self.settings.listen_while_recording {
            self.toast("Turn on Listen while recording to play tracks while capturing.");
            return;
        }
        let spec = {
            let Some(track) = self.project().track(id) else {
                return;
            };
            let at = at.clamp(0.0, track.duration.max(0.0));
            (track_spec(track), at, track.duration)
        };
        let (spec, at, _) = spec;
        self.engine.play(spec, at);
        if let Some(track) = self.project_mut().track_mut(id) {
            track.playhead = at;
        }
        self.selected = Some(id);
        self.center = Center::Track(id);
        self.audition = Audition::Track(id);
    }

    pub fn play_stems(&mut self, id: u64, at: f32) {
        let prepared = {
            let track = self.project().track(id);
            track.and_then(|track| {
                track.stems.as_ref().map(|stems| {
                    let gains = stems.effective_gains();
                    let spec = PlaySpec {
                        duration: stems.duration,
                        kind: PlayKind::Stems {
                            paths: stems.paths.clone(),
                            rate: stems.rate,
                        },
                    };
                    (spec, gains, at.clamp(0.0, stems.duration))
                })
            })
        };
        let Some((spec, gains, at)) = prepared else {
            if self.project().track(id).is_some() {
                self.toast("Separate the instruments first.");
            }
            return;
        };
        self.engine.set_stem_gains(gains);
        self.last_gains = gains;
        self.engine.play(spec, at);
        if let Some(track) = self.project_mut().track_mut(id) {
            track.playhead = at;
        }
        self.selected = Some(id);
        self.center = Center::Stems(id);
        self.audition = Audition::Stems(id);
    }

    pub fn play_recording(&mut self, id: u64, at: f32) {
        let prepared = {
            let rec = self.project().recordings.iter().find(|rec| rec.id == id);
            rec.map(|rec| {
                let duration = rec.frames as f32 / rec.sample_rate.max(1) as f32;
                let at = at.clamp(0.0, duration.max(0.0));
                (
                    PlaySpec {
                        duration: duration.max(0.1),
                        kind: PlayKind::File {
                            path: rec.path.clone(),
                            start_frame: 0,
                            end_frame: rec.frames,
                            rate: rec.sample_rate,
                        },
                    },
                    at,
                )
            })
        };
        let Some((spec, at)) = prepared else {
            return;
        };
        self.engine.play(spec, at);
        if let Some(rec) = self.project_mut().recordings.iter_mut().find(|rec| rec.id == id) {
            rec.playhead = at;
        }
        self.audition = Audition::Recording(id);
    }

    /// Play, pause, or resume one take from the recordings list.
    pub fn toggle_recording_playback(&mut self, id: u64) {
        let same = self.audition == Audition::Recording(id);
        if same && self.engine.is_playing() {
            self.engine.set_playing(false);
            return;
        }
        if same {
            let finished = self.project().recordings.iter().find(|rec| rec.id == id).is_some_and(|rec| {
                let duration = rec.frames as f32 / rec.sample_rate.max(1) as f32;
                rec.playhead >= duration - 0.05
            });
            if finished {
                self.play_recording(id, 0.0);
            } else {
                self.engine.set_playing(true);
            }
            return;
        }
        self.play_recording(id, 0.0);
    }

    pub fn seek_recording(&mut self, id: u64, seconds: f32) {
        if self.audition == Audition::Recording(id) && self.engine.is_playing() {
            self.engine.seek(seconds);
            if let Some(rec) = self.project_mut().recordings.iter_mut().find(|rec| rec.id == id) {
                rec.playhead = seconds;
            }
        } else {
            self.play_recording(id, seconds);
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let name = rename.name.trim().to_string();
        if name.is_empty() {
            self.toast("Give it a name first.");
            self.rename = Some(rename);
            return;
        }
        match rename.target {
            RenameTarget::Project => self.project_mut().name = name,
            RenameTarget::Track(id) => {
                if let Some(track) = self.project_mut().track_mut(id) {
                    if let Some(ch) = name.chars().next() {
                        track.initial = ch.to_uppercase().to_string();
                    }
                    track.name = name;
                    let subtitle = rename.subtitle.trim();
                    if !subtitle.is_empty() {
                        track.subtitle = subtitle.to_string();
                    }
                    track.name_locked = true;
                }
            }
        }
        self.dirty = true;
    }

    pub fn seek_view(&mut self, seconds: f32) {
        let playing_this = self.engine.is_playing() && self.view_matches_audition();
        if playing_this {
            self.engine.seek(seconds);
            self.write_playhead(seconds);
        } else {
            self.write_playhead(seconds);
        }
    }

    pub fn audition_view_at(&mut self, seconds: f32) {
        if self.engine.is_playing() && self.view_matches_audition() {
            self.engine.seek(seconds);
            self.write_playhead(seconds);
            return;
        }
        match self.center {
            Center::Session => self.play_session_at(seconds),
            Center::Track(id) => self.play_track(id, seconds),
            Center::Stems(id) => self.play_stems(id, seconds),
            Center::Edit(id) => self.play_edit(id, seconds),
        }
    }

    pub fn select_track(&mut self, id: u64) {
        let already = self.selected == Some(id) && matches!(self.center, Center::Track(current) if current == id);
        self.selected = Some(id);
        if already || matches!(self.rec_state, RecState::Recording | RecState::Paused) {
            return;
        }
        self.center = Center::Track(id);
    }

    pub fn show_session(&mut self) {
        self.center = Center::Session;
    }

    pub fn show_stems(&mut self, id: u64) {
        self.selected = Some(id);
        self.center = Center::Stems(id);
    }

    pub fn show_edit(&mut self, id: u64) {
        if self.edit_file(id).is_none() {
            self.toast("This track has no recording to edit.");
            return;
        }
        let start = self
            .project()
            .tracks
            .iter()
            .find(|track| track.id == id)
            .and_then(track_bounds)
            .map(|(start, _)| start)
            .unwrap_or(0.0);
        self.selected = Some(id);
        self.center = Center::Edit(id);
        self.edit_playhead = start;
        self.edit_view = (0.0, 0.0);
        self.trim = None;
    }

    pub fn play_edit(&mut self, id: u64, at: f32) {
        if self.engine.is_recording() && !self.settings.listen_while_recording {
            self.toast("Turn on Listen while recording to play tracks while capturing.");
            return;
        }
        let Some((path, rate, frames)) = self.edit_file(id) else {
            self.toast("This track has no recording to edit.");
            return;
        };
        let duration = frames as f32 / rate.max(1) as f32;
        let at = at.clamp(0.0, duration.max(0.0));
        self.engine.play(
            PlaySpec {
                duration: duration.max(0.1),
                kind: PlayKind::File {
                    path,
                    start_frame: 0,
                    end_frame: frames,
                    rate,
                },
            },
            at,
        );
        self.edit_playhead = at;
        self.selected = Some(id);
        self.center = Center::Edit(id);
        self.audition = Audition::Edit(id);
    }

    pub fn seek_edit(&mut self, id: u64, seconds: f32) {
        let Some((_, rate, frames)) = self.edit_file(id) else {
            return;
        };
        let duration = frames as f32 / rate.max(1) as f32;
        let seconds = seconds.clamp(0.0, duration.max(0.0));
        self.edit_playhead = seconds;
        if self.engine.is_playing() && self.audition == Audition::Edit(id) {
            self.engine.seek(seconds);
        }
    }

    /// Cut the track at `at` (seconds on the recording). The view follows the part after the cut.
    pub fn split_track_at(&mut self, id: u64, at: f32) {
        let Some((peaks, rate, frames)) = self.track_timeline(id) else {
            self.toast("This track has no recording to edit.");
            return;
        };
        let Some(track) = self.project().tracks.iter().find(|track| track.id == id).cloned() else {
            return;
        };
        let Some((start, end)) = track_bounds(&track) else {
            self.toast("This track has no recording to edit.");
            return;
        };
        let path = match &track.source {
            TrackSource::Clip { path, .. } => path.clone(),
            TrackSource::Live { .. } => {
                self.toast("Stop the recording before splitting this track.");
                return;
            }
            TrackSource::Demo { .. } => {
                self.toast("This track has no recording to edit.");
                return;
            }
        };
        if at <= start + 0.4 || at >= end - 0.4 {
            self.toast("Park the playhead on the gap, inside the track.");
            return;
        }
        self.set_track_edge(id, TrimEdge::End, at);
        let new_id = self.insert_clip_after(
            id,
            &path,
            &peaks,
            rate,
            frames,
            at,
            end,
            track.recording_id,
            track.hue,
        );
        self.selected = Some(new_id);
        self.center = Center::Edit(new_id);
        self.edit_playhead = at;
        self.dirty = true;
        self.toast("Split at the playhead. This view is the part after the cut.");
    }

    /// Cut this track wherever the level drops between songs.
    pub fn split_track_on_gaps(&mut self, id: u64) {
        let Some((peaks, rate, frames)) = self.track_timeline(id) else {
            self.toast("This track has no recording to edit.");
            return;
        };
        let Some(track) = self.project().tracks.iter().find(|track| track.id == id).cloned() else {
            return;
        };
        let Some((start, end)) = track_bounds(&track) else {
            self.toast("This track has no recording to edit.");
            return;
        };
        let path = match &track.source {
            TrackSource::Clip { path, .. } => path.clone(),
            TrackSource::Live { .. } => {
                self.toast("Stop the recording before splitting this track.");
                return;
            }
            TrackSource::Demo { .. } => {
                self.toast("This track has no recording to edit.");
                return;
            }
        };
        let pieces = analyze::split_on_soft_gaps(&peaks, PEAK_HOP, rate, start as f64, end as f64, 0.65);
        if pieces.len() < 2 {
            self.toast("No gap in this track yet. Park the playhead on the break and use Split here.");
            return;
        }
        let first_end = pieces[0].1 as f32;
        self.set_track_edge(id, TrimEdge::End, first_end);
        let mut after = id;
        for (piece_start, piece_end) in pieces.iter().skip(1) {
            after = self.insert_clip_after(
                after,
                &path,
                &peaks,
                rate,
                frames,
                *piece_start as f32,
                *piece_end as f32,
                track.recording_id,
                track.hue,
            );
        }
        self.center = Center::Edit(id);
        self.edit_playhead = start;
        self.dirty = true;
        self.toast(format!("Split into {} songs where the level drops.", pieces.len()));
    }

    fn insert_clip_after(
        &mut self,
        after: u64,
        path: &std::path::Path,
        peaks: &[f32],
        rate: u32,
        frames: u64,
        start: f32,
        end: f32,
        recording_id: Option<u64>,
        hue: f32,
    ) -> u64 {
        let rate = rate.max(1);
        let start_frame = (start * rate as f32) as u64;
        let end_frame = ((end * rate as f32) as u64).min(frames).max(start_frame + 1);
        let new_id = model::next_id();
        let number = self.project().tracks.len() + 1;
        let duration = (end_frame - start_frame) as f32 / rate as f32;
        let track = Track {
            id: new_id,
            name: format!("Track {number}"),
            subtitle: "Split".into(),
            duration: duration.max(0.1),
            peaks: analyze::slice_peaks(peaks, PEAK_HOP, rate, start as f64, end as f64),
            initial: "T".into(),
            hue,
            ready: true,
            playhead: 0.0,
            source: TrackSource::Clip {
                path: path.to_path_buf(),
                start_frame,
                end_frame,
                sample_rate: rate,
            },
            stems: None,
            name_locked: false,
            live: false,
            recording_id,
        };
        if let Some(index) = self.project().tracks.iter().position(|track| track.id == after) {
            self.project_mut().tracks.insert(index + 1, track);
        } else {
            self.project_mut().tracks.push(track);
        }
        new_id
    }

    fn edit_file(&mut self, id: u64) -> Option<(PathBuf, u32, u64)> {
        let timeline = self.track_timeline(id)?;
        let track = self.project().tracks.iter().find(|track| track.id == id)?;
        match &track.source {
            TrackSource::Clip { path, .. } => Some((path.clone(), timeline.1, timeline.2)),
            TrackSource::Live { .. } | TrackSource::Demo { .. } => None,
        }
    }

    pub fn separate(&mut self, id: u64) {
        if self.separating.is_some() {
            self.toast("A separation is already running.");
            return;
        }
        let Some(track) = self.project().track(id).cloned() else {
            return;
        };
        let dir = persist::project_dir(&self.data_dir, &self.project().id)
            .join("stems")
            .join(id.to_string());
        let tx = self.stem_tx.clone();
        self.separating = Some(id);
        if let Some(track) = self.project_mut().track_mut(id) {
            track.ready = false;
        }
        std::thread::spawn(move || {
            let result = separate_track(&track, &dir);
            let _ = tx.send(StemMsg { track_id: id, result });
        });
    }

    pub fn add_recording(&mut self) {
        if !self.tab_open() {
            self.toast("Open a session before adding a recording.");
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Audio", &["wav", "wave", "mp3"])
            .add_filter("WAV", &["wav", "wave"])
            .add_filter("MP3", &["mp3"])
            .pick_file()
        else {
            return;
        };
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Recording")
            .to_string();
        let id = model::next_id();
        let dest = persist::project_dir(&self.data_dir, &self.project().id)
            .join("recordings")
            .join(format!("rec_{id}.wav"));
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let copied = if ext == "mp3" {
            crate::mp3::decode_to_wav(&path, &dest)
        } else {
            std::fs::copy(&path, &dest).map(|_| ()).map_err(|err| err.to_string())
        };
        if let Err(err) = copied {
            let _ = std::fs::remove_file(&dest);
            self.toast(format!("Could not add the recording: {err}"));
            return;
        }
        match wavio::scan(&dest, PEAK_HOP) {
            Ok(info) => {
                self.cut_recording(id, dest, info.peaks, info.rate, info.frames, name, false);
                self.nav = Nav::Tracks;
            }
            Err(err) => {
                let _ = std::fs::remove_file(&dest);
                self.toast(err);
            }
        }
    }

    pub fn import_audio(&mut self) {
        if !self.tab_open() {
            self.toast("Open a session before importing.");
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Audio", &["wav", "wave", "mp3"])
            .add_filter("WAV", &["wav", "wave"])
            .add_filter("MP3", &["mp3"])
            .pick_file()
        else {
            return;
        };
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported")
            .to_string();
        let dest = persist::project_dir(&self.data_dir, &self.project().id)
            .join("recordings")
            .join(format!("import_{}.wav", model::next_id()));
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let copied = if ext == "mp3" {
            crate::mp3::decode_to_wav(&path, &dest)
        } else {
            std::fs::copy(&path, &dest).map(|_| ()).map_err(|err| err.to_string())
        };
        if let Err(err) = copied {
            let _ = std::fs::remove_file(&dest);
            self.toast(format!("Import failed: {err}"));
            return;
        }
        match wavio::scan(&dest, PEAK_HOP) {
            Ok(info) => {
                let duration = info.frames as f32 / info.rate.max(1) as f32;
                let id = model::next_id();
                let number = self.project().tracks.len() + 1;
                self.project_mut().tracks.push(Track {
                    id,
                    name: format!("Track {number} - {name}"),
                    subtitle: "Imported".into(),
                    duration,
                    peaks: info.peaks,
                    initial: name.chars().next().unwrap_or('I').to_string(),
                    hue: 0.55,
                    ready: true,
                    playhead: 0.0,
                    source: TrackSource::Clip {
                        path: dest,
                        start_frame: 0,
                        end_frame: info.frames,
                        sample_rate: info.rate,
                    },
                    stems: None,
                    name_locked: true,
                    live: false,
                    recording_id: None,
                });
                self.selected = Some(id);
                self.center = Center::Track(id);
                self.dirty = true;
            }
            Err(err) => self.toast(err),
        }
    }

    pub fn export_track(&mut self, id: u64) {
        let Some(track) = self.project().track(id).cloned() else {
            return;
        };
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(format!("{}.wav", slug(&track.name)))
            .add_filter("WAV audio", &["wav"])
            .save_file()
        else {
            return;
        };
        match export_track_audio(&track, &dest) {
            Ok(()) => self.toast(format!("Exported {}", dest.display())),
            Err(err) => self.toast(err),
        }
    }

    /// Write every finished track into sessions/{session name}/{track name}.wav.
    pub fn export_all_tracks(&mut self) {
        if self.projects.is_empty() {
            return;
        }
        let session = file_stem(&self.project().name);
        let tracks: Vec<Track> = self
            .project()
            .tracks
            .iter()
            .filter(|track| !track.live)
            .cloned()
            .collect();
        if tracks.is_empty() {
            self.toast("This session has no tracks to export.");
            return;
        }
        let dir = self.data_dir.join("sessions").join(&session);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.toast(err.to_string());
            return;
        }
        let mut used = std::collections::HashSet::new();
        let mut exported = 0usize;
        let mut failed = 0usize;
        for track in &tracks {
            let mut stem = file_stem(&track.name);
            let base = stem.clone();
            let mut number = 2u32;
            while !used.insert(stem.to_lowercase()) {
                stem = format!("{base} {number}");
                number += 1;
            }
            let dest = dir.join(format!("{stem}.wav"));
            match export_track_audio(track, &dest) {
                Ok(()) => exported += 1,
                Err(_) => failed += 1,
            }
        }
        self.reveal(&dir);
        if failed == 0 {
            self.toast(format!("Exported {exported} tracks to {}", dir.display()));
        } else {
            self.toast(format!("Exported {exported} tracks. {failed} could not be written."));
        }
    }

    pub fn export_stems(&mut self, id: u64) {
        let Some(track) = self.project().track(id) else {
            return;
        };
        let Some(stems) = track.stems.clone() else {
            self.toast("Separate the instruments before exporting stems.");
            return;
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        for (index, label) in analyze::STEM_LABELS.iter().enumerate() {
            let dest = dir.join(format!("{label}.wav"));
            if let Err(err) = std::fs::copy(&stems.paths[index], &dest) {
                self.toast(format!("Could not export {label}: {err}"));
                return;
            }
        }
        self.toast(format!("Exported stems to {}", dir.display()));
    }

    pub fn add_project(&mut self) {
        if matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving) {
            self.toast("Stop the recording before opening another project.");
            return;
        }
        let name = unique_name(&self.projects);
        let project = empty_project(name);
        self.settings.open_tabs.push(project.id.clone());
        self.projects.push(project);
        self.active = self.projects.len() - 1;
        self.selected = None;
        self.center = Center::Session;
        self.engine.stop_play();
        self.audition = Audition::None;
        self.dirty = true;
    }

    pub fn select_project(&mut self, index: usize) {
        if index == self.active || index >= self.projects.len() {
            return;
        }
        if matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving) {
            self.toast("Stop the recording before switching projects.");
            return;
        }
        self.engine.stop_play();
        self.audition = Audition::None;
        self.active = index;
        self.selected = self.project().tracks.first().map(|t| t.id);
        self.center = Center::Session;
        self.dirty = true;
    }

    pub fn close_tab(&mut self, index: usize) {
        let Some(id) = self.projects.get(index).map(|project| project.id.clone()) else {
            return;
        };
        if index == self.active
            && matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving)
        {
            self.toast("Stop the recording before closing this tab.");
            return;
        }
        self.settings.open_tabs.retain(|open| open != &id);
        if index == self.active {
            self.engine.stop_play();
            self.audition = Audition::None;
            self.focus_an_open_tab();
        }
        self.dirty = true;
    }

    pub fn open_session(&mut self, index: usize) {
        let Some(id) = self.projects.get(index).map(|project| project.id.clone()) else {
            return;
        };
        if !self.settings.open_tabs.iter().any(|open| open == &id) {
            self.settings.open_tabs.push(id);
            self.dirty = true;
        }
        self.select_project(index);
    }

    pub fn begin_rename_track(&mut self, id: u64) {
        let Some(track) = self.project().tracks.iter().find(|track| track.id == id) else {
            return;
        };
        let name = track.name.clone();
        let subtitle = track.subtitle.clone();
        self.rename = Some(Rename {
            target: RenameTarget::Track(id),
            name,
            subtitle,
        });
    }

    pub fn set_track_edge(&mut self, id: u64, edge: TrimEdge, seconds: f32) {
        let Some((peaks, rate, frames)) = self.track_timeline(id) else {
            return;
        };
        let Some(track) = self.project().tracks.iter().find(|track| track.id == id) else {
            return;
        };
        let Some((mut start, mut end)) = track_bounds(track) else {
            return;
        };
        let total = frames as f32 / rate.max(1) as f32;
        let seconds = seconds.clamp(0.0, total);
        match edge {
            TrimEdge::Start => start = seconds.min(end - 0.4),
            TrimEdge::End => end = seconds.max(start + 0.4),
        }
        start = start.max(0.0);
        end = end.min(total);
        if end < start + 0.4 {
            return;
        }
        let start_frame = (start * rate as f32) as u64;
        let end_frame = ((end * rate as f32) as u64).min(frames).max(start_frame + 1);
        let sliced = analyze::slice_peaks(&peaks, PEAK_HOP, rate, start as f64, end as f64);
        let duration = (end_frame - start_frame) as f32 / rate.max(1) as f32;
        let Some(track) = self.project_mut().tracks.iter_mut().find(|track| track.id == id) else {
            return;
        };
        match &mut track.source {
            TrackSource::Clip {
                start_frame: slot_start,
                end_frame: slot_end,
                ..
            }
            | TrackSource::Live {
                start_frame: slot_start,
                end_frame: slot_end,
                ..
            } => {
                *slot_start = start_frame;
                *slot_end = end_frame;
            }
            TrackSource::Demo { .. } => return,
        }
        track.duration = duration.max(0.1);
        track.peaks = sliced;
        track.playhead = track.playhead.clamp(0.0, track.duration);
        track.stems = None;
        self.dirty = true;
    }

    pub fn refit_playback(&mut self, id: u64) {
        let playing = self.engine.is_playing()
            && matches!(self.audition, Audition::Track(current) | Audition::Stems(current) if current == id);
        if !playing {
            return;
        }
        let Some(track) = self.project().tracks.iter().find(|track| track.id == id).cloned() else {
            return;
        };
        let at = track.playhead;
        self.audition = Audition::Track(id);
        self.engine.play(track_spec(&track), at);
    }

    pub fn edit_span(&mut self, id: u64) -> Option<(Vec<f32>, f32, f32, f32)> {
        let (peaks, rate, frames) = self.track_timeline(id)?;
        let (start, end) = self.project().tracks.iter().find(|track| track.id == id).and_then(track_bounds)?;
        let duration = frames as f32 / rate.max(1) as f32;
        Some((peaks, duration.max(0.1), start, end))
    }

    fn track_timeline(&mut self, id: u64) -> Option<(Vec<f32>, u32, u64)> {
        if self.projects.is_empty() {
            return None;
        }
        let project = self.project();
        let track = project.tracks.iter().find(|track| track.id == id)?;
        match &track.source {
            TrackSource::Demo { .. } => None,
            TrackSource::Live { sample_rate, .. } => {
                if project.session_peaks.is_empty() {
                    return None;
                }
                let rate = (*sample_rate).max(1);
                let frames = (project.session_seconds * rate as f32).max(1.0) as u64;
                Some((project.session_peaks.clone(), rate, frames))
            }
            TrackSource::Clip {
                path,
                sample_rate,
                ..
            } => {
                let on_session = matches!(project.session, SessionSource::Take { recording_id } if track.recording_id == Some(recording_id))
                    && !project.session_peaks.is_empty();
                if on_session {
                    let rate = (*sample_rate).max(1);
                    let frames = (project.session_seconds * rate as f32).max(1.0) as u64;
                    return Some((project.session_peaks.clone(), rate, frames));
                }
                let path = path.clone();
                if self.clip_scan.as_ref().is_some_and(|scan| scan.path == path) {
                    let scan = self.clip_scan.as_ref()?;
                    return Some((scan.peaks.clone(), scan.rate, scan.frames));
                }
                let info = wavio::scan(&path, PEAK_HOP).ok()?;
                self.clip_scan = Some(ClipScan {
                    path,
                    rate: info.rate,
                    frames: info.frames,
                    peaks: info.peaks.clone(),
                });
                Some((info.peaks, info.rate, info.frames))
            }
        }
    }

    pub fn begin_rename_project(&mut self, index: usize) {
        if self.active != index {
            self.select_project(index);
            if self.active != index {
                return;
            }
        }
        let name = self.project().name.clone();
        self.rename = Some(Rename {
            target: RenameTarget::Project,
            name,
            subtitle: String::new(),
        });
    }

    pub fn delete_project(&mut self, index: usize) {
        if index == self.active
            && matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving)
        {
            self.toast("Stop the recording before deleting this session.");
            return;
        }
        self.confirm = Some(Confirm::DeleteProject(index));
    }

    fn focus_an_open_tab(&mut self) {
        let Some(index) = self.settings.open_tabs.iter().find_map(|id| {
            self.projects.iter().position(|project| &project.id == id)
        }) else {
            self.selected = None;
            self.center = Center::Session;
            return;
        };
        self.active = index;
        self.selected = self.project().tracks.first().map(|track| track.id);
        self.center = Center::Session;
    }

    pub fn confirm_pending(&mut self) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        match confirm {
            Confirm::DeleteProject(index) => {
                if let Some(project) = self.projects.get(index) {
                    let id = project.id.clone();
                    let _ = persist::delete_project_files(&self.data_dir, project);
                    self.settings.open_tabs.retain(|open| open != &id);
                }
                if index < self.projects.len() {
                    self.projects.remove(index);
                }
                if self.active > index {
                    self.active -= 1;
                }
                if self.projects.is_empty() {
                    self.active = 0;
                    self.selected = None;
                    self.center = Center::Session;
                } else if !self.tab_open() {
                    self.focus_an_open_tab();
                } else {
                    self.selected = self.project().tracks.first().map(|track| track.id);
                    self.center = Center::Session;
                }
                self.dirty = true;
            }
            Confirm::DeleteTrack(id) => {
                self.project_mut().tracks.retain(|t| t.id != id);
                if self.selected == Some(id) {
                    self.selected = None;
                    self.center = Center::Session;
                }
                self.dirty = true;
            }
            Confirm::DeleteRecording(id) => {
                let path = self
                    .project()
                    .recordings
                    .iter()
                    .find(|r| r.id == id)
                    .map(|r| r.path.clone());
                self.project_mut().recordings.retain(|r| r.id != id);
                self.project_mut().tracks.retain(|t| t.recording_id != Some(id));
                if let Some(path) = path {
                    let _ = std::fs::remove_file(path);
                }
                self.dirty = true;
            }
        }
    }

    pub fn set_accent(&mut self, rgb: [u8; 3]) {
        self.settings.accent = rgb;
        self.dirty = true;
    }

    pub fn set_buffer(&mut self, size: u32) {
        if matches!(self.rec_state, RecState::Recording | RecState::Paused) {
            self.toast("Stop the recording before changing the buffer.");
            return;
        }
        self.settings.buffer_size = size;
        self.engine.set_buffer(size);
        self.dirty = true;
    }

    pub fn choose_input(&mut self, name: String) {
        if matches!(self.rec_state, RecState::Recording | RecState::Paused) {
            self.toast("Stop the recording before changing devices.");
            return;
        }
        self.settings.input_device = name.clone();
        self.engine.set_input(name);
        self.dirty = true;
    }

    pub fn choose_output(&mut self, name: String) {
        if matches!(self.rec_state, RecState::Recording | RecState::Paused) {
            self.toast("Stop the recording before changing devices.");
            return;
        }
        self.settings.output_device = name.clone();
        self.engine.set_output(name);
        self.dirty = true;
    }

    pub fn reveal(&self, path: &std::path::Path) {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("explorer").arg(target).spawn();
    }

    pub fn persist(&mut self) {
        if let Err(err) = persist::save_settings(&self.data_dir, &self.settings) {
            self.toast(err);
            return;
        }
        for project in &self.projects {
            if let Err(err) = persist::save_project(&self.data_dir, project) {
                self.toast(err);
                return;
            }
        }
        self.dirty = false;
        self.save_accum = 0.0;
    }

    pub fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.nav != crate::model::Nav::Hotkeys {
            self.capturing_hotkey = None;
        }
        if self.capturing_hotkey.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (pause, record, close, stop, save) = ctx.input(|input| {
            (
                self.settings.hotkeys.pause.pressed(input),
                self.settings.hotkeys.record.pressed(input),
                self.settings.hotkeys.close.pressed(input),
                self.settings.hotkeys.stop.pressed(input),
                self.settings.hotkeys.save.pressed(input),
            )
        });
        if pause {
            self.toggle_pause();
        }
        if record {
            self.toggle_record();
        }
        if close {
            self.popup = None;
            self.popup_pos = None;
            self.confirm = None;
            self.rename = None;
        }
        if stop {
            self.stop_all();
        }
        if save {
            self.persist();
            self.toast("Project saved.");
        }
    }

    pub fn assign_hotkey(&mut self, action: crate::model::HotkeyAction, hotkey: crate::model::Hotkey) {
        if let Some(other) = self.settings.hotkeys.taken_by(&hotkey, action) {
            self.toast(format!("{} is already {}.", hotkey.label(), other.label()));
            return;
        }
        self.settings.hotkeys.set(action, hotkey);
        self.capturing_hotkey = None;
        self.dirty = true;
        if let Err(err) = persist::save_settings(&self.data_dir, &self.settings) {
            self.toast(err);
        }
    }

    pub fn reset_hotkeys(&mut self) {
        self.settings.hotkeys = crate::model::HotkeyMap::default();
        self.capturing_hotkey = None;
        self.dirty = true;
        if let Err(err) = persist::save_settings(&self.data_dir, &self.settings) {
            self.toast(err);
        } else {
            self.toast("Hotkeys reset.");
        }
    }

    fn view_matches_audition(&self) -> bool {
        match (self.center, self.audition) {
            (Center::Session, Audition::Session) => true,
            (Center::Track(a), Audition::Track(b)) => a == b,
            (Center::Stems(a), Audition::Stems(b)) => a == b,
            (Center::Edit(a), Audition::Edit(b)) => a == b,
            _ => false,
        }
    }

    fn write_playhead(&mut self, pos: f32) {
        if self.projects.is_empty() {
            return;
        }
        match self.audition {
            Audition::Session => self.project_mut().session_playhead = pos,
            Audition::Track(id) | Audition::Stems(id) => {
                if let Some(track) = self.project_mut().track_mut(id) {
                    track.playhead = pos;
                }
            }
            Audition::Edit(_) => self.edit_playhead = pos,
            Audition::Recording(id) => {
                if let Some(rec) = self
                    .project_mut()
                    .recordings
                    .iter_mut()
                    .find(|rec| rec.id == id)
                {
                    rec.playhead = pos;
                }
            }
            Audition::None => {}
        }
    }

    fn sync_fx(&mut self) {
        let duck = if self.engine.is_recording() && self.engine.is_playing() {
            0.28
        } else {
            1.0
        };
        let fx = fx_from(&self.settings, duck);
        if fx != self.last_fx {
            self.engine.set_fx(fx);
            self.last_fx = fx;
        }
        if let Audition::Stems(id) = self.audition {
            if let Some(gains) = self
                .project()
                .track(id)
                .and_then(|t| t.stems.as_ref())
                .map(|s| s.effective_gains())
            {
                if gains != self.last_gains {
                    self.engine.set_stem_gains(gains);
                    self.last_gains = gains;
                }
            }
        }
    }

    fn finish_take(&mut self, done: FinishedTake) {
        self.rec_state = RecState::Idle;
        if let Some(err) = done.error {
            self.toast(err);
        }
        let peaks = if done.peaks.is_empty() {
            self.project().session_peaks.clone()
        } else {
            done.peaks
        };
        let number = self.project().recordings.len() + 1;
        let id = self.live_token;
        self.cut_recording(id, done.path, peaks, done.rate, done.frames, format!("Take {number}"), true);
    }

    /// Split a recording into tracks with the song finder and keep the whole file.
    fn cut_recording(
        &mut self,
        rec_id: u64,
        path: PathBuf,
        peaks: Vec<f32>,
        rate: u32,
        frames: u64,
        name: String,
        replace_live: bool,
    ) {
        let rate = rate.max(1);
        let seconds = frames as f32 / rate as f32;
        let split = analyze::find_segments(
            &peaks,
            PEAK_HOP,
            rate,
            self.settings.min_song_secs,
            self.settings.gap_secs,
        );
        {
            let project = self.project_mut();
            if replace_live {
                project.tracks.retain(|track| track.recording_id != Some(rec_id));
            }
            project.session_peaks = peaks.clone();
            project.session_seconds = seconds.max(0.1);
            project.session_playhead = 0.0;
            project.session = SessionSource::Take {
                recording_id: rec_id,
            };
        }
        let mut kept = 0usize;
        let songs = split.songs.clone();
        for (start, end) in &songs {
            let start_frame = (*start * rate as f64) as u64;
            let end_frame = ((*end * rate as f64) as u64).min(frames);
            if end_frame <= start_frame {
                continue;
            }
            let id = model::next_id();
            let number = self.project().tracks.len() + 1;
            let duration = (end_frame - start_frame) as f32 / rate as f32;
            self.project_mut().tracks.push(Track {
                id,
                name: format!("Track {number}"),
                subtitle: "Detecting…".into(),
                duration,
                peaks: analyze::slice_peaks(&peaks, PEAK_HOP, rate, *start, *end),
                initial: "T".into(),
                hue: (number as f32 * 0.17) % 1.0,
                ready: false,
                playhead: 0.0,
                source: TrackSource::Clip {
                    path: path.clone(),
                    start_frame,
                    end_frame,
                    sample_rate: rate,
                },
                stems: None,
                name_locked: false,
                live: false,
                recording_id: Some(rec_id),
            });
            kept += 1;
            self.spawn_analysis(id, path.clone(), start_frame, end_frame, rate);
        }
        if kept == 0 && frames > rate as u64 / 2 {
            let id = model::next_id();
            self.project_mut().tracks.push(Track {
                id,
                name: "Take".into(),
                subtitle: "Full recording".into(),
                duration: seconds,
                peaks: peaks.clone(),
                initial: "T".into(),
                hue: 0.62,
                ready: true,
                playhead: 0.0,
                source: TrackSource::Clip {
                    path: path.clone(),
                    start_frame: 0,
                    end_frame: frames,
                    sample_rate: rate,
                },
                stems: None,
                name_locked: true,
                live: false,
                recording_id: Some(rec_id),
            });
            kept = 1;
        }
        self.project_mut().recordings.push(Recording {
            id: rec_id,
            name,
            path,
            sample_rate: rate,
            frames,
            peaks,
            kept,
            skipped: split.skipped,
            playhead: 0.0,
        });
        self.center = Center::Session;
        self.dirty = true;
        self.toast(format!(
            "Saved {kept} song{} · skipped {} short or quiet section{}",
            if kept == 1 { "" } else { "s" },
            split.skipped,
            if split.skipped == 1 { "" } else { "s" }
        ));
    }

    fn refresh_live_segments(&mut self) {
        let rate = self.engine.input_rate().max(1);
        let peaks = self.project().session_peaks.clone();
        let now = self.engine.recorded_frames() as f64 / rate as f64;
        let split = analyze::find_segments(
            &peaks,
            PEAK_HOP,
            rate,
            self.settings.min_song_secs,
            self.settings.gap_secs,
        );
        let gap = self.settings.gap_secs as f64;
        let closed: Vec<(f64, f64)> = split
            .songs
            .into_iter()
            .filter(|(_, end)| now - *end >= gap * 0.85)
            .collect();
        let token = self.live_token;
        let path_rate = rate;
        self.project_mut().tracks.retain(|track| {
            if !(track.live && track.recording_id == Some(token)) {
                return true;
            }
            let TrackSource::Live { start_frame, .. } = track.source else {
                return false;
            };
            closed.iter().any(|(start, _)| {
                let existing = start_frame as f64 / path_rate as f64;
                (existing - *start).abs() < 1.0
            })
        });
        for (start, end) in closed {
            let start_frame = (start * rate as f64) as u64;
            let end_frame = (end * rate as f64) as u64;
            let project = self.project_mut();
            if let Some(track) = project.tracks.iter_mut().find(|track| {
                track.live && track.recording_id == Some(token) && matches!(
                    track.source,
                    TrackSource::Live { start_frame: got, .. } if got.abs_diff(start_frame) < rate as u64
                )
            }) {
                track.duration = (end - start) as f32;
                track.peaks = analyze::slice_peaks(&peaks, PEAK_HOP, rate, start, end);
                if let TrackSource::Live { end_frame: slot, .. } = &mut track.source {
                    *slot = end_frame;
                }
            } else {
                let number = project.tracks.len() + 1;
                let id = model::next_id();
                project.tracks.push(Track {
                    id,
                    name: format!("Track {number}"),
                    subtitle: "Live segment".into(),
                    duration: (end - start) as f32,
                    peaks: analyze::slice_peaks(&peaks, PEAK_HOP, rate, start, end),
                    initial: "L".into(),
                    hue: 0.78,
                    ready: false,
                    playhead: 0.0,
                    source: TrackSource::Live {
                        start_frame,
                        end_frame,
                        sample_rate: rate,
                    },
                    stems: None,
                    name_locked: false,
                    live: true,
                    recording_id: Some(token),
                });
            }
        }
    }

    fn spawn_analysis(&self, id: u64, path: PathBuf, start: u64, end: u64, rate: u32) {
        let tx = self.analysis_tx.clone();
        std::thread::spawn(move || {
            let frames = (end - start).min(rate as u64 * 20);
            let msg = match wavio::read_mono(&path, start, frames) {
                Ok((mono, file_rate)) => AnalysisMsg {
                    track_id: id,
                    musical: analyze::is_musical(&mono, file_rate),
                    tempo: analyze::estimate_tempo(&mono, file_rate),
                    key: analyze::estimate_key(&mono, file_rate),
                },
                Err(_) => AnalysisMsg {
                    track_id: id,
                    musical: true,
                    tempo: None,
                    key: None,
                },
            };
            let _ = tx.send(msg);
        });
    }

    fn apply_analysis(&mut self, msg: AnalysisMsg) {
        let mut recording_id = None;
        let mut duration = 0.0;
        let found = self.projects.iter().enumerate().find_map(|(pi, project)| {
            project
                .tracks
                .iter()
                .position(|t| t.id == msg.track_id)
                .map(|ti| (pi, ti))
        });
        let Some((pi, ti)) = found else {
            return;
        };
        {
            let track = &self.projects[pi].tracks[ti];
            recording_id = track.recording_id;
            duration = track.duration;
        }
        if !msg.musical && duration < 20.0 {
            self.projects[pi].tracks.remove(ti);
            if let Some(id) = recording_id {
                if let Some(rec) = self.projects[pi].recordings.iter_mut().find(|r| r.id == id) {
                    rec.kept = rec.kept.saturating_sub(1);
                    rec.skipped += 1;
                }
            }
            self.dirty = true;
            return;
        }
        let track = &mut self.projects[pi].tracks[ti];
        track.ready = true;
        track.subtitle = match (&msg.key, msg.tempo) {
            (Some(key), Some(bpm)) => format!("{key} · {bpm:.0} bpm"),
            (Some(key), None) => key.clone(),
            (None, Some(bpm)) => format!("{bpm:.0} bpm"),
            (None, None) => "Recorded".into(),
        };
        self.dirty = true;
    }

    fn apply_stems(&mut self, msg: StemMsg) {
        self.separating = None;
        match msg.result {
            Ok(stems) => {
                let duration = stems.frames as f32 / stems.rate.max(1) as f32;
                for project in &mut self.projects {
                    if let Some(track) = project.track_mut(msg.track_id) {
                        track.ready = true;
                        track.stems = Some(StemSet {
                            rate: stems.rate,
                            duration,
                            paths: stems.paths,
                            peaks: stems.peaks,
                            gain: [1.0; 4],
                            mute: [false; 4],
                            solo: [false; 4],
                        });
                        self.center = Center::Stems(msg.track_id);
                        self.dirty = true;
                        self.toast("Stems are ready. Drums follow the attacks, bass keeps the low notes, and vocals stay centered.");
                        return;
                    }
                }
            }
            Err(err) => {
                for project in &mut self.projects {
                    if let Some(track) = project.track_mut(msg.track_id) {
                        track.ready = true;
                    }
                }
                self.toast(err);
            }
        }
    }
}

impl GainApp {
    fn sync_brand(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.icon_accent == Some(self.settings.accent) {
            return;
        }
        let (rgba, width, height) = crate::logo::waveform(self.settings.accent);
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(
            egui::IconData {
                rgba: rgba.clone(),
                width,
                height,
            },
        ))));
        #[cfg(windows)]
        {
            if let Some(tray) = &self.tray {
                tray.set_icon(&rgba, width, height);
            } else if !self.tray_failed {
                match crate::tray::TrayLogo::install(frame, &rgba, width, height) {
                    Some(tray) => self.tray = Some(tray),
                    None => self.tray_failed = true,
                }
            }
        }
        #[cfg(not(windows))]
        let _ = frame;
        self.icon_accent = Some(self.settings.accent);
    }
}

impl eframe::App for GainApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.visuals_accent != self.settings.accent {
            theme::install_visuals(ui.ctx(), self.settings.accent);
            self.visuals_accent = self.settings.accent;
        }
        self.sync_brand(ui.ctx(), frame);
        self.handle_keys(ui.ctx());
        crate::ui::render(self, ui);
        self.popup_just_opened = false;
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        let busy = self.engine.is_playing()
            || self.engine.is_recording()
            || self.separating.is_some()
            || self.toast.is_some();
        ctx.request_repaint_after(Duration::from_millis(if busy { 16 } else { 66 }));
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.persist();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::clear_rgba()
    }
}

fn fx_from(settings: &Settings, duck: f32) -> FxParams {
    FxParams {
        monitor: settings.monitor_gain,
        playback: settings.playback_gain,
        duck,
        highpass: settings.highpass_hz,
        compress: settings.compressor,
    }
}

fn follow(shown: &mut f32, target: f32) {
    if target > *shown {
        *shown = target;
    } else {
        *shown *= 0.86;
        if *shown < target {
            *shown = target;
        }
    }
}

fn track_bounds(track: &Track) -> Option<(f32, f32)> {
    let (start, end, rate) = match &track.source {
        TrackSource::Clip {
            start_frame,
            end_frame,
            sample_rate,
            ..
        }
        | TrackSource::Live {
            start_frame,
            end_frame,
            sample_rate,
        } => (*start_frame, *end_frame, *sample_rate),
        TrackSource::Demo { .. } => return None,
    };
    let rate = rate.max(1) as f32;
    Some((start as f32 / rate, end as f32 / rate))
}

fn track_spec(track: &Track) -> PlaySpec {
    match &track.source {
        TrackSource::Demo { seed, kind } => PlaySpec {
            duration: track.duration.max(0.1),
            kind: PlayKind::Demo {
                kind: *kind,
                seed: *seed,
            },
        },
        TrackSource::Clip {
            path,
            start_frame,
            end_frame,
            sample_rate,
        } => PlaySpec {
            duration: track.duration.max(0.1),
            kind: PlayKind::File {
                path: path.clone(),
                start_frame: *start_frame,
                end_frame: *end_frame,
                rate: *sample_rate,
            },
        },
        TrackSource::Live {
            start_frame,
            end_frame,
            sample_rate,
        } => PlaySpec {
            duration: ((*end_frame - *start_frame) as f32 / (*sample_rate).max(1) as f32).max(0.1),
            kind: PlayKind::Live {
                start_frame: *start_frame,
                rate: *sample_rate,
            },
        },
    }
}

fn separate_track(track: &Track, dir: &std::path::Path) -> Result<analyze::Stems, String> {
    match &track.source {
        TrackSource::Clip {
            path,
            start_frame,
            end_frame,
            ..
        } => analyze::separate_to_dir(path, *start_frame, *end_frame, dir),
        TrackSource::Live { .. } => {
            Err("Stop the recording before separating a live segment.".into())
        }
        TrackSource::Demo { seed, kind } => {
            let seconds = track.duration.min(240.0);
            let samples = demo::render(*kind, *seed, 0.0, seconds, 48_000);
            let path = dir.join("source.wav");
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            wavio::write_stereo_file(&path, &samples, 48_000)?;
            let frames = samples.len() as u64 / 2;
            analyze::separate_to_dir(&path, 0, frames, dir)
        }
    }
}

fn export_track_audio(track: &Track, dest: &std::path::Path) -> Result<(), String> {
    match &track.source {
        TrackSource::Demo { seed, kind } => {
            let samples = demo::render(*kind, *seed, 0.0, track.duration.min(240.0), 48_000);
            wavio::write_stereo_file(dest, &samples, 48_000)
        }
        TrackSource::Clip {
            path,
            start_frame,
            end_frame,
            sample_rate,
        } => {
            let (samples, rate) =
                wavio::read_stereo(path, *start_frame, end_frame.saturating_sub(*start_frame))?;
            wavio::write_stereo_file(dest, &samples, rate.max(*sample_rate))
        }
        TrackSource::Live { .. } => Err("Stop the recording before exporting this segment.".into()),
    }
}

fn empty_project(name: String) -> Project {
    Project {
        id: format!("{:x}", model::next_id()),
        name,
        tracks: Vec::new(),
        recordings: Vec::new(),
        session_peaks: Vec::new(),
        session_seconds: 30.0,
        session_playhead: 0.0,
        session: SessionSource::Empty,
    }
}

fn unique_name(projects: &[Project]) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            "New Session".to_string()
        } else {
            format!("New Session {n}")
        };
        if projects.iter().all(|p| p.name != name) {
            return name;
        }
        n += 1;
    }
}

fn file_stem(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control() {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "track".into()
    } else {
        trimmed.to_string()
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if ch == ' ' || ch == '-' {
            out.push('_');
        }
    }
    if out.is_empty() {
        "track".into()
    } else {
        out
    }
}

pub fn track_total_label(project: &Project) -> String {
    format!(
        "{} tracks · {} total",
        project.tracks.len(),
        fmt_mmss(project.total_seconds())
    )
}
