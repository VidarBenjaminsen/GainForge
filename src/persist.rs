//! Project JSON and the settings file live in the user data directory.

use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{self, Project, Settings, TrackSource};

pub fn data_dir() -> PathBuf {
    if let Some(path) = env_path("GAINFORGE_DATA").or_else(|| env_path("GROOVEFORGE_DATA")) {
        return path;
    }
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

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

fn project_data(name: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("com", name, name).map(|dirs| dirs.data_dir().to_path_buf())
}

pub fn load() -> (Settings, Vec<Project>, PathBuf) {
    let root = data_dir();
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
