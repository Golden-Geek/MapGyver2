//! One persistent compute pass per channel, with ordinary channel sizing on its result.

use super::{PreparedChannel, fit, plan::allocate};
use crate::media::{
    extensions::field_source::Prepared,
    protocol::{ChannelDefinition, SizePolicy},
    resolution::{self, ChannelAvailability, ChannelResolution, SourceObservation},
};
use golden_video::{
    LinearColor, PassId, TextureId,
    plan::{RenderOperation, RenderPass, SampleFilter},
};

#[derive(Clone, Copy)]
pub(super) struct Targets {
    compute: TextureId,
    input: Option<TextureId>,
}

impl Targets {
    pub(super) fn textures(self) -> impl Iterator<Item = TextureId> {
        std::iter::once(self.compute).chain(self.input)
    }
}

pub(super) fn append(
    field: &Prepared,
    definition: &ChannelDefinition,
    source: Option<&PreparedChannel>,
    targets: &mut Option<Targets>,
    next: &mut u64,
    passes: &mut Vec<RenderPass>,
    max_dimension: u32,
) -> Result<(ChannelResolution, RenderOperation), String> {
    let extent = match definition.size {
        SizePolicy::Automatic => resolution::default_canvas(),
        SizePolicy::Fixed { extent } => extent,
    };
    if extent.width().max(extent.height()) > max_dimension {
        return Err(format!(
            "Requested field extent {} × {} exceeds the device limit of {max_dimension} texels",
            extent.width(),
            extent.height()
        ));
    }
    let input_descriptor = field.texture_input_at_extent(extent);
    let ids = match *targets {
        Some(ids) if ids.input.is_some() == input_descriptor.is_some() => ids,
        Some(ids) => Targets {
            compute: ids.compute,
            input: input_descriptor.map(|_| allocate(next)).transpose()?,
        },
        None => Targets {
            compute: allocate(next)?,
            input: input_descriptor.map(|_| allocate(next)).transpose()?,
        },
    };
    let invocation = field.bind(extent, ids.input)?;
    let descriptor = invocation.output_descriptor();
    if std::iter::once(descriptor)
        .chain(input_descriptor)
        .any(|desc| desc.extent.width().max(desc.extent.height()) > max_dimension)
    {
        return Err("The field program's textures exceed the device size limit".into());
    }
    let resolution = resolution::resolve(definition, SourceObservation::Available(descriptor))?;
    let operation = fit::operation(
        ids.compute,
        descriptor.extent,
        resolution.extent.expect("ready field extent"),
        definition.fit_mode,
        None,
    )?;
    if let Some((id, descriptor)) = ids.input.zip(input_descriptor) {
        let operation = source
            .filter(|channel| channel.resolution.availability == ChannelAvailability::Ready)
            .map_or(RenderOperation::Clear(LinearColor::TRANSPARENT), |channel| {
                RenderOperation::Sample {
                    source: channel.target,
                    filter: SampleFilter::Linear,
                }
            });
        passes.push(RenderPass {
            id: PassId::new(id.get()).unwrap(),
            output: id,
            descriptor,
            operation,
        });
    }
    passes.push(RenderPass {
        id: PassId::new(ids.compute.get()).unwrap(),
        output: ids.compute,
        descriptor,
        operation: RenderOperation::Compute(invocation),
    });
    *targets = Some(ids);
    Ok((resolution, operation))
}
