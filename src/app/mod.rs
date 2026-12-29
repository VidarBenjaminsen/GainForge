//! Application state: projects, transport, and the bridge to the audio engine.

mod edit;
mod keys;
mod library;
mod transport;
mod types;

pub use types::*;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use crate::analyze::{self, PEAK_HOP};
use crate::audio::{Engine, FinishedTake, FxParams, PlayKind, PlaySpec};
use crate::demo;
use crate::model::{
    self, fmt_mmss, Nav, Project, Recording, SessionSource, Settings, StemSet, Track, TrackSource,
};
use crate::persist;
use crate::wavio;

const WAVE_COLUMNS: usize = 2400;

struct WaveDetail {
    path: PathBuf,
    start_frame: u64,
    frames: u64,
    columns: usize,
    peaks: Vec<f32>,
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

enum UpdateMsg {
    Checked {
        manual: bool,
        result: Result<crate::update::Release, String>,
    },
    Downloaded {
        version: String,
        result: Result<PathBuf, String>,
    },
}

enum AddMsg {
    Ready {
        project_id: String,
        rec_id: u64,
        path: PathBuf,
        name: String,
        peaks: Vec<f32>,
        rate: u32,
        frames: u64,
        split: analyze::Split,
    },
    Failed {
        path: PathBuf,
        error: String,
    },
}


pub struct GainApp {
    pub engine: Engine,
    pub settings: Settings,
    pub projects: Vec<Project>,
    pub active: usize,
    pub nav: Nav,
    pub settings_tab: SettingsTab,
    pub selected: Option<u64>,
    pub center: Center,
    pub audition: Audition,
    pub popup: Option<Popup>,
    pub popup_just_opened: bool,
    pub popup_pos: Option<(f32, f32)>,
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
    pub adding_recording: Option<AddingRecording>,
    pub update: UpdateStatus,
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
    add_tx: Sender<AddMsg>,
    add_rx: Receiver<AddMsg>,
    update_tx: Sender<UpdateMsg>,
    update_rx: Receiver<UpdateMsg>,
    clip_scan: Option<ClipScan>,
    wave_detail: Option<WaveDetail>,
    pub trim: Option<(u64, TrimEdge)>,
    pub edit_press: Option<f32>,
    pub edit_dragged: bool,
    pub edit_pan_x: Option<f32>,
    pub edit_playhead: f32,
    /// Visible slice of the edit waveform, in seconds: origin and width. Width 0 shows the whole recording.
    pub edit_view: (f32, f32),
    /// Visible slice of the session or track waveform. Width 0 shows the whole wave.
    pub wave_view: (f32, f32),
    pub capturing_hotkey: Option<crate::model::HotkeyAction>,
}

impl GainApp {
    pub fn new() -> Self {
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
        let engine = Engine::start();
        engine.set_buffer(settings.buffer_size);
        settings.input_device = crate::audio::normalize_input_device(settings.input_device);
        if !settings.input_device.is_empty() {
            engine.set_input(settings.input_device.clone());
        }
        if !settings.output_device.is_empty() {
            engine.set_output(settings.output_device.clone());
        }
        engine.set_fx(fx_from(&settings, 1.0));
        let (analysis_tx, analysis_rx) = mpsc::channel();
        let (stem_tx, stem_rx) = mpsc::channel();
        let (add_tx, add_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let selected = projects.get(active).and_then(|p| p.tracks.first().map(|t| t.id));
        let mut app = Self {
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
            settings_tab: SettingsTab::General,
            selected,
            center: selected.map(Center::Track).unwrap_or(Center::Session),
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
            adding_recording: None,
            update: UpdateStatus::Idle,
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
            add_tx,
            add_rx,
            update_tx,
            update_rx,
            clip_scan: None,
            wave_detail: None,
            trim: None,
            edit_press: None,
            edit_dragged: false,
            edit_pan_x: None,
            edit_playhead: 0.0,
            edit_view: (0.0, 0.0),
            wave_view: (0.0, 0.0),
            capturing_hotkey: None,
        };
        app.check_for_updates(false);
        app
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

    pub fn poll(&mut self, now: f64) {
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
            let follow_head = matches!(self.center, Center::Session)
                && (self.audition == Audition::Session || self.audition == Audition::None)
                && !self.engine.is_playing();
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
        if !self.projects.is_empty()
            && (self.engine.is_playing() || self.rec_state == RecState::Recording)
        {
            self.follow_wave();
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
        while let Ok(msg) = self.add_rx.try_recv() {
            self.apply_added_recording(msg);
        }
        while let Ok(msg) = self.update_rx.try_recv() {
            self.apply_update(msg);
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

    pub fn open_popup(&mut self, popup: Popup, pos: (f32, f32)) {
        if self.popup == Some(popup) {
            self.close_popup();
            return;
        }
        self.popup = Some(popup);
        self.popup_pos = Some(pos);
        self.popup_just_opened = true;
    }

    pub fn close_popup(&mut self) {
        self.popup = None;
        self.popup_pos = None;
    }

    pub fn open_track_menu(&mut self, id: u64, pos: (f32, f32)) {
        let popup = Popup::Track(id);
        if self.popup == Some(popup) {
            self.close_popup();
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

    pub(super) fn view_matches_audition(&self) -> bool {
        match (self.center, self.audition) {
            (Center::Session, Audition::Session) => true,
            (Center::Track(a), Audition::Track(b)) => a == b,
            (Center::Stems(a), Audition::Stems(b)) => a == b,
            (Center::Edit(a), Audition::Edit(b)) => a == b,
            _ => false,
        }
    }

    pub fn wave_duration(&self) -> f32 {
        match self.center {
            Center::Track(id) | Center::Stems(id) | Center::Edit(id) => self
                .project()
                .track(id)
                .map(|track| track.duration)
                .unwrap_or(0.1),
            _ => self.project().session_seconds,
        }
        .max(0.1)
    }

    pub fn wave_playhead(&self) -> f32 {
        match self.center {
            Center::Track(id) | Center::Stems(id) => self
                .project()
                .track(id)
                .map(|track| track.playhead)
                .unwrap_or(0.0),
            Center::Edit(_) => self.edit_playhead,
            _ => self.project().session_playhead,
        }
    }

    pub fn wave_window(&self, duration: f32) -> (f32, f32) {
        let duration = duration.max(0.1);
        if self.wave_view.1 <= 0.05 {
            (0.0, duration)
        } else {
            let span = self.wave_view.1.clamp(0.25, duration);
            let start = self.wave_view.0.clamp(0.0, (duration - span).max(0.0));
            (start, span)
        }
    }

    pub fn fit_wave(&mut self) {
        self.wave_view = (0.0, 0.0);
    }

    pub fn zoom_wave(&mut self, duration: f32, factor: f32, anchor: f32) {
        let duration = duration.max(0.1);
        let (start, span) = self.wave_window(duration);
        let anchor = anchor.clamp(start, start + span);
        let next = (span * factor).clamp(0.25, duration);
        let next_start =
            (anchor - (anchor - start) * (next / span.max(0.001))).clamp(0.0, (duration - next).max(0.0));
        self.wave_view = if next >= duration - 0.05 {
            (0.0, 0.0)
        } else {
            (next_start, next)
        };
    }

    pub fn pan_wave(&mut self, duration: f32, delta: f32) {
        let duration = duration.max(0.1);
        let (start, span) = self.wave_window(duration);
        if span >= duration - 0.05 {
            return;
        }
        let next = (start + delta).clamp(0.0, (duration - span).max(0.0));
        self.wave_view = (next, span);
    }

    /// When the zoomed view has fewer stored peaks than columns, read the
    /// recording and build one peak per column so the wave stays sharp.
    pub fn zoom_wave_peaks(
        &mut self,
        view_start: f32,
        view_span: f32,
        duration: f32,
        stored_len: usize,
    ) -> Option<Vec<f32>> {
        let duration = duration.max(0.001);
        if view_span >= duration - 0.02 || stored_len == 0 {
            return None;
        }
        let visible = ((stored_len as f32) * view_span / duration).ceil() as usize;
        if visible >= WAVE_COLUMNS {
            return None;
        }
        let (path, rate, origin, available, _) = self.wave_audio()?;
        let rate_f = rate.max(1) as f32;
        let start_frame = origin.saturating_add((view_start.max(0.0) * rate_f) as u64);
        let frames = ((view_span.max(0.001) * rate_f).ceil() as u64).max(1);
        let frames = if available > 0 {
            let end = origin.saturating_add(available);
            frames.min(end.saturating_sub(start_frame)).max(1)
        } else {
            frames
        };
        if let Some(detail) = &self.wave_detail {
            if detail.path == path
                && detail.start_frame == start_frame
                && detail.frames == frames
                && detail.columns == WAVE_COLUMNS
            {
                return Some(detail.peaks.clone());
            }
        }
        let peaks = wavio::column_peaks(&path, start_frame, frames, WAVE_COLUMNS).ok()?;
        self.wave_detail = Some(WaveDetail {
            path,
            start_frame,
            frames,
            columns: WAVE_COLUMNS,
            peaks: peaks.clone(),
        });
        Some(peaks)
    }

    fn wave_audio(&self) -> Option<(PathBuf, u32, u64, u64, bool)> {
        if self.projects.is_empty() {
            return None;
        }
        let project = self.project();
        match self.center {
            Center::Track(id) | Center::Stems(id) => {
                let track = project.track(id)?;
                match &track.source {
                    TrackSource::Clip {
                        path,
                        start_frame,
                        end_frame,
                        sample_rate,
                    } => Some((
                        path.clone(),
                        (*sample_rate).max(1),
                        *start_frame,
                        end_frame.saturating_sub(*start_frame),
                        true,
                    )),
                    TrackSource::Live {
                        start_frame,
                        end_frame,
                        sample_rate,
                    } if !self.live_path.as_os_str().is_empty() => Some((
                        self.live_path.clone(),
                        (*sample_rate).max(1),
                        *start_frame,
                        end_frame.saturating_sub(*start_frame),
                        true,
                    )),
                    _ => None,
                }
            }
            Center::Edit(id) => {
                let track = project.track(id)?;
                match &track.source {
                    TrackSource::Clip {
                        path, sample_rate, ..
                    } => Some((path.clone(), (*sample_rate).max(1), 0, 0, false)),
                    TrackSource::Live { sample_rate, .. }
                        if !self.live_path.as_os_str().is_empty() =>
                    {
                        Some((self.live_path.clone(), (*sample_rate).max(1), 0, 0, false))
                    }
                    _ => None,
                }
            }
            Center::Session => {
                if matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving)
                    && !self.live_path.as_os_str().is_empty()
                {
                    let rate = self.engine.input_rate().max(1);
                    return Some((self.live_path.clone(), rate, 0, 0, false));
                }
                let SessionSource::Take { recording_id } = project.session else {
                    return None;
                };
                let recording = project
                    .recordings
                    .iter()
                    .find(|recording| recording.id == recording_id)?;
                Some((
                    recording.path.clone(),
                    recording.sample_rate.max(1),
                    0,
                    recording.frames,
                    false,
                ))
            }
        }
    }

    fn follow_wave(&mut self) {
        if let Center::Edit(id) = self.center {
            if self.edit_view.1 <= 0.05 {
                return;
            }
            let Some((_, duration, _, _)) = self.edit_span(id) else {
                return;
            };
            let playhead = self.edit_playhead;
            let span = self.edit_view.1.clamp(0.4, duration.max(0.4));
            let start = self.edit_view.0.clamp(0.0, (duration - span).max(0.0));
            if playhead >= start && playhead <= start + span {
                return;
            }
            let next = (playhead - span * 0.12).clamp(0.0, (duration - span).max(0.0));
            self.edit_view = (next, span);
            return;
        }
        if self.wave_view.1 <= 0.05 {
            return;
        }
        if !matches!(self.center, Center::Session | Center::Track(_)) {
            return;
        }
        let duration = self.wave_duration();
        let playhead = self.wave_playhead();
        let (start, span) = self.wave_window(duration);
        if playhead >= start && playhead <= start + span {
            return;
        }
        let next = (playhead - span * 0.12).clamp(0.0, (duration - span).max(0.0));
        self.wave_view = (next, span);
    }

    pub(super) fn write_playhead(&mut self, pos: f32) {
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
        let mut split = analyze::find_segments(
            &peaks,
            PEAK_HOP,
            done.rate.max(1),
            self.settings.min_song_secs,
            self.settings.gap_secs,
        );
        if let Ok((mono, file_rate)) = wavio::read_mono(&done.path, 0, done.frames) {
            split = analyze::refine_split_with_audio(
                split,
                &mono,
                file_rate.max(done.rate).max(1),
                self.settings.min_song_secs,
            );
        }
        let index = self.active.min(self.projects.len().saturating_sub(1));
        self.cut_recording(
            index,
            id,
            done.path,
            peaks,
            done.rate,
            done.frames,
            format!("Take {number}"),
            true,
            split,
            true,
        );
    }

    /// Split a recording into tracks with the song finder and keep the whole file.
    fn cut_recording(
        &mut self,
        index: usize,
        rec_id: u64,
        path: PathBuf,
        peaks: Vec<f32>,
        rate: u32,
        frames: u64,
        name: String,
        replace_live: bool,
        split: analyze::Split,
        focus: bool,
    ) {
        if index >= self.projects.len() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        let rate = rate.max(1);
        let seconds = frames as f32 / rate as f32;
        {
            let project = &mut self.projects[index];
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
            let number = self.projects[index].tracks.len() + 1;
            let duration = (end_frame - start_frame) as f32 / rate as f32;
            self.projects[index].tracks.push(Track {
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
            self.projects[index].tracks.push(Track {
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
        self.projects[index].recordings.push(Recording {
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
        if focus && index == self.active {
            self.selected = self.project().tracks.first().map(|track| track.id);
            self.show_tracks();
            self.nav = Nav::Tracks;
        }
        self.dirty = true;
        self.toast(format!(
            "Saved {kept} song{} · skipped {} short or quiet section{}",
            if kept == 1 { "" } else { "s" },
            split.skipped,
            if split.skipped == 1 { "" } else { "s" }
        ));
    }

    fn apply_added_recording(&mut self, msg: AddMsg) {
        self.adding_recording = None;
        match msg {
            AddMsg::Failed { path, error } => {
                let _ = std::fs::remove_file(&path);
                self.toast(error);
            }
            AddMsg::Ready {
                project_id,
                rec_id,
                path,
                name,
                peaks,
                rate,
                frames,
                split,
            } => {
                let Some(index) = self.projects.iter().position(|project| project.id == project_id)
                else {
                    let _ = std::fs::remove_file(&path);
                    self.toast("That session was closed before the recording finished.");
                    return;
                };
                self.cut_recording(
                    index, rec_id, path, peaks, rate, frames, name, false, split, true,
                );
            }
        }
    }

    pub fn check_for_updates(&mut self, manual: bool) {
        if matches!(
            self.update,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            if manual {
                self.toast("An update check is already running.");
            }
            return;
        }
        self.update = UpdateStatus::Checking;
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let result = crate::update::check_latest();
            let _ = tx.send(UpdateMsg::Checked { manual, result });
        });
    }

    pub fn request_update_install(&mut self) {
        if matches!(
            self.rec_state,
            RecState::Recording | RecState::Paused | RecState::Saving
        ) {
            self.toast("Stop the recording before installing an update.");
            return;
        }
        if !matches!(self.update, UpdateStatus::Available { .. }) {
            self.toast("Check for updates first.");
            return;
        }
        self.confirm = Some(Confirm::InstallUpdate);
    }

    /// Start the available update from the notice bar.
    pub fn update_now(&mut self) {
        if matches!(
            self.rec_state,
            RecState::Recording | RecState::Paused | RecState::Saving
        ) {
            self.toast("Stop the recording before installing an update.");
            return;
        }
        if !matches!(self.update, UpdateStatus::Available { .. }) {
            return;
        }
        self.confirm = None;
        self.start_update_install();
    }

    fn start_update_install(&mut self) {
        let UpdateStatus::Available {
            version,
            installer_url,
        } = self.update.clone()
        else {
            return;
        };
        if !cfg!(windows) {
            self.toast("The update installer is available on Windows.");
            return;
        }
        self.update = UpdateStatus::Downloading {
            version: version.clone(),
        };
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let dest = crate::update::installer_path(&version);
            let result = crate::update::download(&installer_url, &dest).map(|()| dest);
            let _ = tx.send(UpdateMsg::Downloaded { version, result });
        });
    }

    fn apply_update(&mut self, msg: UpdateMsg) {
        match msg {
            UpdateMsg::Checked { manual, result } => match result {
                Ok(release) if crate::update::is_newer(&release.version, crate::update::current_version()) => {
                    self.update = UpdateStatus::Available {
                        version: release.version.clone(),
                        installer_url: release.installer_url,
                    };
                    self.toast(format!("GainForge {} is available.", release.version));
                }
                Ok(_) => {
                    self.update = UpdateStatus::Current;
                    if manual {
                        self.toast(format!(
                            "GainForge {} is up to date.",
                            crate::update::current_version()
                        ));
                    }
                }
                Err(err) => {
                    self.update = UpdateStatus::Failed(err.clone());
                    if manual {
                        self.toast(err);
                    }
                }
            },
            UpdateMsg::Downloaded { version, result } => match result {
                Ok(path) => {
                    self.persist();
                    match crate::update::launch_installer(&path) {
                        Ok(()) => {
                            self.toast(format!("Installing GainForge {version}…"));
                            std::process::exit(0);
                        }
                        Err(err) => {
                            self.update = UpdateStatus::Failed(err.clone());
                            self.toast(err);
                        }
                    }
                }
                Err(err) => {
                    self.update = UpdateStatus::Failed(err.clone());
                    self.toast(err);
                }
            },
        }
    }

    pub fn adding_here(&self) -> bool {
        self.adding_recording.as_ref().is_some_and(|job| {
            self.projects
                .get(self.active)
                .is_some_and(|project| project.id == job.project_id)
        })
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
        let closed: Vec<(f64, f64, bool)> = split
            .songs
            .into_iter()
            .map(|(start, end)| {
                let open = now - end < gap * 0.85;
                (start, end, open)
            })
            .filter(|(_, end, open)| *open || now - *end >= gap * 0.85)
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
            closed.iter().any(|(start, _, _)| {
                let existing = start_frame as f64 / path_rate as f64;
                (existing - *start).abs() < 1.0
            })
        });
        for (start, end, open) in closed {
            let start_frame = (start * rate as f64) as u64;
            let end_frame = (end * rate as f64) as u64;
            let subtitle = if open { "Still recording" } else { "Suggestion" };
            let project = self.project_mut();
            if let Some(track) = project.tracks.iter_mut().find(|track| {
                track.live && track.recording_id == Some(token) && matches!(
                    track.source,
                    TrackSource::Live { start_frame: got, .. } if got.abs_diff(start_frame) < rate as u64
                )
            }) {
                track.duration = (end - start) as f32;
                track.peaks = analyze::slice_peaks(&peaks, PEAK_HOP, rate, start, end);
                track.subtitle = subtitle.into();
                if let TrackSource::Live { end_frame: slot, .. } = &mut track.source {
                    *slot = end_frame;
                }
            } else {
                let number = project.tracks.len() + 1;
                let id = model::next_id();
                project.tracks.push(Track {
                    id,
                    name: format!("Track {number}"),
                    subtitle: subtitle.into(),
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
            (Some(key), Some(bpm)) => format!("{key} Â· {bpm:.0} bpm"),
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
    #[cfg(windows)]
    pub fn sync_tray(&mut self, hwnd: windows::Win32::Foundation::HWND) {
        if self.icon_accent == Some(self.settings.accent) && self.tray.is_some() {
            return;
        }
        let (rgba, width, height) = crate::logo::waveform(self.settings.accent);
        if let Some(tray) = &self.tray {
            tray.set_icon(&rgba, width, height);
        } else if !self.tray_failed {
            match crate::tray::TrayLogo::install(hwnd, &rgba, width, height) {
                Some(tray) => self.tray = Some(tray),
                None => self.tray_failed = true,
            }
        }
        self.icon_accent = Some(self.settings.accent);
    }

    pub fn busy(&self) -> bool {
        self.engine.is_playing()
            || self.engine.is_recording()
            || self.separating.is_some()
            || self.adding_recording.is_some()
            || self.toast.is_some()
    }
}

pub(super) fn fx_from(settings: &Settings, duck: f32) -> FxParams {
    FxParams {
        monitor: settings.monitor_gain,
        playback: settings.playback_gain,
        duck,
        highpass: settings.highpass_hz,
        compress: settings.compressor,
    }
}

pub(super) fn follow(shown: &mut f32, target: f32) {
    if target > *shown {
        *shown = target;
    } else {
        *shown *= 0.86;
        if *shown < target {
            *shown = target;
        }
    }
}

pub(crate) fn track_bounds(track: &Track) -> Option<(f32, f32)> {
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

pub(super) fn track_spec(track: &Track) -> PlaySpec {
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

pub(super) fn separate_track(track: &Track, dir: &std::path::Path) -> Result<analyze::Stems, String> {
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

pub(super) fn export_track_audio(track: &Track, dest: &std::path::Path) -> Result<(), String> {
    match &track.source {
        TrackSource::Demo { seed, kind } => {
            let samples = demo::render(*kind, *seed, 0.0, track.duration.min(240.0), 48_000);
            write_export_audio(dest, &samples, 48_000)
        }
        TrackSource::Clip {
            path,
            start_frame,
            end_frame,
            sample_rate,
        } => {
            let (samples, rate) =
                wavio::read_stereo(path, *start_frame, end_frame.saturating_sub(*start_frame))?;
            write_export_audio(dest, &samples, rate.max(*sample_rate))
        }
        TrackSource::Live { .. } => Err("Stop the recording before exporting this segment.".into()),
    }
}

pub(super) fn export_wav_as_mp3(src: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let info = wavio::scan(src, 1024)?;
    let (samples, rate) = wavio::read_stereo(src, 0, info.frames)?;
    crate::mp3::write_stereo_file(dest, &samples, rate)
}

fn write_export_audio(dest: &std::path::Path, samples: &[f32], rate: u32) -> Result<(), String> {
    let mp3 = dest
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"));
    if mp3 {
        crate::mp3::write_stereo_file(dest, samples, rate)
    } else {
        wavio::write_stereo_file(dest, samples, rate)
    }
}

pub(super) fn empty_project(name: String) -> Project {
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

pub(super) fn unique_name(projects: &[Project]) -> String {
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

pub(super) fn file_stem(name: &str) -> String {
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

pub(super) fn slug(name: &str) -> String {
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
