use golden_video::runtime::{DeviceGeneration, ProjectEpoch, VideoRuntime};
use golden_video::{TextureDescriptor, TextureId};

#[derive(Clone, Debug)]
pub struct SourceObservations {
    pub(super) project: ProjectEpoch,
    pub(super) device: Option<DeviceGeneration>,
    pub(super) sources: Vec<Source>,
    #[cfg(particle_gpu)]
    pub(super) gpu_procedures: bool,
    #[cfg(particle_gpu)]
    pub(super) particle_clock: (f64, f64),
    #[cfg(kinect_runtime)]
    pub(super) kinect: super::kinect::Observations,
    #[cfg(webcam_runtime)]
    pub(super) webcam: super::webcam::Observations,
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(super) ndi: super::ndi::Observations,
    #[cfg(web_runtime)]
    pub(super) web:
        std::collections::HashMap<crate::media::protocol::ChannelReference, crate::media::web::runtime::Observation>,
}

#[derive(Clone, Debug)]
pub(super) struct Source {
    pub guard: golden_io::RevisionGuard,
    pub texture: TextureId,
    pub binding: uuid::Uuid,
    pub generation: u64,
    pub pool_generation: u64,
    pub descriptor: Option<TextureDescriptor>,
    pub incompatible: bool,
}

impl SourceObservations {
    pub(super) fn equivalent(&self, other: &Self) -> bool {
        let equivalent = self.project == other.project
            && self.device == other.device
            && self.sources.len() == other.sources.len()
            && self.sources.iter().zip(&other.sources).all(|(a, b)| {
                a.guard.is_current()
                    && b.guard.is_current()
                    && (
                        a.texture,
                        a.binding,
                        a.generation,
                        a.pool_generation,
                        a.descriptor,
                        a.incompatible,
                    ) == (
                        b.texture,
                        b.binding,
                        b.generation,
                        b.pool_generation,
                        b.descriptor,
                        b.incompatible,
                    )
            });
        #[cfg(particle_gpu)]
        let equivalent = equivalent && self.gpu_procedures == other.gpu_procedures;
        #[cfg(all(windows, target_arch = "x86_64"))]
        let equivalent = equivalent && self.ndi == other.ndi;
        #[cfg(kinect_runtime)]
        let equivalent = equivalent && self.kinect == other.kinect;
        #[cfg(webcam_runtime)]
        let equivalent = equivalent && self.webcam == other.webcam;
        #[cfg(web_runtime)]
        let equivalent = equivalent && self.web == other.web;
        equivalent
    }
}

pub(super) fn capture(
    runtime: &VideoRuntime,
    #[cfg(webcam_runtime)] webcam: super::webcam::Observations,
    #[cfg(kinect_runtime)] kinect: super::kinect::Observations,
    #[cfg(all(windows, target_arch = "x86_64"))] ndi: super::ndi::Observations,
    #[cfg(web_runtime)] web: std::collections::HashMap<
        crate::media::protocol::ChannelReference,
        crate::media::web::runtime::Observation,
    >,
) -> SourceObservations {
    let snapshot = runtime.snapshot();
    let device = snapshot.resources.map(|resources| resources.last_submitted.device);
    #[cfg(not(all(windows, feature = "native-video")))]
    let sources = Vec::new();
    #[cfg(all(windows, feature = "native-video"))]
    let sources = runtime
        .d3d11_control()
        .map(|control| {
            use golden_video::native::SourceState;
            control
                .source_observations()
                .iter()
                .filter(|source| Some(source.snapshot.device) == device)
                .map(|observed| {
                    let source = &observed.snapshot;
                    Source {
                        guard: observed.guard.clone(),
                        texture: source.texture,
                        binding: source.binding,
                        generation: source.generation,
                        pool_generation: source.pool_generation,
                        descriptor: (source.state == SourceState::Streaming)
                            .then_some(source.observed_descriptor)
                            .flatten(),
                        incompatible: source.state == SourceState::DescriptorMismatch,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    SourceObservations {
        project: snapshot.project,
        device,
        sources,
        #[cfg(native_d3d11)]
        gpu_procedures: runtime.d3d11_control().is_some(),
        #[cfg(portable_preview)]
        gpu_procedures: runtime.null_control().is_none(),
        #[cfg(particle_gpu)]
        particle_clock: (0.0, 0.0),
        #[cfg(kinect_runtime)]
        kinect,
        #[cfg(webcam_runtime)]
        webcam,
        #[cfg(all(windows, target_arch = "x86_64"))]
        ndi,
        #[cfg(web_runtime)]
        web,
    }
}
