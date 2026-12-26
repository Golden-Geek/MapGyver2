//! Keep authored identities beside the sampled guides in the local session.
//! The numeric service input and the GPU payload never include these addresses.
use super::*;
use serde_json::{Value, json};
use std::time::Instant;

pub(in crate::media::extensions) struct PoseSampler {
    graph: pose::Compiled,
    selection: Vec<(usize, LocalId)>,
    camera: Option<CameraFields>,
    transforms: bool,
}

#[derive(Clone, Copy)]
struct CameraFields {
    eye: NodeId,
    target: NodeId,
    fov: Option<NodeId>,
    roll: Option<NodeId>,
}

impl Geometry {
    pub(in crate::media::extensions) fn sample_selection(
        &self,
        engine: &AppEngine,
        media: NodeId,
        selection: &[(golden_core::node::NodeUuid, &LocalId)],
        frames: &[(Option<u64>, u64)],
    ) -> Result<Value, String> {
        self.review_sampler(engine, media, selection, false)?.sample(frames)
    }

    pub(in crate::media::extensions) fn generation_sampler(
        &self,
        engine: &AppEngine,
        media: NodeId,
        selection: &[(golden_core::node::NodeUuid, &LocalId)],
    ) -> Result<PoseSampler, String> {
        self.review_sampler(engine, media, selection, true)
    }

    fn review_sampler(
        &self,
        engine: &AppEngine,
        media: NodeId,
        selection: &[(golden_core::node::NodeUuid, &LocalId)],
        transforms: bool,
    ) -> Result<PoseSampler, String> {
        let graph = self.compile_pose(engine, media, MAX_DEPTH)?;
        let selected: Vec<_> = selection
            .iter()
            .filter_map(|(id, handle)| graph.index(*id).map(|index| (index, (*handle).clone())))
            .collect();
        if transforms && selected.len() != selection.len() {
            return Err("Sample subjects must address staged spatial rows".into());
        }
        if selected.len() > crate::media::source_contract::schema::MAX_POSE_SELECTION {
            return Err("Select at most 64 spatial rows for tool samples".into());
        }
        let camera = self
            .camera
            .as_ref()
            .map(|camera| {
                let field = |path: &Path| self.camera_field(&graph, path);
                Ok::<_, String>(CameraFields {
                    eye: field(&camera.eye)?,
                    target: field(&camera.target)?,
                    fov: camera.fov.as_ref().map(field).transpose()?,
                    roll: camera.roll.as_ref().map(field).transpose()?,
                })
            })
            .transpose()?;
        Ok(PoseSampler {
            graph,
            selection: selected,
            camera,
            transforms,
        })
    }
}

impl PoseSampler {
    pub(in crate::media::extensions) fn check_sample_budget(&self, count: usize) -> Result<(), String> {
        if self.selection.len() * count > crate::media::source_contract::schema::MAX_POSE_BOUNDS {
            return Err("Select fewer spatial rows or their common assembly root for these samples".into());
        }
        Ok(())
    }

    pub(in crate::media::extensions) fn sample(&self, frames: &[(Option<u64>, u64)]) -> Result<Value, String> {
        self.check_sample_budget(frames.len())?;
        let empty = Samples::new();
        let samples = frames
            .iter()
            .map(|&(frame, at_ns)| {
                let pose = self.graph.sample(
                    Sample {
                        clock: Clock::Draft,
                        at_ns,
                        view: None,
                    },
                    &empty,
                    &empty,
                )?;
                let mut bounds = Vec::with_capacity(self.selection.len());
                for (index, handle) in &self.selection {
                    let volume =
                        pose.aggregate[*index].map(|b| json!({"min": b.min.to_array(), "max": b.max.to_array()}));
                    let mut observation = json!({"handle":handle,"bounds":volume});
                    if self.transforms {
                        let world = pose.world[*index];
                        let spatial = self.graph.rows()[*index].spatial.as_ref();
                        observation["active"] = json!(pose.active[*index]);
                        observation["origin"] = json!(world.origin.to_array());
                        observation["rotation"] = json!(world.rotation.to_array());
                        observation["scale"] = json!(world.scale);
                        let pivot = spatial
                            .and_then(|row| row.pivot)
                            .map(|field| point(&pose.fields[&field]))
                            .transpose()?
                            .unwrap_or_default();
                        observation["pin"] = json!(world.point(pivot).to_array());
                        if let Some(spatial) = spatial {
                            observation["localAngles"] = json!(point(&pose.fields[&spatial.rotation])?.to_array());
                        }
                    }
                    bounds.push(observation);
                }
                let mut sample = json!({"frame": frame, "atNs": at_ns.to_string(), "selection": bounds});
                if let Some(CameraFields { eye, target, fov, roll }) = self.camera {
                    let scalar = |id| {
                        let ParamValue::Float(value) = pose.fields[&id] else {
                            return Err("Expected camera Float".to_owned());
                        };
                        Ok(value)
                    };
                    sample["camera"] = json!({
                        "eye": point(&pose.fields[&eye])?.to_array(),
                        "target": point(&pose.fields[&target])?.to_array(),
                        "fov": fov.map(scalar).transpose()?,
                        "roll": roll.map(scalar).transpose()?.unwrap_or(0.),
                    });
                    if let Some(focus) = self.graph.focus(&pose)? {
                        sample["camera"]["focus"] = json!(focus);
                    }
                }
                Ok(sample)
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(json!(samples))
    }
}

impl Geometry {
    fn camera_field(&self, graph: &pose::Compiled, path: &Path) -> Result<NodeId, String> {
        let slot = self
            .uniforms
            .iter()
            .position(|p| p == path)
            .ok_or("Missing camera uniform")?;
        Ok(graph.uniforms()[slot])
    }

    pub(in crate::media::extensions) fn snapshot(
        &self,
        engine: &AppEngine,
        media: NodeId,
        requested: Option<u64>,
    ) -> Result<(Draw, Value), String> {
        let graph = self.compile_pose(engine, media, MAX_DEPTH)?;
        let (source, at_ns) = if self.animation.is_some() {
            let timeline = sequence::sequence_node(engine, media)?;
            let now = Instant::now();
            let source = match requested {
                Some(t) => t,
                None => sequence::sample_position(timeline, None, now)?,
            };
            if source > timeline.compile(Vec::new())?.duration() {
                return Err("Choose a frame within the timeline".into());
            }
            (source, sequence::sample_position(timeline, Some(source), now)?)
        } else {
            (requested.unwrap_or_default(), 0)
        };
        let draw = graph.draw(
            Sample {
                clock: Clock::Draft,
                at_ns,
                view: None,
            },
            &Samples::new(),
            &Samples::new(),
        )?;
        let pose = &draw.pose;
        let uuid = |node| {
            engine
                .nodes
                .get(node)
                .map(|n| n.node_data().meta.uuid)
                .ok_or("Missing pose node")
        };
        let motion = if self.animation.is_some() {
            let timeline = sequence::sequence_node(engine, media)?;
            Some(json!({"at":at_ns.to_string(),"sequence":timeline.node_data().meta.uuid,
                "fps":timeline.fps(),"playing":animation::editor::playing(engine,timeline),
                "links":graph.links(),"pose":{}}))
        } else {
            None
        };
        let mut rows = Vec::new();
        for (i, row) in graph.rows().iter().enumerate() {
            let world = pose.world[i];
            let pivot = match row.spatial.as_ref().and_then(|s| s.pivot) {
                Some(p) => point(&pose.fields[&p])?,
                None => glam::DVec3::ZERO,
            };
            let bounds = pose.aggregate[i].map(|b| json!({"min":b.min.to_array(),"max":b.max.to_array()}));
            rows.push(json!({
                "id":row.uuid, "node":row.node,
                "fields":row.spatial.as_ref().map(|s|json!({
                    "position":s.position,"rotation":s.rotation,"scale":s.scale,"parent":s.parent,"pivot":s.pivot
                })),
                "angles":&animation::angles(world.rotation)[..3],
                "parent":row.parent.map(|p|graph.rows()[p].uuid),
                "active":pose.active[i], "drawable":pose.drawable[i],
                "origin":world.origin.to_array(), "pin":world.point(pivot).to_array(),
                "rotation":world.rotation.to_array(), "scale":world.scale, "bounds":bounds,
            }));
        }
        let mut items = Vec::new();
        let mut targets = Vec::new();
        for &i in &pose.draw_rows {
            let row = &graph.rows()[i];
            let node = engine.nodes.get(row.node).ok_or("Missing guide row")?;
            let mut target = json!({"id":row.uuid,"name":node.node_data().meta.label});
            let (form, center, size) = if let Some(fields) = &row.spatial {
                target["position"] = json!(uuid(fields.position)?);
                let world = pose.world[i];
                (
                    "box",
                    world.point(point(&pose.fields[&fields.center])?),
                    point(&pose.fields[&fields.size])? * world.scale,
                )
            } else {
                ("skip", glam::DVec3::ZERO, glam::DVec3::ZERO)
            };
            // The common viewport uses clockwise X/Y angles in degrees.
            let rotation = animation::angles(pose.world[i].rotation);
            items.push(json!({"id":row.uuid,"form":form,"center":center.to_array(),"size":size.to_array(),"rotation":&rotation[..3]}));
            targets.push(target);
        }
        let mut guides = json!({"items":items});
        let mut bindings = Value::Null;
        if let Some(camera) = &self.camera {
            let field = |path: &Path| self.camera_field(&graph, path);
            bindings = json!({"eye":field(&camera.eye)?,"target":field(&camera.target)?,
                "roll":camera.roll.as_ref().map(field).transpose()?,"fov":camera.fov.as_ref().map(field).transpose()?});
            let value = |path: &Path| Ok::<_, String>(&pose.fields[&field(path)?]);
            let number = |path: &Path| match value(path)? {
                ParamValue::Float(n) => Ok(*n),
                _ => Err("Invalid camera scalar".to_owned()),
            };
            guides["eye"] = json!(point(value(&camera.eye)?)?.to_array());
            guides["target"] = json!(point(value(&camera.target)?)?.to_array());
            guides["roll"] = json!(camera.roll.as_ref().map(number).transpose()?.unwrap_or(0.));
            guides["fov"] = json!(camera.fov.as_ref().map(number).transpose()?);
            if let Some(focus) = graph.focus(pose)? {
                guides["focus"] = json!(focus);
            }
        }
        let mut result = json!({"reviewView":self.review_view,"at":at_ns.to_string(),"source":source,
            "graph":rows,"collection":self.collection,"camera":bindings,"targets":targets,"guides":guides,"editable":false});
        if let Some(motion) = motion {
            result["motion"] = motion;
        }
        Ok((draw, result))
    }

    pub(in crate::media::extensions) fn freeze(
        &self,
        engine: &AppEngine,
        media: NodeId,
        root: NodeId,
        renderer: QualifiedId,
        requested: Option<u64>,
    ) -> Result<(Source, Value, Value), String> {
        let view = self
            .views
            .iter()
            .position(|v| v.id == self.review_view)
            .ok_or("Missing review view")?;
        let (draw, result) = self.snapshot(engine, media, requested)?;
        let input = draw.guide_input();
        let source = self.output(
            renderer,
            view,
            self.resolve(engine, root, view, &Samples::new())?,
            draw,
            None,
        )?;
        Ok((source, input, result))
    }
}

fn point(value: &ParamValue) -> Result<glam::DVec3, String> {
    match value {
        ParamValue::Vec3(x, y, z) => Ok(glam::DVec3::new(*x, *y, *z)),
        _ => Err("Invalid spatial point".into()),
    }
}
