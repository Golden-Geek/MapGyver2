//! One sensor and one reader per used mode, shared by Screen and preview hosts.
//! The capture worker applies live settings to stable channel image streams.
use super::{
    KinectMode, KinectSettings, LiveSettings,
    pixels::{Colorizer, Samples},
    sdk::Sensor,
};
use crate::media::{
    CapturedChannels,
    protocol::{ChannelReference, ChannelSource},
};
use golden_io::WorkerNotifier;
use golden_video::{
    AlphaMode, ColorEncoding, PixelFormat, TextureDescriptor,
    image::{ImageData, ImageStream},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(crate) struct Observation {
    pub mode: KinectMode,
    pub stream: ImageStream,
}

impl PartialEq for Observation {
    fn eq(&self, other: &Self) -> bool {
        self.mode == other.mode && self.stream.id() == other.stream.id()
    }
}
pub(crate) type Observations = HashMap<ChannelReference, Observation>;

struct Output {
    id: uuid::Uuid,
    state: Mutex<OutputState>,
    notify: WorkerNotifier,
}

struct OutputState {
    settings: Arc<LiveSettings>,
    observation: Option<Observation>,
}

impl Output {
    fn new(settings: Arc<LiveSettings>, notify: WorkerNotifier) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            state: Mutex::new(OutputState {
                settings,
                observation: None,
            }),
            notify,
        }
    }

    fn bind(&self, settings: Arc<LiveSettings>) {
        self.state.lock().unwrap().settings = settings;
    }

    fn observe(&self, feed: &Feed) {
        let mut state = self.state.lock().unwrap();
        if state.settings.get().mode != feed.settings.mode {
            return;
        }
        let next = feed.last_frame.map(|_| Observation {
            mode: feed.settings.mode,
            stream: feed.stream.clone(),
        });
        if state.observation != next {
            state.observation = next;
            drop(state);
            self.notify.notify();
        }
    }
}

pub(crate) struct Consumer {
    outputs: HashMap<ChannelReference, Arc<Output>>,
    notify: WorkerNotifier,
}

impl Consumer {
    pub fn new(notify: WorkerNotifier) -> Self {
        Self {
            outputs: HashMap::new(),
            notify,
        }
    }

    pub fn clear(&mut self) {
        self.outputs.clear();
    }

    pub fn sync(
        &mut self,
        capture: &CapturedChannels,
        demand: &[ChannelReference],
        limit: usize,
    ) -> Result<(), String> {
        let demand: HashSet<_> = demand.iter().copied().collect();
        let wanted: HashMap<_, _> = capture
            .channels
            .iter()
            .filter(|ch| ch.enabled && demand.contains(&ch.reference))
            .filter_map(|ch| match &ch.definition.as_ref()?.source {
                ChannelSource::KinectV2 { .. } => Some((ch.reference, ch.kinect_control.as_ref()?.clone())),
                _ => None,
            })
            .take(limit)
            .collect();
        for (&reference, settings) in &wanted {
            match self.outputs.entry(reference) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.get().bind(settings.clone()),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let output = Arc::new(Output::new(settings.clone(), self.notify.clone()));
                    register(&output)?;
                    entry.insert(output);
                }
            }
        }
        self.outputs.retain(|reference, _| wanted.contains_key(reference));
        Ok(())
    }

    pub fn observations(&self) -> Observations {
        self.outputs
            .iter()
            .filter_map(|(&reference, output)| {
                let observation = output.state.lock().unwrap().observation.clone()?;
                Some((reference, observation))
            })
            .collect()
    }
}

struct Feed {
    settings: KinectSettings,
    colors: Colorizer,
    stream: ImageStream,
    last_frame: Option<Instant>,
}

impl Feed {
    fn new(settings: KinectSettings) -> Self {
        let descriptor = TextureDescriptor {
            extent: settings.mode.extent(),
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Srgb,
            alpha_mode: AlphaMode::Straight,
        };
        Self {
            settings,
            colors: Colorizer::new(settings),
            stream: ImageStream::new(descriptor),
            last_frame: None,
        }
    }

    fn configure(&mut self, settings: KinectSettings) -> bool {
        if self.settings == settings {
            return false;
        }
        if self.settings.mode != settings.mode {
            *self = Self::new(settings);
        } else {
            self.colors = Colorizer::new(settings);
            self.settings = settings;
        }
        true
    }

    fn publish(&mut self, raw: &Samples, captured_at: Instant) {
        let rgba = self.colors.rgba(raw);
        let frame =
            ImageData::new(self.stream.descriptor(), rgba).expect("Kinect reader uses the native stream extent");
        self.stream
            .publish(Some(frame))
            .expect("fixed Kinect stream descriptor");
        self.last_frame = Some(captured_at);
    }

    fn withdraw(&mut self) {
        if self.last_frame.take().is_some() {
            let _ = self.stream.publish(None);
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.withdraw();
    }
}

struct Hub {
    running: bool,
    outputs: Vec<Weak<Output>>,
}

static HUB: Mutex<Hub> = Mutex::new(Hub {
    running: false,
    outputs: Vec::new(),
});

fn register(output: &Arc<Output>) -> Result<(), String> {
    let mut hub = HUB.lock().unwrap();
    if !hub.running {
        thread::Builder::new()
            .name("mapgyver-kinect-v2".into())
            .spawn(capture_loop)
            .map_err(|e| e.to_string())?;
        hub.running = true;
    }
    hub.outputs.push(Arc::downgrade(output));
    Ok(())
}

const MODES: [KinectMode; 4] = [
    KinectMode::Rgb,
    KinectMode::Depth,
    KinectMode::Ir,
    KinectMode::UserMasks,
];
const RETRY: Duration = Duration::from_secs(1);
const IDLE_TIMEOUT: Duration = Duration::from_secs(3);
const SESSION_ERROR_TIMEOUT: Duration = Duration::from_secs(5);
const ACTIVE_POLL: Duration = Duration::from_millis(8);
const IDLE_POLL: Duration = Duration::from_millis(100);

fn capture_loop() {
    let mut sensor: Option<Sensor> = None;
    let mut feeds = HashMap::<uuid::Uuid, Feed>::new();
    let mut retry_at = Instant::now();
    let mut last_activity = retry_at;
    let mut idle_since = None;
    let mut errors_since = HashMap::<KinectMode, Instant>::new();
    let mut last_error = String::new();
    loop {
        let outputs: Vec<_> = {
            let mut hub = HUB.lock().unwrap();
            hub.outputs.retain(|weak| weak.strong_count() != 0);
            hub.outputs.iter().filter_map(Weak::upgrade).collect()
        };
        if outputs.is_empty() {
            feeds.clear();
            // A preview can briefly lose demand while rebuilding its routes.
            if idle_since.get_or_insert_with(Instant::now).elapsed() < IDLE_TIMEOUT {
                thread::sleep(IDLE_POLL);
                continue;
            }
            let mut hub = HUB.lock().unwrap();
            if hub.outputs.iter().all(|weak| weak.strong_count() == 0) {
                // Keep the hub marked running until this worker has closed the device.
                drop(hub);
                drop(sensor.take());
                hub = HUB.lock().unwrap();
                if hub.outputs.iter().all(|weak| weak.strong_count() == 0) {
                    hub.outputs.clear();
                    hub.running = false;
                    return;
                }
            }
            continue;
        }
        idle_since = None;
        let wanted: HashSet<_> = outputs.iter().map(|output| output.id).collect();
        feeds.retain(|id, _| wanted.contains(id));
        for output in &outputs {
            let settings = output.state.lock().unwrap().settings.get();
            let feed = feeds.entry(output.id).or_insert_with(|| Feed::new(settings));
            if feed.configure(settings)
                && let Some((raw, captured_at)) = sensor.as_ref().and_then(|device| device.latest_frame(settings.mode))
                && captured_at.elapsed() < RETRY
            {
                // A grading edit can use the last raw frame immediately, even between SDK arrivals.
                feed.publish(raw, captured_at);
            }
        }
        let mut error = None;
        if sensor.is_none() && Instant::now() >= retry_at {
            match Sensor::open() {
                Ok(device) => {
                    sensor = Some(device);
                    last_activity = Instant::now();
                    errors_since.clear();
                }
                Err(failure) => error = Some(failure),
            }
        }
        if let Some(device) = &mut sensor {
            errors_since.retain(|mode, _| feeds.values().any(|feed| feed.settings.mode == *mode));
            for mode in MODES {
                if !feeds.values().any(|feed| feed.settings.mode == mode) {
                    continue;
                }
                match device.frame(mode) {
                    Ok(Some(raw)) => {
                        last_activity = Instant::now();
                        for feed in feeds.values_mut().filter(|feed| feed.settings.mode == mode) {
                            feed.publish(raw, last_activity);
                        }
                        errors_since.remove(&mode);
                        last_error.clear();
                    }
                    Ok(None) => {}
                    Err(failure) => {
                        let failed_since = errors_since.entry(mode).or_insert_with(Instant::now);
                        if failed_since.elapsed() >= RETRY {
                            device.reset_reader(mode);
                            *failed_since = Instant::now();
                            if last_activity.elapsed() >= SESSION_ERROR_TIMEOUT {
                                error = Some(format!("Capture stopped: {failure}"));
                            }
                        }
                    }
                }
            }
        }
        if let Some(error) = error
            && (sensor.is_none() || last_activity.elapsed() >= SESSION_ERROR_TIMEOUT)
        {
            if error != last_error {
                eprintln!("[mapgyver-kinect-v2] {error}");
                last_error = error;
            }
            drop(sensor.take());
            retry_at = Instant::now() + RETRY;
        }
        for feed in feeds.values_mut() {
            if sensor.is_none() || feed.last_frame.is_some_and(|last| last.elapsed() >= RETRY) {
                feed.withdraw();
            }
        }
        for output in outputs {
            output.observe(&feeds[&output.id]);
        }
        thread::sleep(if sensor.is_some() { ACTIVE_POLL } else { IDLE_POLL });
    }
}

#[cfg(test)]
mod tests;
