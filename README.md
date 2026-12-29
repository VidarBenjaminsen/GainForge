# GainForge

GainForge is a desktop band-practice recorder. It captures a full rehearsal, keeps the raw take, and cuts the session into song tracks. Quiet gaps, short bursts, and non-musical stretches are skipped. Each kept song can be renamed, trimmed, split, exported, and separated into vocals, bass, guitar, and drums.

The app is a single dark window with session tabs, a live track list, waveform transport, and always-visible input/output meters.

![GainForge after a rehearsal has been split into songs](docs/images/tracks.png)

## Download

You can run GainForge without building it from source. Tagged builds are published on [GitHub Releases](https://github.com/VidarBenjaminsen/GainForge/releases):

- Windows installer: `GainForge-Setup-x64.exe`
- Windows zip: `GainForge-windows-x64.zip` — unpack and run `GainForge.exe`
- Linux: `GainForge-linux-x64.tar.gz` — unpack and run `gainforge`
- macOS: `GainForge-macos-arm64.zip` — unpack and open `GainForge.app`

The first launch creates demo sessions if no projects exist yet. Record from a real input, or use **Add Track** to import audio.

## What it does

A typical session looks like this:

1. Open or create a session tab.
2. Pick an input device, output device, and buffer size.
3. Record the rehearsal. The waveform grows live, and finished songs appear in the track list as gaps are detected.
4. Press the record button again to stop the take. GainForge keeps the full recording, drops short or quiet sections, and writes the songs into the playlist.
5. Open a song to play it, rename it, trim the edges, or split it further.
6. Separate a finished track into stems, then mute, solo, and mix those lanes.
7. Export one track, every track in the session, or the four stem files.

![A song opened in the waveform view](docs/images/track.png)

## Features

### Recording and monitoring

- Continuous capture from the selected input device.
- Live session waveform with a running clock.
- The record button starts a take and stops it. The play button shows play when idle and pause while audio is playing.
- Recording always captures the input, including breaks. You can play songs and move around while a take is running. The live wave grows as you record, song suggestions appear in the track list, and the take is checked again after you stop.
- Input and output cards with peak meters. On Windows, the output slider sets the device volume.
- Buffer size from 64 to 2048 samples, with a latency readout.

### Song detection

When a take stops, GainForge scans the recording and keeps the songs. Quiet patches, talking, and short jams that only show a part are counted as skipped. A steady beat counts, and a shorter song is kept when it is still a full performance. Settings control:

- **Minimum song** length
- **Gap between songs** — a short stop stays inside the same track

Each kept song is analyzed for a key and tempo guess, shown under the track name.

### Tracks, editing, and export

- Session tabs across the top. Closing a tab hides the session; deleting it removes the files.
- Track list with duration, ready state, and play controls.
- Waveform scrubbing for the selected song. Full takes play from **Recordings**.
- Waveform zoom with **−**, **+**, and **Fit**. The mouse wheel zooms around the pointer; Shift-wheel pans.
- Edit view for trim handles, zoom, **Split here**, and **Split at gaps**.
- **Add Track** opens a file picker and imports WAV or MP3 as a new track. **Add recording** opens a file picker and lets the song finder cut the file into songs. On **Recordings**, the plus icon on a take creates a track from that file so you can set the start and end.
- Export one track, every finished track into `sessions/{session name}/`, or separated stems into a folder. **Settings → General → Export format** chooses MP3 or WAV.

### Stems

Stem separation is local DSP: attacks go to drums, low sustain to bass, centered midrange to vocals, and the rest to guitar. It is a practice tool, and the original recording stays intact. After separation, each lane has its own waveform, mute, solo, and gain.

### Sessions, effects, and shortcuts

- **Recordings** keeps every take, including the parts between songs. The plus icon on a take creates a track from that recording so you can set the start and end.
- **Sessions** lists every project, with rename and delete.
- **Effects** sets monitor level, playback level, high-pass, and compressor.
- **Settings** opens on a left-hand list: **General** for accent color, song detection, and the sessions folder, and **Hotkeys** for shortcuts.
- Auto-save writes project state a couple of seconds after a change.

## Getting started

Download a release, unpack it, and run the app. No Rust toolchain is required for that path.

To try a session quickly:

1. Open or create a session tab.
2. Choose the input and output devices.
3. Press record, play, then press record again to stop and split the take.

## Build from source

Developers can build GainForge with a recent Rust toolchain.

```bash
cargo run
```

Release build:

```bash
cargo build --release
```

On Windows the binary is `target\release\gainforge.exe`.

## Publishing a release

1. Bump `version` in `Cargo.toml`.
2. Commit and push that change to `master`.

CI builds and tests every push and pull request. On a push to `master`, if `v` plus the `Cargo.toml` version is not already a GitHub Release, CI packages the Windows installer, Windows zip, Linux tarball, and macOS app and publishes that release.

## Default hotkeys

| Action | Key |
| --- | --- |
| Play or pause | `Space` |
| Record or stop recording | `R` |
| Stop playback | `.` |
| Next song | `Right` |
| Previous song | `Left` |
| Save the session | `Ctrl+S` |
| Close a menu or dialog | `Esc` |

Change these on **Settings → Hotkeys**. Shortcuts are ignored while a text field is focused.

## Where files live

Projects, recordings, stems, and settings are stored in the GainForge data directory:

- Default: the `data` folder next to `GainForge.exe`, for example `C:\Program Files\GainForge\data`
- Change the folder in **Settings → General**
- Override with the `GAINFORGE_DATA` environment variable

Each session has a `project.json` plus `recordings` and `stems` folders. The export icon on Live Tracks or Sessions writes files in the chosen export format under `sessions/{session name}/` inside that data directory.

## Stack

- Rust
- [GPUI](https://www.gpui.rs/) for the interface
- [cpal](https://github.com/RustAudio/cpal) for audio devices
- Local analysis for song splits, key, tempo, and stem masks

## License

MIT
