//! Each encoder owns its pipe and trailer. No pipe or filesystem write blocks the actor or GPU.
use super::{Codec, Spec};
use crate::preview::layout::RecordingPixels;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const QUEUE: usize = 6;

pub(super) fn ffmpeg() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("MAPGYVER_RECORDER_FFMPEG") {
        let path = PathBuf::from(path);
        if !path.is_absolute() || !path.is_file() {
            return Err("MAPGYVER_RECORDER_FFMPEG must name an absolute FFmpeg executable".into());
        }
        return Ok(path);
    }
    let executable = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(bundled) = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.parent()
                .map(|directory| directory.join(format!("mapgyver-{executable}")))
        })
        .filter(|path| path.is_file())
    {
        return Ok(bundled);
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join(executable))
        .find(|path| path.is_file())
        .or_else(|| {
            #[cfg(target_os = "linux")]
            {
                let packaged = PathBuf::from("/usr/bin/ffmpeg");
                packaged.is_file().then_some(packaged)
            }
            #[cfg(not(target_os = "linux"))]
            None
        })
        .ok_or(
            "The Recorder's FFmpeg executable is missing. Reinstall MapGyver or set MAPGYVER_RECORDER_FFMPEG.".into(),
        )
}

fn process(ffmpeg: &Path) -> Command {
    let mut command = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

impl Codec {
    fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::H264 => &[
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "ultrafast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
            ],
            Self::H265 => &[
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-tag:v",
                "hvc1",
            ],
            Self::ProRes => &[
                "-c:v",
                "prores_ks",
                "-threads",
                "4",
                "-profile:v",
                "2",
                "-pix_fmt",
                "yuv422p10le",
            ],
            Self::Hap => &["-c:v", "hap", "-threads", "4", "-format", "hap"],
        }
    }

    fn container(self) -> &'static str {
        match self {
            Self::H264 | Self::H265 => "mp4",
            Self::ProRes | Self::Hap => "mov",
        }
    }
}

fn command(ffmpeg: &Path, spec: &Spec, width: u32, height: u32) -> Command {
    let mut command = process(ffmpeg);
    let large_realtime_hevc = spec.realtime
        && matches!(spec.codec, Codec::H265)
        && u64::from(width) * u64::from(height) * u64::from(spec.fps) > 1920 * 1080 * 60;
    let hevc_workers = if large_realtime_hevc {
        let cpus = thread::available_parallelism().map_or(4, |count| count.get());
        (cpus.saturating_sub(4) / spec.tracks.len().max(1)).clamp(2, 8)
    } else {
        2
    };
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-filter_threads",
            if hevc_workers >= 6 { "2" } else { "1" },
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            &format!("{width}x{height}"),
            "-framerate",
            &spec.fps.to_string(),
            "-i",
            "pipe:0",
            "-an",
        ])
        .args(spec.codec.arguments());
    if matches!(spec.codec, Codec::H265) {
        command.args([
            "-threads",
            "4",
            "-x265-params",
            &format!("pools={hevc_workers}:frame-threads=2:log-level=error"),
        ]);
    }
    command
        .args(["-f", spec.codec.container()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    command
}

/// Exercise the actual encoder at the take dimensions before applying any show actions.
pub(super) fn probe(ffmpeg: &Path, spec: &Spec, folder: &Path, cancelled: impl Fn() -> bool) -> Result<(), String> {
    let path = folder.join("encoder-check.tmp");
    let mut encoder = launch(ffmpeg, spec, &path)?;
    let check = (|| {
        let bytes = spec.extent.width() as usize * spec.extent.height() as usize * 4;
        encoder.frame(vec![0; bytes].into(), 1)?;
        encoder.end();
        await_all(std::slice::from_mut(&mut encoder), Duration::from_secs(12), cancelled)
    })();
    drop(encoder);
    let _ = fs::remove_file(path);
    check
}

type Frame = (RecordingPixels, u32);

/// Keep the already finalized video intact until its audio-bearing replacement is complete.
pub(super) fn embed_audio(ffmpeg: &Path, codec: Codec, directory: &Path, files: &[String]) -> Result<(), String> {
    let audio_encoder = match codec {
        Codec::H264 | Codec::H265 => "aac",
        Codec::ProRes | Codec::Hap => "pcm_s16le",
    };
    for file in files {
        let source = directory.join(file);
        let output = directory.join(format!(".audio-{file}"));
        let log = directory.join(format!(".audio-{file}.log"));
        let stderr = File::create(&log).map_err(|error| error.to_string())?;
        let mut child = process(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-n", "-i"])
            .arg(&source)
            .arg("-i")
            .arg(directory.join("Audio.wav"))
            .args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", audio_encoder])
            .arg(&output)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .map_err(|error| format!("Could not open the audio muxer: {error}"))?;
        // This is a linear disk copy, not a second render. Allow larger takes longer to close.
        let size = fs::metadata(&source).map_or(0, |metadata| metadata.len());
        let deadline = Instant::now() + Duration::from_secs(30 + (size / (16 * 1024 * 1024)).min(600));
        let mut status = None;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(result)) => {
                    status = Some(result);
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(12)),
                Err(_) => break,
            }
        }
        if !status.is_some_and(|status| status.success()) {
            if status.is_none() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let mut message = String::new();
            if let Ok(file) = File::open(&log) {
                let _ = file.take(8192).read_to_string(&mut message);
            }
            return Err(format!("Could not embed audio in {file}. {}", message.trim()));
        }
        fs::rename(&output, &source).map_err(|error| format!("Could not finalize audio in {file}: {error}"))?;
        let _ = fs::remove_file(log);
    }
    Ok(())
}

pub(super) struct Encoder {
    child: Arc<Mutex<Child>>,
    sender: Option<SyncSender<Frame>>,
    thread: Option<JoinHandle<()>>,
    result: Receiver<Result<(), String>>,
    pending: Arc<AtomicUsize>,
    log: PathBuf,
    file: String,
    done: bool,
}

pub(super) fn track_name(index: usize, label: &str, codec: Codec) -> String {
    let safe: String = label
        .chars()
        .take(80)
        .map(|character| {
            if character.is_alphanumeric() || matches!(character, '-' | '_' | ' ') {
                character
            } else {
                '_'
            }
        })
        .collect();
    format!("{:02}-{}.{}", index + 1, safe.trim(), codec.container())
}

pub(super) fn launch(ffmpeg: &Path, spec: &Spec, path: &Path) -> Result<Encoder, String> {
    let log = path.with_extension(format!(
        "{}.encoder.log",
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    let stderr = File::create(&log).map_err(|error| error.to_string())?;
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut child = command(ffmpeg, spec, spec.extent.width(), spec.extent.height())
        .arg(path)
        .stderr(stderr)
        .spawn()
        .map_err(|error| format!("Could not launch FFmpeg at {}: {error}", ffmpeg.display()))?;
    let mut stdin = child.stdin.take().expect("piped encoder input");
    let child = Arc::new(Mutex::new(child));
    let process = child.clone();
    let diagnostic = log.clone();
    let (sender, frames) = mpsc::sync_channel::<Frame>(QUEUE);
    let (reply, result) = mpsc::sync_channel(1);
    let pending = Arc::new(AtomicUsize::new(0));
    let writing = pending.clone();
    let thread = thread::Builder::new()
        .name("mapgyver-recorder-encoder".into())
        .spawn(move || {
            let write = (|| -> io::Result<()> {
                while let Ok((pixels, copies)) = frames.recv() {
                    let result = (0..copies).try_for_each(|_| stdin.write_all(pixels.as_ref()));
                    writing.fetch_sub(1, Ordering::Release);
                    result?;
                }
                Ok(())
            })();
            drop(stdin);
            let result = loop {
                let status = process.lock().unwrap().try_wait();
                match status {
                    Ok(None) => thread::sleep(Duration::from_millis(5)),
                    Ok(Some(status)) => {
                        if status.success() {
                            break write.map_err(|error| error.to_string());
                        }
                        let mut message = String::new();
                        if let Ok(file) = File::open(&diagnostic) {
                            let _ = file.take(8192).read_to_string(&mut message);
                        }
                        break Err(format!("FFmpeg exited with {status}. {}", message.trim()));
                    }
                    Err(error) => break Err(error.to_string()),
                }
            };
            let _ = reply.send(result);
        });
    match thread {
        Ok(thread) => Ok(Encoder {
            child,
            sender: Some(sender),
            thread: Some(thread),
            result,
            pending,
            log,
            file,
            done: false,
        }),
        Err(error) => {
            let mut child = child.lock().unwrap();
            let _ = child.kill();
            let _ = child.wait();
            Err(error.to_string())
        }
    }
}

impl Encoder {
    /// There is one producer per take. After checking all tracks, only the
    /// pipe workers can change their occupancy before the frame set is sent.
    pub fn can_accept(&mut self) -> Result<bool, String> {
        if self.ready()? {
            return Err(format!("{} encoder stopped", self.file));
        }
        Ok(self.pending.load(Ordering::Acquire) < QUEUE)
    }

    pub fn frame(&mut self, pixels: RecordingPixels, copies: u32) -> Result<(), String> {
        if self.try_frame(pixels, copies)? {
            return Ok(());
        }
        Err(format!(
            "{} could not keep up with the selected recording settings",
            self.file
        ))
    }

    pub fn frame_perfect(&mut self, pixels: RecordingPixels, interrupted: impl Fn() -> bool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(25);
        while !self.can_accept()? {
            if interrupted() || Instant::now() >= deadline {
                return Err(format!("{} stopped accepting frames", self.file));
            }
            thread::sleep(Duration::from_millis(2));
        }
        self.frame(pixels, 1)
    }

    fn try_frame(&self, pixels: RecordingPixels, copies: u32) -> Result<bool, String> {
        let sender = self.sender.as_ref().ok_or("Encoder input is closed")?;
        self.pending.fetch_add(1, Ordering::Relaxed);
        let result = sender.try_send((pixels, copies));
        if result.is_err() {
            self.pending.fetch_sub(1, Ordering::Relaxed);
        }
        match result {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err(match self.result.try_recv() {
                Ok(Err(message)) => format!("{}: {message}", self.file),
                _ => format!("{} encoder stopped", self.file),
            }),
        }
    }

    pub fn end(&mut self) {
        self.sender.take();
    }

    fn ready(&mut self) -> Result<bool, String> {
        if self.done {
            return Ok(true);
        }
        match self.result.try_recv() {
            Ok(Ok(())) => {
                self.done = true;
                let _ = fs::remove_file(&self.log);
                Ok(true)
            }
            Ok(Err(error)) => Err(format!("{}: {error}", self.file)),
            Err(mpsc::TryRecvError::Empty) => Ok(false),
            Err(mpsc::TryRecvError::Disconnected) => Err(format!("{} encoder worker disconnected", self.file)),
        }
    }
}

pub(super) fn await_all(
    encoders: &mut [Encoder],
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut complete = true;
        for encoder in encoders.iter_mut() {
            complete &= encoder.ready()?;
        }
        if complete {
            return Ok(());
        }
        if cancelled() {
            return Err("Recording cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("FFmpeg timed out while finalizing".into());
        }
        thread::sleep(Duration::from_millis(8));
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.end();
        if !self.done {
            let _ = self.child.lock().unwrap().kill();
        }
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}
