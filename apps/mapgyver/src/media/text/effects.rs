use crate::app::{AppEngine, AppNode};
use golden_core::{
    node,
    node::{
        Gradient, GradientNode, Node, NodeId, NodeUserPermissions, UserContainerRules, UserCreatableItem,
        gradient_from_snapshot,
    },
    parameter::{Color, Enum, Vec2},
    process_ctx::{ProcessCtx, ProcessTreeSnapshot},
};
use golden_io::{RevisionGuard, RevisionSource};
use std::{cell::OnceCell, sync::Arc};

macro_rules! text_effects {
    ($($kind:ident = $type_id:literal, $variant:ident, $name:ident, $label:literal, { $($children:tt)* } => |$effect:ident, $values:ident, $gradient:ident| $sample:expr;)*) => {
        $(pub(super) const $kind: &str = $type_id;)*
        const TYPES: &[&str] = &[$($kind),*];

        impl EffectsNode {
            fn items() -> Vec<UserCreatableItem> {
                vec![$(UserCreatableItem::new($kind, $kind, $label).with_select_when_created(false)),*]
            }

            fn create_effect(node_type: &str) -> Option<Box<dyn Node>> {
                match node_type {
                    $($kind => Some(Box::new($name::new())),)*
                    _ => None,
                }
            }
        }

        fn capture_effect(
            node: &AppNode,
            values: &Samples,
            guards: &mut Vec<RevisionGuard>,
            gradient: impl Fn(NodeId) -> Option<Gradient>,
        ) -> Option<Effect> {
            match node {
                $(AppNode::$variant($effect) => {
                    guard(&$effect.revision, guards);
                    if !$effect.node_data().effective_enabled {
                        return None;
                    }
                    let $values = values;
                    let $gradient = &gradient;
                    Some(Effect {
                        unit: if read(values, &$effect.unit).as_str() == "Word" { Unit::Word } else { Unit::Character },
                        start: read(values, &$effect.start),
                        end: read(values, &$effect.end),
                        fade: read(values, &$effect.fade),
                        action: $sample,
                    })
                },)*
                _ => None,
            }
        }

        $(
            #[node($type_id, label = $label, can_be_disabled = true, user_permissions = effect_permissions())]
            #[children(
                unit: Enum = "Character" (label = "Apply To", enum_options = crate::parameters::enum_options(&["Character", "Word"]), constraint_policy = "reject");
                start: f64 = 0.0 [0.0..1.0] (label = "Start", description = "Start of the effect's range in reading order.", constraint_policy = "reject");
                end: f64 = 1.0 [0.0..1.0] (label = "End", description = "End of the effect's range in reading order.", constraint_policy = "reject");
                fade: f64 = 0.0 [0.0..1.0] (label = "Fade", description = "Softens both edges inside the effect's range. At 1, the two fades meet in the middle.", constraint_policy = "reject");
                $($children)*
            )]
            pub struct $name {
                #[state(default = RevisionSource::default())]
                revision: RevisionSource,
            }

            #[node($type_id, from_struct)]
            impl Node for $name {
                fn needs_update(&self) -> bool { false }
                fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
                    golden_core::engine::NodeExecutionRule::passive()
                }
                fn init(&mut self, ctx: &mut ProcessCtx) {
                    ctx.add_event_listener_subtree(self.id(), self.id(), u32::MAX);
                }
                fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool { false }
                fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
                    self.dispatch_inbox(ctx);
                    self.revision.advance();
                }
                fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, _: bool) {
                    self.revision.advance();
                }
                fn destroy(&mut self, _: &mut ProcessCtx) {
                    self.revision.advance();
                }
            }
        )*
    };
}

use super::super::sequence::animation::{Samples, read};

text_effects! {
    COLOR = "mapgyver.media.text_effect.color", TextColorEffect, ColorEffect, "Color Override", {
        color: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Color", constraint_policy = "reject");
    } => |effect, values, _gradient| Action::Color(rgba(read(values, &effect.color)));
    GRADIENT = "mapgyver.media.text_effect.gradient", TextGradientEffect, GradientEffect, "Gradient", {
        node gradient: GradientNode = (GradientNode::new()) (label = "Gradient", description = "Colors the selected characters or words in reading order.");
    } => |effect, _values, gradient| Action::Gradient(gradient(effect.gradient.current_id()?)?);
    CHARACTER_OFFSET = "mapgyver.media.text_effect.character_offset", TextCharacterOffsetEffect, CharacterOffsetEffect, "Character Offset", {
        character_offset: i32 = 0 [-1024..1024] (label = "Offset", description = "Shift letters and digits within their alphabets.", constraint_policy = "reject");
    } => |effect, values, _gradient| Action::CharacterOffset(read(values, &effect.character_offset));
    OPACITY = "mapgyver.media.text_effect.opacity", TextOpacityEffect, OpacityEffect, "Opacity", {
        opacity: f64 = 1.0 [0.0..1.0] (label = "Opacity", description = "Multiplies the selected text's opacity.", constraint_policy = "reject");
    } => |effect, values, _gradient| Action::Opacity(read(values, &effect.opacity) as f32);
    POSITION = "mapgyver.media.text_effect.position", TextPositionEffect, PositionEffect, "Position", {
        position_offset: Vec2 = Vec2::new(0.0, 0.0) [(-16384.0, -16384.0)..(16384.0, 16384.0)] (label = "Offset", unit = "px", description = "Move the selected text in canvas pixels. Positive Y moves down.", constraint_policy = "reject");
    } => |effect, values, _gradient| {
        let value = read(values, &effect.position_offset);
        Action::Position([value.x as f32, value.y as f32])
    };
    ROTATION = "mapgyver.media.text_effect.rotation", TextRotationEffect, RotationEffect, "Rotation", {
        rotation: f64 = 0.0 [-360.0..360.0] (label = "Angle", unit = "deg", description = "Rotate clockwise around the center of each selected character or word.", constraint_policy = "reject");
    } => |effect, values, _gradient| Action::Rotation(read(values, &effect.rotation) as f32);
}

fn effect_permissions() -> NodeUserPermissions {
    NodeUserPermissions {
        can_edit_name: true,
        can_remove_and_duplicate: true,
        ..Default::default()
    }
}

pub(crate) fn is_effect(node_type: &str) -> bool {
    TYPES.contains(&node_type)
}

pub(in crate::media) fn is_fixed_gradient(engine: &AppEngine, node: &AppNode) -> bool {
    matches!(node, AppNode::Gradient(_))
        && matches!(
            node.node_data().parent.and_then(|id| engine.nodes.get(id)),
            Some(AppNode::TextGradientEffect(_))
        )
}

#[node(
    "mapgyver.media.text_effects",
    label = "Text Effects",
    can_be_disabled = false,
    collapsed = false
)]
pub struct EffectsNode {
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
}

#[node("mapgyver.media.text_effects", from_struct)]
impl Node for EffectsNode {
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(TYPES))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        Self::items()
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        Self::create_effect(node_type)
    }

    fn on_structure_changed(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }

    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unit {
    Character,
    Word,
}

impl Unit {
    pub(super) fn count(self, text: &str) -> usize {
        match self {
            Self::Character => text.bytes().filter(|byte| !byte.is_ascii_whitespace()).count(),
            Self::Word => text.split_ascii_whitespace().count(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Effect {
    pub unit: Unit,
    pub start: f64,
    pub end: f64,
    pub fade: f64,
    pub action: Action,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Action {
    Color([f32; 4]),
    Gradient(Gradient),
    CharacterOffset(i32),
    Opacity(f32),
    Position([f32; 2]),
    Rotation(f32),
}

pub(super) fn rgba(value: Color) -> [f32; 4] {
    [value.r(), value.g(), value.b(), value.a()].map(|component| component as f32)
}

fn guard(revision: &RevisionSource, guards: &mut Vec<RevisionGuard>) {
    let reader = revision.reader();
    guards.push(reader.guard_at(reader.current()));
}

pub(in crate::media) fn capture(
    engine: &AppEngine,
    container: NodeId,
    values: &Samples,
    guards: &mut Vec<RevisionGuard>,
    tree: &OnceCell<Arc<ProcessTreeSnapshot>>,
) -> Arc<[Effect]> {
    let Some(AppNode::TextEffects(node)) = engine.nodes.get(container) else {
        return Arc::default();
    };
    guard(&node.revision, guards);
    super::super::source_parameters::children(engine, container)
        .filter_map(|child| {
            capture_effect(child, values, guards, |id| {
                gradient_from_snapshot(tree.get_or_init(|| engine.process_tree_snapshot()), id)
            })
        })
        .collect()
}
