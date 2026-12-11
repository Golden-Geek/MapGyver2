//! Bounded request-to-plan correlation; reliable outcomes authorize installation metadata.
use super::{ChannelRenderer, PreparedChannel};
use crate::{
    matrix::protocol::*,
    media::{
        capture::CapturedChannels,
        protocol::{ChannelReference, MediaActivitySnapshot, MediaId},
    },
};
use golden_video::runtime::{OutcomeKind, PlanIdentity, RequestId, RuntimeOutcome, RuntimeSnapshot, RuntimeState};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};

type ActivityView = Mutex<Option<Arc<[MediaId]>>>;

/// A project-local union of the native, browser and recorder owners' current plan metadata.
/// No registry entry keeps a renderer alive, and closing one does not clear the others.
#[derive(Default)]
pub(in crate::media) struct RuntimeActivity(Mutex<Vec<Weak<ActivityView>>>);

impl RuntimeActivity {
    fn attach(&self) -> Arc<ActivityView> {
        let view = Arc::new(ActivityView::default());
        let mut views = self.0.lock().expect("media activity registry lock poisoned");
        views.retain(|view| view.strong_count() != 0);
        views.push(Arc::downgrade(&view));
        view
    }

    pub(in crate::media) fn read(&self) -> MediaActivitySnapshot {
        let mut live = HashSet::new();
        for view in self.0.lock().expect("media activity registry lock poisoned").iter() {
            if let Some(view) = view.upgrade()
                && let Some(media) = &*view.lock().expect("media activity view lock poisoned")
            {
                live.extend(media.iter().copied());
            }
        }
        let mut live_media: Vec<_> = live.into_iter().collect();
        live_media.sort_unstable_by_key(|media| (media.0).0);
        MediaActivitySnapshot { live_media }
    }
}

#[derive(Clone)]
struct Binding {
    reference: ChannelReference,
    stamp: MatrixPlanStamp,
    mix: Option<std::sync::Arc<MatrixPlaybackMix>>,
    availability: crate::media::resolution::ChannelAvailability,
}
struct Publication {
    request: RequestId,
    project: uuid::Uuid,
    bindings: Vec<Binding>,
    live_media: Arc<[MediaId]>,
}

#[derive(Default)]
pub(super) struct Feedback {
    // Admission credits also bound all undrained outcomes, hence this metadata map.
    pending: HashMap<RequestId, Publication>,
    installed: Option<(PlanIdentity, Publication)>,
    rejected: Option<(RequestId, String)>,
    latest: Option<RequestId>,
    activity: Option<Arc<ActivityView>>,
}
impl Feedback {
    pub fn publish(
        &mut self,
        request: RequestId,
        capture: &CapturedChannels,
        channels: &[PreparedChannel],
        live_media: Vec<MediaId>,
        reports_activity: bool,
    ) {
        if reports_activity && !live_media.is_empty() {
            self.activity.get_or_insert_with(|| capture.activity.attach());
        }
        let bindings = capture
            .channels
            .iter()
            .filter_map(|channel| {
                let matrix = channel.matrix.as_ref()?;
                let prepared = channels
                    .iter()
                    .find(|prepared| prepared.reference == channel.reference)?;
                Some(Binding {
                    reference: channel.reference,
                    stamp: matrix.observation.clone(),
                    mix: matrix.mix.clone(),
                    availability: prepared.resolution.availability,
                })
            })
            .collect();
        self.pending.insert(
            request,
            Publication {
                request,
                project: capture.project,
                bindings,
                live_media: live_media.into(),
            },
        );
        self.rejected = None;
        self.latest = Some(request);
    }
    pub fn complete(&mut self, outcome: &RuntimeOutcome) {
        let Some(publication) = self.pending.remove(&outcome.request) else {
            return;
        };
        match &outcome.result {
            OutcomeKind::Installed { generation, .. } => self.installed = Some((generation.identity, publication)),
            OutcomeKind::Rejected(failure) if Some(outcome.request) == self.latest => {
                self.rejected = Some((outcome.request, failure.to_string()))
            }
            _ => {}
        }
    }
    fn installed(&self, snapshot: &RuntimeSnapshot, project: uuid::Uuid) -> Option<&Publication> {
        let (identity, publication) = self.installed.as_ref()?;
        let resources = snapshot.resources?;
        (publication.project == project
            && snapshot.state == RuntimeState::Running
            && resources.initialized
            && !resources.device_lost
            && resources
                .active
                .is_some_and(|active| active.identity == *identity && identity.project == snapshot.project))
        .then_some(publication)
    }

    pub fn reports_activity(&self) -> bool {
        self.activity.is_some()
    }

    pub fn report_activity(&self, snapshot: &RuntimeSnapshot, project: Option<uuid::Uuid>) {
        if let Some(activity) = &self.activity {
            let media = project
                .and_then(|project| self.installed(snapshot, project))
                .map(|publication| publication.live_media.clone());
            *activity.lock().expect("media activity view lock poisoned") = media;
        }
    }
}
impl ChannelRenderer {
    /// Worker-side sparse metadata only. Frame counters never enter coalesced UI event equality.
    pub fn matrix_statuses(&self) -> Vec<(ChannelReference, MatrixRenderStatus)> {
        self.matrix_statuses_from(self.snapshot())
    }
    fn matrix_statuses_from(&self, snapshot: RuntimeSnapshot) -> Vec<(ChannelReference, MatrixRenderStatus)> {
        let Some(desired) = &self.desired else {
            return vec![];
        };
        let feedback = self.feedback.lock().expect("Matrix feedback lock poisoned");
        let installed = feedback.installed(&snapshot, desired.capture.project);
        let error = feedback
            .rejected
            .as_ref()
            .filter(|(request, _)| Some(*request) == self.latest_request)
            .map(|(_, error)| error.clone())
            .or_else(|| {
                (snapshot.state == RuntimeState::Faulted)
                    .then(|| snapshot.failure.as_ref().map(ToString::to_string))
                    .flatten()
            });
        let stage = if !desired.capture.is_current() {
            MatrixPreparationStage::Changed
        } else if matches!(snapshot.state, RuntimeState::Stopping | RuntimeState::Stopped) {
            MatrixPreparationStage::Stopped
        } else if snapshot.resources.is_some_and(|resources| resources.device_lost) {
            MatrixPreparationStage::Recovering
        } else if snapshot.state == RuntimeState::Faulted {
            MatrixPreparationStage::Faulted
        } else if error.is_some() {
            MatrixPreparationStage::Rejected
        } else if installed.is_some_and(|publication| Some(publication.request) == self.latest_request) {
            MatrixPreparationStage::Installed
        } else if snapshot.prepared {
            MatrixPreparationStage::Prepared
        } else if snapshot.preparing || snapshot.waiting_for_resources {
            MatrixPreparationStage::Preparing
        } else {
            MatrixPreparationStage::Published
        };
        self.channels
            .iter()
            .filter_map(|channel| {
                let captured = desired
                    .capture
                    .channels
                    .iter()
                    .find(|captured| captured.reference == channel.reference)?;
                let matrix = captured.matrix.as_ref()?;
                let installed_stamp = installed.and_then(|publication| {
                    publication.bindings.iter().find(|binding| {
                        binding.reference == channel.reference
                            && binding.availability == crate::media::resolution::ChannelAvailability::Ready
                    })
                });
                let submitted = installed_stamp.filter(|_| {
                    snapshot.last_frame.is_some_and(|frame| {
                        snapshot
                            .resources
                            .and_then(|resources| resources.active)
                            .is_some_and(|active| {
                                frame.identity == active.identity
                                    && frame.generation == active.generation
                                    && frame.completion.device == active.device
                                    && frame.time.epoch() == snapshot.time.epoch()
                            })
                    })
                });
                Some((
                    channel.reference,
                    MatrixRenderStatus {
                        project: desired.capture.project,
                        desired: matrix.observation.clone(),
                        stage,
                        availability: channel.resolution.availability,
                        installed: installed_stamp.map(|binding| binding.stamp.clone()),
                        submitted: submitted.map(|binding| binding.stamp.clone()),
                        mix: submitted.and_then(|binding| binding.mix.clone()),
                        observed_at_ms: None,
                        error: error.clone(),
                    },
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
