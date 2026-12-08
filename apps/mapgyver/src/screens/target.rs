//! Shared cached output identity/extent resolution for rendering and authored pixel intents.
use super::{ScreenManagerNode, ScreenNode, protocol::*};
use crate::app::{AppEngine, AppNode};
use golden_core::node::Node;
use golden_video::Extent2D;

pub(super) fn fullscreen_display<'a>(
    screen: &ScreenNode,
    manager: &ScreenManagerNode,
    displays: &'a [DisplayInfo],
) -> Option<&'a DisplayInfo> {
    if !screen.is_fullscreen() || screen.authored_display_identity().is_empty() {
        return None;
    }
    let display = screen.authored_display_identity();
    let hint = screen.display_hint();
    manager
        .resolved_display(ScreenId(screen.node_data().meta.uuid), &hint)
        .and_then(|resolved| displays.iter().find(|found| *found == resolved))
        .or_else(|| {
            if manager.has_runtime_allocation() {
                return None;
            }
            displays.iter().find(|found| {
                found.id == display && (manager.displays().is_empty() || DisplayIdentityHint::from(*found) == hint)
            })
        })
}

pub(super) fn output_extent(engine: &AppEngine, screen: ScreenId) -> Result<Option<Extent2D>, String> {
    let id = super::authoring::screen_id(engine, screen)?;
    let Some(AppNode::Screen(node)) = engine.nodes.get(id) else {
        unreachable!()
    };
    Ok(match node.definition(engine).target {
        Some(
            ScreenTarget::Spout { extent, .. }
            | ScreenTarget::AutomaticSpout { extent }
            | ScreenTarget::Ndi { extent, .. }
            | ScreenTarget::Omt { extent, .. },
        ) => Some(extent),
        Some(ScreenTarget::Rectangle { bounds }) => Some(bounds.extent),
        Some(ScreenTarget::Fullscreen { .. }) => {
            let manager = super::authoring::manager(engine)?;
            let Some(AppNode::ScreenManager(manager)) = engine.nodes.get(manager) else {
                unreachable!()
            };
            let displays = manager.displays();
            let display = fullscreen_display(node, manager, &displays)
                .ok_or("output pixel extent is unavailable for the intended fullscreen display")?;
            Some(display.bounds.extent)
        }
        None => None,
    })
}
