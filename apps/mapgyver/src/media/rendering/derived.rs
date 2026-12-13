//! Bounded derived-channel ordering and geometry run on the preparation worker.
use super::PreparedChannel;
use crate::media::resolution::ChannelAvailability;
use crate::media::{
    capture::{CapturedChannel, CapturedChannels},
    protocol::{ChannelReference, ChannelSource, SizePolicy},
};
use golden_video::plan::{Layer, Point, ProjectiveMapping, Quad, SampleFilter, UnitRect};
use golden_video::{Extent2D, Opacity};
use std::collections::{HashMap, HashSet};

/// Conservative leaf/pass allowance shared by rendering and Picture preparation.
pub(super) fn base_passes(capture: &CapturedChannels) -> usize {
    let references = capture
        .channels
        .iter()
        .map(|channel| channel.reference)
        .collect::<HashSet<_>>();
    // Automatic References share their producer texture and consume no render pass.
    capture
        .channels
        .iter()
        .filter(|channel| {
            let Some(definition) = channel.definition.as_ref().filter(|_| channel.enabled) else {
                return true;
            };
            if channel.fx_parent.is_none()
                && let (ChannelSource::Reference { target: Some(target) }, SizePolicy::Automatic) =
                    (&definition.source, &definition.size)
            {
                return *target == channel.reference || !references.contains(target);
            }
            true
        })
        .count()
}

pub(super) struct Ordered {
    pub references: Vec<ChannelReference>,
    pub rejected: HashSet<ChannelReference>,
    #[cfg(all(windows, feature = "native-video"))]
    pub passes_left: usize,
    #[cfg(all(windows, feature = "native-video"))]
    pub dependencies_left: usize,
}

pub(super) fn ordered(
    capture: &CapturedChannels,
    roots: &[ChannelReference],
    mut budget: usize,
    mut guard_budget: usize,
    mut extra_passes: usize,
    extra_work: impl Fn(&CapturedChannel) -> (usize, usize),
) -> Result<Ordered, String> {
    let channels = capture
        .channels
        .iter()
        .map(|channel| (channel.reference, channel))
        .collect::<HashMap<_, _>>();
    let mut states = HashMap::new();
    let mut rejected = HashSet::new();
    let mut result = Vec::new();
    for root in roots {
        let mut pending = vec![(*root, false)];
        while let Some((reference, exiting)) = pending.pop() {
            if exiting {
                states.insert(reference, 2u8);
                result.push(reference);
                continue;
            }
            match states.get(&reference) {
                Some(2) => continue,
                Some(1) => {
                    // Live shader routing can close a loop through another derived channel.
                    // Clear the repeated output and keep preparing independent branches.
                    rejected.insert(reference);
                    continue;
                }
                _ => {}
            }
            let channel = channels
                .get(&reference)
                .ok_or("dependency was not captured from the backend")?;
            states.insert(reference, 1);
            pending.push((reference, true));
            let (extra, extra_dependencies) = extra_work(channel);
            if channel.enabled && (channel.derived() || extra != 0 || extra_dependencies != 0) {
                let matrix_extra = usize::from(channel.matrix.as_ref().is_some_and(|matrix| matrix.needs_scratch()));
                let extra = matrix_extra + extra;
                let count = channel.dependencies().count() + matrix_extra + extra_dependencies;
                match channel
                    .definition
                    .as_ref()
                    .is_some_and(|definition| match definition.source {
                        ChannelSource::Composition { .. } | ChannelSource::Sequence { .. } => {
                            channel.instances.is_some()
                        }
                        ChannelSource::Matrix { .. } => channel.matrix.is_some(),
                        _ => true,
                    }) {
                    true if channel.dependencies().all(|source| channels.contains_key(&source))
                        && count <= budget
                        && channel.instance_guards.len() <= guard_budget
                        && extra <= extra_passes =>
                    {
                        budget -= count;
                        guard_budget -= channel.instance_guards.len();
                        extra_passes -= extra;
                        let children = channel.dependencies().collect::<Vec<_>>();
                        pending.extend(children.into_iter().rev().map(|source| (source, false)));
                    }
                    _ => {
                        rejected.insert(reference);
                    }
                }
            }
        }
    }
    Ok(Ordered {
        references: result,
        rejected,
        #[cfg(all(windows, feature = "native-video"))]
        passes_left: extra_passes,
        #[cfg(all(windows, feature = "native-video"))]
        dependencies_left: budget,
    })
}

/// A pending-only composite is not ready to replace a different preview. Keep its actual
/// output plan unchanged, including intentional empty and partially ready compositions.
pub(super) fn waiting_for_preview_inputs(
    channel: &CapturedChannel,
    prepared: &HashMap<ChannelReference, PreparedChannel>,
) -> bool {
    let instances = channel
        .instances
        .iter()
        .flatten()
        .filter(|item| item.opacity > 0. && !item.transform.scale.contains(&0.))
        .filter_map(|item| item.source);
    let matrix = channel
        .matrix
        .iter()
        .flat_map(|matrix| &matrix.inputs)
        .filter(|input| input.opacity > 0.)
        .map(|input| input.source);
    let reference = channel
        .definition
        .iter()
        .filter_map(|definition| match definition.source {
            ChannelSource::Reference { target } => target,
            _ => None,
        });
    let mut waiting = false;
    for input in instances
        .chain(matrix)
        .chain(reference)
        .filter_map(|reference| prepared.get(&reference))
    {
        match input.resolution.availability {
            ChannelAvailability::Ready if !input.preview_waiting => return false,
            ChannelAvailability::Ready | ChannelAvailability::Unavailable => waiting = true,
            _ => {}
        }
    }
    waiting
}

pub(super) fn composition_layers(
    channel: &CapturedChannel,
    canvas: Extent2D,
    prepared: &HashMap<ChannelReference, PreparedChannel>,
) -> Result<Vec<Layer>, String> {
    let mut result = Vec::new();
    // Authored children are front-first; Golden's compositing passes paint back-to-front.
    for (index, instance) in channel
        .instances
        .as_ref()
        .ok_or("Composition instance admission failed")?
        .iter()
        .enumerate()
        .rev()
    {
        // A collapsed item remains authored and inspectable, but has no drawable area.
        // Keep degenerate geometry out of homography validation for healthy siblings.
        if instance.transform.scale.contains(&0.0) {
            continue;
        }
        let Some(source) = instance.source.and_then(|reference| prepared.get(&reference)) else {
            continue;
        };
        if source.resolution.availability != ChannelAvailability::Ready {
            continue;
        }
        let extent = source.resolution.extent.ok_or("ready source has no extent")?;
        if let Some(placement) = channel.sequence_placements.as_ref().and_then(|items| items.get(index)) {
            let (crop, fitted) = super::fit::geometry(extent, placement.size, placement.fit);
            let (sin, cos) = placement.rotation.to_radians().sin_cos();
            let width = f64::from(placement.size.width());
            let height = f64::from(placement.size.height());
            let corners = fitted.corners.map(|point| {
                let x = (f64::from(point.x) - 0.5) * width;
                let y = (f64::from(point.y) - 0.5) * height;
                Point {
                    x: ((f64::from(placement.position[0]) + width / 2.0 + cos * x - sin * y)
                        / f64::from(canvas.width())) as f32,
                    y: ((f64::from(placement.position[1]) + height / 2.0 + sin * x + cos * y)
                        / f64::from(canvas.height())) as f32,
                }
            });
            result.push(Layer {
                source: source.target.into(),
                opacity: Opacity::new(instance.opacity).map_err(|error| error.to_string())?,
                opacity_envelope: None,
                blend: instance.blend,
                filter: SampleFilter::Linear,
                mapping: Some(ProjectiveMapping::new(crop, Quad { corners }).map_err(|error| error.to_string())?),
            });
            continue;
        }
        let transform = instance.transform;
        let (sin, cos) = f64::from(transform.rotation_degrees).to_radians().sin_cos();
        let size = [f64::from(extent.width()), f64::from(extent.height())];
        let dimensions = [f64::from(canvas.width()), f64::from(canvas.height())];
        let corners = [[0.0, 0.0], [size[0], 0.0], size, [0.0, size[1]]].map(|point| {
            let x = (point[0] - f64::from(transform.pivot[0]) * size[0]) * f64::from(transform.scale[0]);
            let y = (point[1] - f64::from(transform.pivot[1]) * size[1]) * f64::from(transform.scale[1]);
            Point {
                x: ((f64::from(transform.position[0]) + cos * x - sin * y) / dimensions[0]) as f32,
                y: ((f64::from(transform.position[1]) + sin * x + cos * y) / dimensions[1]) as f32,
            }
        });
        let mapping = ProjectiveMapping::new(UnitRect::FULL, Quad { corners }).map_err(|error| error.to_string())?;
        result.push(Layer {
            source: source.target.into(),
            opacity: Opacity::new(instance.opacity).map_err(|error| error.to_string())?,
            opacity_envelope: None,
            blend: instance.blend,
            filter: SampleFilter::Linear,
            mapping: Some(mapping),
        });
    }
    Ok(result)
}

pub(super) fn reachable(
    capture: &CapturedChannels,
    roots: &[ChannelReference],
    rejected: &HashSet<ChannelReference>,
) -> HashSet<ChannelReference> {
    let channels = capture
        .channels
        .iter()
        .map(|channel| (channel.reference, channel))
        .collect::<HashMap<_, _>>();
    let mut live = HashSet::new();
    let mut pending = roots.to_vec();
    while let Some(reference) = pending.pop() {
        if !live.insert(reference) || rejected.contains(&reference) {
            continue;
        }
        if let Some(channel) = channels.get(&reference) {
            pending.extend(channel.dependencies());
        }
    }
    live
}

pub(super) fn matrix_layers(
    channel: &CapturedChannel,
    prepared: &HashMap<ChannelReference, PreparedChannel>,
) -> Result<Vec<Layer>, String> {
    channel
        .matrix
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .filter_map(|input| {
            let source = prepared.get(&input.source)?;
            if source.resolution.availability != ChannelAvailability::Ready {
                return None;
            }
            // Layer and Group canvases feed their own Matrix before the media FX.
            let target = if input.source.media == channel.reference.media {
                source.raw_target
            } else {
                source.target
            };
            let mapping = input
                .placement
                .map(|placement| {
                    let intrinsic = source.resolution.extent.ok_or("ready Matrix source has no extent")?;
                    let canvas = channel.matrix.as_ref().unwrap().canvas;
                    let extent = placement.size.unwrap_or(canvas);
                    let (crop, quad) = super::fit::geometry(intrinsic, extent, placement.fit_mode);
                    let [x, y] = placement.position.map(f64::from);
                    let width = f64::from(extent.width());
                    let height = f64::from(extent.height());
                    let corners = quad.corners.map(|point| Point {
                        x: ((x + f64::from(point.x) * width) / f64::from(canvas.width())) as f32,
                        y: ((y + f64::from(point.y) * height) / f64::from(canvas.height())) as f32,
                    });
                    ProjectiveMapping::new(crop, Quad { corners }).map_err(|error| error.to_string())
                })
                .transpose();
            Some(mapping.and_then(|mapping| {
                Ok(Layer {
                    source: target.into(),
                    opacity: Opacity::new(input.opacity).map_err(|error| error.to_string())?,
                    opacity_envelope: input.weight.clone(),
                    blend: input.blend,
                    filter: SampleFilter::Linear,
                    mapping,
                })
            }))
        })
        .collect()
}
