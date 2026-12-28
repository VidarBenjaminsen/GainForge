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

pub fn save_audio_dialog(window: &Window, file_name: String, mp3: bool) -> AsyncFileDialog {
    let dialog = AsyncFileDialog::new()
        .set_title("Export track")
        .set_parent(window)
        .set_file_name(file_name);
    if mp3 {
        dialog.add_filter("MP3 audio", &["mp3"])
    } else {
        dialog.add_filter("WAV audio", &["wav"])
    }
}

pub fn folder_dialog(window: &Window, title: &str) -> AsyncFileDialog {
    AsyncFileDialog::new().set_title(title).set_parent(window)
}
