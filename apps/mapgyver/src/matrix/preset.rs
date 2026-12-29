//! Golden preset slots for the Matrix hierarchy and its launch destinations.
use super::{
    cell_node::CELL_TYPE,
    column_group_node::COLUMN_GROUP_TYPE,
    column_node::COLUMN_TYPE,
    node::{GROUP_TYPE, LAYER_TYPE},
    playback::preset::{LayerDestination, RECALL_EVENT, Recall, RecallTiming},
    protocol::{ColumnId, LayerId},
};
use crate::media::{
    ChannelNode, MediaNode,
    preset_provider::{OUTPUT_SETTINGS, output_options, resolve_output_exclusions, resolve_outputs, selected, toggle},
};
use golden_core::{
    edit::Edit,
    events::CustomEvent,
    node::{Node, NodeId, NodeMetaPatch, NodeUuid},
    parameter::{NodeReference, ParamValue, Parameter, ParameterConstraints},
    presets::{
        NodeEnablementPreset, ParameterPresetProvider, PresetAction, PresetActionKey, PresetActionTime, PresetCapture,
        PresetContext, PresetDeclaration, PresetOption, PresetPreparation, PresetPreview, PresetProvider,
        PresetRecallTransition, PresetTarget, PresetTargetDeclaration, PresetValue, ResolvedPresetTarget,
    },
};
use std::collections::{BTreeMap, HashMap};

pub(crate) static MATRIX_PROVIDER: MatrixProvider = MatrixProvider;
pub(crate) struct MatrixProvider;

const ORDER: &str = "matrix-order";
const ENABLED: &str = "matrix-enabled";
const LOADED_COLUMN: &str = "matrix-loaded-column";
const LOADED_LAYER: &str = "matrix-loaded-layer";
const LOADED_TRANSITION: &str = "loaded-transition";
const CONFIGURED: &str = "Matrix transitions";
const CUT: &str = "Cut";
const PRESET: &str = "Preset transition";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Axis {
    Row,
    Column,
}

fn axis(node: &dyn Node) -> Option<Axis> {
    match node.get_type() {
        LAYER_TYPE | GROUP_TYPE => Some(Axis::Row),
        COLUMN_TYPE | COLUMN_GROUP_TYPE => Some(Axis::Column),
        _ => None,
    }
}

pub(crate) fn owns_element(node: &dyn Node) -> bool {
    axis(node).is_some() || node.get_type() == CELL_TYPE
}

#[derive(Clone, Copy)]
enum CaptureCategory {
    Transitions,
    Appearance,
    Additional,
}

struct Options {
    ordering: bool,
    enablement: bool,
    loaded: bool,
    transitions: bool,
    appearance: bool,
    additional: bool,
}

fn options() -> [PresetOption; 7] {
    [
        toggle("ordering", "Ordering", true),
        toggle("enablement", "Enablement", false),
        toggle("loaded", "Loaded state", false),
        toggle("transitions", "Transitions", false),
        toggle("appearance", "Appearance", false),
        toggle("additional", "Additional parameters", false),
        PresetOption {
            name: LOADED_TRANSITION,
            label: "Loaded state transition",
            default: ParamValue::Enum(CONFIGURED.into()),
            constraints: ParameterConstraints {
                enum_options: crate::parameters::enum_options(&[CONFIGURED, CUT, PRESET]).into(),
                ..Default::default()
            },
        },
    ]
}

impl Options {
    fn read(context: PresetContext<'_>) -> Self {
        let [ordering, enablement, loaded, transitions, appearance, additional, _] = options();
        Self {
            ordering: selected(context, &ordering),
            enablement: selected(context, &enablement),
            loaded: selected(context, &loaded),
            transitions: selected(context, &transitions),
            appearance: selected(context, &appearance),
            additional: selected(context, &additional),
        }
    }

    fn includes(&self, category: CaptureCategory) -> bool {
        match category {
            CaptureCategory::Transitions => self.transitions,
            CaptureCategory::Appearance => self.appearance,
            CaptureCategory::Additional => self.additional,
        }
    }
}

fn category(owner: &dyn Node, declaration: &str) -> Option<CaptureCategory> {
    use CaptureCategory::*;
    let field = declaration.rsplit('/').next()?;
    Some(match (owner.get_type(), field) {
        ("mapgyver.media", "matrix_transition_ms")
        | (LAYER_TYPE | COLUMN_TYPE | CELL_TYPE, "duration_ms")
        | (COLUMN_TYPE | CELL_TYPE, "curve") => Transitions,
        (LAYER_TYPE | GROUP_TYPE | CELL_TYPE, "opacity")
        | (LAYER_TYPE | GROUP_TYPE, "blend")
        | (LAYER_TYPE, "position" | "canvas_size")
        | (CELL_TYPE, "position" | "size" | "fit_mode") => Appearance,
        (LAYER_TYPE | COLUMN_TYPE | COLUMN_GROUP_TYPE | "mapgyver.media", "navigation_wait")
        | (LAYER_TYPE | CELL_TYPE, "auto_next" | "auto_next_time_ms" | "auto_next_lead")
        | (CELL_TYPE, "extend" | "audio_gain") => Additional,
        _ => return None,
    })
}

fn final_channel(context: PresetContext<'_>) -> Result<&ChannelNode, String> {
    let media = context
        .source()
        .as_any()
        .downcast_ref::<MediaNode>()
        .ok_or("Matrix source is missing")?;
    let channels = media.channels_node().ok_or("Matrix channels are missing")?;
    context
        .children(channels)
        .filter_map(|node| node.as_any().downcast_ref::<ChannelNode>())
        .find(|channel| channel.is_matrix_final())
        .ok_or_else(|| "Matrix Final channel is missing".into())
}

fn visit_elements<'a>(context: PresetContext<'a>, root: NodeId) -> impl Iterator<Item = (usize, &'a dyn Node)> {
    let mut pending = vec![root];
    let mut siblings: Vec<(usize, &'a dyn Node)> = Vec::new();
    std::iter::from_fn(move || {
        loop {
            if let Some((position, child)) = siblings.pop() {
                if child.get_type() != CELL_TYPE {
                    pending.push(child.id());
                }
                return Some((position, child));
            }
            let parent = pending.pop()?;
            siblings.extend(
                context
                    .children(parent)
                    .enumerate()
                    .filter(|(_, child)| owns_element(*child)),
            );
            siblings.reverse();
        }
    })
}

fn parameter_contexts<'a>(
    context: PresetContext<'a>,
    owner: &'a dyn Node,
    options: &Options,
) -> Vec<PresetContext<'a>> {
    let mut pending = crate::media::preset_provider::parameters(context, owner).collect::<Vec<_>>();
    pending.reverse();
    let mut slots = Vec::new();
    while let Some(node) = pending.pop() {
        if node.get_type() == "folder" {
            let mut children = context.children(node.id()).collect::<Vec<_>>();
            children.reverse();
            pending.extend(children);
        } else if category(owner, &node.node_data().meta.decl_id.0).is_some_and(|category| options.includes(category))
            && let Some(parameter) = context.for_source(node.id())
        {
            slots.push(parameter);
        }
    }
    slots
}

struct Slots {
    declaration: PresetDeclaration,
    captured: Vec<PresetCapture>,
    capture: bool,
}

impl Slots {
    fn parameters(&mut self, context: PresetContext<'_>, owner: &dyn Node, options: &Options) -> Result<(), String> {
        for parameter in parameter_contexts(context, owner, options) {
            if self.capture {
                self.captured.extend(ParameterPresetProvider.capture(parameter)?);
            } else {
                for mut slot in ParameterPresetProvider.declare(parameter)?.targets {
                    slot.label = format!("{} · {}", owner.node_data().meta.label, slot.label);
                    self.declaration.targets.push(slot);
                }
            }
        }
        Ok(())
    }

    fn aspect(&mut self, owner: &dyn Node, aspect: &'static str, label: &str, value: ParamValue) {
        self.add_aspect(owner, aspect, label, value, None);
    }

    fn loaded(&mut self, owner: &dyn Node, aspect: &'static str, label: &str, value: NodeUuid, default: NodeUuid) {
        self.add_aspect(
            owner,
            aspect,
            label,
            ParamValue::Reference(NodeReference::new(value)),
            Some(ParamValue::Reference(NodeReference::new(default)).into()),
        );
    }

    fn add_aspect(
        &mut self,
        owner: &dyn Node,
        aspect: &'static str,
        label: &str,
        value: ParamValue,
        default: Option<PresetValue>,
    ) {
        let target = PresetTarget {
            node: owner.node_data().meta.uuid,
            aspect: Some(aspect.into()),
        };
        if self.capture {
            self.captured.push(PresetCapture {
                target,
                value: value.into(),
            });
        } else {
            self.declaration.targets.push(PresetTargetDeclaration {
                target,
                label: format!("{} · {label}", owner.node_data().meta.label),
                default,
            });
        }
    }
}

fn slots(context: PresetContext<'_>, capture: bool) -> Result<Slots, String> {
    let root = final_channel(context)?;
    let selection = Options::read(context);
    let mut slots = Slots {
        declaration: PresetDeclaration {
            options: options().into(),
            ..Default::default()
        },
        captured: Vec::new(),
        capture,
    };
    if capture {
        if selection.enablement {
            slots.captured.extend(NodeEnablementPreset::capture(context.source()));
        }
    } else {
        slots
            .declaration
            .targets
            .extend(NodeEnablementPreset::declare(context.source(), "Enabled"));
    }
    let snapshot = (selection.loaded && capture).then(|| {
        root.observed_matrix_playback()
            .map(|control| control.preset_snapshot())
            .unwrap_or_default()
    });
    let base = snapshot.as_ref().and_then(|state| state.snapshot.desired_column);
    let loaded_layers = snapshot
        .as_ref()
        .into_iter()
        .flat_map(|state| {
            state
                .snapshot
                .layers
                .iter()
                .filter(|request| state.overrides_column(request))
        })
        .map(|request| (request.layer, request))
        .collect::<HashMap<_, _>>();
    if selection.loaded {
        slots.loaded(
            context.source(),
            LOADED_COLUMN,
            "Desired Column",
            base.map_or_else(NodeUuid::nil, |id| id.0),
            NodeUuid::nil(),
        );
    }
    slots.parameters(context, context.source(), &selection)?;
    for (position, node) in visit_elements(context, root.id()) {
        if selection.ordering && axis(node).is_some() {
            slots.aspect(node, ORDER, "Sibling order", ParamValue::Int(position as i32));
        }
        let meta = &node.node_data().meta;
        if selection.enablement && meta.can_be_disabled {
            slots.aspect(node, ENABLED, "Enabled", ParamValue::Bool(meta.enabled));
        }
        if selection.loaded && node.get_type() == LAYER_TYPE {
            let destination = loaded_layers.get(&LayerId(meta.uuid)).map_or(meta.uuid, |request| {
                request.column.map_or_else(NodeUuid::nil, |id| id.0)
            });
            slots.loaded(node, LOADED_LAYER, "Layer launch", destination, meta.uuid);
        }
        slots.parameters(context, node, &selection)?;
    }
    Ok(slots)
}

fn in_matrix(context: PresetContext<'_>, root: NodeId, node: &dyn Node) -> bool {
    let mut parent = node.node_data().parent;
    while let Some(id) = parent {
        if id == root {
            return true;
        }
        let Some(node) = context.node(id).filter(|node| owns_element(*node)) else {
            return false;
        };
        parent = node.node_data().parent;
    }
    false
}

fn target_node<'a>(context: PresetContext<'a>, target: &PresetTarget) -> Option<&'a dyn Node> {
    context.resolve(target.node).and_then(|id| context.node(id))
}

fn parameter_owner<'a>(context: PresetContext<'a>, parameter: &dyn Node) -> Option<&'a dyn Node> {
    let mut parent = parameter.node_data().parent;
    while let Some(node) = parent.and_then(|id| context.node(id)) {
        if node.get_type() != "folder" {
            return Some(node);
        }
        parent = node.node_data().parent;
    }
    None
}

fn prepare_target(
    context: PresetContext<'_>,
    root: NodeId,
    target: &PresetTarget,
    value: &PresetValue,
) -> Result<PresetPreparation, String> {
    let node = target_node(context, target).ok_or("Matrix target is no longer available")?;
    if target.is_node_enablement() {
        if node.id() != context.source().id()
            && !(in_matrix(context, root, node) && (axis(node).is_some() || node.get_type() == CELL_TYPE))
        {
            return Err("invalid Matrix Enabled target".into());
        }
        let capture = PresetCapture {
            target: target.clone(),
            value: value.clone(),
        };
        return NodeEnablementPreset::prepare(node, &capture)?.ok_or_else(|| "invalid Matrix Enabled target".into());
    }
    match target.aspect.as_deref() {
        None => {
            let owner = parameter_owner(context, node).ok_or("Matrix parameter owner is missing")?;
            if node.as_any().downcast_ref::<Parameter>().is_none()
                || category(owner, &node.node_data().meta.decl_id.0).is_none()
                || !(owner.id() == context.source().id() || in_matrix(context, root, owner))
            {
                return Err("target is outside the Matrix's exposed preset parameters".into());
            }
            let capture = PresetCapture {
                target: target.clone(),
                value: value.clone(),
            };
            ParameterPresetProvider
                .prepare(context, &capture)?
                .ok_or("Matrix Parameter is missing".into())
        }
        Some(ENABLED)
            if in_matrix(context, root, node)
                && (axis(node).is_some() || node.get_type() == CELL_TYPE)
                && node.node_data().meta.can_be_disabled =>
        {
            let ParamValue::Bool(enabled) = value.value() else {
                return Err("Matrix enablement must be a Boolean".into());
            };
            let authored = (node.node_data().meta.enabled != *enabled)
                .then(|| Edit::PatchMeta {
                    node: node.id(),
                    patch: NodeMetaPatch {
                        enabled: Some(*enabled),
                        ..Default::default()
                    },
                })
                .into_iter()
                .collect();
            Ok(PresetPreparation::Actions {
                authored,
                timed: Vec::new(),
            })
        }
        _ => Err("invalid Matrix preset target".into()),
    }
}

fn ordering(context: PresetContext<'_>, root: NodeId, rows: &[&ResolvedPresetTarget]) -> Result<Vec<Edit>, String> {
    let mut parents = BTreeMap::<u64, HashMap<NodeId, (Axis, i32, NodeUuid)>>::new();
    for row in rows.iter().filter(|row| row.target.aspect.as_deref() == Some(ORDER)) {
        let node = target_node(context, &row.target).ok_or("Matrix order target is missing")?;
        let Some(axis) = axis(node).filter(|_| in_matrix(context, root, node)) else {
            return Err("Matrix order target belongs to another hierarchy".into());
        };
        let Some(ParamValue::Int(rank)) = row.entry.value().map(PresetValue::value) else {
            return Err("Matrix sibling order must be an Integer".into());
        };
        if *rank < 0 {
            return Err("Matrix sibling order must be non-negative".into());
        }
        let parent = node.node_data().parent.ok_or("Matrix order target has no parent")?;
        parents
            .entry(parent.0)
            .or_default()
            .insert(node.id(), (axis, *rank, row.target.node));
    }
    let mut edits = Vec::new();
    for (parent, captured) in parents {
        let parent = NodeId(parent);
        let current = context.children(parent).map(Node::id).collect::<Vec<_>>();
        let mut ordered = captured.keys().copied().collect::<Vec<_>>();
        ordered.sort_unstable_by_key(|id| captured[id]);
        let (rows, columns): (Vec<_>, Vec<_>) = ordered.into_iter().partition(|id| captured[id].0 == Axis::Row);
        let mut rows = rows.into_iter();
        let mut columns = columns.into_iter();
        let desired = current
            .iter()
            .map(|id| match captured.get(id).map(|value| value.0) {
                Some(Axis::Row) => rows.next().expect("captured row occupies its current parent's slot"),
                Some(Axis::Column) => columns
                    .next()
                    .expect("captured column occupies its current parent's slot"),
                None => *id,
            })
            .collect::<Vec<_>>();
        if desired != current {
            let mut previous = None;
            for node in desired {
                if captured.contains_key(&node) {
                    edits.push(Edit::MoveNode {
                        node,
                        new_parent: parent,
                        new_prev_sibling: previous,
                    });
                }
                previous = Some(node);
            }
        }
    }
    Ok(edits)
}

impl PresetProvider for MatrixProvider {
    fn group_options(&self, _: PresetContext<'_>) -> Vec<PresetOption> {
        output_options(false)
    }

    fn declare(&self, context: PresetContext<'_>) -> Result<PresetDeclaration, String> {
        let mut declaration = slots(context, false)?.declaration;
        declaration.targets.extend(OUTPUT_SETTINGS.declare(context)?.targets);
        declaration.value_editor_targets = Some(
            declaration
                .targets
                .iter()
                .filter(|slot| slot.target.aspect.as_deref() != Some(ORDER))
                .map(|slot| slot.target.clone())
                .collect(),
        );
        Ok(declaration)
    }

    fn capture(&self, context: PresetContext<'_>) -> Result<Vec<PresetCapture>, String> {
        let mut captured = slots(context, true)?.captured;
        captured.extend(OUTPUT_SETTINGS.capture(context)?);
        Ok(captured)
    }

    fn resolve(
        &self,
        context: PresetContext<'_>,
        captured: &[PresetCapture],
        emit: &mut dyn FnMut(&PresetTarget, &PresetCapture) -> Result<(), String>,
    ) -> Result<(), String> {
        resolve_outputs(context, captured, &mut |slot, capture| {
            if slot.aspect.as_deref() == Some(ENABLED) {
                let resolved = PresetCapture {
                    target: PresetTarget::node_enablement(capture.target.node),
                    value: capture.value.clone(),
                };
                emit(slot, &resolved)
            } else {
                emit(slot, capture)
            }
        })
    }

    fn resolve_exclusions(
        &self,
        context: PresetContext<'_>,
        excluded: &[PresetTarget],
        emit: &mut dyn FnMut(&PresetTarget, &PresetTarget) -> Result<(), String>,
    ) -> Result<(), String> {
        resolve_output_exclusions(context, excluded, &mut |slot, target| {
            if slot.aspect.as_deref() == Some(ENABLED) {
                emit(slot, &PresetTarget::node_enablement(target.node))
            } else {
                emit(slot, target)
            }
        })
    }

    fn prepare(
        &self,
        context: PresetContext<'_>,
        resolved: &PresetCapture,
    ) -> Result<Option<PresetPreparation>, String> {
        if OUTPUT_SETTINGS.includes(context, &resolved.target) {
            return OUTPUT_SETTINGS.prepare(context, resolved);
        }
        let channel = final_channel(context)?;
        if loaded_target(&resolved.target) {
            return prepare_loaded(
                context,
                channel,
                PresetRecallTransition {
                    duration: Default::default(),
                    curve: None,
                },
                [(&resolved.target, &resolved.value)],
            );
        }
        prepare_target(context, channel.id(), &resolved.target, &resolved.value).map(Some)
    }

    fn prepare_member(
        &self,
        context: PresetContext<'_>,
        transition: PresetRecallTransition<'_>,
        rows: &[&ResolvedPresetTarget],
        emit: &mut dyn FnMut(PresetPreparation) -> Result<(), String>,
    ) -> Result<(), String> {
        let channel = final_channel(context)?;
        let root = channel.id();
        let mut order = ordering(context, root, rows)?;
        let mut loaded = prepare_loaded(
            context,
            channel,
            transition,
            rows.iter().filter(|row| loaded_target(&row.target)).map(|row| {
                (
                    &row.target,
                    row.entry.value().expect("live preset destination supplies a value"),
                )
            }),
        )?;
        for row in rows {
            let prepared = if row.target.aspect.as_deref() == Some(ORDER) {
                PresetPreparation::Actions {
                    authored: std::mem::take(&mut order),
                    timed: Vec::new(),
                }
            } else if loaded_target(&row.target) {
                loaded.take().unwrap_or_else(|| PresetPreparation::Actions {
                    authored: Vec::new(),
                    timed: Vec::new(),
                })
            } else if OUTPUT_SETTINGS.includes(context, &row.target) {
                let capture = PresetCapture {
                    target: row.target.clone(),
                    value: row
                        .entry
                        .value()
                        .expect("live preset destination supplies a value")
                        .clone(),
                };
                OUTPUT_SETTINGS
                    .prepare(context, &capture)?
                    .ok_or("Matrix output setting is unavailable")?
            } else {
                prepare_target(
                    context,
                    root,
                    &row.target,
                    row.entry.value().expect("live preset destination supplies a value"),
                )?
            };
            emit(prepared)?;
        }
        Ok(())
    }

    fn preview(&self, context: PresetContext<'_>, resolved: &PresetCapture) -> PresetPreview {
        if resolved.target.aspect.is_none() || resolved.target.is_node_enablement() {
            return ParameterPresetProvider.preview(context, resolved);
        }
        let summary = match (resolved.target.aspect.as_deref(), resolved.value.value()) {
            (Some(ORDER), ParamValue::Int(rank)) => Some(format!("Sibling position {}", i64::from(*rank) + 1)),
            (Some(ENABLED), ParamValue::Bool(enabled)) => Some(if *enabled { "Enabled" } else { "Disabled" }.into()),
            (Some(LOADED_COLUMN | LOADED_LAYER), ParamValue::Reference(destination)) => {
                let id = destination.uuid();
                Some(if id.is_nil() {
                    "Stopped".into()
                } else if id == resolved.target.node {
                    "Follow the desired Column".into()
                } else {
                    context.resolve(id).and_then(|id| context.node(id)).map_or_else(
                        || "Column unavailable".into(),
                        |column| column.node_data().meta.label.clone(),
                    )
                })
            }
            _ => None,
        };
        PresetPreview { value: None, summary }
    }
}

pub(super) fn loaded_target(target: &PresetTarget) -> bool {
    matches!(target.aspect.as_deref(), Some(LOADED_COLUMN | LOADED_LAYER))
}

fn prepare_loaded<'a>(
    context: PresetContext<'_>,
    channel: &ChannelNode,
    transition: PresetRecallTransition<'_>,
    rows: impl IntoIterator<Item = (&'a PresetTarget, &'a PresetValue)>,
) -> Result<Option<PresetPreparation>, String> {
    let mut rows = rows.into_iter().peekable();
    let Some((owner, _)) = rows.peek() else { return Ok(None) };
    let key = PresetActionKey {
        target: (*owner).clone(),
        name: "matrix-launch".into(),
    };
    let timing = match context.option(LOADED_TRANSITION) {
        Some(ParamValue::Enum(mode)) if mode == CUT => RecallTiming::Cut,
        Some(ParamValue::Enum(mode)) if mode == PRESET => RecallTiming::Preset {
            duration: transition.duration,
            curve: transition.curve.cloned(),
        },
        _ => RecallTiming::Configured,
    };
    let mut request = Recall {
        timing,
        column: None,
        layers: BTreeMap::new(),
    };
    for (target, value) in rows {
        let ParamValue::Reference(reference) = value.value() else {
            return Err("Matrix launch destination must be a Node Reference".into());
        };
        let id = reference.uuid();
        let column = (!id.is_nil()).then_some(ColumnId(id));
        match target.aspect.as_deref() {
            Some(LOADED_COLUMN) if target.node == context.source().node_data().meta.uuid => {
                request.column = Some(column);
            }
            Some(LOADED_LAYER)
                if target_node(context, target)
                    .is_some_and(|node| node.get_type() == LAYER_TYPE && in_matrix(context, channel.id(), node)) =>
            {
                let destination = if id == target.node {
                    LayerDestination::Follow
                } else {
                    column.map_or(LayerDestination::Stopped, LayerDestination::Column)
                };
                request.layers.insert(target.node, destination);
            }
            _ => return Err("Loaded state target is outside the Matrix".into()),
        }
    }
    let origin = channel.id();
    let request = std::sync::Arc::new(request);
    Ok(Some(PresetPreparation::Actions {
        authored: Vec::new(),
        timed: vec![PresetAction {
            key,
            after: Vec::new(),
            time: PresetActionTime::Start,
            execute: Box::new(move |_, edits| {
                edits.push(Edit::EmitCustomEvent {
                    event: CustomEvent::local(RECALL_EVENT, Some(origin), request.clone()),
                })
            }),
        }],
    }))
}
