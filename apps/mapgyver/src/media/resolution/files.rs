//! Intrinsic file dimensions are available to the Inspector without starting playback.
use crate::media::protocol::{ChannelSource, MediaKind};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits};
use golden_video::Extent2D;
use image::{ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufReader, Cursor, Read},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

const FILE_LIMIT: usize = 256;
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const MAX_PICTURE_BYTES: u64 = 64 * 1024 * 1024;
type Key = (MediaKind, PathBuf);
type Fingerprint = (u64, SystemTime);

#[derive(Clone, Copy)]
struct Observation {
    fingerprint: Option<Fingerprint>,
    extent: Option<Extent2D>,
    checked: Instant,
    pending: bool,
}

#[derive(Default)]
pub(super) struct FileResolutions(Mutex<Option<Probe>>);

impl FileResolutions {
    pub fn read(&self, source: &ChannelSource, root: Option<&Path>) -> Option<Extent2D> {
        let (kind, file) = match source {
            ChannelSource::Picture { file: Some(file) } => (MediaKind::Picture, file),
            #[cfg(feature = "video-files")]
            ChannelSource::Video { file: Some(file) } => (MediaKind::Video, file),
            _ => return None,
        };
        let mut probe = self.0.lock().ok()?;
        if probe.is_none() {
            *probe = Some(Probe::start()?);
        }
        probe
            .as_ref()?
            .read((kind, file.resolve(root.unwrap_or_else(|| Path::new(".")))))
    }
}

struct Probe {
    worker: BoundedWorker<Key, ()>,
    observations: Arc<Mutex<HashMap<Key, Observation>>>,
}

impl Probe {
    fn start() -> Option<Self> {
        static POOL: OnceLock<RetirementPool> = OnceLock::new();
        let observations = Arc::new(Mutex::new(HashMap::<Key, Observation>::new()));
        let results = observations.clone();
        let worker = BoundedWorker::<Key, ()>::spawn(
            "mapgyver-file-resolutions",
            POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(2).unwrap())),
            WorkerLimits {
                command_items: 32,
                command_weight: 32,
                event_items: 1,
                event_weight: 1,
            },
            move |context| {
                while let Some(key) = context.receive() {
                    let previous = results.lock().unwrap()[&key];
                    let fingerprint = fingerprint(&key.1);
                    let extent = if fingerprint == previous.fingerprint && previous.extent.is_some() {
                        previous.extent
                    } else {
                        fingerprint.and_then(|(bytes, _)| match key.0 {
                            MediaKind::Picture if bytes <= MAX_PICTURE_BYTES => picture(&key.1),
                            #[cfg(feature = "video-files")]
                            MediaKind::Video => video(&key.1, context.cancellation().clone()),
                            _ => None,
                        })
                    };
                    // Recheck the file if it changed while the codec was reading its headers.
                    let current = fingerprint == self::fingerprint(&key.1);
                    results.lock().unwrap().insert(
                        key,
                        Observation {
                            fingerprint: if current { fingerprint } else { None },
                            extent: if current { extent } else { None },
                            checked: Instant::now(),
                            pending: false,
                        },
                    );
                }
            },
        )
        .ok()?;
        Some(Self { worker, observations })
    }

    fn read(&self, key: Key) -> Option<Extent2D> {
        let mut observations = self.observations.lock().ok()?;
        let now = Instant::now();
        if let Some(value) = observations.get_mut(&key) {
            let interval = if value.extent.is_some() {
                REFRESH_INTERVAL
            } else {
                Duration::from_secs(5)
            };
            if !value.pending && now.duration_since(value.checked) >= interval {
                value.pending = self.worker.send_weighted(key, 1).is_ok();
            }
            return value.extent;
        }
        if observations.len() == FILE_LIMIT {
            let oldest = observations
                .iter()
                .filter(|(_, value)| !value.pending)
                .min_by_key(|(_, value)| value.checked)
                .map(|(key, _)| key.clone())?;
            observations.remove(&oldest);
        }
        self.worker.send_weighted(key.clone(), 1).ok()?;
        observations.insert(
            key,
            Observation {
                fingerprint: None,
                extent: None,
                checked: now,
                pending: true,
            },
        );
        None
    }
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let file = fs::metadata(path).ok()?;
    if !file.is_file() {
        return None;
    }
    Some((file.len(), file.modified().ok()?))
}

fn picture(path: &Path) -> Option<Extent2D> {
    let mut reader = ImageReader::new(BufReader::new(File::open(path).ok()?))
        .with_guessed_format()
        .ok()?;
    let (width, height, orientation) = match reader.format()? {
        ImageFormat::Png => {
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(MAX_PICTURE_BYTES);
            reader.limits(limits);
            let mut decoder = reader.into_decoder().ok()?;
            let (width, height) = decoder.dimensions();
            (width, height, decoder.orientation().ok()?)
        }
        ImageFormat::Jpeg => {
            let mut encoded = Vec::new();
            reader
                .into_inner()
                .take(MAX_PICTURE_BYTES + 1)
                .read_to_end(&mut encoded)
                .ok()?;
            if encoded.len() as u64 > MAX_PICTURE_BYTES {
                return None;
            }
            let mut decoder = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&encoded)).ok()?;
            let (width, height) = decoder.dimensions();
            (width, height, decoder.orientation().ok()?)
        }
        ImageFormat::WebP => {
            let mut decoder = image_webp::WebPDecoder::new(reader.into_inner()).ok()?;
            if decoder.is_animated() {
                return None;
            }
            decoder.set_memory_limit(MAX_PICTURE_BYTES as usize);
            let (width, height) = decoder.dimensions();
            let orientation = decoder
                .exif_metadata()
                .ok()?
                .as_deref()
                .and_then(Orientation::from_exif_chunk)
                .unwrap_or(Orientation::NoTransforms);
            (width, height, orientation)
        }
        _ => return None,
    };
    match orientation {
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH => {
            Extent2D::new(height, width).ok()
        }
        _ => Extent2D::new(width, height).ok(),
    }
}

#[cfg(feature = "video-files")]
fn video(path: &Path, cancel: golden_io::WorkerCancellation) -> Option<Extent2D> {
    let deadline = Instant::now() + REFRESH_INTERVAL;
    let decoder = golden_video::decode::Decoder::open_with_interrupt(
        path,
        golden_video::decode::DecodeLimits {
            max_pixels: u64::from(super::MAX_CHANNEL_DIMENSION).pow(2),
            max_cpu_frame_bytes: 64 * 1024 * 1024,
            max_packet_bytes: 16 * 1024 * 1024,
            max_packets_per_frame: 256,
            software_threads: Default::default(),
        },
        move || cancel.is_cancelled() || Instant::now() >= deadline,
    )
    .ok()?;
    let info = decoder.info();
    Extent2D::new(info.width, info.height).ok()
}
