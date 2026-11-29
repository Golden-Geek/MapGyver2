use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use golden_core::{
    edit::{Edit, NodeTree},
    node::{DeclId, Node, NodeId},
    parameter::{ParamValue, Parameter, ParameterChangeCheck, ParameterConstraintPolicy, RangeConstraint},
    process_ctx::ProcessTreeSnapshot,
};
use golden_io::RevisionGuard;
use golden_video::web::{Control, ControlKind, ControlValue, DocumentControls, MAX_TEXT_LENGTH};
use reqwest::Url;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::app::{AppEngine, AppNode};
use crate::media::protocol::{ChannelReference, MediaEditResult, MediaKind, WebControlRow, WebSource};
use crate::media::source_parameters::{children, parameters};

use super::CONTROL_PREFIX;

const MAX_AUTHORED: usize = 128;

pub(super) type Values = Arc<BTreeMap<String, ControlValue>>;

pub(super) struct Declaration {
    pub snapshot: DocumentControls,
    pub guard: RevisionGuard,
    keys: Vec<String>,
}

impl Declaration {
    pub fn new(
        authored: &WebSource,
        snapshot: DocumentControls,
        guard: RevisionGuard,
        project: Uuid,
        reference: ChannelReference,
    ) -> Option<Self> {
        let mut url = Url::parse(&snapshot.url).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        url.set_fragment(None);
        let local_host = format!("p{}.c{}.invalid", project.simple(), reference.channel.0.0.simple());
        if matches!(authored, WebSource::LocalHtml { .. }) && url.host_str() == Some(&local_host) {
            url.set_host(Some("local.invalid")).ok()?;
        }
        let mut digest = Sha256::new();
        digest.update(serde_json::to_vec(authored).ok()?);
        digest.update([0]);
        digest.update(url.as_str().as_bytes());
        let scope = format!("{:x}", digest.finalize());
        let keys = snapshot
            .declarations
            .iter()
            .map(|control| control_key(&scope, control))
            .collect();
        Some(Self { snapshot, guard, keys })
    }

    pub fn controls(&self) -> impl Iterator<Item = (&str, &Control)> {
        self.keys.iter().map(String::as_str).zip(&self.snapshot.declarations)
    }
}

fn control_key(scope: &str, control: &Control) -> String {
    let kind = match control.kind {
        ControlKind::Boolean { .. } => "boolean",
        ControlKind::Integer { .. } => "integer",
        ControlKind::Number { .. } => "number",
        ControlKind::Point2D { .. } => "point2d",
        ControlKind::Text { .. } => "text",
        ControlKind::Select { .. } => "select",
    };
    format!("{CONTROL_PREFIX}{scope}/{kind}/{}", control.id)
}

fn control_value(value: &ParamValue) -> Option<ControlValue> {
    Some(match value {
        ParamValue::Bool(value) => ControlValue::Boolean(*value),
        ParamValue::Int(value) => ControlValue::Integer(*value),
        ParamValue::Float(value) => ControlValue::Number(*value),
        ParamValue::Vec2(x, y) => ControlValue::Point2D([*x, *y]),
        ParamValue::Str(value) | ParamValue::Enum(value)
            if value.chars().take(MAX_TEXT_LENGTH + 1).count() <= MAX_TEXT_LENGTH && !value.contains('\0') =>
        {
            ControlValue::String(value.clone())
        }
        _ => return None,
    })
}

pub(in crate::media) fn validate(
    channel: &crate::media::ChannelNode,
    key: &str,
    value: &ParamValue,
) -> Result<(), String> {
    let value = control_value(value).ok_or("Invalid Web page control value")?;
    if let Some(declaration) = channel.web_controls().declaration()
        && let Some((_, control)) = declaration.controls().find(|(current, _)| *current == key)
        && !control.kind.accepts(&value)
    {
        return Err(format!(
            "Value is outside the declared constraints for {}",
            control.label
        ));
    }
    Ok(())
}

fn authored(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = (&str, &Parameter)> {
    children(engine, parent).filter_map(|node| {
        let AppNode::Parameter(parameter) = node else {
            return None;
        };
        let decl = &parameter.node_data().meta.decl_id.0;
        super::is_control(decl).then_some((decl.as_str(), parameter.as_ref()))
    })
}

pub(in crate::media) fn capture(tree: &ProcessTreeSnapshot, channel: NodeId) -> Values {
    let Some(parent) = tree.find_child_by_decl_id(channel, "parameters") else {
        return Arc::default();
    };
    Arc::new(
        tree.child_ids_slice(parent)
            .iter()
            .filter_map(|id| tree.node(*id))
            .filter(|node| node.is_parameter() && super::is_control(&node.decl_id))
            .take(MAX_AUTHORED)
            .filter_map(|node| {
                if !node.enabled {
                    return None;
                }
                Some((node.decl_id.clone(), control_value(node.param_value.as_ref()?)?))
            })
            .collect(),
    )
}

fn channel(engine: &AppEngine, reference: ChannelReference) -> Result<&crate::media::ChannelNode, String> {
    let node = crate::media::authoring::channel_id(engine, reference)?;
    match engine.nodes.get(node) {
        Some(AppNode::MediaChannel(channel)) if channel.kind() == MediaKind::Web => Ok(channel),
        _ => Err("Choose a Web Channel".into()),
    }
}

pub(super) fn inspect(engine: &AppEngine, reference: ChannelReference) -> Result<MediaEditResult, String> {
    let channel = channel(engine, reference)?;
    let Some(declaration) = channel.web_controls().declaration() else {
        return Ok(MediaEditResult::WebControls {
            document: None,
            rows: Vec::new(),
        });
    };
    let parent = parameters(engine, channel.node_data().id).ok_or("Web Parameters are missing")?;
    let current = authored(engine, parent).map(|(key, _)| key).collect::<HashSet<_>>();
    let rows = declaration
        .controls()
        .map(|(key, control)| WebControlRow {
            id: control.id.clone(),
            label: control.label.clone(),
            added: current.contains(key),
        })
        .collect();
    Ok(MediaEditResult::WebControls {
        document: Some(declaration.snapshot.document),
        rows,
    })
}

pub(super) fn discover(engine: &AppEngine, reference: ChannelReference) -> Result<(), String> {
    let channel = channel(engine, reference)?;
    if !channel.node_data().effective_enabled {
        return Err("Choose an enabled Web Channel".into());
    }
    channel.web_controls().activate();
    Ok(())
}

pub(super) fn add(
    engine: &mut AppEngine,
    reference: ChannelReference,
    document: Uuid,
    id: Option<&str>,
) -> Result<(), String> {
    let channel = channel(engine, reference)?;
    let active = channel.web_controls();
    let declaration = active
        .declaration()
        .filter(|value| value.snapshot.document == document)
        .ok_or("The Web page changed. Choose a control from the current page.")?;
    if id.is_some_and(|id| !declaration.controls().any(|(_, control)| control.id == id)) {
        return Err("The current Web page did not declare that control".into());
    }
    let parent = parameters(engine, channel.node_data().id).ok_or("Web Parameters are missing")?;
    let current = authored(engine, parent).map(|(key, _)| key).collect::<HashSet<_>>();
    let mut labels = Vec::new();
    let mut additions = Vec::new();
    for (key, control) in declaration
        .controls()
        .filter(|(key, control)| id.is_none_or(|id| control.id == id) && !current.contains(key))
    {
        if current.len() + additions.len() >= MAX_AUTHORED {
            return Err(format!("A Web Channel can store up to {MAX_AUTHORED} page controls"));
        }
        let reserved = labels.iter().map(String::as_str).collect::<Vec<_>>();
        let label = crate::app::labels::unique(engine, parent, Some(control.label.clone()), &control.id, &reserved)?;
        additions.push(NodeTree::new(parameter(control, key.to_owned(), &label)));
        labels.push(label);
    }
    for tree in additions {
        engine.edits.push(Edit::AddNodeTree {
            parent,
            prev_sibling: None,
            tree,
        });
    }
    active.activate();
    Ok(())
}

fn parameter(control: &Control, key: String, label: &str) -> Parameter {
    let value = match control.kind.default_value() {
        ControlValue::Boolean(value) => ParamValue::Bool(value),
        ControlValue::Integer(value) => ParamValue::Int(value),
        ControlValue::Number(value) => ParamValue::Float(value),
        ControlValue::Point2D([x, y]) => ParamValue::Vec2(x, y),
        ControlValue::String(value) if matches!(control.kind, ControlKind::Select { .. }) => ParamValue::Enum(value),
        ControlValue::String(value) => ParamValue::Str(value),
    };
    let mut parameter = Parameter::new(label, value, ParameterChangeCheck::ValueChange);
    parameter.node_data_mut().meta.decl_id = DeclId(key);
    parameter.constraints.policy = ParameterConstraintPolicy::Reject;
    match &control.kind {
        ControlKind::Integer { min, max, .. } => {
            parameter.constraints.range = RangeConstraint::uniform(min.map(f64::from), max.map(f64::from));
        }
        ControlKind::Number { min, max, .. } => {
            parameter.constraints.range = RangeConstraint::uniform(*min, *max);
        }
        ControlKind::Point2D { min, max, .. } => {
            parameter.constraints.range = RangeConstraint::components(min.map(Vec::from), max.map(Vec::from));
        }
        ControlKind::Select { options, .. } => {
            let options = options.iter().map(String::as_str).collect::<Vec<_>>();
            parameter.constraints.enum_options = crate::parameters::enum_options(&options).into();
        }
        _ => {}
    }
    parameter
}
