//! A demand-driven camera worker shared by Screen and preview hosts.
use super::{WebcamCatalog, WebcamControlInfo, WebcamDevice, WebcamMode, WebcamSettings, windows};
use crate::media::{
    CapturedChannels,
    protocol::{ChannelReference, ChannelSource},
};
use golden_core::engine::NodeWaker;
use golden_io::WorkerNotifier;
use golden_video::image::{ImageData, ImageStream};
use std::{
    collections::{HashMap, HashSet},
    mem,
    sync::{Arc, LazyLock, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(crate) struct Observation {
    pub settings: Arc<WebcamSettings>,
    pub stream: ImageStream,
}

impl PartialEq for Observation {
    fn eq(&self, other: &Self) -> bool {
        self.settings.same_capture(&other.settings) && self.stream.id() == other.stream.id()
    }
}

pub(crate) type Observations = HashMap<ChannelReference, Observation>;

struct Output {
    reference: ChannelReference,
    settings: Arc<WebcamSettings>,
    notify: WorkerNotifier,
    observed: Mutex<Option<Observation>>,
}

impl Output {
    fn observe(&self, observation: Option<Observation>) {
        let mut current = self.observed.lock().unwrap();
        if *current != observation {
            *current = observation;
            drop(current);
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
        let wanted: Vec<_> = capture
            .channels
            .iter()
            .filter(|channel| channel.enabled && demand.contains(&channel.reference))
            .filter_map(|channel| match &channel.definition.as_ref()?.source {
                ChannelSource::Webcam { settings } if settings.device.is_some() => Some((channel.reference, settings)),
                _ => None,
            })
            .take(limit)
            .collect();
        let mut next = HashMap::new();
        for (reference, settings) in wanted {
            if let Some(existing) = self
                .outputs
                .get(&reference)
                .filter(|output| output.settings.same_capture(settings))
            {
                next.insert(reference, existing.clone());
                continue;
            }
            let output = Arc::new(Output {
                reference,
                settings: Arc::new(settings.clone()),
                notify: self.notify.clone(),
                observed: Mutex::new(None),
            });
            let mut hub = HUB.lock().unwrap();
            hub.start()?;
            hub.outputs.push(Arc::downgrade(&output));
            next.insert(reference, output);
        }
        self.outputs = next;
        Ok(())
    }

    pub fn observations(&self) -> Observations {
        self.outputs
            .iter()
            .filter_map(|(&reference, output)| Some((reference, output.observed.lock().unwrap().clone()?)))
            .collect()
    }
}

type Capabilities = (Vec<WebcamMode>, Vec<WebcamControlInfo>);

#[derive(Clone, PartialEq, Eq)]
struct Status {
    settings: Arc<WebcamSettings>,
    mode: Option<WebcamMode>,
    message: Option<String>,
}

#[derive(Default)]
struct Hub {
    running: bool,
    outputs: Vec<Weak<Output>>,
    watchers: Vec<Weak<NodeWaker>>,
    discover: bool,
    discovering: bool,
    probes: HashSet<String>,
    probing: HashSet<String>,
    devices: Vec<WebcamDevice>,
    device_error: Option<String>,
    discovered_at: Option<Instant>,
    catalog: HashMap<String, Result<Capabilities, String>>,
    status: HashMap<String, Status>,
}

static HUB: LazyLock<Mutex<Hub>> = LazyLock::new(|| Mutex::new(Hub::default()));
const DISCOVERY_INTERVAL: Duration = Duration::from_secs(3);
const RETRY_INTERVAL: Duration = Duration::from_secs(2);
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);

impl Hub {
    fn start(&mut self) -> Result<(), String> {
        if !self.running {
            thread::Builder::new()
                .name("mapgyver-webcam".into())
                .spawn(run)
                .map_err(|error| error.to_string())?;
            self.running = true;
        }
        Ok(())
    }

    fn notify_catalog(&mut self) {
        self.watchers.retain(|watcher| {
            let Some(waker) = watcher.upgrade() else { return false };
            let _ = waker.wake();
            true
        });
    }
}

pub(crate) fn watch_catalog(waker: &Arc<NodeWaker>) {
    let mut hub = HUB.lock().unwrap();
    hub.watchers.retain(|watcher| watcher.strong_count() != 0);
    hub.watchers.push(Arc::downgrade(waker));
}

pub(crate) fn catalog(settings: &WebcamSettings, refresh: bool) -> WebcamCatalog {
    let mut hub = HUB.lock().unwrap();
    let discover = refresh || hub.discovered_at.is_none_or(|at| at.elapsed() >= DISCOVERY_INTERVAL);
    hub.discover |= discover && !hub.discovering;
    let mut result = WebcamCatalog {
        supported: true,
        devices: hub.devices.clone(),
        ..Default::default()
    };
    if let Some(id) = &settings.device {
        let present = hub.devices.iter().any(|device| &device.id == id);
        if present && !hub.probing.contains(id) && (refresh || !hub.catalog.contains_key(id)) {
            hub.probes.insert(id.clone());
        }
        if let Some(capabilities) = hub.catalog.get(id).filter(|_| present) {
            match capabilities {
                Ok((modes, controls)) => {
                    result.modes.clone_from(modes);
                    result.controls.clone_from(controls);
                }
                Err(error) => result.message = Some(error.clone()),
            }
        }
        if let Some(status) = hub.status.get(id) {
            if status.settings.same_capture(settings) {
                result.active_mode.clone_from(&status.mode);
                result.message.clone_from(&status.message);
            } else {
                result.message = Some("This Webcam is in use by a channel with different capture settings.".into());
            }
        } else if !present && hub.discovered_at.is_some() {
            result.message = Some("The selected Webcam is disconnected.".into());
        }
    }
    if hub.discover || hub.discovering {
        result.loading = true;
    }
    result.loading |= settings
        .device
        .as_ref()
        .is_some_and(|id| hub.probes.contains(id) || hub.probing.contains(id));
    if let Some(error) = hub.device_error.as_ref() {
        result.message = Some(error.clone());
    }
    if (hub.discover || !hub.probes.is_empty())
        && let Err(error) = hub.start()
    {
        result.loading = false;
        result.message = Some(error);
    }
    result
}

struct Feed {
    settings: Arc<WebcamSettings>,
    session: Option<Session>,
    retry: Instant,
    message: Option<String>,
}

struct Session {
    device: windows::Device,
    mode: WebcamMode,
    stream: ImageStream,
    last_frame: Instant,
    ready: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stream.publish(None);
    }
}

impl Feed {
    fn new(settings: Arc<WebcamSettings>) -> Self {
        Self {
            settings,
            session: None,
            retry: Instant::now(),
            message: None,
        }
    }

    fn sync(&mut self, settings: &Arc<WebcamSettings>, id: &str, platform: Result<&windows::Platform, &String>) {
        if !self.settings.same_capture(settings) {
            if self.settings.mode != settings.mode {
                self.session = None;
            }
            self.settings = settings.clone();
            self.message = self
                .session
                .as_mut()
                .and_then(|session| session.device.apply_controls(&settings.controls));
            self.retry = Instant::now();
        }
        if self.session.is_none() && Instant::now() >= self.retry {
            match platform.map_err(Clone::clone).and_then(|_| self.open(id)) {
                Ok(session) => self.session = Some(session),
                Err(error) => self.fail(error),
            }
        }
        if let Some(session) = &mut self.session {
            match session.device.poll() {
                Ok(Some(pixels)) => {
                    let frame = ImageData::new(session.stream.descriptor(), pixels)
                        .map_err(|error| error.to_string())
                        .and_then(|frame| session.stream.publish(Some(frame)).map_err(str::to_owned));
                    match frame {
                        Ok(()) => {
                            session.ready = true;
                            session.last_frame = Instant::now();
                        }
                        Err(error) => self.fail(error),
                    }
                }
                Ok(None) if session.last_frame.elapsed() < FRAME_TIMEOUT => {}
                Ok(None) => self.fail("The Webcam stopped delivering frames.".into()),
                Err(error) => self.fail(error),
            }
        }
    }

    fn open(&mut self, id: &str) -> Result<Session, String> {
        let mut device =
            windows::Device::open(id).map_err(|error| format!("Cannot open the selected Webcam. {error}"))?;
        let (mode, descriptor) = device.start(self.settings.mode.as_ref())?;
        self.message = device.apply_controls(&self.settings.controls);
        let capabilities = (device.modes(), device.controls());
        let mut hub = HUB.lock().unwrap();
        hub.catalog.insert(id.into(), Ok(capabilities));
        hub.notify_catalog();
        Ok(Session {
            device,
            mode,
            stream: ImageStream::new(descriptor),
            last_frame: Instant::now(),
            ready: false,
        })
    }

    fn fail(&mut self, message: String) {
        self.session = None;
        self.message = Some(message);
        self.retry = Instant::now() + RETRY_INTERVAL;
    }

    fn status(&self) -> Status {
        Status {
            settings: self.settings.clone(),
            mode: self
                .session
                .as_ref()
                .filter(|session| session.ready)
                .map(|session| session.mode.clone()),
            message: self.message.clone(),
        }
    }

    fn observation(&self) -> Option<Observation> {
        let session = self.session.as_ref().filter(|session| session.ready)?;
        Some(Observation {
            settings: self.settings.clone(),
            stream: session.stream.clone(),
        })
    }
}

fn run() {
    let platform = windows::Platform::start();
    let mut feeds: HashMap<String, Feed> = HashMap::new();
    loop {
        let (outputs, discover, probes) = {
            let mut hub = HUB.lock().unwrap();
            hub.outputs.retain(|output| output.strong_count() != 0);
            if hub.outputs.is_empty() && !hub.discover && hub.probes.is_empty() && feeds.is_empty() {
                hub.status.clear();
                hub.running = false;
                return;
            }
            let outputs: Vec<_> = hub.outputs.iter().filter_map(Weak::upgrade).collect();
            let discover = mem::take(&mut hub.discover);
            hub.discovering = discover;
            let probes = mem::take(&mut hub.probes);
            hub.probing.clone_from(&probes);
            (outputs, discover, probes)
        };
        let mut groups: HashMap<&str, Vec<&Output>> = HashMap::new();
        for output in &outputs {
            let id = output.settings.device.as_deref().expect("registered Webcam device");
            groups.entry(id).or_default().push(output);
        }
        feeds.retain(|id, _| groups.contains_key(id.as_str()));
        for (id, group) in groups {
            // The first channel owns the device while demanded. Its most recent host agrees
            // with edits even when a second host is still retiring the previous configuration.
            let reference = group[0].reference;
            let owner = group.iter().rev().find(|output| output.reference == reference).unwrap();
            let feed = feeds
                .entry(id.into())
                .or_insert_with(|| Feed::new(owner.settings.clone()));
            feed.sync(&owner.settings, id, platform.as_ref());
            let observation = feed.observation();
            for output in group {
                output.observe(
                    output
                        .settings
                        .same_capture(&feed.settings)
                        .then(|| observation.clone())
                        .flatten(),
                );
            }
        }
        let status = feeds.iter().map(|(id, feed)| (id.clone(), feed.status())).collect();
        HUB.lock().unwrap().status = status;
        if discover {
            update_devices(platform.as_ref());
        }
        for id in probes {
            let capabilities = if let Some(session) = feeds.get(&id).and_then(|feed| feed.session.as_ref()) {
                Ok((session.device.modes(), session.device.controls()))
            } else {
                platform
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|_| windows::Device::open(&id))
                    .map(|device| (device.modes(), device.controls()))
            };
            let mut hub = HUB.lock().unwrap();
            hub.probing.remove(&id);
            if hub.devices.iter().any(|device| device.id == id) {
                hub.catalog.insert(id, capabilities);
            }
            hub.notify_catalog();
        }
        drop(outputs);
        if !feeds.is_empty() {
            thread::sleep(Duration::from_millis(3));
        }
    }
}

fn update_devices(platform: Result<&windows::Platform, &String>) {
    let devices = platform.map_err(Clone::clone).and_then(|_| windows::devices());
    let mut hub = HUB.lock().unwrap();
    hub.discovering = false;
    hub.discovered_at = Some(Instant::now());
    match devices {
        Ok(devices) => {
            hub.catalog
                .retain(|id, _| devices.iter().any(|device| &device.id == id));
            hub.devices = devices;
            hub.device_error = None;
        }
        Err(error) => hub.device_error = Some(format!("Cannot list Webcams. {error}")),
    }
    hub.notify_catalog();
}
