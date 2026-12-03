//! Golden nodes for inner warp geometry. The spline DTO is a read projection.

use super::inner_warp::{CustomWarpPoint, GridWarp, InnerWarp, MAX_SEGMENTS, finite, inside};
use super::protocol::Point;
use golden_core::{
    edit::NodeTree,
    engine::{NodeExecutionRule, ProjectNodeMeta, ProjectNodeRecord},
    node,
    node::{DeclId, Node, NodeId, NodeUuid, ParameterHandle, ParameterValidationContext},
    parameter::{ParamValue, Parameter, ParameterChangeCheck, Vec2},
};
use std::borrow::Cow;

const SIDE: usize = MAX_SEGMENTS as usize + 1;
const SLOTS: usize = SIDE * SIDE;
pub(super) const GROUP: &str = "parameters/warp";
const POINTS: &str = "parameters/warp/warp_points";
const POINT_TYPE: &str = "mapgyver.surface.warp_point";

#[node(
    "mapgyver.surface.grid_handles",
    label = "Grid Handles",
    collapsed = true,
    can_be_disabled = false
)]
pub struct WarpGridNode {}

#[node("mapgyver.surface.grid_handles", from_struct)]
impl Node for WarpGridNode {
    fn execution_rule(&self) -> NodeExecutionRule {
        NodeExecutionRule::passive()
    }
    fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool {
        false
    }
    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

impl WarpGridNode {
    pub(super) fn tree(grid: &GridWarp) -> NodeTree {
        let mut tree = NodeTree::new(Self::new());
        for index in 0..SLOTS {
            tree.push_child(NodeTree::new(grid_parameter(grid, index)));
        }
        tree
    }

    fn slots<'a>(&self, lookup: impl Fn(NodeId) -> Option<&'a dyn Node> + Copy) -> [Option<NodeId>; SLOTS] {
        let mut slots = [None; SLOTS];
        for child in children(self, lookup) {
            if let Some(slot) = child
                .node_data()
                .meta
                .decl_id
                .0
                .strip_prefix("offset_")
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|&value| value < SLOTS)
            {
                slots[slot] = Some(child.node_data().id);
            }
        }
        slots
    }
}

#[node(
    "mapgyver.surface.warp_point",
    label = "Warp Point",
    can_be_disabled = false,
    collapsed = true
)]
#[children(folder(parameters, label = "Parameters") {
    anchor: Vec2 = Vec2::new(0.5, 0.5) (label = "Source Anchor");
    destination: Vec2 = Vec2::new(0.5, 0.5) (label = "Destination");
})]
pub struct WarpPointNode {}

#[node("mapgyver.surface.warp_point", from_struct)]
impl Node for WarpPointNode {
    fn execution_rule(&self) -> NodeExecutionRule {
        NodeExecutionRule::passive()
    }
    fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool {
        false
    }
    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

impl WarpPointNode {
    pub(super) fn anchor_id(&self) -> NodeId {
        self.anchor.id()
    }

    pub(super) fn destination_id(&self) -> NodeId {
        self.destination.id()
    }

    pub(super) fn tree(point: CustomWarpPoint) -> NodeTree {
        let mut node = Self::new();
        node.set_identity(NodeUuid(point.id));
        node.anchor = ParameterHandle::new(Vec2::new(f64::from(point.source.x), f64::from(point.source.y)));
        node.destination = ParameterHandle::new(Vec2::new(
            f64::from(point.destination.x),
            f64::from(point.destination.y),
        ));
        NodeTree::new(node)
    }

    fn set_identity(&mut self, id: NodeUuid) {
        let meta = &mut self.node_data_mut().meta;
        meta.uuid = id;
        meta.decl_id = DeclId(format!("warp_point_{}", id.0.simple()));
    }

    fn value(&self, change: Option<&ParameterValidationContext<'_>>) -> CustomWarpPoint {
        let read = |handle: &ParameterHandle<Vec2>| {
            change
                .and_then(|change| change.proposed_value(handle.id()))
                .and_then(point_value)
                .unwrap_or_else(|| {
                    let value = handle.get_ref();
                    Point {
                        x: value.x as f32,
                        y: value.y as f32,
                    }
                })
        };
        CustomWarpPoint {
            id: self.node_data().meta.uuid.0,
            source: read(&self.anchor),
            destination: read(&self.destination),
        }
    }
}

pub(super) struct WarpNodes<'a> {
    slots: [Option<NodeId>; SLOTS],
    points: Vec<&'a WarpPointNode>,
}

impl<'a> WarpNodes<'a> {
    pub(super) fn read(group: Option<&'a dyn Node>, lookup: impl Fn(NodeId) -> Option<&'a dyn Node> + Copy) -> Self {
        let mut result = Self {
            slots: [None; SLOTS],
            points: Vec::new(),
        };
        if let Some(group) = group {
            for child in children(group, lookup) {
                if let Some(bank) = child.as_any().downcast_ref::<WarpGridNode>() {
                    result.slots = bank.slots(lookup);
                }
            }
            if let Some(folder) = points_folder(group, lookup) {
                result.points.extend(
                    children(folder, lookup).filter_map(|child| child.as_any().downcast_ref::<WarpPointNode>()),
                );
            }
        }
        result
    }

    pub(super) fn grid(&self, x: u8, y: u8, read: impl Fn(NodeId) -> Option<Point>) -> GridWarp {
        let offsets = (0..=y)
            .flat_map(|row| (0..=x).map(move |column| (column, row)))
            .map(|(column, row)| {
                self.slot(column, row)
                    .and_then(&read)
                    .unwrap_or(Point { x: 0.0, y: 0.0 })
            })
            .collect();
        GridWarp { x, y, offsets }
    }

    pub(super) fn custom(&self, change: Option<&ParameterValidationContext<'_>>) -> Vec<CustomWarpPoint> {
        self.points.iter().map(|point| point.value(change)).collect()
    }

    pub(super) fn slot(&self, column: u8, row: u8) -> Option<NodeId> {
        self.slots[usize::from(row) * SIDE + usize::from(column)]
    }

    pub(super) fn point(&self, uuid: uuid::Uuid) -> Option<&'a WarpPointNode> {
        self.points
            .iter()
            .copied()
            .find(|point| point.node_data().meta.uuid.0 == uuid)
    }

    pub(super) fn grid_values(&self, grid: &GridWarp) -> Vec<(NodeId, ParamValue)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, id)| Some(((*id)?, vector(slot_value(grid, index)))))
            .collect()
    }

    pub(super) fn validate_change(&self, change: &ParameterValidationContext<'_>, x: u8, y: u8) -> Result<(), String> {
        if let Some(index) = self.slots.iter().position(|id| *id == Some(change.parameter)) {
            let (column, row) = slot_coordinates(index);
            let value = point_value(change.value)
                .filter(|point| finite(*point))
                .ok_or("Grid offset must be finite")?;
            if (column > x || row > y) && (value.x != 0.0 || value.y != 0.0) {
                return Err("Grid offset belongs to an inactive handle".into());
            }
        }
        if self
            .points
            .iter()
            .any(|point| point.destination.id() == change.parameter || point.anchor.id() == change.parameter)
        {
            let points = self.custom(Some(change));
            InnerWarp {
                custom_points: points,
                ..InnerWarp::default()
            }
            .validate()?;
        }
        Ok(())
    }
}

pub(super) fn children<'a>(
    node: &dyn Node,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node> + Copy,
) -> impl Iterator<Item = &'a dyn Node> {
    std::iter::successors(node.node_data().first_child.and_then(lookup), move |child| {
        child.node_data().next_sibling.and_then(lookup)
    })
}

pub(super) fn points_folder<'a>(
    group: &dyn Node,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node> + Copy,
) -> Option<&'a dyn Node> {
    children(group, lookup).find(|child| child.node_data().meta.decl_id.0 == POINTS)
}

fn slot_coordinates(index: usize) -> (u8, u8) {
    ((index % SIDE) as u8, (index / SIDE) as u8)
}
fn slot_value(grid: &GridWarp, index: usize) -> Point {
    let (column, row) = slot_coordinates(index);
    grid.offset(column, row)
}

pub(super) fn vector(point: Point) -> ParamValue {
    ParamValue::Vec2(f64::from(point.x), f64::from(point.y))
}

pub(super) fn point_value(value: &ParamValue) -> Option<Point> {
    let ParamValue::Vec2(x, y) = *value else {
        return None;
    };
    Some(Point {
        x: x as f32,
        y: y as f32,
    })
}

fn grid_parameter(grid: &GridWarp, index: usize) -> Parameter {
    let (column, row) = slot_coordinates(index);
    let mut parameter = Parameter::new(
        &format!("Offset {}, {}", column + 1, row + 1),
        ParamValue::Vec2(0.0, 0.0),
        ParameterChangeCheck::ValueChange,
    );
    parameter.value = vector(slot_value(grid, index));
    parameter.node_data_mut().meta.decl_id = DeclId(format!("offset_{index}"));
    parameter
}

/// Convert legacy settings and move older point nodes into the declared Warp Points folder.
pub(super) fn migrate(records: &[ProjectNodeRecord]) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let mut records = migrate_legacy(records)?;
    let group_index = |records: &[ProjectNodeRecord]| {
        let parameters = records.iter().position(|record| declared(record, "parameters"))?;
        let group = records[parameters]
            .children
            .iter()
            .position(|record| declared(record, GROUP))?;
        Some((parameters, group))
    };
    let Some((parameters, group)) = group_index(&records) else {
        return Ok(records);
    };
    if !records[parameters].children[group]
        .children
        .iter()
        .any(|child| child.node_type == POINT_TYPE)
    {
        return Ok(records);
    }
    let group = &mut records.to_mut()[parameters].children[group];
    let mut points = Vec::new();
    let mut children = Vec::new();
    for child in std::mem::take(&mut group.children) {
        if child.node_type == POINT_TYPE {
            points.push(child);
        } else {
            children.push(child);
        }
    }
    if let Some(folder) = children.iter_mut().find(|child| declared(child, POINTS)) {
        folder.children.extend(points);
    } else {
        let mut folder = golden_core::node::Folder::new_schema_owned("Warp Points");
        folder.node_data_mut().meta.decl_id = DeclId(POINTS.into());
        children.push(record(&folder, derived_id(group.uuid, POINTS), points)?);
    }
    group.children = children;
    Ok(records)
}

fn migrate_legacy(records: &[ProjectNodeRecord]) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let Some(index) = records.iter().position(|record| declared(record, "parameters")) else {
        return Ok(Cow::Borrowed(records));
    };
    let Some(legacy) = records[index]
        .children
        .iter()
        .position(|record| declared(record, "parameters/inner_warp"))
    else {
        return Ok(Cow::Borrowed(records));
    };
    let mut records = records.to_vec();
    let parameters = &mut records[index].children;
    let legacy = parameters.remove(legacy);
    let data = legacy.data.as_ref().and_then(|data| data.get("value")).cloned();
    let value = match data
        .map(serde_json::from_value::<ParamValue>)
        .transpose()
        .map_err(|error| error.to_string())?
    {
        Some(ParamValue::Str(value)) => value,
        None => String::new(),
        _ => return Err("invalid legacy Surface inner warp".into()),
    };
    if value.is_empty() || parameters.iter().any(|record| declared(record, GROUP)) {
        return Ok(Cow::Owned(records));
    }
    let warp = InnerWarp::decode(&value)?;
    let id = legacy.uuid;
    let mut folder = golden_core::node::Folder::new_schema_owned("Inner Warp");
    folder.node_data_mut().meta.decl_id = DeclId(GROUP.into());
    let mut group = record(&folder, derived_id(id, GROUP), vec![])?;
    for (name, value) in [
        ("warp_mode", ParamValue::Enum(warp.mode.key().into())),
        ("warp_columns", ParamValue::Int(i32::from(warp.grid.x))),
        ("warp_rows", ParamValue::Int(i32::from(warp.grid.y))),
    ] {
        let key = format!("{GROUP}/{name}");
        group.children.push(parameter_record(id, &key, value)?);
    }
    if warp.grid.offsets.iter().any(|point| point.x != 0.0 || point.y != 0.0) {
        let bank_id = derived_id(id, "warp-grid");
        let entries = (0..SLOTS)
            .map(|index| {
                let parameter = grid_parameter(&warp.grid, index);
                record(&parameter, derived_id(bank_id, &index.to_string()), vec![])
            })
            .collect::<Result<Vec<_>, _>>()?;
        group.children.push(record(&WarpGridNode::new(), bank_id, entries)?);
    }
    for point in warp.custom_points {
        if !inside(point.source) {
            return Err("invalid legacy custom anchor".into());
        }
        let id = NodeUuid(point.id);
        let mut parameters = golden_core::node::Folder::new_schema_owned("Parameters");
        parameters.node_data_mut().meta.decl_id = DeclId("parameters".into());
        let folder = record(
            &parameters,
            derived_id(id, "parameters"),
            vec![
                parameter_record(id, "parameters/anchor", vector(point.source))?,
                parameter_record(id, "parameters/destination", vector(point.destination))?,
            ],
        )?;
        let mut node = WarpPointNode::new();
        node.set_identity(id);
        group.children.push(record(&node, id, vec![folder])?);
    }
    parameters.push(group);
    Ok(Cow::Owned(records))
}

fn declared(record: &ProjectNodeRecord, key: &str) -> bool {
    record.meta.decl_id.as_ref().is_some_and(|id| id.0 == key)
}

fn derived_id(parent: NodeUuid, label: &str) -> NodeUuid {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(parent.0.as_bytes());
    hash.update(label.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    NodeUuid(uuid::Builder::from_custom_bytes(bytes).into_uuid())
}

fn record(node: &dyn Node, uuid: NodeUuid, children: Vec<ProjectNodeRecord>) -> Result<ProjectNodeRecord, String> {
    let meta = &node.node_data().meta;
    let data = node.project_encode_data()?;
    Ok(ProjectNodeRecord {
        uuid,
        node_type: node.get_type().to_owned(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(meta.decl_id.clone()),
            label: Some(meta.label.clone()),
            ..Default::default()
        },
        data: (!data.is_null()).then_some(data),
        children,
    })
}

fn parameter_record(parent: NodeUuid, key: &str, value: ParamValue) -> Result<ProjectNodeRecord, String> {
    let parameter = Parameter::new(key, value.clone(), ParameterChangeCheck::ValueChange);
    let mut record = record(&parameter, derived_id(parent, key), vec![])?;
    record.meta.decl_id = Some(DeclId(key.into()));
    record.meta.label = None;
    record.data = Some(serde_json::json!({ "value": value }));
    Ok(record)
}
