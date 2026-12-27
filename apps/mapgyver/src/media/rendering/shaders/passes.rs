use std::collections::HashMap;

use golden_video::plan::{
    ExternalSource, ExternalTexture, RenderOperation, RenderPass, RenderPlan, SampleFilter, ShaderTexture,
};
use golden_video::shader::{
    FragmentEffect, FragmentInput, FragmentStage, FragmentUniform, TEXTURE_INPUTS, UniformValue,
};
use golden_video::{PassId, TextureDescriptor, TextureId};

use crate::media::capture::{CapturedChannel, CapturedChannels};
use crate::media::fx::{EffectProgram, Kind};
use crate::media::protocol::{ChannelReference, ChannelSource};
use crate::media::resolution::{self, ChannelAvailability, SourceObservation};

use super::super::{Entry, PreparedChannel, ShaderPending, plan};
use super::{Program, Shaders};

pub(in crate::media) fn standalone_plan(
    effect: &FragmentEffect,
    extent: golden_video::Extent2D,
    output: golden_video::OutputId,
    sample: Option<&FragmentEffect>,
) -> Result<RenderPlan, String> {
    let descriptor = crate::app::render_quality::Precision::default().target(extent);
    let draws = Passes::with_uniforms(effect, descriptor, 640, |_| None)
        .map_err(|_| "Shader passes exceed the thumbnail limits")?;
    let mut plan = RenderPlan::default();
    let target = TextureId::new(1).unwrap();
    let mut next = 2;
    let input = if let Some(sample) = sample {
        let id = plan::allocate(&mut next)?;
        let sample = Passes::with_uniforms(sample, descriptor, 640, |_| None)
            .map_err(|_| "Could not prepare the shader thumbnail's sample image")?;
        let operation = sample.append(
            &mut plan.passes,
            id,
            &mut Vec::new(),
            [None; TEXTURE_INPUTS],
            None,
            &mut next,
        )?;
        plan.passes.push(RenderPass {
            id: PassId::new(id.get()).unwrap(),
            output: id,
            descriptor,
            operation,
        });
        Some(id)
    } else {
        None
    };
    let operation = draws.append(
        &mut plan.passes,
        target,
        &mut Vec::new(),
        [input; TEXTURE_INPUTS],
        None,
        &mut next,
    )?;
    plan.passes.push(RenderPass {
        id: PassId::new(1).unwrap(),
        output: target,
        descriptor,
        operation,
    });
    plan.outputs.push(golden_video::plan::PlanOutput {
        id: output,
        source: target,
    });
    Ok(plan)
}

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
                            capture.quality.target(extent),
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
        Self::with_uniforms(effect, output, dimension_limit, |uniform| {
            values
                .get(&uniform.name)
                .and_then(crate::media::shader::uniforms::value)
        })
    }

    fn with_uniforms(
        effect: &FragmentEffect,
        output: TextureDescriptor,
        dimension_limit: u32,
        read: impl FnMut(&FragmentUniform) -> Option<UniformValue>,
    ) -> Result<Self, ChannelAvailability> {
        let stages = effect
            .stage_layout_with_uniforms(output, read)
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
    pub lut: Option<(golden_assets::AssetId, TextureId)>,
    pub lut_conversion: Option<TextureId>,
    history_input: Option<(TextureId, TextureDescriptor)>,
}

pub(in crate::media::rendering) struct Chain<'a> {
    pub shaders: Option<&'a Shaders>,
    pub pictures: Option<&'a crate::media::picture::Pictures>,
    pub dimension_limit: u32,
    pub external_limit: usize,
    pub passes_left: usize,
    pub dependencies_left: usize,
    pub stages: HashMap<(ChannelReference, ChannelReference), TextureId>,
    pub luts: HashMap<golden_assets::AssetId, TextureId>,
    pub previous_luts: HashMap<golden_assets::AssetId, TextureId>,
}

impl Chain<'_> {
    #[allow(clippy::too_many_arguments)]
    pub fn append(
        &mut self,
        channel: &CapturedChannel,
        descriptor: TextureDescriptor,
        prepared: &HashMap<ChannelReference, PreparedChannel>,
        entry: &mut Entry,
        plan: &mut RenderPlan,
        next: &mut u64,
        mut source: TextureId,
    ) -> Result<TextureId, String> {
        let mut previous = std::mem::take(&mut entry.effects);
        for effect in &channel.effects {
            let (draws, custom_stage, kind) = match &effect.program {
                EffectProgram::Builtin(settings) => {
                    let draws =
                        Passes::with_uniforms(settings.kind.program()?, descriptor, self.dimension_limit, |uniform| {
                            settings
                                .values
                                .iter()
                                .find(|(name, _)| *name == uniform.name)
                                .map(|(_, value)| *value)
                        })
                        .ok();
                    (draws, None, Some(settings.kind))
                }
                EffectProgram::Custom {
                    reference,
                    format,
                    input,
                    uniforms,
                } => {
                    let draws = match self.shaders.and_then(|shaders| shaders.program(*format, input).ok()) {
                        Some(Program::Ready(program)) => {
                            Passes::new(program, descriptor, self.dimension_limit, uniforms).ok()
                        }
                        _ => None,
                    };
                    (draws, Some(*reference), None)
                }
            };
            if let Some(draws) = draws {
                let mut inputs = effect.inputs.map(|input| {
                    prepared
                        .get(&input?)
                        .filter(|input| input.resolution.availability == ChannelAvailability::Ready)
                        .map(|input| input.target)
                });
                inputs[0] = Some(source);
                let lut = if let Some(id) = effect.lut_id() {
                    let Some(lut) = self.pictures.and_then(|pictures| pictures.lut(id)) else {
                        continue;
                    };
                    let extent = lut.value().descriptor().extent;
                    if extent.width() > self.dimension_limit
                        || extent.height() > self.dimension_limit
                        || (!self.luts.contains_key(&lut.id()) && plan.external_textures.len() >= self.external_limit)
                    {
                        continue;
                    }
                    Some(lut)
                } else {
                    None
                };
                if kind == Some(Kind::Displacement) && inputs[1].is_none() {
                    continue;
                }
                let raster_lut = lut
                    .is_some_and(|asset| asset.value().descriptor().format != golden_video::PixelFormat::Rgba32Float);
                let history_input =
                    matches!(kind, Some(Kind::FeedbackLoop | Kind::OpticalFlow)).then_some((source, descriptor));
                let pass_count = draws.buffer_count() + 1 + usize::from(raster_lut);
                let dependencies = draws.dependencies(|slot| inputs[slot].is_some() || (slot == 1 && lut.is_some()))
                    + 2 * usize::from(raster_lut);
                if pass_count <= self.passes_left && dependencies <= self.dependencies_left {
                    self.passes_left -= pass_count;
                    self.dependencies_left -= dependencies;
                    let mut targets = match previous
                        .remove(&effect.id)
                        .filter(|old| old.history_input == history_input)
                    {
                        Some(targets) => targets,
                        None => EffectTargets {
                            target: plan::allocate(next)?,
                            buffers: Vec::new(),
                            lut: None,
                            lut_conversion: None,
                            history_input,
                        },
                    };
                    if let Some(lut) = lut {
                        let asset = lut.id();
                        let target = match self.luts.entry(asset) {
                            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                let id = match self.previous_luts.get(&asset) {
                                    Some(&id) => id,
                                    None => plan::allocate(next)?,
                                };
                                plan.external_textures.push(ExternalTexture {
                                    id,
                                    descriptor: lut.value().descriptor(),
                                    source: Some(ExternalSource::Image(lut.clone())),
                                });
                                *entry.insert(id)
                            }
                        };
                        inputs[1] = Some(target);
                        targets.lut = Some((asset, target));
                        if raster_lut {
                            let converted = match targets.lut_conversion {
                                Some(id) => id,
                                None => plan::allocate(next)?,
                            };
                            plan.passes.push(RenderPass {
                                id: PassId::new(converted.get()).unwrap(),
                                output: converted,
                                descriptor: crate::app::render_quality::Precision::High
                                    .target(lut.value().descriptor().extent),
                                operation: RenderOperation::Sample {
                                    source: target,
                                    filter: SampleFilter::Nearest,
                                },
                            });
                            inputs[1] = Some(converted);
                            targets.lut_conversion = Some(converted);
                        } else {
                            targets.lut_conversion = None;
                        }
                    } else {
                        targets.lut = None;
                        targets.lut_conversion = None;
                    }
                    let operation = draws.append(
                        &mut plan.passes,
                        targets.target,
                        &mut targets.buffers,
                        inputs,
                        channel.shader_position,
                        next,
                    )?;
                    source = targets.target;
                    plan.passes.push(RenderPass {
                        id: PassId::new(source.get()).unwrap(),
                        output: source,
                        descriptor,
                        operation,
                    });
                    entry.effects.insert(effect.id, targets);
                }
            }
            if let Some(reference) = custom_stage {
                self.stages.insert((channel.reference, reference), source);
            }
        }
        Ok(source)
    }
}
