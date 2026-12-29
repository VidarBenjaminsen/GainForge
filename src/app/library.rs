//! Sessions, recordings, import, export, and device settings.

use super::*;
use crate::analyze::{self, PEAK_HOP};
use crate::model::{self, TrackSource};
use crate::persist;
use crate::wavio;
use std::path::PathBuf;

impl GainApp {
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

    pub fn add_recording(&mut self, path: PathBuf) {
        if !self.tab_open() {
            self.toast("Open a session before adding a recording.");
            return;
        }
        if self.adding_recording.is_some() {
            self.toast("A recording is already being added.");
            return;
        }
        if matches!(
            self.rec_state,
            RecState::Recording | RecState::Paused | RecState::Saving
        ) {
            self.toast("Stop the recording before adding another one.");
            return;
        }
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Recording")
            .to_string();
        let id = model::next_id();
        let project_id = self.project().id.clone();
        let dest = persist::project_dir(&self.data_dir, &project_id)
            .join("recordings")
            .join(format!("rec_{id}.wav"));
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.adding_recording = Some(AddingRecording {
            project_id: project_id.clone(),
            name: name.clone(),
        });
        self.nav = Nav::Tracks;
        self.show_tracks();
        let tx = self.add_tx.clone();
        let min_song = self.settings.min_song_secs;
        let gap = self.settings.gap_secs;
        std::thread::spawn(move || {
            let msg = match prepare_added_recording(&path, &dest, min_song, gap) {
                Ok((info, split)) => AddMsg::Ready {
                    project_id,
                    rec_id: id,
                    path: dest,
                    name,
                    peaks: info.peaks,
                    rate: info.rate,
                    frames: info.frames,
                    split,
                },
                Err(error) => AddMsg::Failed { path: dest, error },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn import_audio(&mut self, path: PathBuf) {
        if !self.tab_open() {
            self.toast("Open a session before importing.");
            return;
        }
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
                self.fit_wave();
                self.dirty = true;
            }
            Err(err) => self.toast(err),
        }
    }

    pub fn create_track_from_recording(&mut self, rec_id: u64) {
        if !self.tab_open() {
            self.toast("Open a session before creating a track.");
            return;
        }
        let Some(rec) = self
            .project()
            .recordings
            .iter()
            .find(|recording| recording.id == rec_id)
            .cloned()
        else {
            self.toast("That recording is missing.");
            return;
        };
        if !rec.path.exists() {
            self.toast("That recording file is missing.");
            return;
        }
        self.engine.stop_play();
        let duration = rec.frames as f32 / rec.sample_rate.max(1) as f32;
        let id = model::next_id();
        let number = self.project().tracks.len() + 1;
        self.project_mut().tracks.push(Track {
            id,
            name: format!("Track {number} - {}", rec.name),
            subtitle: rec.name.clone(),
            duration,
            peaks: rec.peaks.clone(),
            initial: rec.name.chars().next().unwrap_or('R').to_string(),
            hue: (number as f32 * 0.17) % 1.0,
            ready: true,
            playhead: 0.0,
            source: TrackSource::Clip {
                path: rec.path.clone(),
                start_frame: 0,
                end_frame: rec.frames,
                sample_rate: rec.sample_rate,
            },
            stems: None,
            name_locked: true,
            live: false,
            recording_id: Some(rec_id),
        });
        self.selected = Some(id);
        self.nav = Nav::Tracks;
        self.show_edit(id);
        self.dirty = true;
        self.toast("Set the start and end, then save the track.");
    }

    pub fn export_track(&mut self, id: u64, mut dest: PathBuf) {
        let Some(track) = self.project().track(id).cloned() else {
            return;
        };
        dest.set_extension(self.settings.export_format.extension());
        match export_track_audio(&track, &dest) {
            Ok(()) => self.toast(format!("Exported {}", dest.display())),
            Err(err) => self.toast(err),
        }
    }

    pub fn export_track_name(&self, id: u64) -> Option<String> {
        let ext = self.settings.export_format.extension();
        self.project()
            .track(id)
            .map(|track| format!("{}.{ext}", slug(&track.name)))
    }

    /// Write every finished track into sessions/{session name}/.
    pub fn export_all_tracks(&mut self) {
        self.export_project_tracks(self.active);
    }

    pub fn export_project_tracks(&mut self, index: usize) {
        let ext = self.settings.export_format.extension();
        let Some(project) = self.projects.get(index) else {
            return;
        };
        let session = file_stem(&project.name);
        let tracks: Vec<Track> = project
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
            let dest = dir.join(format!("{stem}.{ext}"));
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

    pub fn export_stems(&mut self, id: u64, dir: PathBuf) {
        let Some(track) = self.project().track(id) else {
            return;
        };
        let Some(stems) = track.stems.clone() else {
            self.toast("Separate the instruments before exporting stems.");
            return;
        };
        let ext = self.settings.export_format.extension();
        for (index, label) in analyze::STEM_LABELS.iter().enumerate() {
            let dest = dir.join(format!("{label}.{ext}"));
            let result = if self.settings.export_format == crate::model::ExportFormat::Mp3 {
                export_wav_as_mp3(&stems.paths[index], &dest)
            } else {
                std::fs::copy(&stems.paths[index], &dest)
                    .map(|_| ())
                    .map_err(|err| err.to_string())
            };
            if let Err(err) = result {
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
        self.show_tracks();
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
        self.show_tracks();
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
            edit_subtitle: false,
        });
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
            edit_subtitle: false,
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
        self.show_tracks();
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
                    self.show_tracks();
                }
                self.dirty = true;
            }
            Confirm::DeleteTrack(id) => {
                self.project_mut().tracks.retain(|t| t.id != id);
                if self.selected == Some(id) {
                    self.selected = self.project().tracks.first().map(|track| track.id);
                    self.show_tracks();
                }
                self.dirty = true;
            }
            Confirm::InstallUpdate => {
                self.start_update_install();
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
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let _ = std::process::Command::new("explorer").arg(target).spawn();
    }

    pub fn change_data_dir(&mut self, next: PathBuf) {
        if matches!(self.rec_state, RecState::Recording | RecState::Paused | RecState::Saving) {
            self.toast("Stop the recording before changing the data folder.");
            return;
        }
        if self.adding_recording.is_some() {
            self.toast("Wait for the recording being added to finish.");
            return;
        }
        self.persist();
        if self.dirty {
            return;
        }
        self.stop_all();
        let previous = self.data_dir.clone();
        match persist::adopt_data_dir(&previous, &next) {
            Ok(persist::DataDirChange::Unchanged) => {}
            Ok(persist::DataDirChange::Moved) => {
                let root = persist::resolved_data_dir(&next);
                for project in &mut self.projects {
                    persist::rewrite_project_paths(project, &previous, &root);
                }
                self.data_dir = root;
                self.persist();
                self.toast(format!("Saving data in {}", self.data_dir.display()));
            }
            Ok(persist::DataDirChange::Switched) => {
                let (settings, projects, data_dir) = persist::load_from(&next);
                self.settings = settings;
                self.projects = projects;
                self.data_dir = data_dir;
                self.settings
                    .open_tabs
                    .retain(|id| self.projects.iter().any(|project| &project.id == id));
                if self.settings.open_tabs.is_empty() {
                    self.settings.open_tabs = self.projects.iter().map(|project| project.id.clone()).collect();
                }
                self.active = self
                    .settings
                    .open_tabs
                    .first()
                    .and_then(|id| self.projects.iter().position(|project| &project.id == id))
                    .unwrap_or(0);
                self.selected = self.projects.get(self.active).and_then(|project| project.tracks.first().map(|track| track.id));
                self.center = self.selected.map(Center::Track).unwrap_or(Center::Session);
                self.dirty = true;
                self.persist();
                self.toast(format!("Saving data in {}", self.data_dir.display()));
            }
            Err(err) => self.toast(err),
        }
    }
}

fn prepare_added_recording(
    src: &std::path::Path,
    dest: &std::path::Path,
    min_song: f32,
    gap: f32,
) -> Result<(wavio::Info, analyze::Split), String> {
    let ext = src
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let copied = if ext == "mp3" {
        crate::mp3::decode_to_wav(src, dest)
    } else {
        std::fs::copy(src, dest)
            .map(|_| ())
            .map_err(|err| err.to_string())
    };
    if let Err(err) = copied {
        let _ = std::fs::remove_file(dest);
        return Err(format!("Could not add the recording: {err}"));
    }
    let info = wavio::scan(dest, PEAK_HOP).map_err(|err| {
        let _ = std::fs::remove_file(dest);
        err
    })?;
    let mut split = analyze::find_segments(&info.peaks, PEAK_HOP, info.rate, min_song, gap);
    if let Ok((mono, file_rate)) = wavio::read_mono(dest, 0, info.frames) {
        split = analyze::refine_split_with_audio(split, &mono, file_rate.max(info.rate).max(1), min_song);
    }
    Ok((info, split))
}
