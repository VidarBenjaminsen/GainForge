//! Capture, monitoring, and playback.
//!
//! The device thread owns the streams. A render thread fills an 8 second
//! playback window. A writer thread drains the input ring to a WAV file.
//! The output callback only copies from that window and mixes the monitor.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Sample;
use cpal::{BufferSize, SampleFormat, StreamConfig, SupportedStreamConfig, SupportedStreamConfigRange};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::analyze::{self, Biquad, PEAK_HOP};
use crate::demo::{self, DemoKind};
use crate::model::resample;
use crate::wavio::{self, Writer};

const TAKE_FRAMES: usize = 16_384;

fn bits(value: f32) -> u32 {
    value.to_bits()
}
fn unbits(value: u32) -> f32 {
    f32::from_bits(value)
}
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxParams {
    pub monitor: f32,
    pub playback: f32,
    pub duck: f32,
    pub highpass: f32,
    pub compress: f32,
}

impl Default for FxParams {
    fn default() -> Self {
        Self {
            monitor: 0.75,
            playback: 0.9,
            duck: 1.0,
            highpass: 30.0,
            compress: 0.2,
        }
    }
}

#[derive(Clone)]
pub struct PlaySpec {
    pub duration: f32,
    pub kind: PlayKind,
}

#[derive(Clone)]
pub enum PlayKind {
    Demo { kind: DemoKind, seed: u32 },
    File {
        path: PathBuf,
        start_frame: u64,
        end_frame: u64,
        rate: u32,
    },
    Stems { paths: [PathBuf; 4], rate: u32 },
    Live { start_frame: u64, rate: u32 },
}

pub struct FinishedTake {
    pub path: PathBuf,
    pub frames: u64,
    pub rate: u32,
    pub peaks: Vec<f32>,
    pub error: Option<String>,
}

#[derive(Clone)]
struct AudioWindow {
    start: f32,
    rate: u32,
    samples: Arc<Vec<f32>>,
    source_gen: u64,
}

impl Default for AudioWindow {
    fn default() -> Self {
        Self {
            start: 0.0,
            rate: 0,
            samples: Arc::new(Vec::new()),
            source_gen: 0,
        }
    }
}

struct Shared {
    in_l: AtomicU32,
    in_r: AtomicU32,
    out_l: AtomicU32,
    out_r: AtomicU32,
    in_rate: AtomicU32,
    out_rate: AtomicU32,
    buffer: AtomicU32,
    rec_frames: AtomicU64,
    take_frames: AtomicU64,
    recording: AtomicBool,
    rec_paused: AtomicBool,
    rec_stop: AtomicBool,
    monitor_on: AtomicBool,
    flush_monitor: AtomicBool,
    playing: AtomicBool,
    play_pos: AtomicU32,
    play_len: AtomicU32,
    seek_pos: AtomicU32,
    seek_seq: AtomicU64,
    source_gen: AtomicU64,
    stem_gen: AtomicU64,
    rendered_stem: AtomicU64,
    monitor: AtomicU32,
    playback: AtomicU32,
    /// The capture stream is a speaker loopback, so it must not be fed back out.
    hear_output: AtomicBool,
    duck: AtomicU32,
    hpf: AtomicU32,
    comp: AtomicU32,
    stem_gain: [AtomicU32; 4],
    live_on: AtomicBool,
    live_origin: AtomicU64,
    live_rate: AtomicU32,
    quit: AtomicBool,
    inputs: Mutex<Vec<String>>,
    outputs: Mutex<Vec<String>>,
    input_name: Mutex<String>,
    output_name: Mutex<String>,
    error: Mutex<Option<String>>,
    peaks: Mutex<Consumer<f32>>,
    spec: Mutex<Option<PlaySpec>>,
    window: Mutex<AudioWindow>,
    take_sealed: Mutex<Vec<Arc<Vec<f32>>>>,
    take_open: Mutex<Vec<f32>>,
    want_input: Mutex<String>,
    want_output: Mutex<String>,
    want_buffer: AtomicU32,
}

impl Shared {
    fn new(peaks: Consumer<f32>) -> Self {
        let fx = FxParams::default();
        Self {
            in_l: AtomicU32::new(0),
            in_r: AtomicU32::new(0),
            out_l: AtomicU32::new(0),
            out_r: AtomicU32::new(0),
            in_rate: AtomicU32::new(0),
            out_rate: AtomicU32::new(0),
            buffer: AtomicU32::new(256),
            rec_frames: AtomicU64::new(0),
            take_frames: AtomicU64::new(0),
            recording: AtomicBool::new(false),
            rec_paused: AtomicBool::new(false),
            rec_stop: AtomicBool::new(false),
            monitor_on: AtomicBool::new(false),
            flush_monitor: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            play_pos: AtomicU32::new(0),
            play_len: AtomicU32::new(bits(0.0)),
            seek_pos: AtomicU32::new(0),
            seek_seq: AtomicU64::new(1),
            source_gen: AtomicU64::new(1),
            stem_gen: AtomicU64::new(1),
            rendered_stem: AtomicU64::new(0),
            monitor: AtomicU32::new(bits(fx.monitor)),
            playback: AtomicU32::new(bits(fx.playback)),
            hear_output: AtomicBool::new(false),
            duck: AtomicU32::new(bits(fx.duck)),
            hpf: AtomicU32::new(bits(fx.highpass)),
            comp: AtomicU32::new(bits(fx.compress)),
            stem_gain: std::array::from_fn(|_| AtomicU32::new(bits(1.0))),
            live_on: AtomicBool::new(false),
            live_origin: AtomicU64::new(0),
            live_rate: AtomicU32::new(48_000),
            quit: AtomicBool::new(false),
            inputs: Mutex::new(Vec::new()),
            outputs: Mutex::new(Vec::new()),
            input_name: Mutex::new("No input device".into()),
            output_name: Mutex::new("No output device".into()),
            error: Mutex::new(None),
            peaks: Mutex::new(peaks),
            spec: Mutex::new(None),
            window: Mutex::new(AudioWindow::default()),
            take_sealed: Mutex::new(Vec::new()),
            take_open: Mutex::new(Vec::new()),
            want_input: Mutex::new(String::new()),
            want_output: Mutex::new(String::new()),
            want_buffer: AtomicU32::new(256),
        }
    }

    fn fail(&self, message: impl Into<String>) {
        let mut slot = lock(&self.error);
        if slot.is_none() {
            *slot = Some(message.into());
        }
    }
}

enum Cmd {
    Reopen,
    StartRec(PathBuf),
    PauseRec(bool),
    StopRec,
    Shutdown,
}

pub struct Engine {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
    events: Receiver<FinishedTake>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start() -> Self {
        let (_prod, peak_cons) = RingBuffer::<f32>::new(64);
        let shared = Arc::new(Shared::new(peak_cons));
        let (tx, rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let thread_shared = Arc::clone(&shared);
        let thread = thread::spawn(move || audio_thread(rx, thread_shared, event_tx));
        Self {
            tx,
            shared,
            events,
            thread: Some(thread),
        }
    }

    pub fn set_input(&self, name: String) {
        *lock(&self.shared.want_input) = normalize_input_device(name);
        let _ = self.tx.send(Cmd::Reopen);
    }

    pub fn set_output(&self, name: String) {
        *lock(&self.shared.want_output) = name;
        let _ = self.tx.send(Cmd::Reopen);
    }

    pub fn set_buffer(&self, frames: u32) {
        self.shared
            .want_buffer
            .store(frames.max(32), Ordering::Relaxed);
        let _ = self.tx.send(Cmd::Reopen);
    }

    pub fn start_record(&self, path: PathBuf) {
        let _ = self.tx.send(Cmd::StartRec(path));
    }

    pub fn pause_record(&self, paused: bool) {
        let _ = self.tx.send(Cmd::PauseRec(paused));
    }

    pub fn stop_record(&self) {
        let _ = self.tx.send(Cmd::StopRec);
    }

    pub fn play(&self, spec: PlaySpec, from: f32) {
        let from = from.clamp(0.0, spec.duration.max(0.0));
        match &spec.kind {
            PlayKind::Live { start_frame, rate } => {
                self.shared.live_origin.store(*start_frame, Ordering::Relaxed);
                self.shared.live_rate.store(*rate, Ordering::Relaxed);
                self.shared.live_on.store(true, Ordering::Relaxed);
            }
            _ => self.shared.live_on.store(false, Ordering::Relaxed),
        }
        *lock(&self.shared.spec) = Some(spec.clone());
        self.shared
            .play_len
            .store(bits(spec.duration), Ordering::Relaxed);
        self.shared.seek_pos.store(bits(from), Ordering::Relaxed);
        self.shared.play_pos.store(bits(from), Ordering::Relaxed);
        self.shared.seek_seq.fetch_add(1, Ordering::Release);
        self.shared.source_gen.fetch_add(1, Ordering::Relaxed);
        *lock(&self.shared.window) = AudioWindow::default();
        self.shared.playing.store(true, Ordering::Relaxed);
    }

    pub fn set_play_len(&self, seconds: f32) {
        self.shared
            .play_len
            .store(bits(seconds.max(0.0)), Ordering::Relaxed);
    }

    pub fn set_playing(&self, playing: bool) {
        self.shared.playing.store(playing, Ordering::Relaxed);
    }

    pub fn seek(&self, seconds: f32) {
        let seconds = seconds.max(0.0);
        self.shared.seek_pos.store(bits(seconds), Ordering::Relaxed);
        self.shared.play_pos.store(bits(seconds), Ordering::Relaxed);
        self.shared.seek_seq.fetch_add(1, Ordering::Release);
    }

    pub fn stop_play(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        self.shared.live_on.store(false, Ordering::Relaxed);
        self.seek(0.0);
    }

    pub fn set_fx(&self, fx: FxParams) {
        self.shared.monitor.store(bits(fx.monitor), Ordering::Relaxed);
        self.shared.playback.store(bits(fx.playback), Ordering::Relaxed);
        self.shared.duck.store(bits(fx.duck), Ordering::Relaxed);
        self.shared.hpf.store(bits(fx.highpass), Ordering::Relaxed);
        self.shared.comp.store(bits(fx.compress), Ordering::Relaxed);
    }

    pub fn set_stem_gains(&self, gains: [f32; 4]) {
        for (slot, gain) in self.shared.stem_gain.iter().zip(gains) {
            slot.store(bits(gain.max(0.0)), Ordering::Relaxed);
        }
        self.shared.stem_gen.fetch_add(1, Ordering::Relaxed);
    }

    pub fn poll_finished(&self) -> Option<FinishedTake> {
        self.events.try_recv().ok()
    }

    pub fn take_error(&self) -> Option<String> {
        lock(&self.shared.error).take()
    }

    pub fn take_peaks(&self) -> Vec<f32> {
        let mut peaks = Vec::new();
        let mut consumer = lock(&self.shared.peaks);
        while let Ok(peak) = consumer.pop() {
            peaks.push(peak);
        }
        peaks
    }

    pub fn meters(&self) -> [f32; 4] {
        [
            unbits(self.shared.in_l.load(Ordering::Relaxed)),
            unbits(self.shared.in_r.load(Ordering::Relaxed)),
            unbits(self.shared.out_l.load(Ordering::Relaxed)),
            unbits(self.shared.out_r.load(Ordering::Relaxed)),
        ]
    }

    pub fn inputs(&self) -> Vec<String> {
        lock(&self.shared.inputs).clone()
    }

    pub fn outputs(&self) -> Vec<String> {
        lock(&self.shared.outputs).clone()
    }

    pub fn input_name(&self) -> String {
        lock(&self.shared.input_name).clone()
    }

    pub fn output_name(&self) -> String {
        lock(&self.shared.output_name).clone()
    }

    pub fn input_rate(&self) -> u32 {
        self.shared.in_rate.load(Ordering::Relaxed)
    }

    pub fn output_rate(&self) -> u32 {
        self.shared.out_rate.load(Ordering::Relaxed)
    }

    pub fn buffer_size(&self) -> u32 {
        self.shared.buffer.load(Ordering::Relaxed)
    }

    pub fn recorded_frames(&self) -> u64 {
        self.shared.rec_frames.load(Ordering::Relaxed)
    }

    pub fn is_recording(&self) -> bool {
        self.shared.recording.load(Ordering::Relaxed)
    }

    pub fn is_record_paused(&self) -> bool {
        self.shared.rec_paused.load(Ordering::Relaxed)
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    pub fn playhead(&self) -> f32 {
        unbits(self.shared.play_pos.load(Ordering::Relaxed))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Io {
    input: Option<cpal::Stream>,
    output: Option<cpal::Stream>,
    rec_cons: Option<Consumer<f32>>,
}

struct RecDone {
    cons: Consumer<f32>,
    path: PathBuf,
    frames: u64,
    rate: u32,
    peaks: Vec<f32>,
    error: Option<String>,
}

fn audio_thread(rx: Receiver<Cmd>, shared: Arc<Shared>, events: Sender<FinishedTake>) {
    let host = cpal::default_host();
    let mut io = Io {
        input: None,
        output: None,
        rec_cons: None,
    };
    let mut writer: Option<JoinHandle<RecDone>> = None;
    refresh_device_lists(&host, &shared);
    reopen(&host, &shared, &mut io);

    let streamer_shared = Arc::clone(&shared);
    let streamer = thread::spawn(move || streamer_loop(streamer_shared));

    loop {
        if let Some(handle) = writer.as_ref() {
            if handle.is_finished() {
                let handle = writer.take().unwrap();
                match handle.join() {
                    Ok(done) => {
                        io.rec_cons = Some(done.cons);
                        clear_take(&shared);
                        shared.recording.store(false, Ordering::Relaxed);
                        shared.rec_stop.store(false, Ordering::Relaxed);
                        let _ = events.send(FinishedTake {
                            path: done.path,
                            frames: done.frames,
                            rate: done.rate,
                            peaks: done.peaks,
                            error: done.error,
                        });
                    }
                    Err(_) => shared.fail("the recording writer stopped unexpectedly"),
                }
            }
        }

        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(Cmd::Shutdown) => break,
            Ok(Cmd::Reopen) => {
                if shared.recording.load(Ordering::Relaxed) {
                    shared.fail("Stop the recording before changing devices.");
                } else {
                    eprintln!("reopen want_out={:?}", lock(&shared.want_output));
                    refresh_device_lists(&host, &shared);
                    reopen(&host, &shared, &mut io);
                    eprintln!("reopen opened out={:?}", lock(&shared.output_name));
                }
            }
            Ok(Cmd::StartRec(path)) => {
                if writer.is_some() || shared.recording.load(Ordering::Relaxed) {
                    shared.fail("Already recording.");
                    continue;
                }
                let Some(cons) = io.rec_cons.take() else {
                    shared.fail("No input device is open.");
                    continue;
                };
                if shared.in_rate.load(Ordering::Relaxed) == 0 {
                    io.rec_cons = Some(cons);
                    shared.fail("The input device has no sample rate.");
                    continue;
                }
                clear_take(&shared);
                shared.rec_frames.store(0, Ordering::Relaxed);
                shared.rec_stop.store(false, Ordering::Relaxed);
                shared.rec_paused.store(false, Ordering::Relaxed);
                shared.flush_monitor.store(true, Ordering::Relaxed);
                shared.monitor_on.store(false, Ordering::Relaxed);
                shared.recording.store(true, Ordering::Relaxed);
                let rate = shared.in_rate.load(Ordering::Relaxed);
                let writer_shared = Arc::clone(&shared);
                writer = Some(thread::spawn(move || {
                    writer_loop(cons, path, rate, writer_shared)
                }));
                thread::sleep(Duration::from_millis(30));
                shared.flush_monitor.store(false, Ordering::Relaxed);
                if io.output.is_some() && !shared.hear_output.load(Ordering::Relaxed) {
                    shared.monitor_on.store(true, Ordering::Relaxed);
                }
            }
            Ok(Cmd::PauseRec(paused)) => {
                shared.rec_paused.store(paused, Ordering::Relaxed);
            }
            Ok(Cmd::StopRec) => {
                shared.monitor_on.store(false, Ordering::Relaxed);
                shared.recording.store(false, Ordering::Relaxed);
                shared.rec_stop.store(true, Ordering::Relaxed);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if shared.quit.load(Ordering::Relaxed) {
            break;
        }
    }

    shared.quit.store(true, Ordering::Relaxed);
    shared.rec_stop.store(true, Ordering::Relaxed);
    shared.recording.store(false, Ordering::Relaxed);
    if let Some(handle) = writer.take() {
        let _ = handle.join();
    }
    drop(io);
    let _ = streamer.join();
}

fn reopen(host: &cpal::Host, shared: &Arc<Shared>, io: &mut Io) {
    io.input = None;
    io.output = None;
    io.rec_cons = None;

    let want_in = lock(&shared.want_input).clone();
    let want_out = lock(&shared.want_output).clone();
    let buffer = shared.want_buffer.load(Ordering::Relaxed).max(32);
    let (input, hear) = capture_device(host, &want_in);
    shared.hear_output.store(hear, Ordering::Relaxed);
    if hear && input.is_none() {
        shared.fail("That output is not available to record.");
    }
    let listed: Vec<String> = host
        .output_devices()
        .map(|devices| devices.map(|device| device_name(&device)).collect())
        .unwrap_or_default();
    eprintln!("reopen listed outputs {listed:?} want {want_out:?}");
    let output = pick_device(
        host.output_devices().ok(),
        host.default_output_device(),
        &want_out,
    );
    eprintln!(
        "reopen picked {:?}",
        output.as_ref().map(device_name)
    );

    if let Some(device) = input.as_ref() {
        *lock(&shared.input_name) = if hear {
            match loopback_name(&want_in) {
                Some(name) => format!("{HEAR_PREFIX}{name}"),
                None => want_in.clone(),
            }
        } else {
            device_name(device)
        };
    } else {
        *lock(&shared.input_name) = "No input device".into();
        shared.in_rate.store(0, Ordering::Relaxed);
    }
    if let Some(device) = output.as_ref() {
        *lock(&shared.output_name) = device_name(device);
    } else {
        *lock(&shared.output_name) = "No output device".into();
        shared.out_rate.store(0, Ordering::Relaxed);
    }

    let mut opened = open_pair(input.as_ref(), hear, output.as_ref(), buffer, true, shared);
    if opened.is_err() {
        opened = open_pair(input.as_ref(), hear, output.as_ref(), buffer, false, shared);
        if opened.is_ok() {
            shared.fail(format!(
                "This device rejected a {buffer}-sample buffer, so GainForge is using the default size."
            ));
        }
    }
    match opened {
        Ok(parts) => {
            shared.in_rate.store(parts.in_rate, Ordering::Relaxed);
            shared.out_rate.store(parts.out_rate, Ordering::Relaxed);
            shared.buffer.store(parts.buffer, Ordering::Relaxed);
            if let Some(cons) = parts.peak_cons {
                *lock(&shared.peaks) = cons;
            }
            io.rec_cons = parts.rec_cons;
            io.input = parts.input;
            io.output = parts.output;
        }
        Err(err) => shared.fail(err),
    }
}

struct Pair {
    input: Option<cpal::Stream>,
    output: Option<cpal::Stream>,
    rec_cons: Option<Consumer<f32>>,
    peak_cons: Option<Consumer<f32>>,
    in_rate: u32,
    out_rate: u32,
    buffer: u32,
}

fn open_pair(
    input: Option<&cpal::Device>,
    hear: bool,
    output: Option<&cpal::Device>,
    buffer: u32,
    fixed: bool,
    shared: &Arc<Shared>,
) -> Result<Pair, String> {
    let mut pair = Pair {
        input: None,
        output: None,
        rec_cons: None,
        peak_cons: None,
        in_rate: 0,
        out_rate: 0,
        buffer,
    };
    let mut mon_cons = None;
    if let Some(device) = input {
        let supported = if hear {
            device
                .default_output_config()
                .map_err(|e| e.to_string())?
        } else {
            let ranges: Vec<_> = device
                .supported_input_configs()
                .map_err(|e| e.to_string())?
                .collect();
            pick_config(ranges, None).ok_or("no supported input format")?
        };
        let (config, used) = config_for(&supported, buffer, fixed);
        let channels = config.channels.max(1) as usize;
        let rate = config.sample_rate;
        let (rec_prod, rec_cons) = RingBuffer::new((rate as usize).max(8_000) * 2 * 6);
        let (peak_prod, peak_cons) = RingBuffer::new(8192);
        let (mon_prod, cons) = RingBuffer::<f32>::new((rate as usize).max(8_000) * 2);
        let stream = start_input(
            device,
            config,
            supported.sample_format(),
            Arc::clone(shared),
            rec_prod,
            peak_prod,
            mon_prod,
            channels,
        )?;
        pair.input = Some(stream);
        pair.rec_cons = Some(rec_cons);
        pair.peak_cons = Some(peak_cons);
        pair.in_rate = rate;
        pair.buffer = used;
        mon_cons = Some(cons);
    }
    if let Some(device) = output {
        let prefer = if pair.in_rate > 0 {
            Some(pair.in_rate)
        } else {
            None
        };
        let ranges: Vec<_> = device
            .supported_output_configs()
            .map_err(|e| e.to_string())?
            .collect();
        let supported = pick_config(ranges, prefer).ok_or("no supported output format")?;
        let (config, used) = config_for(&supported, buffer, fixed);
        let channels = config.channels.max(1) as usize;
        let rate = config.sample_rate;
        let stream = start_output(
            device,
            config,
            supported.sample_format(),
            Arc::clone(shared),
            mon_cons.take(),
            channels,
            rate,
        )?;
        pair.output = Some(stream);
        pair.out_rate = rate;
        if pair.in_rate == 0 {
            pair.buffer = used;
        }
    }
    Ok(pair)
}

fn start_input(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    shared: Arc<Shared>,
    rec: Producer<f32>,
    peaks: Producer<f32>,
    mon: Producer<f32>,
    channels: usize,
) -> Result<cpal::Stream, String> {
    let stream = match format {
        SampleFormat::F32 => {
            input_typed::<f32>(device, config, shared, rec, peaks, mon, channels)?
        }
        SampleFormat::I16 => {
            input_typed::<i16>(device, config, shared, rec, peaks, mon, channels)?
        }
        SampleFormat::U16 => {
            input_typed::<u16>(device, config, shared, rec, peaks, mon, channels)?
        }
        SampleFormat::I32 => {
            input_typed::<i32>(device, config, shared, rec, peaks, mon, channels)?
        }
        SampleFormat::F64 => {
            input_typed::<f64>(device, config, shared, rec, peaks, mon, channels)?
        }
        other => return Err(format!("unsupported input format {other}")),
    };
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn input_typed<T>(
    device: &cpal::Device,
    config: StreamConfig,
    shared: Arc<Shared>,
    mut rec: Producer<f32>,
    mut peaks: Producer<f32>,
    mut mon: Producer<f32>,
    channels: usize,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let err_shared = Arc::clone(&shared);
    let mut acc = 0.0f32;
    let mut filled = 0usize;
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                ingest::<T>(
                    data,
                    channels,
                    &shared,
                    &mut rec,
                    &mut peaks,
                    &mut mon,
                    &mut acc,
                    &mut filled,
                );
            },
            move |err| err_shared.fail(format!("Input device: {err}")),
            None,
        )
        .map_err(|e| e.to_string())
}

fn start_output(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    shared: Arc<Shared>,
    mon: Option<Consumer<f32>>,
    channels: usize,
    rate: u32,
) -> Result<cpal::Stream, String> {
    let stream = match format {
        SampleFormat::F32 => output_typed::<f32>(device, config, shared, mon, channels, rate)?,
        SampleFormat::I16 => output_typed::<i16>(device, config, shared, mon, channels, rate)?,
        SampleFormat::U16 => output_typed::<u16>(device, config, shared, mon, channels, rate)?,
        SampleFormat::I32 => output_typed::<i32>(device, config, shared, mon, channels, rate)?,
        SampleFormat::F64 => output_typed::<f64>(device, config, shared, mon, channels, rate)?,
        other => return Err(format!("unsupported output format {other}")),
    };
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn output_typed<T>(
    device: &cpal::Device,
    config: StreamConfig,
    shared: Arc<Shared>,
    mut mon: Option<Consumer<f32>>,
    channels: usize,
    rate: u32,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let err_shared = Arc::clone(&shared);
    let atk = 1.0 - (-1.0 / (0.008 * rate as f32)).exp();
    let rel = 1.0 - (-1.0 / (0.12 * rate as f32)).exp();
    let mut pos = 0.0f64;
    let mut seek_seen = 0u64;
    let mut hp_l = Biquad::highpass(rate as f32, 30.0, 0.707);
    let mut hp_r = Biquad::highpass(rate as f32, 30.0, 0.707);
    let mut hp_hz = 30.0f32;
    let mut env = 0.0f32;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let seq = shared.seek_seq.load(Ordering::Acquire);
                if seq != seek_seen {
                    seek_seen = seq;
                    pos = unbits(shared.seek_pos.load(Ordering::Relaxed)) as f64;
                }
                if shared.flush_monitor.load(Ordering::Relaxed) {
                    if let Some(cons) = mon.as_mut() {
                        while cons.pop().is_ok() {}
                    }
                }
                let window = lock(&shared.window).clone();
                let gen = shared.source_gen.load(Ordering::Relaxed);
                let length = unbits(shared.play_len.load(Ordering::Relaxed)) as f64;
                let mut playing = shared.playing.load(Ordering::Relaxed);
                let playback = unbits(shared.playback.load(Ordering::Relaxed));
                let monitor = unbits(shared.monitor.load(Ordering::Relaxed));
                let duck = unbits(shared.duck.load(Ordering::Relaxed));
                let recording = shared.recording.load(Ordering::Relaxed)
                    && !shared.rec_paused.load(Ordering::Relaxed);
                let hpf = unbits(shared.hpf.load(Ordering::Relaxed));
                let comp = unbits(shared.comp.load(Ordering::Relaxed));
                if hpf > 25.0 && (hpf - hp_hz).abs() > 0.5 {
                    hp_l = Biquad::highpass(rate as f32, hpf, 0.707);
                    hp_r = Biquad::highpass(rate as f32, hpf, 0.707);
                    hp_hz = hpf;
                }
                let mut peak_l = 0.0f32;
                let mut peak_r = 0.0f32;
                for frame in data.chunks_mut(channels.max(1)) {
                    let mut left = 0.0f32;
                    let mut right = 0.0f32;
                    if playing && window.source_gen == gen && window.rate == rate {
                        let rel = pos - window.start as f64;
                        if rel >= 0.0 {
                            let index = (rel * rate as f64) as usize;
                            let i = index * 2;
                            if i + 1 < window.samples.len() {
                                left = window.samples[i];
                                right = window.samples[i + 1];
                            }
                        }
                        let mut hold = false;
                        if shared.live_on.load(Ordering::Relaxed) {
                            let origin = shared.live_origin.load(Ordering::Relaxed) as f64;
                            let live_rate = shared.live_rate.load(Ordering::Relaxed).max(1) as f64;
                            let frame_at = origin + pos * live_rate;
                            let available = shared.take_frames.load(Ordering::Relaxed) as f64;
                            if frame_at >= (available - live_rate * 0.02).max(0.0) {
                                if shared.recording.load(Ordering::Relaxed) {
                                    hold = true;
                                } else {
                                    playing = false;
                                    shared.playing.store(false, Ordering::Relaxed);
                                }
                            }
                        }
                        if !hold {
                            pos += 1.0 / rate as f64;
                        }
                        if length > 0.0 && pos >= length {
                            playing = false;
                            shared.playing.store(false, Ordering::Relaxed);
                            pos = length;
                        }
                    }
                    left *= playback;
                    right *= playback;
                    if recording {
                        if let Some(cons) = mon.as_mut() {
                            if let (Ok(ml), Ok(mr)) = (cons.pop(), cons.pop()) {
                                left += ml * monitor * duck;
                                right += mr * monitor * duck;
                            }
                        }
                    }
                    if hpf > 25.0 {
                        left = hp_l.process(left);
                        right = hp_r.process(right);
                    }
                    if comp > 0.01 {
                        let level = left.abs().max(right.abs());
                        let coeff = if level > env { atk } else { rel };
                        env += (level - env) * coeff;
                        let gain = (env / 0.4).max(1.0).powf(-comp);
                        left *= gain;
                        right *= gain;
                    }
                    left = left.tanh();
                    right = right.tanh();
                    peak_l = peak_l.max(left.abs());
                    peak_r = peak_r.max(right.abs());
                    if let Some(slot) = frame.first_mut() {
                        *slot = T::from_sample(left);
                    }
                    if channels > 1 {
                        if let Some(slot) = frame.get_mut(1) {
                            *slot = T::from_sample(right);
                        }
                    }
                    for slot in frame.iter_mut().skip(2) {
                        *slot = T::from_sample(0.0);
                    }
                }
                shared.out_l.store(bits(peak_l), Ordering::Relaxed);
                shared.out_r.store(bits(peak_r), Ordering::Relaxed);
                shared.play_pos.store(bits(pos as f32), Ordering::Relaxed);
            },
            move |err| err_shared.fail(format!("Output device: {err}")),
            None,
        )
        .map_err(|e| e.to_string())
}

fn ingest<T>(
    data: &[T],
    channels: usize,
    shared: &Shared,
    rec: &mut Producer<f32>,
    peaks: &mut Producer<f32>,
    mon: &mut Producer<f32>,
    acc: &mut f32,
    filled: &mut usize,
) where
    T: Copy,
    f32: cpal::FromSample<T>,
{
    let channels = channels.max(1);
    let recording = shared.recording.load(Ordering::Relaxed) && !shared.rec_paused.load(Ordering::Relaxed);
    let monitor = shared.monitor_on.load(Ordering::Relaxed) && recording;
    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    let mut frames = 0u64;
    for frame in data.chunks(channels) {
        if frame.is_empty() {
            continue;
        }
        let left = f32::from_sample(frame[0]);
        let right = if frame.len() > 1 {
            f32::from_sample(frame[1])
        } else {
            left
        };
        peak_l = peak_l.max(left.abs());
        peak_r = peak_r.max(right.abs());
        if recording {
            if rec.push(left).is_err() || rec.push(right).is_err() {
                shared.fail("Recording dropped samples because the disk could not keep up.");
            }
            *acc = acc.max(left.abs()).max(right.abs());
            *filled += 1;
            frames += 1;
            if *filled >= PEAK_HOP {
                let _ = peaks.push(*acc);
                *acc = 0.0;
                *filled = 0;
            }
        }
        if monitor {
            let _ = mon.push(left);
            let _ = mon.push(right);
        }
    }
    if frames > 0 {
        shared.rec_frames.fetch_add(frames, Ordering::Relaxed);
    }
    shared.in_l.store(bits(peak_l), Ordering::Relaxed);
    shared.in_r.store(bits(peak_r), Ordering::Relaxed);
}

fn writer_loop(mut cons: Consumer<f32>, path: PathBuf, rate: u32, shared: Arc<Shared>) -> RecDone {
    let mut writer = Writer::create(&path, rate).ok();
    let mut error = writer
        .is_none()
        .then(|| "Could not create the recording file.".to_string());
    let mut peaks = Vec::new();
    let mut acc = 0.0f32;
    let mut filled = 0usize;
    let mut frames = 0u64;
    let mut pending: Option<f32> = None;
    loop {
        match cons.pop() {
            Ok(sample) => {
                if let Some(left) = pending.take() {
                    let right = sample;
                    if let Some(writer) = writer.as_mut() {
                        if let Err(err) = writer.write_stereo(left, right) {
                            error.get_or_insert(err);
                        }
                    }
                    append_take(&shared, left, right);
                    acc = acc.max(left.abs()).max(right.abs());
                    filled += 1;
                    frames += 1;
                    if filled >= PEAK_HOP {
                        peaks.push(acc);
                        acc = 0.0;
                        filled = 0;
                    }
                } else {
                    pending = Some(sample);
                }
            }
            Err(_) => {
                if shared.rec_stop.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
        }
    }
    if filled > 0 {
        peaks.push(acc);
    }
    if let Some(writer) = writer {
        if let Err(err) = writer.finish() {
            error.get_or_insert(err);
        }
    }
    RecDone {
        cons,
        path,
        frames,
        rate,
        peaks,
        error,
    }
}

fn append_take(shared: &Shared, left: f32, right: f32) {
    let mut open = lock(&shared.take_open);
    open.push(left);
    open.push(right);
    if open.len() >= TAKE_FRAMES * 2 {
        let sealed = std::mem::take(&mut *open);
        drop(open);
        lock(&shared.take_sealed).push(Arc::new(sealed));
    }
    shared.take_frames.fetch_add(1, Ordering::Relaxed);
}

fn clear_take(shared: &Shared) {
    lock(&shared.take_sealed).clear();
    lock(&shared.take_open).clear();
    shared.take_frames.store(0, Ordering::Relaxed);
}

fn sample_take(sealed: &[Arc<Vec<f32>>], open: &[f32], frame: u64) -> (f32, f32) {
    let chunk = (frame as usize) / TAKE_FRAMES;
    let offset = ((frame as usize) % TAKE_FRAMES) * 2;
    let buffer = if chunk < sealed.len() {
        sealed[chunk].as_slice()
    } else if chunk == sealed.len() {
        open
    } else {
        return (0.0, 0.0);
    };
    if offset + 1 < buffer.len() {
        (buffer[offset], buffer[offset + 1])
    } else {
        (0.0, 0.0)
    }
}

fn streamer_loop(shared: Arc<Shared>) {
    let mut live_tick = 0u32;
    while !shared.quit.load(Ordering::Relaxed) {
        let playing = shared.playing.load(Ordering::Relaxed);
        if playing {
            let pos = unbits(shared.play_pos.load(Ordering::Relaxed));
            let gen = shared.source_gen.load(Ordering::Relaxed);
            let stem = shared.stem_gen.load(Ordering::Relaxed);
            let rate = shared.out_rate.load(Ordering::Relaxed).max(1);
            let spec = lock(&shared.spec).clone();
            let window = lock(&shared.window).clone();
            let rendered = shared.rendered_stem.load(Ordering::Relaxed);
            let cover = window_cover(&window);
            let live = spec
                .as_ref()
                .is_some_and(|spec| matches!(spec.kind, PlayKind::Live { .. }));
            if live {
                live_tick = live_tick.wrapping_add(1);
            }
            let rebuild = spec.as_ref().is_some_and(|_| {
                window.source_gen != gen
                    || window.rate != rate
                    || rendered != stem
                    || pos + 0.05 < window.start
                    || pos + 1.5 > cover
                    || (live && live_tick % 4 == 0)
            });
            if rebuild {
                if let Some(spec) = spec.as_ref() {
                    let start = pos.max(0.0);
                    if spec.duration - start > 0.02 {
                        let cap = if live { 4.0 } else { 8.0 };
                        let len = (spec.duration - start).clamp(0.05, cap);
                        let samples = render_spec(&shared, spec, start, len, rate);
                        *lock(&shared.window) = AudioWindow {
                            start,
                            rate,
                            samples: Arc::new(samples),
                            source_gen: gen,
                        };
                        shared.rendered_stem.store(stem, Ordering::Relaxed);
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(if playing { 25 } else { 80 }));
    }
}

fn window_cover(window: &AudioWindow) -> f32 {
    if window.rate == 0 {
        return window.start;
    }
    window.start + (window.samples.len() / 2) as f32 / window.rate as f32
}

fn render_spec(shared: &Shared, spec: &PlaySpec, start: f32, len: f32, out_rate: u32) -> Vec<f32> {
    match &spec.kind {
        PlayKind::Demo { kind, seed } => demo::render(*kind, *seed, start, len, out_rate),
        PlayKind::File {
            path,
            start_frame,
            end_frame,
            rate,
        } => render_file(shared, path, *start_frame, *end_frame, *rate, start, len, out_rate),
        PlayKind::Stems { paths, rate } => {
            let gains = shared
                .stem_gain
                .iter()
                .map(|gain| unbits(gain.load(Ordering::Relaxed)))
                .collect::<Vec<_>>();
            let mut mix = Vec::new();
            for (path, gain) in paths.iter().zip(gains) {
                if gain <= 0.001 {
                    continue;
                }
                let part = render_file(shared, path, 0, u64::MAX, *rate, start, len, out_rate);
                if mix.is_empty() {
                    mix = vec![0.0; part.len()];
                }
                let n = mix.len().min(part.len());
                for i in 0..n {
                    mix[i] += part[i] * gain;
                }
            }
            if mix.is_empty() {
                vec![0.0; ((len * out_rate as f32) as usize) * 2]
            } else {
                mix
            }
        }
        PlayKind::Live { start_frame, rate } => {
            let origin = *start_frame + (start * *rate as f32) as u64;
            let frames = (len * *rate as f32) as usize;
            let sealed = lock(&shared.take_sealed).clone();
            let open = lock(&shared.take_open).clone();
            let mut stereo = vec![0.0f32; frames * 2];
            for i in 0..frames {
                let (left, right) = sample_take(&sealed, &open, origin + i as u64);
                stereo[i * 2] = left;
                stereo[i * 2 + 1] = right;
            }
            resample(&stereo, *rate, out_rate)
        }
    }
}

fn render_file(
    shared: &Shared,
    path: &std::path::Path,
    start_frame: u64,
    end_frame: u64,
    rate: u32,
    start_sec: f32,
    len_sec: f32,
    out_rate: u32,
) -> Vec<f32> {
    let src_start = start_frame.saturating_add((start_sec.max(0.0) * rate as f32) as u64);
    let want = (len_sec * rate as f32) as u64;
    let src_end = src_start.saturating_add(want).min(end_frame);
    if src_end <= src_start {
        return vec![0.0; ((len_sec * out_rate as f32) as usize).max(1) * 2];
    }
    match wavio::read_stereo(path, src_start, src_end - src_start) {
        Ok((samples, file_rate)) => resample(&samples, file_rate, out_rate),
        Err(err) => {
            shared.fail(err);
            vec![0.0; ((len_sec * out_rate as f32) as usize).max(1) * 2]
        }
    }
}

fn pick_config(
    mut ranges: Vec<SupportedStreamConfigRange>,
    prefer: Option<u32>,
) -> Option<SupportedStreamConfig> {
    if ranges.is_empty() {
        return None;
    }
    ranges.sort_by(|a, b| a.cmp_default_heuristics(b));
    let range = if let Some(rate) = prefer {
        ranges
            .iter()
            .rev()
            .find(|range| range.contains_rate(rate))
            .copied()
            .unwrap_or(*ranges.last().unwrap())
    } else {
        *ranges.last().unwrap()
    };
    if let Some(rate) = prefer {
        if range.contains_rate(rate) {
            return range.try_with_sample_rate(rate);
        }
    }
    let min = range.min_sample_rate();
    let max = range.max_sample_rate();
    let rate = [48_000, 44_100, 96_000, 88_200, 32_000, 16_000]
        .into_iter()
        .find(|rate| (min..=max).contains(rate))
        .unwrap_or(max);
    range.try_with_sample_rate(rate)
}

fn config_for(supported: &SupportedStreamConfig, buffer: u32, fixed: bool) -> (StreamConfig, u32) {
    let mut config = supported.config();
    if !fixed {
        config.buffer_size = BufferSize::Default;
        return (config, buffer);
    }
    let mut size = buffer.max(32);
    if let cpal::SupportedBufferSize::Range { min, max } = supported.buffer_size() {
        size = size.clamp(*min, *max);
    }
    config.buffer_size = BufferSize::Fixed(size);
    (config, size)
}

fn pick_device(
    devices: Option<impl Iterator<Item = cpal::Device>>,
    default: Option<cpal::Device>,
    wanted: &str,
) -> Option<cpal::Device> {
    if wanted.is_empty() {
        return default;
    }
    if let Some(devices) = devices {
        for device in devices {
            if device_name(&device) == wanted {
                return Some(device);
            }
        }
    }
    default
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|desc| desc.name().to_string())
        .unwrap_or_else(|_| "Unknown device".into())
}

pub const HEAR_PREFIX: &str = "Output: ";
const LEGACY_HEAR_PREFIX: &str = "Hear: ";

/// Saved loopback inputs used to be labeled "Hear:". Keep those names working.
pub fn normalize_input_device(wanted: String) -> String {
    match wanted.strip_prefix(LEGACY_HEAR_PREFIX) {
        Some(name) => format!("{HEAR_PREFIX}{name}"),
        None => wanted,
    }
}

fn loopback_name(wanted: &str) -> Option<&str> {
    wanted
        .strip_prefix(HEAR_PREFIX)
        .or_else(|| wanted.strip_prefix(LEGACY_HEAR_PREFIX))
}

fn refresh_device_lists(host: &cpal::Host, shared: &Shared) {
    let mut inputs: Vec<String> = host
        .input_devices()
        .map(|iter| iter.map(|device| device_name(&device)).collect())
        .unwrap_or_default();
    let outputs: Vec<String> = host
        .output_devices()
        .map(|iter| iter.map(|device| device_name(&device)).collect())
        .unwrap_or_default();
    for name in &outputs {
        inputs.push(format!("{HEAR_PREFIX}{name}"));
    }
    *lock(&shared.inputs) = inputs;
    *lock(&shared.outputs) = outputs;
}

/// An output chosen as an input is opened in loopback so the take is what that device plays.
fn capture_device(host: &cpal::Host, wanted: &str) -> (Option<cpal::Device>, bool) {
    if let Some(name) = loopback_name(wanted) {
        let device = host.output_devices().ok().and_then(|devices| {
            devices.into_iter().find(|device| device_name(device) == name)
        });
        (device, true)
    } else {
        (
            pick_device(host.input_devices().ok(), host.default_input_device(), wanted),
            false,
        )
    }
}

/// Windows playback-device volume. The output slider reads and sets this, so it
/// moves the same level as the system volume for that device.
pub fn system_volume(device_name: &str) -> Option<f32> {
    endpoint_volume(device_name).and_then(|volume| unsafe { volume.GetMasterVolumeLevelScalar().ok() })
}

pub fn set_system_volume(device_name: &str, level: f32) -> Result<(), String> {
    let volume = endpoint_volume(device_name).ok_or_else(|| "Could not open the system volume.".to_string())?;
    unsafe {
        volume
            .SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null())
            .map_err(|err| err.to_string())
    }
}

#[cfg(not(windows))]
fn endpoint_volume(_device_name: &str) -> Option<NoEndpoint> {
    None
}

#[cfg(not(windows))]
struct NoEndpoint;

#[cfg(not(windows))]
impl NoEndpoint {
    unsafe fn GetMasterVolumeLevelScalar(&self) -> Result<f32, String> {
        Err("System volume is only available on Windows.".into())
    }
    unsafe fn SetMasterVolumeLevelScalar(&self, _level: f32, _context: *const ()) -> Result<(), String> {
        Err("System volume is only available on Windows.".into())
    }
}

#[cfg(windows)]
fn endpoint_volume(device_name: &str) -> Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume> {
    use std::cell::RefCell;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    thread_local! {
        static CACHED: RefCell<Option<(String, IAudioEndpointVolume)>> = RefCell::new(None);
    }
    CACHED.with(|slot| {
        if let Some((name, volume)) = slot.borrow().as_ref() {
            if name == device_name {
                return Some(volume.clone());
            }
        }
        let volume = open_endpoint(device_name)?;
        *slot.borrow_mut() = Some((device_name.to_string(), volume.clone()));
        Some(volume)
    })
}

#[cfg(windows)]
fn open_endpoint(device_name: &str) -> Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = render_device(&enumerator, device_name)?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

#[cfg(windows)]
unsafe fn render_device(
    enumerator: &windows::Win32::Media::Audio::IMMDeviceEnumerator,
    device_name: &str,
) -> Option<windows::Win32::Media::Audio::IMMDevice> {
    use windows::Win32::Media::Audio::{eConsole, eRender, DEVICE_STATE_ACTIVE};

    let named = !device_name.is_empty() && device_name != "No output device";
    if named {
        let list = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        let count = list.GetCount().ok()?;
        for index in 0..count {
            let Ok(device) = list.Item(index) else {
                continue;
            };
            let friendly = device_label(&device, true);
            let desc = device_label(&device, false);
            if friendly.as_deref() == Some(device_name) || desc.as_deref() == Some(device_name) {
                return Some(device);
            }
        }
    }
    enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()
}

#[cfg(windows)]
unsafe fn device_label(device: &windows::Win32::Media::Audio::IMMDevice, friendly: bool) -> Option<String> {
    use windows::Win32::Devices::Properties::{DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName};
    use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
    use windows::Win32::System::Com::STGM_READ;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};

    let store = device.OpenPropertyStore(STGM_READ).ok()?;
    let key: DEVPROPKEY = if friendly {
        DEVPKEY_Device_FriendlyName
    } else {
        DEVPKEY_Device_DeviceDesc
    };
    let property = PROPERTYKEY { fmtid: key.fmtid, pid: key.pid };
    let mut value: PROPVARIANT = store.GetValue(&property).ok()?;
    let text = lpwstr(&value);
    let _ = PropVariantClear(&mut value);
    text
}

#[cfg(windows)]
unsafe fn lpwstr(value: &windows::Win32::System::Com::StructuredStorage::PROPVARIANT) -> Option<String> {
    use windows::Win32::System::Variant::VT_LPWSTR;
    let inner = &value.Anonymous.Anonymous;
    if inner.vt != VT_LPWSTR {
        return None;
    }
    let text = inner.Anonymous.pwszVal;
    if text.is_null() {
        return None;
    }
    text.to_string().ok()
}

#[cfg(all(test, windows))]
mod volume_tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn probe_running_gainforge_sessions() {
        let mut pids = Vec::new();
        if let Ok(output) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Get-Process gainforge | Select-Object -ExpandProperty Id"])
            .output()
        {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if let Ok(pid) = line.trim().parse::<u32>() {
                    pids.push(pid);
                }
            }
        }
        println!("gainforge pids {pids:?}");
        for pid in pids {
            println!("pid {pid} sessions {:?}", sessions_for_pid(pid));
        }
    }

    #[test]
    fn probe_volume_on_each_output() {
        let host = cpal::default_host();
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                let name = device_name(&device);
                let level = system_volume(&name);
                println!("volume {name:?} -> {level:?}");
                if let Some(level) = level {
                    let nudged = if level > 0.08 { level - 0.03 } else { (level + 0.03).min(1.0) };
                    match set_system_volume(&name, nudged) {
                        Ok(()) => {
                            let read = system_volume(&name);
                            println!("  set {nudged:.3} read {read:?}");
                            let _ = set_system_volume(&name, level);
                        }
                        Err(err) => println!("  set failed {err}"),
                    }
                }
            }
        }
    }

    #[test]
    fn output_slider_writes_the_windows_device_volume() {
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            eprintln!("skipping: no default output device");
            return;
        };
        let name = device_name(&device);
        let Some(level) = system_volume(&name) else {
            eprintln!("skipping: no volume for {name}");
            return;
        };
        let nudged = if level > 0.08 { level - 0.04 } else { (level + 0.04).min(1.0) };
        set_system_volume(&name, nudged).expect("set");
        let read = system_volume(&name).expect("reread");
        set_system_volume(&name, level).expect("restore");
        assert!((read - nudged).abs() < 0.025, "{name}: set {nudged:.3}, read {read:.3}");
        let restored = system_volume(&name).expect("restored");
        assert!(
            (restored - level).abs() < 0.025,
            "left volume at {restored:.3}, wanted {level:.3}"
        );
    }

    fn sessions_for_pid(pid: u32) -> Vec<String> {
        use windows::Win32::Media::Audio::{
            eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
            MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
        };
        use windows::core::Interface;

        let mut found = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return found;
            };
            let Ok(list) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return found;
            };
            let Ok(count) = list.GetCount() else {
                return found;
            };
            for index in 0..count {
                let Ok(device) = list.Item(index) else {
                    continue;
                };
                let Some(friendly) = device_label(&device, true) else {
                    continue;
                };
                let Ok(manager): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(session_count) = sessions.GetCount() else {
                    continue;
                };
                for session_index in 0..session_count {
                    let Ok(control) = sessions.GetSession(session_index) else {
                        continue;
                    };
                    let Ok(control2): Result<IAudioSessionControl2, _> = control.cast() else {
                        continue;
                    };
                    if control2.GetProcessId().ok() == Some(pid) {
                        let state = control.GetState().ok();
                        found.push(format!("{friendly} state={state:?}"));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn probe_output_devices_and_gainforge_sessions() {
        use windows::Win32::Media::Audio::{
            eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
            MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
        };
        use windows::core::Interface;

        let host = cpal::default_host();
        println!(
            "cpal default {:?}",
            host.default_output_device().map(|device| device_name(&device))
        );
        if let Ok(devices) = host.output_devices() {
            for device in devices {
                println!("cpal output {}", device_name(&device));
            }
        }

        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("enumerator");
            let default = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .expect("default");
            println!(
                "wasapi default friendly={:?} desc={:?}",
                device_label(&default, true),
                device_label(&default, false)
            );
            let list = enumerator
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .expect("list");
            let count = list.GetCount().expect("count");
            for index in 0..count {
                let device = list.Item(index).expect("item");
                let friendly = device_label(&device, true);
                let manager: IAudioSessionManager2 =
                    device.Activate(CLSCTX_ALL, None).expect("session manager");
                let sessions = manager.GetSessionEnumerator().expect("sessions");
                let session_count = sessions.GetCount().expect("session count");
                let mut pids = Vec::new();
                for session_index in 0..session_count {
                    let control = sessions.GetSession(session_index).expect("session");
                    let control2: IAudioSessionControl2 = control.cast().expect("session2");
                    if let Ok(pid) = control2.GetProcessId() {
                        pids.push(pid);
                        let ident = control2
                            .GetSessionIdentifier()
                            .ok()
                            .and_then(|ptr| ptr.to_string().ok());
                        if ident
                            .as_deref()
                            .is_some_and(|text| text.to_ascii_lowercase().contains("gainforge"))
                        {
                            println!("  gainforge session on {friendly:?}: pid {pid} {ident:?}");
                        }
                    }
                }
                println!("wasapi {friendly:?} session pids {pids:?}");
            }
        }

        let engine = Engine::start();
        thread::sleep(Duration::from_millis(400));
        let pid = std::process::id();
        println!(
            "engine start input={} output={} sessions={:?}",
            engine.input_name(),
            engine.output_name(),
            sessions_for_pid(pid)
        );
        engine.set_buffer(512);
        engine.set_input("Output: Høyttalere (Realtek(R) Audio)".into());
        thread::sleep(Duration::from_millis(1500));
        println!(
            "after loopback input={} output={} sessions={:?}",
            engine.input_name(),
            engine.output_name(),
            sessions_for_pid(pid)
        );
        engine.set_output("PHL 346E2C (HD Audio Driver for Display Audio)".into());
        thread::sleep(Duration::from_millis(1500));
        println!("after PHL output={} sessions={:?}", engine.output_name(), sessions_for_pid(pid));
        engine.set_output("Høyttalere (Realtek(R) Audio)".into());
        thread::sleep(Duration::from_millis(1500));
        println!("after Realtek output={} sessions={:?}", engine.output_name(), sessions_for_pid(pid));
        engine.set_output(String::new());
        thread::sleep(Duration::from_millis(1500));
        println!("after default output={} sessions={:?}", engine.output_name(), sessions_for_pid(pid));
    }
}

