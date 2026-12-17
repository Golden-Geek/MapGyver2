//! Project-owned working precision. Input and delivery formats remain separate contracts.
use super::{AppEngine, AppNode};
use golden_core::{
    app::PROJECT_SETTINGS_DECL_ID,
    edit::{Edit, NodeTree},
    engine::ProjectNodeRecord,
    node::{DeclId, Node, NodeId, NodeMetaPatch},
    parameter::{Enum, ParamValue},
    process_ctx::ProcessCtx,
};
use golden_io::{RevisionGuard, RevisionSource};
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor};
use std::borrow::Cow;

pub(crate) const DECL: &str = "mapgyver_render_quality";
const COLOR_PRECISION: &str = "color_precision";
const HIGH: &str = "High (16-bit float)";
const ECONOMY: &str = "Economy (8-bit)";

#[derive(Clone, Copy, Default)]
pub(crate) enum Precision {
    #[default]
    High,
    Economy,
}

impl Precision {
    fn read(value: &Enum) -> Self {
        if value.as_str() == ECONOMY {
            Self::Economy
        } else {
            Self::High
        }
    }

    pub(crate) fn target(self, extent: Extent2D) -> TextureDescriptor {
        TextureDescriptor {
            extent,
            format: match self {
                Self::High => PixelFormat::Rgba16Float,
                Self::Economy => PixelFormat::Rgba8Unorm,
            },
            color_encoding: ColorEncoding::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        }
    }
}

#[golden_core::node(
    "mapgyver.project.render_quality",
    label = "Render Quality",
    collapsed = false,
    can_be_disabled = false
)]
#[children(
    color_precision: Enum = HIGH (
        label = "Color precision",
        description = "Working precision for media, effects and mapped Screens. High preserves shadow and gradient detail. Economy uses less GPU memory and can introduce banding. This does not change the final output format.",
        enum_options = crate::parameters::enum_options(&[HIGH, ECONOMY]), constraint_policy = "reject"
    );
    prepared_color_provider: Enum = "default" (
        label = "Prepared color provider",
        description = "Choose how generator colors are transformed before compositing. Manage providers in Extensions.",
        enum_options = crate::parameters::enum_options(&["default"]),
        enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open
    );
)]
pub struct RenderQualityNode {
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
}

#[golden_core::node("mapgyver.project.render_quality", from_struct)]
impl Node for RenderQualityNode {
    fn needs_update(&self) -> bool {
        false
    }

    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }

    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        let key = |record: &'a ProjectNodeRecord| record.meta.decl_id.as_ref().map(|id| id.0.as_str());
        let legacy = ["media_precision", "screen_precision"];
        if !children
            .iter()
            .any(|record| key(record).is_some_and(|id| legacy.contains(&id)))
        {
            return Ok(Cow::Borrowed(children));
        }
        let mut current = children
            .iter()
            .filter(|record| !key(record).is_some_and(|id| legacy.contains(&id)))
            .cloned()
            .collect::<Vec<_>>();
        let economy_choices = legacy.map(|decl| {
            children.iter().find(|record| {
                key(record) == Some(decl)
                    && record
                        .data
                        .as_ref()
                        .and_then(|data| data.pointer("/value/Enum"))
                        .and_then(serde_json::Value::as_str)
                        == Some(ECONOMY)
            })
        });
        // The earlier split controls only carry Economy forward when both were Economy.
        // Mixed projects get High rather than unexpectedly reducing precision at either stage.
        if !children.iter().any(|record| key(record) == Some(COLOR_PRECISION))
            && let [Some(previous), Some(_)] = economy_choices
        {
            let mut parameter = previous.clone();
            parameter.meta.decl_id = Some(DeclId(COLOR_PRECISION.into()));
            current.push(parameter);
        }
        Ok(Cow::Owned(current))
    }

    fn on_param_change(&mut self, _: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if parameter == self.color_precision.id() || parameter == self.prepared_color_provider.id() {
            self.revision.advance();
        }
    }

    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }
}

pub(super) fn tree() -> NodeTree {
    let mut quality = RenderQualityNode::new();
    quality.node_data_mut().meta.decl_id = DeclId(DECL.into());
    golden_core::app::default_project_settings_tree().with_child(NodeTree::new(quality))
}

fn settings(engine: &AppEngine) -> Option<&RenderQualityNode> {
    fn child(engine: &AppEngine, parent: NodeId, decl: &str) -> Option<NodeId> {
        let mut next = engine.nodes.get(parent)?.node_data().first_child;
        while let Some(id) = next {
            let data = engine.nodes.get(id)?.node_data();
            if data.meta.decl_id.0 == decl {
                return Some(id);
            }
            next = data.next_sibling;
        }
        None
    }
    let node = child(engine, engine.root, PROJECT_SETTINGS_DECL_ID)
        .and_then(|settings| child(engine, settings, DECL))
        .and_then(|id| engine.nodes.get(id))?;
    match node {
        AppNode::RenderQuality(quality) => Some(quality),
        _ => None,
    }
}

pub(super) fn restore_group_metadata(engine: &mut AppEngine) -> Result<(), String> {
    let Some(node) = settings(engine) else {
        return Ok(());
    };
    let meta = &node.node_data().meta;
    if meta.can_be_disabled || !meta.enabled {
        // A saved disabled group can be loaded before live node-ready callbacks run.
        // Correct its metadata on the detached project before publishing the settings.
        let node = node.id();
        engine.edits.push(Edit::PatchMeta {
            node,
            patch: NodeMetaPatch {
                enabled: Some(true),
                can_be_disabled: Some(false),
                ..Default::default()
            },
        });
        engine.apply_edits().map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(crate) fn capture(engine: &AppEngine) -> (Precision, Option<RevisionGuard>) {
    let Some(node) = settings(engine) else {
        return (Precision::default(), None);
    };
    let reader = node.revision.reader();
    (
        Precision::read(node.color_precision.get_ref()),
        Some(reader.guard_at(reader.current())),
    )
}

#[cfg(test)]
mod tests;
