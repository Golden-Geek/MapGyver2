//! Capture on the actor; solve mapping and build layers on the preparation worker.

use super::{
    authoring,
    mask_node::Mask,
    protocol::{
        Calibration, DisplayInfo, InnerWarp, PhysicalRectangle, ScreenAntiAliasing, ScreenId, ScreenTarget,
        SurfaceDefinition,
    },
};
use crate::{
    app::{AppEngine, AppNode},
    media::{capture_channels, protocol::ChannelReference},
};
use golden_core::node::Node;
use golden_io::RevisionGuard;
use golden_video::plan::{BlendMode, Layer, LayerSource, SampleFilter};
use golden_video::{Extent2D, Opacity, OutputId, TextureId};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Bounded independent native consumers, including eight 4K sources plus shared aliases.
/// The host preview has its own additional binding; byte admission governs actual storage.
pub const MAX_SCREEN_OUTPUTS: usize = 16;
pub const MAX_SCREEN_CATALOG: usize = 128;

#[derive(Clone)]
pub struct CapturedScreen {
    pub(crate) project: uuid::Uuid,
    pub(crate) id: ScreenId,
    pub(crate) guards: Vec<RevisionGuard>,
    surfaces: Vec<CapturedSurface>,
    masks: Vec<Mask>,
    target_extent: Option<Extent2D>,
    pub(crate) anti_aliasing: ScreenAntiAliasing,
}

#[derive(Clone)]
struct CapturedSurface {
    definition: SurfaceDefinition,
    warp: InnerWarp,
    masks_above: usize,
    masks: Arc<[Mask]>,
}

#[derive(Clone)]
pub(crate) struct SurfaceLayer {
    pub layer: Layer,
    pub masks: Arc<[Mask]>,
}

pub(crate) struct LayerGroup {
    pub layers: Vec<SurfaceLayer>,
    pub masks_above: usize,
}

/// Demand for a composed Screen texture. Target activation/placement is a separate host owner;
/// editor previews may demand this texture while the authored physical output is disabled.
#[derive(Clone)]
pub struct ScreenRoute {
    pub output: Option<OutputId>,
    pub extent: Extent2D,
    pub screen: CapturedScreen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedOutput {
    pub screen: ScreenId,
    pub authored: ScreenTarget,
    pub target: ResolvedTarget,
    pub frame_rate: golden_time::RationalRate,
    #[cfg(all(windows, target_arch = "x86_64", feature = "video-files"))]
    pub(crate) ndi_audio: Option<golden_video::ndi::NdiOutputAudio>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedTarget {
    Spout { sender: String, extent: Extent2D },
    Ndi { sender: String, extent: Extent2D },
    Omt { sender: String, extent: Extent2D },
    Rectangle(PhysicalRectangle),
    Fullscreen { display: String, bounds: PhysicalRectangle },
}

impl CapturedOutput {
    pub fn extent(&self) -> Extent2D {
        match &self.target {
            ResolvedTarget::Spout { extent, .. }
            | ResolvedTarget::Ndi { extent, .. }
            | ResolvedTarget::Omt { extent, .. } => *extent,
            ResolvedTarget::Rectangle(bounds) | ResolvedTarget::Fullscreen { bounds, .. } => bounds.extent,
        }
    }
}

pub struct CapturedOutputs {
    /// Hosts retain window identity until a pending display allocation resolves or confirms absence.
    pub allocation_pending: bool,
    pub catalog: Vec<ScreenId>,
    pub outputs: Vec<CapturedOutput>,
    pub guards: Vec<RevisionGuard>,
    pub unavailable: Vec<(ScreenId, String)>,
    pub preview_extents: HashMap<ScreenId, Extent2D>,
}

/// Capture output policy independently of editor registrations. Disabled Screens still contribute
/// guards, so enabling one invalidates the snapshot without scanning the actor every worker tick.
pub fn capture_outputs(
    engine: &AppEngine,
    maximum_screens: usize,
    maximum_outputs: usize,
    displays: &[DisplayInfo],
) -> Result<CapturedOutputs, String> {
    let manager = authoring::manager(engine)?;
    let owner = engine.nodes.get(manager).ok_or("Screens is missing")?;
    let AppNode::ScreenManager(screen_manager) = owner else {
        unreachable!()
    };
    let mut child = owner.node_data().first_child;
    let mut screens = Vec::new();
    let mut outputs = Vec::new();
    let mut guards = vec![membership_guard(engine)?];
    let mut names = HashSet::new();
    let mut ndi_names = HashSet::new();
    let mut omt_names = HashSet::new();
    let mut unavailable = Vec::new();
    let mut preview_extents = HashMap::new();
    let mut physical_displays = HashSet::new();
    let mut allocation_pending = false;
    let pending = screen_manager.allocation_pending(displays);
    while let Some(id) = child {
        let node = engine.nodes.get(id).ok_or("Screens child is missing")?;
        child = node.node_data().next_sibling;
        let AppNode::Screen(node) = node else { continue };
        if screens.len() == maximum_screens {
            return Err("Screen catalog exceeds admitted count".into());
        }
        let screen = ScreenId(node.node_data().meta.uuid);
        screens.push(screen);
        guards.push(node.guard());
        let hint = node.display_hint();
        let resolved = super::target::fullscreen_display(node, screen_manager, displays);
        if let Some(bounds) = hint.bounds {
            preview_extents.insert(screen, bounds.extent);
        }
        if let Some(ScreenTarget::Fullscreen { .. }) = &node.definition(engine).target
            && let Some(found) = resolved
            && found.bounds.extent.width() <= 8192
            && found.bounds.extent.height() <= 8192
        {
            preview_extents.insert(screen, found.bounds.extent);
        }
        if node.node_data().effective_enabled {
            let Some(target) = &node.definition(engine).target else {
                continue;
            };
            let authored = target.clone();
            allocation_pending |= pending && matches!(target, ScreenTarget::Fullscreen { .. });
            let target = match target {
                ScreenTarget::Spout { extent, .. } | ScreenTarget::AutomaticSpout { extent } => {
                    let sender = target
                        .sender_name(&node.node_data().meta.label)
                        .expect("Shared Texture target");
                    if !names.insert(sender.clone()) {
                        return Err("duplicate Shared Texture output sender name".into());
                    }
                    ResolvedTarget::Spout {
                        sender,
                        extent: *extent,
                    }
                }
                ScreenTarget::Ndi { extent, .. } => {
                    let sender = target.sender_name(&node.node_data().meta.label).expect("NDI target");
                    if !golden_video::valid_ndi_sender_name(&sender) || !ndi_names.insert(sender.clone()) {
                        unavailable.push((screen, "NDI Screen requires a valid, unique sender name".into()));
                        continue;
                    }
                    ResolvedTarget::Ndi {
                        sender,
                        extent: *extent,
                    }
                }
                ScreenTarget::Omt { extent, .. } => {
                    let sender = target.sender_name(&node.node_data().meta.label).expect("OMT target");
                    if !crate::omt::valid_sender(&sender)
                        || !crate::omt::valid_extent(*extent)
                        || !omt_names.insert(sender.to_lowercase())
                    {
                        unavailable.push((
                            screen,
                            "OMT Screen requires a valid, unique sender name and at least 16 pixels per axis".into(),
                        ));
                        continue;
                    }
                    if !cfg!(all(windows, target_arch = "x86_64", feature = "native-video")) {
                        unavailable.push((
                            screen,
                            "OMT Screen output requires the Windows x64 native video runtime".into(),
                        ));
                        continue;
                    }
                    ResolvedTarget::Omt {
                        sender,
                        extent: *extent,
                    }
                }
                ScreenTarget::Rectangle { bounds } => ResolvedTarget::Rectangle(*bounds),
                ScreenTarget::Fullscreen { .. } => {
                    let Some(found) = resolved else {
                        unavailable.push((
                            screen,
                            "Intended fullscreen display is unavailable; output is inactive".into(),
                        ));
                        continue;
                    };
                    if found.bounds.extent.width() > 8192 || found.bounds.extent.height() > 8192 {
                        unavailable.push((
                            screen,
                            "Fullscreen display exceeds the admitted 8192-pixel limit; output is inactive".into(),
                        ));
                        continue;
                    }
                    if !physical_displays.insert(found.id.clone()) {
                        unavailable.push((
                            screen,
                            "Fullscreen display reassignment is waiting for a current allocation".into(),
                        ));
                        continue;
                    }
                    ResolvedTarget::Fullscreen {
                        display: found.id.clone(),
                        bounds: found.bounds,
                    }
                }
            };
            if outputs.len() == maximum_outputs {
                return Err("Screen outputs exceed admitted count".into());
            }
            outputs.push(CapturedOutput {
                screen,
                authored,
                frame_rate: super::frame_rate::resolve(node.definition(engine).frame_rate, &target, displays),
                #[cfg(all(windows, target_arch = "x86_64", feature = "video-files"))]
                ndi_audio: matches!(target, ResolvedTarget::Ndi { .. }).then(|| node.ndi_audio().stream.clone()),
                target,
            });
        }
    }
    Ok(CapturedOutputs {
        allocation_pending,
        catalog: screens,
        outputs,
        guards,
        unavailable,
        preview_extents,
    })
}

impl CapturedScreen {
    pub(crate) fn raster_tiles(
        &self,
        extent: Extent2D,
        limits: &golden_video::plan::PlanLimits,
    ) -> Result<Vec<golden_video::plan::RasterTile>, String> {
        if self.anti_aliasing == super::protocol::ScreenAntiAliasing::Smooth4x {
            golden_video::plan::supersample_tiles(
                extent,
                4,
                limits.max_texture_dimension,
                limits.max_passes.saturating_sub(self.surface_mask_pass_count()) / self.pass_count(),
            )
            .ok_or_else(|| "4× Screen raster exceeds admitted texture dimensions or pass count".into())
        } else {
            Ok(vec![golden_video::plan::RasterTile { origin: [0, 0], extent }])
        }
    }
    pub(crate) fn work_count(&self, extent: Extent2D) -> usize {
        self.surfaces
            .iter()
            .map(|surface| &surface.definition)
            .filter(|surface| surface.enabled)
            .map(|surface| super::calibration::work_count(surface.calibration, extent))
            .sum::<usize>()
            + self.anti_aliasing.pass_count()
            - 1
            + self.masked_group_count() * 4
    }
    pub(crate) fn pass_count(&self) -> usize {
        self.anti_aliasing.pass_count() + self.masked_group_count() * 2
    }

    pub(crate) fn surface_mask_pass_count(&self) -> usize {
        self.surfaces
            .iter()
            .filter(|surface| surface.has_content() && !surface.masks.is_empty())
            .map(|surface| 1 + usize::from(surface.definition.calibration != Calibration::Off))
            .sum()
    }

    fn masked_group_count(&self) -> usize {
        let mut last = 0;
        self.surfaces
            .iter()
            .filter(|surface| surface.has_content())
            .filter(|surface| {
                let new_group = surface.masks_above != last;
                last = surface.masks_above;
                new_group
            })
            .count()
    }

    #[cfg(all(windows, feature = "native-video"))]
    pub(crate) fn masks_for(&self, count: usize) -> &[Mask] {
        &self.masks[..count]
    }
    pub(crate) fn render_extent(&self, extent: Extent2D) -> Result<Extent2D, String> {
        self.anti_aliasing.render_extent(extent)
    }
    pub fn preview_extent(&self) -> Extent2D {
        self.target_extent
            .unwrap_or_else(crate::media::resolution::default_canvas)
    }
    pub fn has_content(&self) -> bool {
        self.surfaces.iter().any(CapturedSurface::has_content)
    }
    #[cfg(portable_preview)]
    pub(crate) fn supports_portable_preview(&self) -> bool {
        self.anti_aliasing != ScreenAntiAliasing::Smooth4x
            && self.masked_group_count() == 0
            && self.surface_mask_pass_count() == 0
            && self
                .surfaces
                .iter()
                .map(|surface| &surface.definition)
                .all(|surface| !surface.enabled || surface.calibration == Calibration::Off)
    }
    pub fn id(&self) -> ScreenId {
        self.id
    }
    pub fn is_current(&self) -> bool {
        self.guards.iter().all(RevisionGuard::is_current)
    }

    pub fn references(&self) -> Vec<ChannelReference> {
        let mut seen = HashSet::new();
        self.surfaces
            .iter()
            .map(|surface| &surface.definition)
            .filter(|surface| surface.enabled && surface.calibration == Calibration::Off)
            .filter_map(|surface| surface.source)
            .filter(|source| seen.insert(*source))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn layers(
        &self,
        channels: &HashMap<ChannelReference, TextureId>,
        extent: Extent2D,
        assets: &mut super::CalibrationAssets,
    ) -> Result<Vec<Layer>, String> {
        Ok(self
            .layer_groups(channels, extent, assets)?
            .into_iter()
            .flat_map(|group| group.layers)
            .map(|surface| surface.layer)
            .collect())
    }

    pub(crate) fn layer_groups(
        &self,
        channels: &HashMap<ChannelReference, TextureId>,
        extent: Extent2D,
        assets: &mut super::CalibrationAssets,
    ) -> Result<Vec<LayerGroup>, String> {
        if !self.is_current() {
            return Err("Screen capture is stale".into());
        }
        let mut groups: Vec<LayerGroup> = Vec::new();
        for surface in self.surfaces.iter().rev().filter(|surface| surface.definition.enabled) {
            // A freely edited quad can temporarily have no finite homography. Keep the
            // authored state and healthy peer layers; never publish an unsafe GPU mapping.
            let definition = &surface.definition;
            let Ok(mapping) = surface.warp.mapping(definition, extent) else {
                continue;
            };
            let source = if let Some(pattern) = super::calibration::pattern(definition.calibration, extent, assets)? {
                // Patterns share the source-coordinate domain and crop mapping of media.
                LayerSource::Pattern(pattern)
            } else {
                let Some(source) = definition.source else { continue };
                (*channels.get(&source).ok_or("Surface source was not captured")?).into()
            };
            if groups
                .last()
                .is_none_or(|group| group.masks_above != surface.masks_above)
            {
                groups.push(LayerGroup {
                    layers: Vec::new(),
                    masks_above: surface.masks_above,
                });
            }
            groups.last_mut().unwrap().layers.push(SurfaceLayer {
                layer: Layer {
                    source,
                    opacity: Opacity::new(definition.opacity).map_err(|error| error.to_string())?,
                    opacity_envelope: None,
                    blend: BlendMode::Normal,
                    filter: SampleFilter::Linear,
                    mapping: Some(mapping),
                },
                masks: surface.masks.clone(),
            });
        }
        Ok(groups)
    }
}

impl CapturedSurface {
    fn has_content(&self) -> bool {
        self.definition.enabled && (self.definition.source.is_some() || self.definition.calibration != Calibration::Off)
    }
}

pub fn capture_screen(engine: &AppEngine, screen: ScreenId, maximum_surfaces: usize) -> Result<CapturedScreen, String> {
    let manager = authoring::manager(engine)?;
    let Some(AppNode::ScreenManager(owner)) = engine.nodes.get(manager) else {
        unreachable!()
    };
    let id = engine.node_id_by_uuid(screen.0).ok_or("Screen reference is missing")?;
    let Some(AppNode::Screen(node)) = engine.nodes.get(id) else {
        return Err("reference is not a Screen".into());
    };
    if node.node_data().parent != Some(manager) {
        return Err("Screen is outside its manager".into());
    }
    let project = capture_channels(engine, &[], 0)?;
    let mut guards = vec![owner.guard(), node.guard()];
    guards.extend(project.guards.iter().cloned());
    let mut surfaces = Vec::new();
    let mut masks = Vec::new();
    let mut resolved_sources = HashMap::new();
    let mut slots = 0;
    let mut child = node.node_data().first_child;
    while let Some(id) = child {
        let child_node = engine.nodes.get(id).ok_or("Screen child is missing")?;
        child = child_node.node_data().next_sibling;
        if crate::parameters::is_parameter_folder(child_node) {
            continue;
        }
        if matches!(child_node, AppNode::NdiAudioRoute(_)) {
            continue;
        }
        if slots == maximum_surfaces {
            return Err("Screen exceeds admitted Surface and Mask count".into());
        }
        slots += 1;
        if let AppNode::Mask(mask) = child_node {
            if engine.node_enabled(child_node)
                && let Some(shape) = mask.capture(engine)?
            {
                masks.push(shape);
            }
            guards.push(mask.guard());
            continue;
        }
        let AppNode::Surface(surface) = child_node else {
            return Err("Screen children must be Surfaces".into());
        };
        let mut definition = surface.definition();
        definition.enabled = surface.node_data().effective_enabled;
        if definition.enabled
            && definition.calibration == Calibration::Off
            && let Some(source) = definition.source
        {
            // An unexposed camera face or timeline export keeps its authored route, but
            // contributes no layer until it is exposed again. Capture the route guard even
            // while hidden so an old image cannot stay installed after an authoring edit.
            definition.source = match resolved_sources.entry(source) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => *entry.insert(
                    crate::media::MediaSource {
                        media: source.media,
                        channel: Some(source.channel),
                    }
                    .capture(engine, &mut guards)?,
                ),
            };
        }
        let warp = surface.inner_warp(engine);
        let mut surface_masks = Vec::new();
        let mut mask_child = surface.node_data().first_child;
        while let Some(id) = mask_child {
            let child = engine.nodes.get(id).ok_or("Surface child is missing")?;
            mask_child = child.node_data().next_sibling;
            let AppNode::Mask(mask) = child else { continue };
            if slots == maximum_surfaces {
                return Err("Screen exceeds admitted Surface and Mask count".into());
            }
            slots += 1;
            if engine.node_enabled(child)
                && let Some(shape) = mask.capture(engine)?
            {
                surface_masks.push(shape);
            }
            guards.push(mask.guard());
        }
        surfaces.push(CapturedSurface {
            definition,
            warp,
            masks_above: masks.len(),
            masks: surface_masks.into(),
        });
        guards.push(surface.guard());
    }
    Ok(CapturedScreen {
        project: project.project,
        id: screen,
        guards,
        surfaces,
        masks,
        anti_aliasing: node.definition(engine).anti_aliasing,
        target_extent: match &node.definition(engine).target {
            Some(ScreenTarget::Rectangle { bounds }) => Some(bounds.extent),
            Some(
                ScreenTarget::Spout { extent, .. }
                | ScreenTarget::AutomaticSpout { extent }
                | ScreenTarget::Ndi { extent, .. }
                | ScreenTarget::Omt { extent, .. },
            ) => Some(*extent),
            Some(ScreenTarget::Fullscreen { .. }) => super::target::fullscreen_display(node, owner, &owner.displays())
                .map(|display| display.bounds.extent)
                .filter(|extent| extent.width() <= 8192 && extent.height() <= 8192),
            _ => None,
        },
    })
}

pub(crate) fn membership_guard(engine: &AppEngine) -> Result<RevisionGuard, String> {
    let id = authoring::manager(engine)?;
    let Some(AppNode::ScreenManager(manager)) = engine.nodes.get(id) else {
        unreachable!()
    };
    Ok(manager.guard())
}

pub(crate) fn screen_guard(engine: &AppEngine, screen: ScreenId) -> Option<RevisionGuard> {
    let node = engine.node_id_by_uuid(screen.0).and_then(|id| engine.nodes.get(id))?;
    let AppNode::Screen(node) = node else { return None };
    Some(node.guard())
}
