//! Share compute work across views with identical sampled inputs, in any demand order.
use super::plan::allocate;
use crate::media::{
    extensions::geometry::Prepared,
    protocol::{ChannelReference, MediaId},
};
use golden_video::{
    Extent2D, LinearColor, PassId, TextureId,
    plan::{PlanLimits, RenderOperation, RenderPass, RenderPlan},
};
use std::collections::{HashMap, HashSet};

/// Reuse playback's compute grouping and raster draws in a private plan.
pub(in crate::media) fn stage_plan(
    media: MediaId,
    frames: &[Prepared],
    extent: Extent2D,
    limits: PlanLimits,
) -> Result<RenderPlan, String> {
    let mut plan = RenderPlan::default();
    let mut owners = Owners::default();
    let mut next = 0;
    for (index, view) in frames.iter().enumerate() {
        let operation = if view.empty() {
            RenderOperation::Clear(LinearColor::TRANSPARENT)
        } else {
            let targets = owners.append(media, view, None, &mut plan, &mut next, limits)?;
            let images = owners.images(view, |_| None, &mut plan, &mut next)?;
            let draw = view.view(targets.owner, &images)?;
            resolve(view, targets.owner, draw, &images, None, &mut plan, &mut next, extent)?.1
        };
        let source = allocate(&mut next)?;
        plan.passes.push(RenderPass {
            id: PassId::new(source.get()).unwrap(),
            output: source,
            descriptor: crate::app::render_quality::Precision::High.target(extent),
            operation,
        });
        plan.outputs.push(golden_video::plan::PlanOutput {
            id: golden_video::OutputId::new(index as u64 + 1).unwrap(),
            source,
        });
    }
    Ok(plan)
}

pub(super) fn resolve(
    view: &Prepared,
    owner: TextureId,
    draw: RenderOperation,
    images: &[TextureId],
    previous: Option<TextureId>,
    plan: &mut RenderPlan,
    next: &mut u64,
    extent: Extent2D,
) -> Result<(Option<TextureId>, RenderOperation), String> {
    if !view.has_resolve() {
        return Ok((None, draw));
    }
    let surface = match previous {
        Some(surface) => surface,
        None => allocate(next)?,
    };
    let operation = view.resolve(owner, surface, images)?;
    plan.passes.push(RenderPass {
        id: PassId::new(surface.get()).unwrap(),
        output: surface,
        descriptor: crate::app::render_quality::Precision::High.target(extent),
        operation: draw,
    });
    Ok((Some(surface), operation))
}

#[derive(Clone, Copy)]
pub(super) struct Targets {
    pub owner: TextureId,
    pub input: Option<TextureId>,
}

#[derive(Default)]
pub(super) struct Owners<'a> {
    groups: HashMap<MediaId, Vec<(&'a Prepared, Targets)>>,
    used: HashSet<TextureId>,
    blank: Option<TextureId>,
}

impl<'a> Owners<'a> {
    pub(super) fn images(
        &mut self,
        view: &Prepared,
        ready: impl Fn(ChannelReference) -> Option<TextureId>,
        plan: &mut RenderPlan,
        next: &mut u64,
    ) -> Result<Vec<TextureId>, String> {
        view.raster_inputs()
            .iter()
            .map(|reference| {
                if let Some(texture) = reference.and_then(&ready).or(self.blank) {
                    return Ok(texture);
                }
                let output = allocate(next)?;
                plan.passes.push(RenderPass {
                    id: PassId::new(output.get()).unwrap(),
                    output,
                    descriptor: crate::app::render_quality::Precision::High.target(Extent2D::new(1, 1).unwrap()),
                    operation: RenderOperation::Clear(LinearColor::TRANSPARENT),
                });
                self.blank = Some(output);
                Ok(output)
            })
            .collect()
    }

    pub(super) fn append(
        &mut self,
        media: MediaId,
        view: &'a Prepared,
        previous: Option<Targets>,
        plan: &mut RenderPlan,
        next: &mut u64,
        limits: PlanLimits,
    ) -> Result<Targets, String> {
        let group = self.groups.entry(media).or_default();
        if let Some((_, targets)) = group.iter().find(|(other, _)| view.shares_owner(other)) {
            return Ok(*targets);
        }
        if view.has_input() && plan.external_textures.len() >= limits.max_external_textures {
            return Err("No texture slot for geometry rows".into());
        }
        // Previously shared views can diverge when a timeline samples different times.
        let targets = match previous.filter(|t| !self.used.contains(&t.owner) && t.input.is_some() == view.has_input())
        {
            Some(targets) => targets,
            None => Targets {
                owner: allocate(next)?,
                input: view.has_input().then(|| allocate(next)).transpose()?,
            },
        };
        let (input, operation) = view.bind(targets.input)?;
        if let Some(texture) = input {
            let extent = texture.descriptor.extent;
            if extent.width().max(extent.height()) > limits.max_texture_dimension {
                return Err("Geometry rows exceed the device texture limit".into());
            }
            plan.external_textures.push(texture);
        }
        plan.passes.push(RenderPass {
            id: PassId::new(targets.owner.get()).unwrap(),
            output: targets.owner,
            // Compute produces a storage pool. Each raster pass receives its actual channel size.
            descriptor: crate::app::render_quality::Precision::High.target(Extent2D::new(1, 1).unwrap()),
            operation,
        });
        self.used.insert(targets.owner);
        group.push((view, targets));
        Ok(targets)
    }
}
