use crate::{
    app::AppNode,
    media::{
        capture::CapturedChannels,
        extensions::{CapturedSource, prepare_solid_color},
        prepared_color,
        protocol::{ChannelReference, ChannelSource},
    },
};
use golden_core::{
    application::ProductionRuntime,
    extensions::{ChoiceRequest, QualifiedId, WireCounter},
};
use std::collections::HashMap;

#[derive(Clone)]
pub(super) enum PreparedSource {
    Failed(std::sync::Arc<str>),
    Color([f32; 4]),
    #[cfg(native_d3d11)]
    Sprites(std::sync::Arc<crate::media::extensions::scene::Prepared>),
    Canvas(Vec<golden_video::plan::Layer>),
    #[cfg(particle_gpu)]
    Field(std::sync::Arc<crate::media::extensions::field_source::Prepared>),
    #[cfg(particle_gpu)]
    Geometry(std::sync::Arc<crate::media::extensions::geometry::Prepared>),
}

#[derive(Default)]
pub(super) struct SourcePreparation {
    scope: Option<(uuid::Uuid, WireCounter, Option<QualifiedId>)>,
    cached: HashMap<[u32; 4], [f32; 4]>,
    extensions: HashMap<ChannelReference, (CapturedSource, Option<PreparedSource>)>,
}

impl SourcePreparation {
    pub(super) fn prepare(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        capture: &CapturedChannels,
    ) -> Result<(WireCounter, HashMap<ChannelReference, PreparedSource>), String> {
        let epoch = runtime.extension_registry().epoch();
        if !capture.extension_sources_are_current(epoch) {
            return Err("Media extension changed during capture".into());
        }
        let scope = (capture.project, epoch, capture.color_provider.clone());
        if self.scope.as_ref() != Some(&scope) {
            self.cached.clear();
            self.extensions.clear();
            self.scope = Some(scope);
        }
        let requested = ChoiceRequest::Selected(capture.color_provider.as_ref());
        let mut next = HashMap::new();
        let mut next_extensions = HashMap::new();
        let mut paint = HashMap::new();
        let transform = |rgba| {
            runtime
                .invoke_extension_decision(prepared_color::key(), requested, rgba)
                .map_or(rgba, |decision| decision.output)
        };
        for channel in capture.channels.iter().filter(|channel| channel.enabled) {
            if let Some(source) = &channel.extension_source {
                let prepared = self
                    .extensions
                    .get(&channel.reference)
                    .filter(|(previous, _)| previous == source)
                    .map_or_else(
                        || match source {
                            CapturedSource::Failed(error) => Some(PreparedSource::Failed(error.clone())),
                            CapturedSource::Color(source) => {
                                source.prepare(runtime).ok().map(transform).map(PreparedSource::Color)
                            }
                            #[cfg(native_d3d11)]
                            CapturedSource::Sprites(source) => Some(match source.prepare(runtime) {
                                Ok(p) => PreparedSource::Sprites(std::sync::Arc::new(p)),
                                Err(e) => PreparedSource::Failed(e.into()),
                            }),
                            CapturedSource::Canvas(source) => Some(match source.prepare(runtime) {
                                Ok(canvas) => PreparedSource::Canvas(canvas),
                                Err(error) => PreparedSource::Failed(error.message.into()),
                            }),
                            #[cfg(particle_gpu)]
                            CapturedSource::Geometry(source) => Some(match source.prepare(runtime) {
                                Ok(view) => PreparedSource::Geometry(std::sync::Arc::new(view)),
                                Err(error) => PreparedSource::Failed(error.into()),
                            }),
                            #[cfg(particle_gpu)]
                            CapturedSource::Field(source) => Some(match source.prepare(runtime) {
                                Ok(field) => PreparedSource::Field(std::sync::Arc::new(field)),
                                Err(error) => PreparedSource::Failed(error.message.into()),
                            }),
                        },
                        |(_, prepared)| prepared.clone(),
                    );
                next_extensions.insert(channel.reference, (source.clone(), prepared.clone()));
                paint.extend(prepared.map(|prepared| (channel.reference, prepared)));
                continue;
            }
            let Some(ChannelSource::SolidColor { rgba }) = channel.definition.as_ref().map(|value| &value.source)
            else {
                continue;
            };
            let input = rgba.map(f32::to_bits);
            let prepared = *next.entry(input).or_insert_with(|| {
                self.cached
                    .get(&input)
                    .copied()
                    .unwrap_or_else(|| transform(prepare_solid_color(runtime, *rgba).unwrap_or(*rgba)))
            });
            paint.insert(channel.reference, PreparedSource::Color(prepared));
        }
        if epoch != runtime.extension_registry().epoch() {
            return Err("Media extension changed during plan preparation".into());
        }
        self.cached = next;
        self.extensions = next_extensions;
        Ok((epoch, paint))
    }
}
