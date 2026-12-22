# GainForge: Band Practice Recorder

## Overview

GainForge is a single-window, project-based desktop application written in Rust, designed specifically for band practice sessions. It records entire rehearsals, intelligently filters out non-musical content (talking, breaks, experimentation), automatically splits the recording into individual song tracks, names them, separates instruments, and normalizes audio levels.

The UI adopts a dark theme inspired by Visual Studio Code for a modern, professional, distraction-free experience. Each project lives as a tab at the top of the single main window (like the original design). The left sidebar shows a Spotify-style playlist of tracks that updates live as songs are created during recording. Users can deep-dive into any track to view and control individual instrument stems (vocals, bass, guitar, drums, etc.). Accent color is fully user-configurable in settings (default purple).

## Core Features

### Recording & Live Monitoring
- Continuous recording of full practice sessions from selected input devices.
- Real-time addition of detected song segments to the left-side playlist (Spotify-style).
- Ability to listen to previously recorded tracks or the current session while recording continues.
- During playback-while-recording, the live input monitoring level is automatically attenuated so the band can hear the tracks clearly without feedback or overload.
- Clear, always-visible input and output device selectors with one-click switching and level meters.

### Intelligent Post-Processing & Deep-Dive Stems
- Automatic detection and removal of “bullshit”: talking, silence, tuning, random jamming, and breaks.
- Song boundary detection using silence gaps, energy changes, and musical structure analysis.
- Automatic track naming (based on detected key, tempo, or user-provided session metadata; editable later).
- Per-track instrument separation (stem splitting): deep-dive into any track to isolate and control vocals, bass, guitar, drums, and other stems with individual waveforms, mute/solo, and level controls.
- Automatic gain staging and loudness normalization to consistent, professional levels across all tracks and stems.

### Project & Organization
- One main window with tabs at the top for each project (e.g., “Jazz Jam”, “Rock Rehearsal”, “New Session”).
- Left sidebar: live-updating Spotify-like track list that grows as songs are detected and refined during recording.
- Selecting a track opens a deep-dive view showing its instrument stems (vocals, bass, guitar, etc.).
- Each project maintains its own playlist of refined tracks, raw recording, and settings.
- Full playback, scrubbing, and editing capabilities.

### User Interface Highlights
- Dark VS Code-inspired theme: high contrast, clean typography, minimal chrome.
- User-selectable accent color in settings (default: purple).
- Top: project tabs for switching between sessions/projects.
- Left sidebar: Spotify-like vertical playlist that grows as songs are detected and refined.
- Center: large waveform view of the active recording or selected track, with transport controls; expands or switches to stem deep-dive layout (vocals, bass, guitar) when a track is selected.
- Bottom status bar: prominent Input Device and Output Device display with quick-change controls and peak meters.
- Responsive, single-window design — no multi-monitor or multi-window complexity.

## Technical Architecture

### Language & Framework
- **Rust** for performance, safety, and low-latency audio.
- Audio backend: `cpal` for cross-platform device access, `rodio` or `symphonia` for playback, or a custom real-time pipeline.
- UI: `egui` / `eframe` (immediate-mode, excellent dark-theme support, VS Code-like aesthetics, easy accent color theming) or `iced` / `tauri` if web-based components are preferred later.
- Stem separation: integrate or call external models (e.g., Demucs via ONNX/Rust bindings, or a lighter local model) for instrument isolation (vocals, bass, guitar, etc.).
- Analysis: `aubio` or custom Rust DSP for onset detection, silence detection, tempo, and key estimation.

### Key Modules
1. **Audio Engine** — Low-latency capture, buffering, and simultaneous playback with ducking.
2. **Session Analyzer** — Real-time and post-process silence/talk detection, song boundary finding.
3. **Track Manager** — Playlist state, metadata, automatic naming, deep-dive stem views.
4. **Stem Processor** — Instrument separation (vocals/bass/guitar/etc.) and level normalization pipeline.
5. **Project System** — Tabbed projects at the top, serialization of session state, left-sidebar track lists.
6. **Device Manager** — Enumeration, selection, and monitoring of input/output devices.
7. **Theme Manager** — User-selectable accent color and dark theme persistence.

### Data Flow
1. User starts recording in the current project → continuous audio stream is captured and written to a temporary raw file.
2. Real-time analyzer runs in parallel, marking candidate song segments and updating the left playlist live.
3. User can trigger playback of any completed track; monitoring output is ducked.
4. User selects a track in the left sidebar to deep-dive: view and control individual stems (vocals, bass, guitar, etc.).
5. On stop (or continuously in background): full analysis → filter non-musical sections → split into songs → name tracks → run stem separation → normalize levels → final tracks appear in the playlist ready for export or further editing.

## Development Roadmap

### Phase 1: Foundation (MVP)
- Project tab system (top tabs) and dark VS Code-style UI shell.
- User-selectable accent color in settings (default purple).
- Device selection (input/output) with clear status display.
- Basic continuous recording and raw file saving.
- Simple waveform visualization and transport controls.
- Left sidebar playlist (manual or basic segment list).

### Phase 2: Intelligent Editing
- Silence and non-musical content detection.
- Automatic song splitting and placeholder naming.
- Live playlist updates during recording.
- Playback-while-recording with monitoring ducking.
- Basic track selection and deep-dive placeholder.

### Phase 3: Advanced Audio Processing
- Instrument stem separation (vocals, bass, guitar, drums).
- Full deep-dive view with per-stem waveforms, mute/solo, and controls.
- Automatic level normalization and gain staging.
- Improved naming (tempo/key detection, user templates).
- Export options (individual stems, mixed tracks, full session).

### Phase 4: Polish & Production
- Performance optimization for long sessions.
- Project persistence and multi-session management (via left sidebar or project switcher).
- Keyboard shortcuts, full theming, and accessibility.
- Cross-platform packaging (Windows, macOS, Linux).

## UI Design Reference

The application presents as a single, focused window:

- **Top bar**: Project tabs (“Jazz Jam”, “Rock Rehearsal”, etc.) + window controls.
- **Left sidebar**: Growing Spotify-style track list with titles, durations, and play indicators. Selecting a track opens deep-dive stem view.
- **Center**: Waveform + large record/pause/stop controls + “Listen while recording” mode. Switches to multi-stem layout (vocals, bass, guitar, etc.) on deep-dive.
- **Bottom bar**: Always-visible Input Device and Output Device with change buttons and meters.
- **Settings**: Accent color picker (user decides; default purple), device prefs, and other options.

A dedicated logo (microphone + notes + splitting waveform) reinforces the brand of capturing and refining practice into clean, usable, stem-separated tracks.

## Technology Choices Summary

| Component          | Choice                  | Rationale                              |
|--------------------|-------------------------|----------------------------------------|
| Language           | Rust                    | Performance, safety, audio suitability |
| UI                 | egui / eframe           | Fast, dark-theme friendly, easy accent color theming |
| Audio I/O          | cpal                    | Cross-platform, low latency            |
| Analysis           | Custom DSP + aubio      | Real-time capable                      |
| Stem Separation    | Demucs (ONNX) or similar| High-quality isolation of vocals, bass, guitar, etc. |
| Persistence        | serde + local files     | Simple project state                   |

## Next Steps

1. Scaffold the Rust project with eframe and cpal.
2. Implement the dark theme UI shell with left sidebar playlist and user-selectable accent color.
3. Build the device selector and basic recorder.
4. Prototype the left playlist, waveform view, and track deep-dive layout.
5. Add real-time segment detection.
6. Integrate post-processing and stem separation pipeline.

GainForge turns chaotic band practice into organized, polished, instrument-separated tracks — all inside one clean, dark, left-sidebar-driven window with fully customizable accent color.

---

*Generated as the project plan for GainForge.*
