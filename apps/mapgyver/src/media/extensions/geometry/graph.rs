//! Bind source-2 geometry to the same Golden Video procedure as other triangle
//! sources. A capture shares one immutable topology across all its views.
use super::super::{ParamValue, source_contract::Geometry};
use super::*;
use crate::media::sequence;
use golden_core::extensions::ExtensionCatalogContext;
use golden_timeline::{extensions::TimelineBinding, nodes::CLIP};
use pose::{Clock, Draw, Sample};
mod review;
pub(in crate::media::extensions) use review::PoseSampler;
#[cfg(all(test, feature = "media-source-v2"))]
mod tests;

pub(in crate::media::extensions) const MAX_DEPTH: usize = 64;

impl Geometry {
    pub(in crate::media::extensions) fn check_binding(
        &self,
        program: &TriangleProgram,
        fields: &[AuthoredField],
        context: &ExtensionCatalogContext<'_>,
        timeline: Option<&TimelineBinding>,
        editor: bool,
    ) -> ContractResult<crate::media::source_contract::Layout> {
        let reject = |msg: &str| invalid(DiagnosticPhase::Prepare, msg);
        if editor && self.spatial.is_none() && self.camera.is_none() {
            return Err(reject("A 3D editor needs spatial rows or a camera"));
        }
        let clip = timeline
            .and_then(|t| t.identity_for(CLIP))
            .and_then(|id| context.authored_type(&id.id));
        let tracks = match (timeline, clip.as_ref()) {
            (Some(t), Some(clip)) => {
                let Some(AuthoredDefinition::Collection { fields, .. }) =
                    declared_field(&clip.declaration().fields, std::slice::from_ref(t.track_collection()))
                else {
                    return Err(reject("Missing bound track collection"));
                };
                Some(fields.as_slice())
            }
            _ => None,
        };
        self.validate(fields, tracks, program)
            .map_err(|message| reject(&message))
    }

    pub(in crate::media::extensions) fn capture(
        &self,
        engine: &AppEngine,
        root: NodeId,
        renderer: QualifiedId,
        channel: ChannelId,
        samples: &Samples,
        playback: Playback<'_>,
        guards: &mut Vec<golden_io::RevisionGuard>,
    ) -> Result<Source, String> {
        let id = engine
            .node_id_by_uuid(channel.0)
            .and_then(|id| engine.nodes.get(id))
            .and_then(|node| node.node_data().meta.decl_id.0.strip_prefix("view/"))
            .ok_or("Missing output identity")?;
        let view = self
            .views
            .iter()
            .position(|v| v.id.as_str() == id)
            .ok_or("Unknown geometry view")?;
        let graph = match playback.graphs.borrow_mut().entry(playback.owner) {
            std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
            std::collections::hash_map::Entry::Vacant(e) => e
                .insert(Arc::new(self.compile_pose(engine, playback.owner, MAX_DEPTH)?))
                .clone(),
        };
        let (at_ns, motion) = if self.animation.is_some() {
            let timeline = sequence::sequence_node(engine, playback.owner)?;
            let at = match playback.parent.filter(|_| playback.export) {
                Some(at) => sequence::bound_position(timeline, at)?,
                None => sequence::sample_position(timeline, playback.parent, playback.observed)?,
            };
            (
                at,
                animation::frame::Motion::graph(engine, &playback, graph.clone(), samples)?,
            )
        } else {
            (0, None)
        };
        let (clock, at_ns) = if playback.export {
            (Clock::Export, at_ns)
        } else if playback.parent.is_some() {
            (Clock::Nested, at_ns)
        } else if motion.is_some() {
            // A frame-perfect recording starts at zero independently of the
            // editor playhead. The frame sampler then uses recorder timestamps.
            match playback.clock.as_deref() {
                #[cfg(browser_preview)]
                Some(FrameClock::Recording) => (Clock::Recording, 0),
                _ => (Clock::Playback, at_ns),
            }
        } else {
            (Clock::Paused, at_ns)
        };
        let draw = graph.draw(
            Sample {
                clock,
                at_ns,
                view: None,
            },
            samples,
            &Samples::new(),
        )?;
        let capacity = motion.as_ref().map(|_| graph.capacity(&draw.pose));
        let mut source = self.output(
            renderer,
            view,
            self.resolve(engine, root, view, samples)?,
            draw,
            capacity,
        )?;
        source.raster_inputs = self.capture_images(engine, root, samples, guards)?;
        source.motion = motion;
        Ok(source)
    }

    pub(in crate::media::extensions) fn capture_images(
        &self,
        engine: &AppEngine,
        root: NodeId,
        samples: &Samples,
        guards: &mut Vec<golden_io::RevisionGuard>,
    ) -> Result<Vec<Option<ChannelReference>>, String> {
        self.raster_inputs
            .iter()
            .map(|path| {
                let Some(id) = live_field(engine, root, path) else {
                    return Ok(None);
                };
                let Some(ParamValue::Reference(reference)) = samples.get(&id).cloned().or_else(|| {
                    engine
                        .nodes
                        .get(id)?
                        .engine_param_snapshot()
                        .map(|snapshot| snapshot.value)
                }) else {
                    return Err("Invalid raster image parameter".into());
                };
                crate::media::source_selection(engine, reference.uuid)
                    .ok()
                    .map(|selection| selection.capture(engine, guards))
                    .transpose()
                    .map(Option::flatten)
            })
            .collect()
    }

    fn resolve(&self, engine: &AppEngine, root: NodeId, view: usize, samples: &Samples) -> Result<bool, String> {
        let binding = &self.views[view];
        let Some(path) = &binding.resolve_when else {
            return Ok(false);
        };
        let Some(id) = live_field(engine, root, path) else {
            return binding
                .resolve_fallback
                .ok_or_else(|| "Missing view resolve parameter".to_owned());
        };
        match samples
            .get(&id)
            .cloned()
            .or_else(|| engine.nodes.get(id)?.engine_param_snapshot().map(|s| s.value))
        {
            Some(ParamValue::Bool(resolve)) => Ok(resolve),
            _ => Err("Invalid view resolve parameter".into()),
        }
    }

    fn output(
        &self,
        renderer: QualifiedId,
        view: usize,
        resolve: bool,
        draw: Draw,
        capacity: Option<usize>,
    ) -> Result<Source, String> {
        let width = self.columns.len();
        let count = draw.ids.len();
        let mut values = draw.rows;
        let mut parameters = vec![[0.; 4]; VIEW_SLOTS];
        parameters.extend(draw.uniforms);
        parameters[VIEW_SLOTS - 1] = [0., count as f32, self.instances_per_row as f32, 0.];
        // An untextured procedure has one procedural group and zero authored
        // rows. A textured background needs a zero row even on an empty scene.
        let groups = capacity
            .unwrap_or(count)
            .max(usize::from(self.collection.is_none() || self.draw_empty));
        if groups < count {
            return Err("Geometry exceeds live row capacity".into());
        }
        values.resize(width * groups, [0.; 4]);
        let instances = (groups as u32)
            .checked_mul(self.instances_per_row)
            .ok_or("Excessive geometry instance count")?;
        let extent = if values.is_empty() {
            None
        } else {
            Some(Extent2D::new(width as u32, groups as u32).map_err(|e| e.to_string())?)
        };
        Ok(Source {
            raster_inputs: vec![None; self.raster_inputs.len()],
            motion: None,
            view: view as u32,
            resolve,
            editor: self.spatial.is_some() || self.camera.is_some(),
            data: Arc::new(Data {
                renderer,
                parameters: parameters.into(),
                instances,
                extent,
                values,
            }),
        })
    }
}
