//! Authored effects are ordinary Shader Media owned by a media-level FX manager.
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
const SHADER_TYPE: &str = "mapgyver.media";
const CREATE_SHADER: &str = "mapgyver.media.fx.shader";
const PASSTHROUGH: &str = "void main() {\n    fragColor = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);\n}\n";

#[node("mapgyver.media.fx", label = "FX", color = crate::parameters::folder_colors::ORGANIZATION)]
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
        Some(UserContainerRules::new(&[SHADER_TYPE]))
    }

    fn create_user_item_tree(&self, node_type: &str) -> Option<NodeTree> {
        if node_type != CREATE_SHADER {
            return None;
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
        Some(super::authoring::media_tree("Shader".into(), definition).0)
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![UserCreatableItem::new(CREATE_SHADER, SHADER_TYPE, "Shader").with_select_when_created(false)]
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

pub(super) fn accepts_shader(engine: &AppEngine, source: NodeId, destination: NodeId) -> bool {
    let Some(AppNode::Media(media)) = engine.nodes.get(source) else {
        return false;
    };
    let Some(AppNode::MediaFx(manager)) = engine.nodes.get(destination) else {
        return false;
    };
    let Some(parent) = manager.node_data().parent.and_then(|id| engine.nodes.get(id)) else {
        return false;
    };
    if media.kind() != MediaKind::Shader || owner(engine, parent).is_some() {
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
    pub reference: ChannelReference,
    #[cfg(all(windows, feature = "native-video"))]
    pub format: golden_video::shader::FragmentFormat,
    #[cfg(all(windows, feature = "native-video"))]
    pub input: ShaderInput,
    pub inputs: [Option<ChannelReference>; golden_video::shader::TEXTURE_INPUTS],
    #[cfg(all(windows, feature = "native-video"))]
    pub uniforms: super::shader::uniforms::Values,
}

#[cfg(all(windows, feature = "native-video"))]
pub(super) fn capture(
    engine: &AppEngine,
    media: &AppNode,
    guards: &mut Vec<RevisionGuard>,
    budget: &mut usize,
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
        let Some(AppNode::Media(effect)) = engine.nodes.get(id) else {
            break;
        };
        next = effect.node_data().next_sibling;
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
            let Some(selection) = target.and_then(|target| super::source_selection(engine, target).ok()) else {
                continue;
            };
            let Some(input) = selection.capture(engine, guards)? else {
                continue;
            };
            // The implicit first input already connects the owner. Its output and sibling
            // effects cannot also feed back through an auxiliary texture slot.
            if input.media.0 == media.node_data().meta.uuid
                || engine
                    .node_id_by_uuid(input.media.0)
                    .and_then(|id| engine.nodes.get(id))
                    .and_then(|media| owner(engine, media))
                    == Some(media.node_data().id)
            {
                continue;
            }
            *slot = Some(input);
        }
        effects.push(CapturedEffect {
            reference: ChannelReference {
                media: media_id,
                channel: ChannelId(shader.node_data().meta.uuid),
            },
            format,
            input,
            inputs,
            uniforms: super::shader::uniforms::capture(engine, shader.node_data().id),
        });
    }
    Ok(effects)
}
