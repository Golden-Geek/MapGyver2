use std::collections::HashMap;

use golden_video::plan::{RenderOperation, RenderPass, SampleFilter, ShaderTexture};
use golden_video::shader::{FragmentEffect, FragmentInput, FragmentStage, TEXTURE_INPUTS};
use golden_video::{AlphaMode, ColorEncoding, PassId, PixelFormat, TextureDescriptor, TextureId};

use crate::media::capture::{CapturedChannel, CapturedChannels};
use crate::media::protocol::{ChannelReference, ChannelSource};
use crate::media::resolution::{self, ChannelAvailability, SourceObservation};

use super::super::{Entry, PreparedChannel, ShaderPending, plan};
use super::{Program, Shaders};

#[cfg(test)]
mod tests;

pub(in crate::media::rendering) struct Passes {
    stages: Vec<FragmentStage>,
    resolve_output: bool,
}

pub(in crate::media::rendering) enum PreparationIssue {
    Pending(ShaderPending),
    Unavailable(ChannelAvailability),
}

pub(in crate::media::rendering) fn prepare(
    shaders: Option<&Shaders>,
    capture: &CapturedChannels,
    dimension_limit: u32,
) -> HashMap<ChannelReference, Result<Passes, PreparationIssue>> {
    let Some(shaders) = shaders else {
        return HashMap::new();
    };
    capture
        .channels
        .iter()
        .filter(|channel| channel.enabled)
        .filter_map(|channel| {
            let definition = channel.definition.as_ref()?;
            let ChannelSource::Shader { format, input, .. } = &definition.source else {
                return None;
            };
            let prepared = match shaders.program(*format, input) {
                Ok(Program::Idle) => return None,
                Ok(Program::Pending(pending)) => Err(PreparationIssue::Pending(pending)),
                Err(problem) => Err(PreparationIssue::Unavailable(problem)),
                Ok(Program::Ready(program)) => resolution::resolve(definition, SourceObservation::Unavailable)
                    .ok()
                    .and_then(|value| value.extent)
                    .ok_or(ChannelAvailability::Incompatible)
                    .and_then(|extent| {
                        Passes::new(
                            program,
                            TextureDescriptor {
                                extent,
                                format: PixelFormat::Rgba8Unorm,
                                color_encoding: ColorEncoding::Linear,
                                alpha_mode: AlphaMode::Premultiplied,
                            },
                            dimension_limit,
                            &channel.shader_uniforms,
                        )
                    })
                    .map_err(PreparationIssue::Unavailable),
            };
            Some((channel.reference, prepared))
        })
        .collect()
}

impl Passes {
    fn new(
        effect: &FragmentEffect,
        output: TextureDescriptor,
        dimension_limit: u32,
        values: &crate::media::shader::uniforms::Values,
    ) -> Result<Self, ChannelAvailability> {
        let stages = effect
            .stage_layout_with_uniforms(output, |uniform| {
                values
                    .get(&uniform.name)
                    .and_then(crate::media::shader::uniforms::value)
            })
            .map_err(|_| ChannelAvailability::Incompatible)?;
        if stages.iter().any(|stage| {
            stage.target.extent.width() > dimension_limit || stage.target.extent.height() > dimension_limit
        }) {
            return Err(ChannelAvailability::Incompatible);
        }
        let resolve_output = stages.last().expect("effect has an output stage").target != output;
        Ok(Self { stages, resolve_output })
    }

    fn buffer_count(&self) -> usize {
        self.stages.len() - usize::from(!self.resolve_output)
    }

    pub(in crate::media::rendering) fn work(
        &self,
        references: &[Option<ChannelReference>; TEXTURE_INPUTS],
    ) -> (usize, usize) {
        let dependencies = self.dependencies(|slot| references[slot].is_some());
        // Derived admission already charges the authored Media edges once.
        let extra_dependencies = dependencies.saturating_sub(references.iter().flatten().count());
        (self.buffer_count(), extra_dependencies)
    }

    fn dependencies(&self, media_connected: impl Fn(usize) -> bool) -> usize {
        self.stages
            .iter()
            .map(|stage| {
                1 + stage
                    .inputs
                    .iter()
                    .flatten()
                    .filter(|binding| match binding {
                        FragmentInput::Media(slot) => media_connected(usize::from(*slot)),
                        _ => true,
                    })
                    .count()
            })
            .sum::<usize>()
            + usize::from(self.resolve_output)
    }

    pub(in crate::media::rendering) fn append(
        &self,
        passes: &mut Vec<RenderPass>,
        channel_target: TextureId,
        temporary: &mut Vec<TextureId>,
        media: [Option<TextureId>; TEXTURE_INPUTS],
        show_position: Option<golden_time::ShowPosition>,
        next: &mut u64,
    ) -> Result<RenderOperation, String> {
        temporary.truncate(self.buffer_count());
        while temporary.len() < self.buffer_count() {
            temporary.push(plan::allocate(next)?);
        }
        let clock = PassId::new(channel_target.get()).expect("nonzero channel target");
        let target = |stage: u8| temporary.get(usize::from(stage)).copied().unwrap_or(channel_target);
        let operation = |index: usize, stage: &FragmentStage| RenderOperation::Shader {
            program: stage.program.clone(),
            inputs: stage.inputs.map(|input| match input? {
                FragmentInput::Media(slot) => media[usize::from(slot)].map(ShaderTexture::Current),
                FragmentInput::EarlierPass(writer) => Some(ShaderTexture::Current(target(writer))),
                FragmentInput::PreviousFrame(writer) => Some(ShaderTexture::PreviousFrame(target(writer))),
            }),
            clock,
            show_position,
            index: index as u8,
        };
        let (last, earlier) = self.stages.split_last().expect("effect has an output stage");
        for (index, stage) in earlier.iter().enumerate() {
            let output = temporary[index];
            passes.push(RenderPass {
                id: PassId::new(output.get()).expect("nonzero temporary target"),
                output,
                descriptor: stage.target,
                operation: operation(index, stage),
            });
        }
        let final_draw = operation(earlier.len(), last);
        if !self.resolve_output {
            return Ok(final_draw);
        }
        let output = temporary[earlier.len()];
        passes.push(RenderPass {
            id: PassId::new(output.get()).expect("nonzero temporary target"),
            output,
            descriptor: last.target,
            operation: final_draw,
        });
        Ok(RenderOperation::Sample {
            source: output,
            filter: SampleFilter::Linear,
        })
    }
}

#[derive(Clone)]
pub(in crate::media::rendering) struct EffectTargets {
    pub target: TextureId,
    pub buffers: Vec<TextureId>,
}

pub(in crate::media::rendering) struct Chain<'a> {
    pub shaders: Option<&'a Shaders>,
    pub dimension_limit: u32,
    pub passes_left: usize,
    pub dependencies_left: usize,
    pub stages: HashMap<(ChannelReference, ChannelReference), TextureId>,
}

impl Chain<'_> {
    #[allow(clippy::too_many_arguments)]
    pub fn append(
        &mut self,
        channel: &CapturedChannel,
        descriptor: TextureDescriptor,
        prepared: &HashMap<ChannelReference, PreparedChannel>,
        entry: &mut Entry,
        passes: &mut Vec<RenderPass>,
        next: &mut u64,
        mut source: TextureId,
    ) -> Result<TextureId, String> {
        let mut previous = std::mem::take(&mut entry.effects);
        for effect in &channel.effects {
            if let Some(Program::Ready(program)) = self
                .shaders
                .and_then(|shaders| shaders.program(effect.format, &effect.input).ok())
                && let Ok(draws) = Passes::new(program, descriptor, self.dimension_limit, &effect.uniforms)
            {
                let mut inputs = effect.inputs.map(|input| {
                    prepared
                        .get(&input?)
                        .filter(|input| input.resolution.availability == ChannelAvailability::Ready)
                        .map(|input| input.target)
                });
                inputs[0] = Some(source);
                let pass_count = draws.buffer_count() + 1;
                let dependencies = draws.dependencies(|slot| inputs[slot].is_some());
                if pass_count <= self.passes_left && dependencies <= self.dependencies_left {
                    self.passes_left -= pass_count;
                    self.dependencies_left -= dependencies;
                    let mut targets = match previous.remove(&effect.reference) {
                        Some(targets) => targets,
                        None => EffectTargets {
                            target: plan::allocate(next)?,
                            buffers: Vec::new(),
                        },
                    };
                    let operation = draws.append(
                        passes,
                        targets.target,
                        &mut targets.buffers,
                        inputs,
                        channel.shader_position,
                        next,
                    )?;
                    source = targets.target;
                    passes.push(RenderPass {
                        id: PassId::new(source.get()).unwrap(),
                        output: source,
                        descriptor,
                        operation,
                    });
                    entry.effects.insert(effect.reference, targets);
                }
            }
            self.stages.insert((channel.reference, effect.reference), source);
        }
        Ok(source)
    }
}
