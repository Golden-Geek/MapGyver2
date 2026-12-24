//! Keep authored identities beside the sampled guides in the local session.
//! The numeric service input and the GPU payload never include these addresses.
use super::*;
use serde_json::{Value, json};
use std::time::Instant;

impl Geometry {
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
            let field = |path: &Path| {
                let slot = self
                    .uniforms
                    .iter()
                    .position(|p| p == path)
                    .ok_or("Missing camera uniform")?;
                Ok::<_, String>(graph.uniforms()[slot])
            };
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
