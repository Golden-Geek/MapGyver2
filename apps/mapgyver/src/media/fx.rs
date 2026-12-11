//! Ordered effect ownership, including legacy Shader Media used as Custom Shader FX.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    node,
    node::{Node, NodeId, UserContainerRules, UserCreatableItem, UserItemCreationContext},
    process_ctx::ProcessCtx,
};
#[cfg(all(windows, feature = "native-video"))]
use golden_io::RevisionGuard;
use golden_io::RevisionSource;

use super::protocol::{ChannelDefinition, ChannelReference, ChannelSource, MediaKind, ShaderInput};

pub(crate) const NODE_TYPE: &str = "mapgyver.media.fx";
pub(crate) mod builtin;
#[cfg(native_d3d11)]
pub(super) mod lut;
#[cfg(test)]
#[path = "../../tests/fx/authoring.rs"]
mod tests;
const SHADER_TYPE: &str = "mapgyver.media";
const CREATE_SHADER: &str = "mapgyver.media.fx.shader";
const PASSTHROUGH: &str = "void main() {\n    fragColor = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);\n}\n";

pub(super) fn cube_file(file: &golden_assets::AssetLocator) -> bool {
    std::path::Path::new(super::assets::locator_path(file))
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cube"))
}

#[node("mapgyver.media.fx", label = "FX", color = crate::parameters::folder_colors::ORGANIZATION, can_be_disabled = true)]
pub struct FxManagerNode {
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
}

#[node("mapgyver.media.fx", from_struct)]
impl Node for FxManagerNode {
    fn needs_update(&self) -> bool {
        false
    }

    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[SHADER_TYPE, builtin::ITEM_KIND]))
    }

    fn create_user_item_tree(&self, node_type: &str) -> Option<NodeTree> {
        if node_type != CREATE_SHADER {
            return builtin::tree(node_type);
        }
        let definition = ChannelDefinition {
            source: ChannelSource::Shader {
                format: golden_video::shader::FragmentFormat::Glsl,
                textures: Default::default(),
                input: ShaderInput::Embedded {
                    code: PASSTHROUGH.into(),
                },
            },
            ..ChannelDefinition::for_media(MediaKind::Shader)
        };
        Some(super::authoring::media_tree("Custom Shader".into(), definition).0)
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        let mut items = builtin::items();
        items.push(UserCreatableItem::new(CREATE_SHADER, SHADER_TYPE, "Custom Shader").with_select_when_created(false));
        items
    }

    fn create_user_item_tree_with_context(
        &self,
        node_type: &str,
        context: &UserItemCreationContext<'_>,
    ) -> Option<NodeTree> {
        let media = context.node(self.node_data().parent?)?;
        if media
            .node_data()
            .parent
            .and_then(|id| context.node(id))
            .is_some_and(|node| node.get_type() == NODE_TYPE)
        {
            return None;
        }
        self.create_user_item_tree(node_type)
    }

    fn on_structure_changed(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }

    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, _: bool) {
        self.revision.advance();
    }

    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }
}

#[cfg(all(windows, feature = "native-video"))]
impl FxManagerNode {
    pub(super) fn guard(&self) -> RevisionGuard {
        let reader = self.revision.reader();
        reader.guard_at(reader.current())
    }
}

pub(super) fn manager_id(node: &AppNode) -> Option<NodeId> {
    match node {
        AppNode::Media(media) => media.fx_manager(),
        AppNode::ReferenceMedia(media) => media.fx_manager(),
        _ => None,
    }
}

pub(super) fn owner(engine: &AppEngine, media: &dyn Node) -> Option<NodeId> {
    let AppNode::MediaFx(manager) = engine.nodes.get(media.node_data().parent?)? else {
        return None;
    };
    manager.node_data().parent
}

pub(super) fn parent_output(engine: &AppEngine, media: &dyn Node) -> Option<ChannelReference> {
    let parent = engine.nodes.get(owner(engine, media)?)?;
    super::MediaSource {
        media: super::protocol::MediaId(parent.node_data().meta.uuid),
        channel: None,
    }
    .output(engine)
    .ok()
    .flatten()
}

pub(super) fn is_builtin(node: &AppNode) -> bool {
    builtin::is_effect(node)
}

pub(super) fn accepts_effect(engine: &AppEngine, source: NodeId, destination: NodeId) -> bool {
    let Some(AppNode::MediaFx(manager)) = engine.nodes.get(destination) else {
        return false;
    };
    let Some(parent) = manager.node_data().parent.and_then(|id| engine.nodes.get(id)) else {
        return false;
    };
    if owner(engine, parent).is_some() {
        return false;
    }
    let Some(node) = engine.nodes.get(source) else {
        return false;
    };
    if is_builtin(node) {
        return true;
    }
    let AppNode::Media(media) = node else {
        return false;
    };
    if media.kind() != MediaKind::Shader {
        return false;
    }
    let Ok(children) = crate::parameters::domain_children(engine, source) else {
        return false;
    };
    let mut channels = 0;
    for id in children {
        match engine.nodes.get(id) {
            Some(AppNode::MediaChannels(_)) => {
                let Ok(outputs) = crate::parameters::domain_children(engine, id) else {
                    return false;
                };
                channels += outputs.len();
            }
            Some(AppNode::MediaFx(fx)) if fx.node_data().first_child.is_none() => {}
            _ => return false,
        }
    }
    channels == 1
}

#[derive(Clone)]
pub(super) struct CapturedEffect {
    #[cfg(all(windows, feature = "native-video"))]
    pub id: golden_core::node::NodeUuid,
    pub inputs: [Option<ChannelReference>; golden_video::shader::TEXTURE_INPUTS],
    #[cfg(all(windows, feature = "native-video"))]
    pub program: EffectProgram,
}

#[cfg(all(windows, feature = "native-video"))]
pub(super) use builtin::Kind;

#[cfg(all(windows, feature = "native-video"))]
#[derive(Clone)]
pub(super) enum EffectProgram {
    Builtin(builtin::Settings),
    Custom {
        reference: ChannelReference,
        format: golden_video::shader::FragmentFormat,
        input: ShaderInput,
        uniforms: super::shader::uniforms::Values,
    },
}

#[cfg(all(windows, feature = "native-video"))]
pub(super) fn capture(
    engine: &AppEngine,
    media: &AppNode,
    tree: &std::cell::OnceCell<std::sync::Arc<golden_core::process_ctx::ProcessTreeSnapshot>>,
    guards: &mut Vec<RevisionGuard>,
    budget: &mut usize,
    values: &super::sequence::animation::Samples,
) -> Result<Vec<CapturedEffect>, String> {
    use super::protocol::{ChannelId, MediaId};
    use golden_video::shader::TEXTURE_INPUTS;

    let Some(AppNode::MediaFx(fx)) = manager_id(media).and_then(|id| engine.nodes.get(id)) else {
        return Ok(Vec::new());
    };
    guards.push(fx.guard());
    if !super::routing_enabled(engine, fx.as_ref()) {
        return Ok(Vec::new());
    }
    let mut effects = Vec::new();
    let mut next = fx.node_data().first_child;
    let mut resolver = super::reference::Resolver::new(engine);
    while let Some(id) = next.filter(|_| *budget > 0) {
        *budget -= 1;
        let Some(node) = engine.nodes.get(id) else {
            break;
        };
        next = node.node_data().next_sibling;
        if is_builtin(node) {
            if let Some(settings) = builtin::capture(engine, node, tree, guards, values) {
                let mut inputs = [None; TEXTURE_INPUTS];
                inputs[1] = capture_input(engine, media, settings.map, guards)?;
                effects.push(CapturedEffect {
                    id: node.node_data().meta.uuid,
                    inputs,
                    program: EffectProgram::Builtin(settings),
                });
            }
            continue;
        }
        let AppNode::Media(effect) = node else { continue };
        guards.push(effect.guard());
        let media_id = MediaId(effect.node_data().meta.uuid);
        let Some(shader) = resolver
            .channels(media_id)?
            .next()
            .and_then(|node| node.as_any().downcast_ref::<super::ChannelNode>())
        else {
            continue;
        };
        guards.push(shader.guard());
        if !super::routing_enabled(engine, shader) {
            continue;
        }
        let ChannelSource::Shader {
            textures,
            format,
            input,
        } = shader.definition(effect, engine).source
        else {
            continue;
        };
        let mut inputs = [None; TEXTURE_INPUTS];
        for (slot, target) in inputs.iter_mut().zip(textures).skip(1) {
            *slot = capture_input(engine, media, target, guards)?;
        }
        effects.push(CapturedEffect {
            id: media_id.0,
            inputs,
            program: EffectProgram::Custom {
                reference: ChannelReference {
                    media: media_id,
                    channel: ChannelId(shader.node_data().meta.uuid),
                },
                format,
                input,
                uniforms: super::shader::uniforms::capture_with_samples(engine, shader.id(), values),
            },
        });
    }
    Ok(effects)
}

#[cfg(native_d3d11)]
fn capture_input(
    engine: &AppEngine,
    media: &AppNode,
    target: Option<golden_core::node::NodeUuid>,
    guards: &mut Vec<RevisionGuard>,
) -> Result<Option<ChannelReference>, String> {
    let Some(selection) = target.and_then(|target| super::source_selection(engine, target).ok()) else {
        return Ok(None);
    };
    let Some(input) = selection.capture(engine, guards)? else {
        return Ok(None);
    };
    // The owner and sibling effects already depend on the input of this chain.
    let independent = input.media.0 != media.node_data().meta.uuid
        && engine
            .node_id_by_uuid(input.media.0)
            .and_then(|id| engine.nodes.get(id))
            .and_then(|node| owner(engine, node))
            != Some(media.id());
    Ok(independent.then_some(input))
}

#[cfg(native_d3d11)]
impl CapturedEffect {
    pub(super) fn lut_file(&self) -> Option<&golden_assets::AssetLocator> {
        let EffectProgram::Builtin(settings) = &self.program else {
            return None;
        };
        settings.lut_file.as_ref()
    }

    pub(super) fn lut_id(&self) -> Option<golden_assets::AssetId> {
        self.lut_file().map(|_| golden_assets::AssetId::from_uuid(self.id.0))
    }
}
