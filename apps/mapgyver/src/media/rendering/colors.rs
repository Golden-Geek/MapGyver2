use crate::{
    app::AppNode,
    media::{
        capture::CapturedChannels,
        extensions::{ColorSource, prepare_solid_color},
        prepared_color,
        protocol::{ChannelReference, ChannelSource},
    },
};
use golden_core::{
    application::ProductionRuntime,
    extensions::{ChoiceRequest, QualifiedId, WireCounter},
};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct ColorPreparation {
    scope: Option<(uuid::Uuid, WireCounter, Option<QualifiedId>)>,
    cached: HashMap<[u32; 4], [f32; 4]>,
    extensions: HashMap<ChannelReference, (ColorSource, Option<[f32; 4]>)>,
}

impl ColorPreparation {
    pub(super) fn prepare(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        capture: &CapturedChannels,
    ) -> Result<(WireCounter, HashMap<ChannelReference, [f32; 4]>), String> {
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
        let mut colors = HashMap::new();
        let transform = |rgba| {
            runtime
                .invoke_extension_decision(prepared_color::key(), requested, rgba)
                .map_or(rgba, |decision| decision.output)
        };
        for channel in capture.channels.iter().filter(|channel| channel.enabled) {
            if let Some(source) = &channel.extension_color {
                let prepared = self
                    .extensions
                    .get(&channel.reference)
                    .filter(|(previous, _)| previous == source)
                    .map_or_else(
                        || source.prepare(runtime).ok().map(transform),
                        |(_, prepared)| *prepared,
                    );
                next_extensions.insert(channel.reference, (source.clone(), prepared));
                colors.extend(prepared.map(|rgba| (channel.reference, rgba)));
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
            colors.insert(channel.reference, prepared);
        }
        if epoch != runtime.extension_registry().epoch() {
            return Err("Prepared color provider changed during plan preparation".into());
        }
        self.cached = next;
        self.extensions = next_extensions;
        Ok((epoch, colors))
    }
}
