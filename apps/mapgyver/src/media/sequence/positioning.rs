use crate::{app::AppEngine, media::protocol::MediaFitMode};
use golden_core::{
    node,
    node::{Node, NodeId, NodeUserPermissions},
    parameter::{Enum, Vec2},
};
use golden_video::Extent2D;

#[node("mapgyver.sequence.positioning", label = "Positioning", user_permissions = NodeUserPermissions::none())]
#[children(
    position: Vec2 = Vec2::new(0.0, 0.0) (label = "Position", enabled = false, can_be_disabled = true, description = "Top-left of the box in parent canvas pixels. Disable to center automatically.");
    rotation: f64 = 0.0 (label = "Rotation", description = "Clockwise degrees around the center of the box.");
    size: Vec2 = Vec2::new(1920.0, 1080.0) [(1.0, 1.0)..(16384.0, 16384.0)] (label = "Size", enabled = false, can_be_disabled = true, step = 1.0, constraint_policy = "reject", description = "Size of the box in pixels. Disable to use the whole parent canvas.");
    fit_mode: Enum = "Fit" (label = "Fit Mode", enum_options = crate::parameters::enum_options(&["Fit","Fill","Stretch"]), constraint_policy = "reject");
)]
pub struct PositioningNode {}

#[node("mapgyver.sequence.positioning", from_struct)]
impl Node for PositioningNode {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub position: [f32; 2],
    pub size: Extent2D,
    pub rotation: f64,
    pub fit: MediaFitMode,
}

impl Placement {
    pub(super) fn automatic(canvas: Extent2D) -> Self {
        Self {
            position: [0.0; 2],
            size: canvas,
            rotation: 0.0,
            fit: MediaFitMode::Fit,
        }
    }
}

impl PositioningNode {
    pub(super) fn placement_with_samples(
        &self,
        engine: &AppEngine,
        canvas: Extent2D,
        values: &super::animation::Samples,
    ) -> Result<Placement, String> {
        use super::animation::read;
        let enabled = |id: NodeId| {
            values.contains_key(&id) || engine.nodes.get(id).is_some_and(|node| node.node_data().meta.enabled)
        };
        let size = if enabled(self.size.id()) {
            let size = read(values, &self.size);
            Extent2D::new(size.x.round() as u32, size.y.round() as u32).map_err(|error| error.to_string())?
        } else {
            canvas
        };
        let position = if enabled(self.position.id()) {
            let position = read(values, &self.position);
            [position.x as f32, position.y as f32]
        } else {
            [
                (canvas.width() as f32 - size.width() as f32) / 2.0,
                (canvas.height() as f32 - size.height() as f32) / 2.0,
            ]
        };
        Ok(Placement {
            position,
            size,
            rotation: read(values, &self.rotation),
            fit: MediaFitMode::parse(read(values, &self.fit_mode).as_str())?,
        })
    }
}

pub(super) fn migrate_block(
    records: &[golden_core::engine::ProjectNodeRecord],
) -> Result<std::borrow::Cow<'_, [golden_core::engine::ProjectNodeRecord]>, String> {
    use golden_core::{
        engine::ProjectNodeRecord,
        node::{DeclId, Folder, NodeUuid},
    };
    use std::borrow::Cow;
    fn key(record: &ProjectNodeRecord) -> &str {
        record.meta.decl_id.as_ref().map_or("", |id| id.0.as_str())
    }
    let old_timing = records.iter().position(|record| key(record) == "timing");
    let params = records.iter().position(|record| key(record) == "parameters");
    let has_mute = params.is_some_and(|index| {
        records[index]
            .children
            .iter()
            .any(|record| key(record) == "parameters/mute")
    });
    if old_timing.is_none() && !has_mute {
        return Ok(Cow::Borrowed(records));
    }
    let mut records = records.to_vec();
    let timing = old_timing.map(|index| records.remove(index));
    let params = records
        .iter()
        .position(|record| key(record) == "parameters")
        .unwrap_or_else(|| {
            records.push(ProjectNodeRecord {
                uuid: NodeUuid(uuid::Uuid::new_v4()),
                node_type: Folder::new("Parameters".to_owned()).get_type().to_owned(),
                user_role: Default::default(),
                meta: golden_core::engine::ProjectNodeMeta {
                    decl_id: Some(DeclId("parameters".into())),
                    ..Default::default()
                },
                data: None,
                children: Vec::new(),
            });
            records.len() - 1
        });
    let folder = &mut records[params];
    if folder.meta.label.as_deref() == Some("Media Parameters") {
        folder.meta.label = Some("Parameters".into());
    }
    folder.children.retain(|record| key(record) != "parameters/mute");
    if let Some(mut timing) = timing {
        timing.meta.decl_id = Some(DeclId("parameters/timing".into()));
        timing.meta.label = Some("Block Timing".into());
        folder.children.insert(0, timing);
    }
    Ok(Cow::Owned(records))
}

pub(in crate::media) fn set(
    engine: &mut AppEngine,
    media: crate::media::protocol::MediaId,
    item: golden_core::node::NodeUuid,
    position: Option<[f32; 2]>,
    size: Option<Extent2D>,
    rotation: Option<f64>,
) -> Result<crate::media::protocol::MediaEditResult, String> {
    use crate::app::AppNode;
    use golden_core::{
        edit::Edit,
        node::NodeMetaPatch,
        parameter::{ParamValue, ParameterEventBehaviour},
    };
    let node = engine.node_id_by_uuid(item).ok_or("Sequence item is missing")?;
    let positioning = match engine.nodes.get(node) {
        Some(AppNode::SequenceMediaLayer(layer)) => layer.positioning.current_id(),
        Some(AppNode::SequenceMediaBlock(block)) => block.positioning.current_id(),
        _ => return Err("select a Media Layer or Block".into()),
    }
    .ok_or("Sequence item has no Positioning")?;
    let mut parent = engine.nodes.get(node).and_then(|node| node.node_data().parent);
    let owner = loop {
        match parent.and_then(|id| engine.nodes.get(id)) {
            Some(AppNode::Media(owner)) => break owner,
            Some(node) => parent = node.node_data().parent,
            None => return Err("Sequence item has no media owner".into()),
        }
    };
    if owner.kind() != crate::media::protocol::MediaKind::Sequence || owner.node_data().meta.uuid != media.0 {
        return Err("Sequence item belongs to another media".into());
    }
    let Some(AppNode::SequencePositioning(node)) = engine.nodes.get(positioning) else {
        return Err("invalid Sequence Positioning".into());
    };
    let position_id = node.position.id();
    let size_id = node.size.id();
    let rotation_id = node.rotation.id();
    if position.is_some_and(|p| p.iter().any(|value| !value.is_finite()))
        || rotation.is_some_and(|value| !value.is_finite())
        || size.is_some_and(|size| size.width() > 16384 || size.height() > 16384)
    {
        return Err("Invalid Sequence placement".into());
    }
    let mut values = Vec::new();
    for (id, value) in [
        (
            position_id,
            position.map(|[x, y]| ParamValue::Vec2(f64::from(x), f64::from(y))),
        ),
        (
            size_id,
            size.map(|size| ParamValue::Vec2(f64::from(size.width()), f64::from(size.height()))),
        ),
        (rotation_id, rotation.map(ParamValue::Float)),
    ] {
        if let Some(value) = value {
            if engine.nodes.get(id).is_some_and(|node| !node.node_data().meta.enabled) {
                engine.edits.push(Edit::PatchMeta {
                    node: id,
                    patch: NodeMetaPatch {
                        enabled: Some(true),
                        ..Default::default()
                    },
                });
            }
            values.push((id, value));
        }
    }
    if !values.is_empty() {
        engine.edits.push(Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
    Ok(crate::media::protocol::MediaEditResult::Changed)
}
