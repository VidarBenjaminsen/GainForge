//! Native file dialogs owned by the GainForge window.

use gpui::Window;
use rfd::AsyncFileDialog;

pub fn audio_dialog(window: &Window, title: &str) -> AsyncFileDialog {
    AsyncFileDialog::new()
        .set_title(title)
        .set_parent(window)
        .add_filter("Audio", &["wav", "wave", "mp3"])
        .add_filter("WAV", &["wav", "wave"])
        .add_filter("MP3", &["mp3"])
}

pub fn save_wav_dialog(window: &Window, file_name: String) -> AsyncFileDialog {
    AsyncFileDialog::new()
        .set_title("Export track")
        .set_parent(window)
        .set_file_name(file_name)
        .add_filter("WAV audio", &["wav"])
}

pub fn folder_dialog(window: &Window, title: &str) -> AsyncFileDialog {
    AsyncFileDialog::new().set_title(title).set_parent(window)
}
