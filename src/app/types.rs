//! View and session enums used by the studio state.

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
    Track(u64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    DeleteProject(usize),
    DeleteTrack(u64),
    DeleteRecording(u64),
    InstallUpdate,
}

/// Result of checking GitHub for a newer GainForge release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    Current,
    Available { version: String, installer_url: String },
    Downloading { version: String },
    Failed(String),
}

pub struct Rename {
    pub target: RenameTarget,
    pub name: String,
    pub subtitle: String,
    pub edit_subtitle: bool,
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Hotkeys,
}

/// A recording that is being copied and split off the UI thread.
#[derive(Clone)]
pub struct AddingRecording {
    pub project_id: String,
    pub name: String,
}

