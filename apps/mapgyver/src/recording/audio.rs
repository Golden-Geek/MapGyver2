//! Timestamped stereo/mono capture of Golden's post-gain virtual buses.
use std::{
    fs::File,
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const QUEUE: usize = 64;

#[derive(Clone, Default)]
pub(crate) struct AudioHub(Arc<Mutex<Option<Subscriber>>>);

#[derive(Clone)]
pub(crate) struct Subscriber {
    id: Uuid,
    pub(crate) project: Uuid,
    pub(crate) lanes: Arc<[usize]>,
    output: SyncSender<Packet>,
}

pub(super) struct AudioInput {
    hub: AudioHub,
    id: Uuid,
    pub(super) packets: Receiver<Packet>,
}

pub(super) struct Packet {
    starts_at: Instant,
    rate: u32,
    samples: Vec<i16>,
}

impl AudioHub {
    pub(super) fn subscribe(&self, id: Uuid, project: Uuid, lanes: &[usize]) -> AudioInput {
        let (output, packets) = mpsc::sync_channel(QUEUE);
        *self.0.lock().unwrap() = Some(Subscriber {
            id,
            project,
            lanes: lanes.into(),
            output,
        });
        AudioInput {
            hub: self.clone(),
            id,
            packets,
        }
    }

    #[cfg(feature = "video-files")]
    pub(crate) fn active(&self, project: Uuid, channel_count: usize) -> Option<Subscriber> {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .filter(|subscriber| {
                subscriber.project == project && subscriber.lanes.iter().all(|&lane| lane < channel_count)
            })
            .cloned()
    }
}

impl Drop for AudioInput {
    fn drop(&mut self) {
        let mut current = self.hub.0.lock().unwrap();
        if current.as_ref().is_some_and(|subscriber| subscriber.id == self.id) {
            current.take();
        }
    }
}

#[cfg(feature = "video-files")]
impl Subscriber {
    pub(crate) fn publish(&self, block: &golden_audio::VirtualOutputBlock<'_>) {
        if self
            .lanes
            .iter()
            .any(|&lane| (lane + 1) * block.frames > block.samples.len())
        {
            return;
        }
        let mut samples = Vec::with_capacity(block.frames * self.lanes.len());
        for frame in 0..block.frames {
            for &lane in self.lanes.iter() {
                let sample = block.samples[lane * block.frames + frame];
                samples.push((sample.clamp(-1.0, 1.0) * 32767.0).round() as i16);
            }
        }
        // A dropped packet leaves a timestamp gap, filled with silence rather than shifting sync.
        let _ = self.output.try_send(Packet {
            starts_at: block.starts_at,
            rate: block.sample_rate,
            samples,
        });
    }
}

pub(super) struct Wave {
    out: BufWriter<File>,
    rate: u32,
    channels: usize,
    frames: u64,
    captured: u64,
    started: bool,
}

impl Wave {
    pub(super) fn open(path: &Path, channels: usize) -> io::Result<Self> {
        let rate = golden_audio::AudioEngineConfig::default().sample_rate.get();
        let mut out = BufWriter::new(File::create_new(path)?);
        out.write_all(&[0; 44])?;
        Ok(Self {
            out,
            rate,
            channels,
            frames: 0,
            captured: 0,
            started: false,
        })
    }

    fn samples_at(&self, time: Duration) -> u64 {
        ((time.as_nanos() * u128::from(self.rate) + 500_000_000) / 1_000_000_000) as u64
    }

    pub(super) fn packet(&mut self, epoch: Instant, packet: Packet) -> io::Result<()> {
        if packet.rate != self.rate || packet.samples.len() % self.channels != 0 {
            return Err(io::Error::other("Audio layout changed during the take"));
        }
        let start = packet.starts_at.checked_duration_since(epoch).map_or_else(
            || -(self.samples_at(epoch.duration_since(packet.starts_at)) as i64),
            |delta| self.samples_at(delta) as i64,
        );
        let packet_frames = (packet.samples.len() / self.channels) as i64;
        if start + packet_frames <= 0 {
            return Ok(());
        }
        let start = if self.started && start.abs_diff(self.frames as i64) <= u64::from(self.rate / 250) {
            // Blocks are contiguous in the PCM clock. Preserve samples through small variations
            // in the tap's presentation estimate, correcting larger discontinuities by time.
            self.frames as i64
        } else {
            start
        };
        let skip = (self.frames as i64 - start).clamp(0, packet_frames) as usize;
        if skip * self.channels == packet.samples.len() {
            return Ok(());
        }
        self.pad(start.max(0) as u64)?;
        let samples = &packet.samples[skip * self.channels..];
        let frames = (samples.len() / self.channels) as u64;
        self.sized(self.frames + frames)?;
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for sample in samples {
            bytes.extend(sample.to_le_bytes());
        }
        self.out.write_all(&bytes)?;
        self.frames += frames;
        self.captured += frames;
        self.started = true;
        Ok(())
    }

    fn sized(&self, frames: u64) -> io::Result<u32> {
        u32::try_from(frames.saturating_mul(2 * self.channels as u64))
            .ok()
            .filter(|&bytes| bytes <= u32::MAX - 36)
            .ok_or_else(|| io::Error::other("Audio is too long for a WAV file"))
    }

    fn pad(&mut self, to: u64) -> io::Result<()> {
        let mut remaining = self.sized(to.saturating_sub(self.frames))?;
        self.sized(to.max(self.frames))?;
        let silence = [0; 8192];
        while remaining != 0 {
            let bytes = remaining.min(silence.len() as u32);
            self.out.write_all(&silence[..bytes as usize])?;
            remaining -= bytes;
        }
        self.frames = self.frames.max(to);
        Ok(())
    }

    pub(super) fn finish(mut self, duration: Duration) -> io::Result<u64> {
        let frames = self.samples_at(duration);
        let bytes = self.sized(frames)?;
        self.pad(frames)?;
        self.out.flush()?;
        self.out.get_mut().set_len(u64::from(bytes) + 44)?;
        self.out.seek(SeekFrom::Start(0))?;
        self.out.write_all(b"RIFF")?;
        self.out.write_all(&(36 + bytes).to_le_bytes())?;
        self.out.write_all(b"WAVEfmt ")?;
        self.out.write_all(&16u32.to_le_bytes())?;
        self.out.write_all(&1u16.to_le_bytes())?;
        self.out.write_all(&(self.channels as u16).to_le_bytes())?;
        self.out.write_all(&self.rate.to_le_bytes())?;
        self.out
            .write_all(&(self.rate * self.channels as u32 * 2).to_le_bytes())?;
        self.out.write_all(&(self.channels as u16 * 2).to_le_bytes())?;
        self.out.write_all(&16u16.to_le_bytes())?;
        self.out.write_all(b"data")?;
        self.out.write_all(&bytes.to_le_bytes())?;
        self.out.flush()?;
        self.out.get_ref().sync_all()?;
        Ok(self.captured.min(frames))
    }
}
