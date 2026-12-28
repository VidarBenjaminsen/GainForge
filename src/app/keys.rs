//! Hotkeys and shortcut capture.

use super::*;
use crate::persist;

impl GainApp {
    pub fn handle_key(&mut self, key: &str, ctrl: bool, alt: bool, shift: bool, typing: bool) {
        if self.nav != crate::model::Nav::Settings
            || self.settings_tab != crate::app::SettingsTab::Hotkeys
        {
            self.capturing_hotkey = None;
        }
        if let Some(action) = self.capturing_hotkey {
            if key == "Escape" {
                self.capturing_hotkey = None;
                return;
            }
            if let Some(hotkey) = crate::model::Hotkey::from_press(key, ctrl, alt, shift) {
                self.assign_hotkey(action, hotkey);
            }
            return;
        }
        if typing {
            return;
        }
        if self.settings.hotkeys.pause.matches(key, ctrl, alt, shift) {
            self.toggle_pause();
        }
        if self.settings.hotkeys.record.matches(key, ctrl, alt, shift) {
            self.toggle_record();
        }
        if self.settings.hotkeys.close.matches(key, ctrl, alt, shift) {
            self.close_popup();
            self.confirm = None;
            self.rename = None;
        }
        if self.settings.hotkeys.stop.matches(key, ctrl, alt, shift) {
            self.stop_all();
        }
        if self.settings.hotkeys.save.matches(key, ctrl, alt, shift) {
            self.persist();
            self.toast("Project saved.");
        }
        if self.settings.hotkeys.next.matches(key, ctrl, alt, shift) {
            self.step_song(1);
        }
        if self.settings.hotkeys.previous.matches(key, ctrl, alt, shift) {
            self.step_song(-1);
        }
    }

    fn step_song(&mut self, delta: i32) {
        if !self.tab_open() {
            return;
        }
        let tracks = &self.project().tracks;
        if tracks.is_empty() {
            self.toast("This session has no songs yet.");
            return;
        }
        let current = self
            .selected
            .and_then(|id| tracks.iter().position(|track| track.id == id));
        let next = match (current, delta) {
            (Some(index), 1) if index + 1 < tracks.len() => index + 1,
            (Some(index), -1) if index > 0 => index - 1,
            (None, 1) => 0,
            (None, -1) => tracks.len() - 1,
            (Some(_), 1) => {
                self.toast("Already on the last song.");
                return;
            }
            _ => {
                self.toast("Already on the first song.");
                return;
            }
        };
        let id = self.project().tracks[next].id;
        if self.engine.is_playing() {
            self.play_track(id, 0.0);
        } else {
            self.select_track(id);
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
}
