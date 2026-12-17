use golden_core::{engine::NodeWaker, node::Node, process_ctx::ProcessCtx};
use golden_io::RevisionGuard;
use std::sync::{Arc, Mutex, OnceLock};

const KEY: &str = "extension-media-render";
const MESSAGE: &str = "Extension media is not producing frames";

#[derive(Default)]
pub(in crate::media) struct Inbox {
    waker: OnceLock<NodeWaker>,
    latest: Mutex<Option<Report>>,
}

struct Report {
    guard: RevisionGuard,
    failure: Option<Arc<str>>,
    pending: bool,
}

impl Inbox {
    pub(in crate::media) fn register(&self, ctx: &ProcessCtx) {
        if let Ok(waker) = ctx.node_waker() {
            let _ = self.waker.set(waker);
        }
    }

    pub(in crate::media) fn publish(&self, guard: &RevisionGuard, failure: Option<Arc<str>>) {
        let Some(waker) = self.waker.get() else { return };
        let Ok(mut latest) = self.latest.lock() else { return };
        if !guard.is_current()
            || latest
                .as_ref()
                .is_some_and(|report| report.guard.is_current() && report.failure == failure)
        {
            return;
        }
        *latest = Some(Report {
            guard: guard.clone(),
            failure,
            pending: true,
        });
        drop(latest);
        let _ = waker.wake();
    }

    pub(in crate::media) fn apply(&self, node: &dyn Node, ctx: &mut ProcessCtx) {
        let report = self.latest.lock().ok().and_then(|mut latest| {
            let report = latest
                .as_mut()
                .filter(|report| report.guard.is_current() && report.pending)?;
            report.pending = false;
            Some(report.failure.clone())
        });
        let Some(report) = report else { return };
        let current = node.node_data().meta.presentation.warning(Some(KEY));
        if let Some(detail) = report {
            if current.and_then(|warning| warning.detail.as_deref()) != Some(detail.as_ref()) {
                ctx.set_node_warning_with(node.id(), Some(KEY), MESSAGE, Some(&detail));
                golden_core::logwarning!(tag = "media extension", origin = node.id(); &node.node_data().meta.label, MESSAGE, &detail);
            }
        } else if current.is_some() {
            ctx.clear_node_warning(node.id(), Some(KEY));
        }
    }

    pub(in crate::media) fn clear(&self, node: &dyn Node, ctx: &mut ProcessCtx) {
        if node.node_data().meta.presentation.warning(Some(KEY)).is_some() {
            ctx.clear_node_warning(node.id(), Some(KEY));
        }
    }
}
