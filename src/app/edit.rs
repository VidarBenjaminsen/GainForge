//! Track selection, trimming, splitting, and stem separation.

use std::path::PathBuf;

use super::*;
use crate::analyze::{self, PEAK_HOP};
use crate::model::{self, SessionSource, Track, TrackSource};
use crate::persist;
use crate::wavio;

impl GainApp {
    pub fn select_track(&mut self, id: u64) {
        let already = self.selected == Some(id) && matches!(self.center, Center::Track(current) if current == id);
        self.selected = Some(id);
        if already || matches!(self.rec_state, RecState::Recording | RecState::Paused) {
            return;
        }
        self.center = Center::Track(id);
        self.fit_wave();
    }

    pub fn show_tracks(&mut self) {
        let id = self
            .selected
            .filter(|id| self.project().track(*id).is_some())
            .or_else(|| self.project().tracks.first().map(|track| track.id));
        self.selected = id;
        self.center = match id {
            Some(id) => Center::Track(id),
            None => Center::Session,
        };
        self.fit_wave();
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
        self.edit_press = None;
        self.edit_dragged = false;
        self.edit_pan_x = None;
    }

    pub fn finish_edit(&mut self, id: u64) {
        self.trim = None;
        self.edit_press = None;
        self.edit_dragged = false;
        self.edit_pan_x = None;
        self.selected = Some(id);
        self.center = Center::Track(id);
        self.persist();
    }

    pub fn begin_edit_gesture(&mut self, seconds: f32) {
        self.edit_press = Some(seconds);
        self.edit_dragged = false;
        self.trim = None;
    }

    pub fn drag_edit_gesture(&mut self, id: u64, seconds: f32) {
        let Some(pressed) = self.edit_press else {
            return;
        };
        if !self.edit_dragged {
            let Some((start, end)) = self
                .project()
                .tracks
                .iter()
                .find(|track| track.id == id)
                .and_then(track_bounds)
            else {
                return;
            };
            let edge = if (pressed - start).abs() <= (pressed - end).abs() {
                TrimEdge::Start
            } else {
                TrimEdge::End
            };
            self.trim = Some((id, edge));
            self.edit_dragged = true;
        }
        if let Some((trim_id, edge)) = self.trim {
            if trim_id == id {
                self.set_track_edge(id, edge, seconds);
            }
        }
    }

    pub fn end_edit_gesture(&mut self, id: u64) {
        if self.edit_dragged {
            if self.trim.is_some() {
                self.trim = None;
                self.refit_playback(id);
            }
        } else if let Some(seconds) = self.edit_press {
            self.seek_edit(id, seconds);
        }
        self.edit_press = None;
        self.edit_dragged = false;
    }

    pub fn begin_edit_pan(&mut self, x: f32) {
        self.edit_pan_x = Some(x);
    }

    pub fn drag_edit_pan(&mut self, x: f32, width: f32, duration: f32) {
        let Some(last) = self.edit_pan_x else {
            return;
        };
        self.edit_pan_x = Some(x);
        let width = width.max(1.0);
        let duration = duration.max(0.1);
        let (start, span) = if self.edit_view.1 <= 0.05 {
            (0.0, duration)
        } else {
            (
                self.edit_view.0.clamp(0.0, duration),
                self.edit_view.1.clamp(0.4, duration.max(0.4)),
            )
        };
        if span >= duration - 0.05 {
            return;
        }
        let delta = -(x - last) / width * span;
        let next = (start + delta).clamp(0.0, (duration - span).max(0.0));
        self.edit_view = (next, span);
    }

    pub fn end_edit_pan(&mut self) {
        self.edit_pan_x = None;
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
}
