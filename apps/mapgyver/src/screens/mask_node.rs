//! Authored masks and their ordered Bézier anchors.
use super::protocol::{MaskOperation, MaskPathEdit, MaskShape, Point, ScreenEditResult};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::{Edit, NodeTree},
    engine::NodeExecutionRule,
    node,
    node::{
        Node, NodeCreationContext, NodeId, NodeUuid, ParameterHandle, ParameterValidationContext, UserContainerRules,
        UserCreatableItem,
    },
    parameter::{Enum, ParamValue, ParameterEventBehaviour, Vec2},
    process_ctx::ProcessCtx,
};
use golden_io::{RevisionGuard, RevisionSource};

pub(super) const MASK_TYPE: &str = "mapgyver.screen.mask";
pub(super) const POINT_TYPE: &str = "mapgyver.screen.mask.point";
pub(super) const MAX_MASK_POINTS: usize = 32;

#[node(
    "mapgyver.screen.mask",
    label = "Mask",
    can_be_disabled = true,
    user_permissions = golden_core::node::NodeUserPermissions {
        can_edit_name: true,
        can_remove_and_duplicate: true,
        ..Default::default()
    }
)]
#[children(folder(parameters, label = "Mask Parameters", short_name = "parameters", color = crate::parameters::folder_colors::SCREEN) {
    shape: Enum = "Rectangle" (label = "Shape", enum_options = crate::parameters::enum_options(&["Rectangle", "Circle", "Bezier"]));
    operation: Enum = "Subtract" (label = "Operation", enum_options = crate::parameters::enum_options(&["Add", "Subtract", "Intersect"]));
    reverse: bool = false (label = "Reverse", description = "Use the area outside the shape.");
    feather: f64 = 0.0 [0.0..4096.0] (label = "Feather", unit = "px", description = "Width of the soft border in Screen output or Surface source pixels.", constraint_policy = "reject");
    center: Vec2 = Vec2::new(0.5, 0.5) [(-8.0, -8.0)..(8.0, 8.0)] (label = "Center", description = "Normalized Screen output or full Surface source coordinates.", constraint_policy = "reject");
    size: Vec2 = Vec2::new(0.5, 0.5) [(0.0001, 0.0001)..(8.0, 8.0)] (label = "Size", description = "Fractions of the mask coordinate space width and height.", constraint_policy = "reject");
    radius: f64 = 0.25 [0.0001..8.0] (label = "Radius", description = "Fraction of the shorter side of the mask coordinate space.", constraint_policy = "reject");
    ellipse_scale: Vec2 = Vec2::new(1.0, 1.0) [(0.001, 0.001)..(64.0, 64.0)] (label = "Ellipse Scale", description = "Horizontal and vertical multipliers of the base radius along the local axes.", constraint_policy = "reject");
    rotation: f64 = 0.0 [-180.0..180.0] (label = "Rotation", description = "Clockwise rotation in the mask coordinate space.", unit = "°", constraint_policy = "reject");
})]
pub struct MaskNode {
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
}

#[node("mapgyver.screen.mask", from_struct)]
impl Node for MaskNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        super::creation::place_layer_at_front(self, ctx, creation);
    }

    fn child_event_interest_depth(&self, _: &golden_core::events::Event) -> u32 {
        // Mask / Bezier Point / Parameters / Anchor or tangent.
        3
    }

    fn execution_rule(&self) -> NodeExecutionRule {
        NodeExecutionRule::passive()
    }

    fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool {
        false
    }

    fn on_structure_changed(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }

    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: golden_core::node::NodeId, _: ParamValue) {
        self.revision.advance();
        if parameter == self.shape.id()
            && let Ok(event) = golden_core::events::CustomEvent::from_latest_payload(
                golden_core::events::NODE_CREATABLE_ITEMS_CHANGED_TOPIC,
                Some(self.id()),
                &self.user_creatable_items(),
            )
        {
            ctx.emit_custom_event(event);
        }
    }

    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, _: bool) {
        self.revision.advance();
    }

    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[POINT_TYPE]))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        if self.shape.get_ref().as_str() == "Bezier" {
            vec![UserCreatableItem::new(POINT_TYPE, POINT_TYPE, "Bezier Point")]
        } else {
            Vec::new()
        }
    }

    fn create_user_item_tree(&self, node_type: &str) -> Option<NodeTree> {
        (node_type == POINT_TYPE).then(|| NodeTree::new(MaskPointNode::new()))
    }

    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

#[node(
    "mapgyver.screen.mask.point",
    label = "Bezier Point",
    can_be_disabled = false,
    collapsed = true,
    user_permissions = golden_core::node::NodeUserPermissions {
        can_remove_and_duplicate: true,
        ..Default::default()
    }
)]
#[children(folder(parameters, label = "Bezier Point Parameters", short_name = "parameters", color = crate::parameters::folder_colors::SCREEN) {
    anchor: Vec2 = Vec2::new(0.5, 0.5) [(-8.0, -8.0)..(8.0, 8.0)] (label = "Anchor", constraint_policy = "reject");
    incoming: Vec2 = Vec2::new(-0.05, 0.0) [(-8.0, -8.0)..(8.0, 8.0)] (label = "Incoming", description = "Offset from the anchor.", constraint_policy = "reject");
    outgoing: Vec2 = Vec2::new(0.05, 0.0) [(-8.0, -8.0)..(8.0, 8.0)] (label = "Outgoing", description = "Offset from the anchor.", constraint_policy = "reject");
    linked: bool = true (label = "Link Tangents", description = "Keep the incoming and outgoing tangents on the same axis.");
})]
pub struct MaskPointNode {}

#[node("mapgyver.screen.mask.point", from_struct)]
impl Node for MaskPointNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        if creation.is_project_load() && *self.linked.get_ref() {
            let a = self.incoming.get_ref();
            let b = self.outgoing.get_ref();
            let lengths = a.x.hypot(a.y) * b.x.hypot(b.y);
            // Older projects could store independent tangents before Link Tangents was authored.
            if lengths > 0.0 && ((a.x * b.y - a.y * b.x).abs() > 1e-8 * lengths || a.x * b.x + a.y * b.y > 0.0) {
                ctx.set_param(self.linked.id(), ParamValue::Bool(false));
            }
        }
    }

    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        let incoming = self.incoming.id();
        let outgoing = self.outgoing.id();
        if (change.is_proposed(incoming) && change.is_proposed(outgoing))
            || change.parameter_value(self.linked.id()) != Some(ParamValue::Bool(true))
        {
            return Ok(Vec::new());
        }
        let (driver, follower) = if change.parameter == incoming {
            (incoming, outgoing)
        } else if change.parameter == outgoing
            || (change.parameter == self.linked.id() && !change.is_proposed(incoming))
        {
            (outgoing, incoming)
        } else {
            return Ok(Vec::new());
        };
        let (Some(ParamValue::Vec2(x, y)), Some(ParamValue::Vec2(px, py))) =
            (change.parameter_value(driver), change.parameter_value(follower))
        else {
            return Ok(Vec::new());
        };
        let length = x.hypot(y);
        if length == 0.0 {
            return Ok(Vec::new());
        }
        let ratio = (px.hypot(py) / length).min(8.0 / x.abs().max(y.abs()));
        Ok(vec![(follower, ParamValue::Vec2(-x * ratio, -y * ratio))])
    }

    fn execution_rule(&self) -> NodeExecutionRule {
        NodeExecutionRule::passive()
    }

    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BezierPoint {
    pub anchor: Point,
    pub incoming: Point,
    pub outgoing: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mask {
    pub shape: MaskShape,
    pub operation: MaskOperation,
    pub reverse: bool,
    pub feather: f32,
    pub center: Point,
    pub size: Point,
    pub radius: f32,
    pub ellipse_scale: Point,
    pub rotation: f32,
    pub(crate) points: Vec<BezierPoint>,
}

impl MaskNode {
    pub(super) fn tree(shape: MaskShape, label: String) -> NodeTree {
        let mut node = Self::new();
        node.node_data_mut().meta.label = label;
        node.shape = ParameterHandle::new(Enum::new(shape.key()));
        // Keep a useful path ready when Shape changes in the Inspector.
        let mut tree = NodeTree::new(node);
        for (x, y, tx, ty) in [
            (0.25, 0.5, 0.0, -0.14),
            (0.5, 0.25, 0.14, 0.0),
            (0.75, 0.5, 0.0, 0.14),
            (0.5, 0.75, -0.14, 0.0),
        ] {
            let mut point = MaskPointNode::new();
            point.anchor = ParameterHandle::new(Vec2::new(x, y));
            point.incoming = ParameterHandle::new(Vec2::new(-tx, -ty));
            point.outgoing = ParameterHandle::new(Vec2::new(tx, ty));
            tree.push_child(NodeTree::new(point).as_user_item());
        }
        tree
    }

    pub(super) fn guard(&self) -> RevisionGuard {
        let reader = self.revision.reader();
        reader.guard_at(reader.current())
    }

    fn points<'a>(&'a self, engine: &'a AppEngine) -> impl Iterator<Item = &'a MaskPointNode> {
        let lookup = move |id| engine.nodes.get(id).map(|child| child as &dyn Node);
        super::warp_nodes::children(self, lookup).filter_map(|child| child.as_any().downcast_ref::<MaskPointNode>())
    }

    pub(super) fn capture(&self, engine: &AppEngine) -> Result<Option<Mask>, String> {
        let shape = match self.shape.get_ref().as_str() {
            "Circle" => MaskShape::Circle,
            "Bezier" => MaskShape::Bezier,
            _ => MaskShape::Rectangle,
        };
        let mut points = Vec::new();
        if shape == MaskShape::Bezier {
            for point in self.points(engine) {
                if points.len() == MAX_MASK_POINTS {
                    return Err("Mask exceeds admitted Bezier Point count".into());
                }
                points.push(BezierPoint {
                    anchor: xy(point.anchor.get_ref()),
                    incoming: xy(point.incoming.get_ref()),
                    outgoing: xy(point.outgoing.get_ref()),
                });
            }
            if points.len() < 2 {
                return Ok(None);
            }
        }
        Ok(Some(Mask {
            shape,
            operation: match self.operation.get_ref().as_str() {
                "Add" => MaskOperation::Add,
                "Intersect" => MaskOperation::Intersect,
                _ => MaskOperation::Subtract,
            },
            reverse: *self.reverse.get_ref(),
            feather: *self.feather.get_ref() as f32,
            center: xy(self.center.get_ref()),
            size: xy(self.size.get_ref()),
            radius: *self.radius.get_ref() as f32,
            ellipse_scale: xy(self.ellipse_scale.get_ref()),
            rotation: *self.rotation.get_ref() as f32,
            points,
        }))
    }
}

pub(super) fn edit_path(
    engine: &mut AppEngine,
    mask: NodeUuid,
    edit: MaskPathEdit,
) -> Result<ScreenEditResult, String> {
    let parent = engine.node_id_by_uuid(mask).ok_or("Mask is missing")?;
    let Some(AppNode::Mask(mask)) = engine.nodes.get(parent) else {
        return Err("Reference is not a Mask".into());
    };
    if mask.shape.get_ref().as_str() != "Bezier" {
        return Err("Mask shape is not Bézier".into());
    }
    let points = mask.points(engine).collect::<Vec<_>>();
    let index = |uuid| {
        points
            .iter()
            .position(|point| point.node_data().meta.uuid == uuid)
            .ok_or("Bézier point is missing")
    };
    match edit {
        MaskPathEdit::Insert { after, before, t } => {
            if points.len() < 2 || points.len() >= MAX_MASK_POINTS || !(0.0 < t && t < 1.0) {
                return Err("Cannot split this Bézier segment".into());
            }
            let i = index(after)?;
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            if b.node_data().meta.uuid != before {
                return Err("Bézier segment changed before it could be split".into());
            }
            // De Casteljau subdivision keeps both replacement cubics on the original curve.
            let p = *a.anchor.get_ref();
            let q = *b.anchor.get_ref();
            let c = add(p, *a.outgoing.get_ref());
            let d = add(q, *b.incoming.get_ref());
            let pc = mix(p, c, t);
            let cd = mix(c, d, t);
            let dq = mix(d, q, t);
            let left = mix(pc, cd, t);
            let right = mix(cd, dq, t);
            let anchor = mix(left, right, t);

            let mut point = MaskPointNode::new();
            point.anchor = ParameterHandle::new(anchor);
            point.incoming = ParameterHandle::new(difference(left, anchor));
            point.outgoing = ParameterHandle::new(difference(right, anchor));
            let point_id = point.node_data().meta.uuid;
            let edits = [
                // Include each untouched counterpart so the linked-tangent companion preserves it exactly.
                Edit::SetParamsAtomic {
                    values: vec![
                        (a.incoming.id(), param_vec(*a.incoming.get_ref())),
                        (a.outgoing.id(), param_vec(difference(pc, p))),
                        (b.incoming.id(), param_vec(difference(dq, q))),
                        (b.outgoing.id(), param_vec(*b.outgoing.get_ref())),
                    ],
                    behaviour: ParameterEventBehaviour::Coalesce,
                },
                Edit::AddUserItemTree {
                    parent,
                    prev_sibling: Some(a.id()),
                    tree: NodeTree::new(point),
                },
            ];
            for edit in edits {
                engine.edits.push(edit);
            }
            Ok(ScreenEditResult::MaskPointCreated { point: point_id })
        }
        MaskPathEdit::Remove { point } => {
            if points.len() <= 2 {
                return Err("A closed mask needs at least two Bézier points".into());
            }
            let node = points[index(point)?].id();
            engine.edits.push(Edit::RemoveNode { node });
            Ok(ScreenEditResult::Changed)
        }
        MaskPathEdit::SetTangents {
            point,
            incoming: [ix, iy],
            outgoing: [ox, oy],
            linked,
        } => {
            let point = points[index(point)?];
            let edit = Edit::SetParamsAtomic {
                values: vec![
                    (point.incoming.id(), ParamValue::Vec2(ix, iy)),
                    (point.outgoing.id(), ParamValue::Vec2(ox, oy)),
                    (point.linked.id(), ParamValue::Bool(linked)),
                ],
                behaviour: ParameterEventBehaviour::Coalesce,
            };
            engine.edits.push(edit);
            Ok(ScreenEditResult::Changed)
        }
    }
}

fn mix(a: Vec2, b: Vec2, t: f64) -> Vec2 {
    Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}

fn difference(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}

fn param_vec(point: Vec2) -> ParamValue {
    ParamValue::Vec2(point.x, point.y)
}

fn xy(value: &Vec2) -> Point {
    Point {
        x: value.x as f32,
        y: value.y as f32,
    }
}

pub(super) fn validate_owner(engine: &AppEngine, node: &dyn Node) -> Result<(), String> {
    let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
    match (node.get_type(), parent) {
        (MASK_TYPE, Some(AppNode::Screen(_) | AppNode::Surface(_))) | (POINT_TYPE, Some(AppNode::Mask(_))) => Ok(()),
        _ => Err("Invalid Mask or Bezier Point owner".into()),
    }
}
