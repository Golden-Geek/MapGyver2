//! Golden nodes for inner warp geometry. The spline DTO is a read projection.

use super::inner_warp::{CustomWarpPoint, GridWarp, InnerWarp, MAX_SEGMENTS, finite};
use super::protocol::Point;
use golden_core::{
    edit::NodeTree,
    engine::NodeExecutionRule,
    node,
    node::{DeclId, Node, NodeId, NodeUuid, ParameterHandle, ParameterValidationContext},
    parameter::{ParamValue, Parameter, ParameterChangeCheck, Vec2},
};

const SIDE: usize = MAX_SEGMENTS as usize + 1;
const SLOTS: usize = SIDE * SIDE;
const POINTS: &str = "parameters/warp/warp_points";

#[node(
    "mapgyver.surface.grid_handles",
    label = "Grid Handles",
    color = crate::parameters::folder_colors::SCREEN,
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
#[children(folder(parameters, label = "Warp Point Parameters", short_name = "parameters", color = crate::parameters::folder_colors::SCREEN) {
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
