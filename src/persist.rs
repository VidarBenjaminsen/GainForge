//! Project JSON and the settings file live in the GainForge data directory.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{self, Project, Settings, TrackSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirChange {
    Unchanged,
    Moved,
    Switched,
}

#[derive(Serialize, Deserialize)]
struct DataLocation {
    path: PathBuf,
}

pub fn data_dir() -> PathBuf {
    if let Some(path) = env_path("GAINFORGE_DATA").or_else(|| env_path("GROOVEFORGE_DATA")) {
        return path;
    }
    if let Some(saved) = read_locator() {
        if ensure_writable(&saved).is_ok() {
            return saved;
        }
    }
    let install = install_data_dir();
    let legacy = legacy_data_dir();
    if has_user_data(&legacy) && !has_user_data(&install) {
        if !running_from_build_dir()
            && ensure_writable(&install).is_ok()
            && migrate_data(&legacy, &install).is_ok()
        {
            let _ = write_locator(&install);
            return install;
        }
        return legacy;
    }
    if has_user_data(&install) || ensure_writable(&install).is_ok() {
        return install;
    }
    legacy
}

pub fn install_data_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
}

fn running_from_build_dir() -> bool {
    std::env::current_exe()
        .ok()
        .map(|exe| {
            exe.ancestors().any(|dir| {
                dir.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case("target"))
            })
        })
        .unwrap_or(false)
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

fn project_data(name: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("com", name, name).map(|dirs| dirs.data_dir().to_path_buf())
}

fn legacy_data_dir() -> PathBuf {
    let preferred = project_data("GainForge").unwrap_or_else(|| PathBuf::from("gainforge-data"));
    if preferred.exists() {
        return preferred;
    }
    let previous = project_data("GrooveForge").unwrap_or_else(|| PathBuf::from("grooveforge-data"));
    if previous.exists() {
        if let Some(parent) = preferred.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&previous, &preferred).is_ok() {
            return preferred;
        }
        return previous;
    }
    preferred
}

fn locator_file() -> Option<PathBuf> {
    #[cfg(test)]
    {
        return Some(std::env::temp_dir().join("gainforge-test-data-location.json"));
    }
    #[cfg(not(test))]
    project_data("GainForge").and_then(|data| data.parent().map(|parent| parent.join("data-location.json")))
}

fn read_locator() -> Option<PathBuf> {
    let path = locator_file()?;
    let location = read_json::<DataLocation>(&path)?;
    if location.path.as_os_str().is_empty() {
        None
    } else {
        Some(location.path)
    }
}

fn write_locator(path: &Path) -> Result<(), String> {
    let Some(file) = locator_file() else {
        return Ok(());
    };
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    write_json(
        &file,
        &DataLocation {
            path: path.to_path_buf(),
        },
    )
}

fn ensure_writable(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let probe = dir.join(".gainforge-write");
    fs::write(&probe, b"ok").map_err(|e| e.to_string())?;
    let _ = fs::remove_file(probe);
    Ok(())
}

fn has_user_data(dir: &Path) -> bool {
    if dir.join("settings.json").is_file() {
        return true;
    }
    let projects = dir.join("projects");
    fs::read_dir(projects)
        .map(|entries| entries.filter_map(|entry| entry.ok()).any(|entry| entry.path().is_dir()))
        .unwrap_or(false)
}

fn migrate_data(from: &Path, to: &Path) -> Result<(), String> {
    move_contents(from, to)?;
    rewrite_stored_paths(to, from, to)
}

pub fn adopt_data_dir(current: &Path, next: &Path) -> Result<DataDirChange, String> {
    ensure_writable(next)?;
    let next = normalize_dir(next);
    if same_path(current, &next) {
        return Ok(DataDirChange::Unchanged);
    }
    if is_inside(&next, current) {
        return Err("Choose a folder outside the current data folder.".into());
    }
    if has_user_data(&next) {
        write_locator(&next)?;
        return Ok(DataDirChange::Switched);
    }
    if current.exists() {
        move_contents(current, &next)?;
        rewrite_stored_paths(&next, current, &next)?;
    }
    write_locator(&next)?;
    Ok(DataDirChange::Moved)
}

pub fn rewrite_project_paths(project: &mut Project, from: &Path, to: &Path) -> bool {
    let mut changed = false;
    for track in &mut project.tracks {
        if let TrackSource::Clip { path, .. } = &mut track.source {
            changed |= rebase_path(path, from, to);
        }
        if let Some(stems) = &mut track.stems {
            for path in &mut stems.paths {
                changed |= rebase_path(path, from, to);
            }
        }
    }
    for recording in &mut project.recordings {
        changed |= rebase_path(&mut recording.path, from, to);
    }
    changed
}

fn rewrite_stored_paths(root: &Path, from: &Path, to: &Path) -> Result<(), String> {
    let projects_root = root.join("projects");
    let Ok(entries) = fs::read_dir(&projects_root) else {
        return Ok(());
    };
    for entry in entries.filter_map(|entry| entry.ok()) {
        let file = entry.path().join("project.json");
        let Some(mut project) = read_json::<Project>(&file) else {
            continue;
        };
        let from_canon = normalize_dir(from);
        if rewrite_project_paths(&mut project, from, to) || rewrite_project_paths(&mut project, &from_canon, to) {
            write_json(&file, &project)?;
        }
    }
    Ok(())
}

fn move_contents(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    if !from.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let dest = to.join(entry.file_name());
        if dest.exists() {
            return Err(format!("{} already exists in the new folder.", dest.display()));
        }
        if fs::rename(entry.path(), &dest).is_err() {
            copy_entry(&entry.path(), &dest)?;
            remove_entry(&entry.path())?;
        }
    }
    Ok(())
}

fn copy_entry(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_entry(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
    }
}

fn remove_entry(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(|e| e.to_string())
    } else {
        fs::remove_file(path).map_err(|e| e.to_string())
    }
}

pub fn resolved_data_dir(path: &Path) -> PathBuf {
    normalize_dir(path)
}

fn normalize_dir(path: &Path) -> PathBuf {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canon.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        canon
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left = normalize_dir(left);
    let right = normalize_dir(right);
    left.to_string_lossy().eq_ignore_ascii_case(&right.to_string_lossy())
}

fn is_inside(path: &Path, root: &Path) -> bool {
    let path = normalize_dir(path).to_string_lossy().to_ascii_lowercase();
    let mut root = normalize_dir(root).to_string_lossy().to_ascii_lowercase();
    if !root.ends_with(['\\', '/']) {
        root.push(std::path::MAIN_SEPARATOR);
    }
    path.starts_with(&root)
}

fn rebase_path(path: &mut PathBuf, from: &Path, to: &Path) -> bool {
    let path_text = path.to_string_lossy();
    let from_text = from.to_string_lossy();
    let from_trim = from_text.trim_end_matches(['\\', '/']);
    if path_text.len() < from_trim.len() || !path_text[..from_trim.len()].eq_ignore_ascii_case(from_trim) {
        return false;
    }
    let rest = &path_text[from_trim.len()..];
    if !rest.is_empty() && !rest.starts_with(['\\', '/']) {
        return false;
    }
    let rest = rest.trim_start_matches(['\\', '/']);
    let mut rewritten = to.to_path_buf();
    for part in rest.split(['\\', '/']).filter(|part| !part.is_empty()) {
        rewritten.push(part);
    }
    *path = rewritten;
    true
}

pub fn load() -> (Settings, Vec<Project>, PathBuf) {
    load_from(&data_dir())
}

pub fn load_from(root: &Path) -> (Settings, Vec<Project>, PathBuf) {
    let root = root.to_path_buf();
    let _ = fs::create_dir_all(&root);
    let settings = read_json(&root.join("settings.json")).unwrap_or_default();
    let mut projects = Vec::new();
    let projects_root = root.join("projects");
    if let Ok(entries) = fs::read_dir(&projects_root) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        paths.sort();
        for dir in paths {
            let file = dir.join("project.json");
            if let Some(mut project) = read_json::<Project>(&file) {
                remember_ids(&project);
                if relocate_project(&mut project) {
                    let _ = save_project(&root, &project);
                }
                projects.push(project);
            }
        }
    }
    if projects.is_empty() {
        projects = model::seed_projects();
        for project in &projects {
            let _ = save_project(&root, project);
        }
        let _ = save_settings(&root, &settings);
    }
    (settings, projects, root)
}

pub fn save_settings(root: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    write_json(&root.join("settings.json"), settings)
}

pub fn save_project(root: &Path, project: &Project) -> Result<(), String> {
    let mut stored = project.clone();
    stored.tracks.retain(|track| !track.live);
    let dir = root.join("projects").join(&stored.id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_json(&dir.join("project.json"), &stored)
}

pub fn delete_project_files(root: &Path, project: &Project) -> Result<(), String> {
    let dir = root.join("projects").join(&project.id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn project_dir(root: &Path, project_id: &str) -> PathBuf {
    root.join("projects").join(project_id)
}

fn relocate_project(project: &mut Project) -> bool {
    let mut changed = false;
    for track in &mut project.tracks {
        if let TrackSource::Clip { path, .. } = &mut track.source {
            changed |= relocate_path(path);
        }
        if let Some(stems) = &mut track.stems {
            for path in &mut stems.paths {
                changed |= relocate_path(path);
            }
        }
    }
    for recording in &mut project.recordings {
        changed |= relocate_path(&mut recording.path);
    }
    changed
}

fn relocate_path(path: &mut PathBuf) -> bool {
    if path.exists() {
        return false;
    }
    let rewritten = PathBuf::from(
        path.to_string_lossy()
            .replace("GrooveForge", "GainForge")
            .replace("grooveforge", "gainforge"),
    );
    if rewritten != *path && rewritten.exists() {
        *path = rewritten;
        true
    } else {
        false
    }
}

fn remember_ids(project: &Project) {
    for track in &project.tracks {
        model::note_id(track.id);
    }
    for recording in &project.recordings {
        model::note_id(recording.id);
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebase_rewrites_paths_under_the_old_folder() {
        let mut path = PathBuf::from(r"C:\Users\Vidar\AppData\Roaming\GainForge\GainForge\data\projects\ab\take.wav");
        let from = PathBuf::from(r"C:\Users\Vidar\AppData\Roaming\GainForge\GainForge\data");
        let to = PathBuf::from(r"C:\Program Files\GainForge\data");
        assert!(rebase_path(&mut path, &from, &to));
        assert_eq!(
            path,
            to.join("projects").join("ab").join("take.wav")
        );
    }

    #[test]
    fn adopt_moves_existing_files_and_rewrites_project_paths() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("gainforge-data-move-{stamp}"));
        let from = root.join("from");
        let to = root.join("to");
        let project_dir = from.join("projects").join("sess");
        fs::create_dir_all(&project_dir).unwrap();
        let take = project_dir.join("take.wav");
        fs::write(&take, b"wav").unwrap();
        let project = Project {
            id: "sess".into(),
            name: "Session".into(),
            tracks: Vec::new(),
            recordings: vec![crate::model::Recording {
                id: 1,
                name: "Take".into(),
                path: take,
                sample_rate: 48_000,
                frames: 1,
                peaks: Vec::new(),
                kept: 0,
                skipped: 0,
                playhead: 0.0,
            }],
            session_peaks: Vec::new(),
            session_seconds: 0.0,
            session_playhead: 0.0,
            session: crate::model::SessionSource::Empty,
        };
        write_json(&project_dir.join("project.json"), &project).unwrap();
        fs::write(from.join("settings.json"), b"{}").unwrap();

        assert_eq!(adopt_data_dir(&from, &to).unwrap(), DataDirChange::Moved);
        let stored_root = normalize_dir(&to);
        let moved = read_json::<Project>(&stored_root.join("projects").join("sess").join("project.json")).unwrap();
        assert_eq!(
            moved.recordings[0].path,
            stored_root.join("projects").join("sess").join("take.wav")
        );
        assert!(stored_root.join("projects").join("sess").join("take.wav").is_file());
        let _ = fs::remove_dir_all(root);
    }
}
