//! Recording, playback, and seeking.

use super::*;
use crate::audio::{PlayKind, PlaySpec};
use crate::demo::DemoKind;
use crate::model::{self, SessionSource};
use crate::persist;

impl GainApp {
    pub fn toggle_record(&mut self) {
        match self.rec_state {
            RecState::Recording | RecState::Paused => self.stop_all(),
            RecState::Saving => {}
            RecState::Idle => {
                if !self.tab_open() {
                    self.toast("Open a session before recording.");
                    return;
                }
                if self.adding_recording.is_some() {
                    self.toast("Wait for the recording being added to finish.");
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
                self.fit_wave();
                self.audition = Audition::Session;
                self.engine.stop_play();
                self.engine.start_record(path);
                self.rec_state = RecState::Recording;
                self.dirty = true;
            }
        }
    }

    pub fn toggle_pause(&mut self) {
        self.toggle_playback();
    }

    /// Pause while audio is playing, otherwise start or resume the current view.
    pub fn toggle_playback(&mut self) {
        if self.engine.is_playing() {
            self.engine.set_playing(false);
            return;
        }
        if self.view_matches_audition() {
            self.engine.set_playing(true);
            return;
        }
        match self.center {
            Center::Track(id) => {
                let at = self
                    .project()
                    .track(id)
                    .map(|track| track.playhead)
                    .unwrap_or(0.0);
                self.play_track(id, at);
            }
            Center::Stems(id) => {
                let at = self
                    .project()
                    .track(id)
                    .map(|track| track.playhead)
                    .unwrap_or(0.0);
                self.play_stems(id, at);
            }
            Center::Edit(id) => self.play_edit(id, self.edit_playhead),
            Center::Session => {
                let at = self.project().session_playhead;
                self.play_session_at(at);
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
        if !matches!(self.center, Center::Session) {
            self.fit_wave();
        }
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
        if !matches!(self.center, Center::Track(current) if current == id) {
            self.fit_wave();
        }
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
}
