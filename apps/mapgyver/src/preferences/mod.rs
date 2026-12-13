//! Typed app-wide options; Golden owns their Inspector and separate Preferences persistence.
use golden_core::{
    app::{PREFERENCES_APP_DATA_TAG, PREFERENCES_INTERFACE_DECL_ID},
    edit::NodeTree,
    node,
    node::{DeclId, Node},
    parameter::{Enum, ParamValue, Parameter, ParameterChangeCheck, RangeConstraint},
    process_ctx::ProcessCtx,
};

mod catalog;
#[cfg(all(windows, feature = "native-video"))]
pub(crate) mod native;
#[cfg(any(test, all(windows, feature = "native-video")))]
pub(crate) use catalog::Source;

pub(crate) const VIDEO_DECL_ID: &str = "mapgyver_video";
pub(crate) const AUTOMATIC: &str = "Automatic";

#[node("mapgyver.preferences.video", label = "Video", collapsed = false)]
#[children(
    adapter: Enum = "Automatic" (
        label = "GPU",
        description = "Automatic prefers the high-performance GPU. Changes apply after restarting the app. A missing explicit GPU never falls back to another adapter.",
        enum_options = crate::parameters::enum_options(&[crate::preferences::AUTOMATIC])
    );
)]
pub struct VideoPreferencesNode {
    #[state(default = catalog::Inbox::default())]
    inbox: catalog::Inbox,
}

#[node("mapgyver.preferences.video", from_struct)]
impl Node for VideoPreferencesNode {
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        if let Err(error) = self.inbox.register(ctx) {
            ctx.set_node_warning(self.id(), error);
        }
    }
    fn on_worker_wake(&mut self, ctx: &mut ProcessCtx) {
        if let Some(update) = self.inbox.take() {
            update.apply(ctx);
        }
    }
    fn worker_wake_when_disabled(&self) -> bool {
        true
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.inbox = Default::default();
    }
}

pub(crate) fn tree(default_data_folder: String) -> NodeTree {
    let mut root = golden_core::app::default_preferences_tree(default_data_folder);
    if let Some(interface) = root
        .children
        .iter_mut()
        .find(|child| child.node.node_data().meta.decl_id.0 == PREFERENCES_INTERFACE_DECL_ID)
    {
        let mut delay = Parameter::new(
            "Media Hover Preview Delay (ms)",
            ParamValue::Int(500),
            ParameterChangeCheck::ValueChange,
        );
        let meta = &mut delay.node_data_mut().meta;
        meta.decl_id = DeclId("mapgyver_media_hover_delay_ms".into());
        meta.description = Some("How long to hover over a media item before showing its thumbnail.".into());
        meta.tags.push(PREFERENCES_APP_DATA_TAG.into());
        delay.constraints.range = RangeConstraint::uniform(Some(0.0), None);
        delay.control_modes_enabled = false;
        interface.push_child(NodeTree::new(delay));
    }
    let mut video = VideoPreferencesNode::new();
    video.node_data_mut().meta.decl_id = DeclId(VIDEO_DECL_ID.into());
    root.push_child(NodeTree::new(video));
    root.push_child(crate::audio::tree());
    root
}

#[cfg(test)]
mod tests;
