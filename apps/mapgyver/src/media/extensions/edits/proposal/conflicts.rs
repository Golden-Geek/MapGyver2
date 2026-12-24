use super::{
    AppEngine, Capture, LocalId, Node, NodeId, NodeUuid, RemovalConflict, Value,
    diff::{Diagnostic, Severity, TimeRange},
    snapshot::Snapshot,
};
use golden_core::node::Folder;
use golden_timeline::nodes::{BlockNode, ClipNode, SequenceNode};

fn handle(address: &Value) -> Option<LocalId> {
    address["handle"].as_str()?.parse().ok()
}

struct Referer {
    handle: Option<LocalId>,
    path: Vec<String>,
    track: Option<String>,
    time: Option<TimeRange>,
}

impl Referer {
    fn locate(view: &AppEngine, after: &Snapshot, uuid: NodeUuid) -> Option<Self> {
        let id = view.node_id_by_uuid(uuid)?;
        let ancestry: Vec<_> = std::iter::successors(Some(id), |&node| view.nodes.get(node)?.node_data().parent)
            .filter_map(|node| view.nodes.get(node))
            .collect();
        let mut referer = Self {
            handle: after.addresses.get(&uuid).and_then(handle),
            path: ancestry
                .iter()
                .rev()
                .map(|node| node.node_data().meta.label.clone())
                .collect(),
            track: None,
            time: None,
        };
        if let Some((clip_index, clip, track)) = track_owner(view, &ancestry) {
            let item = view.nodes.get(track)?;
            referer.handle = after.handles.get(&item.node_data().meta.uuid).cloned();
            referer.track = Some(item.node_data().meta.label.clone());
            referer.path = ancestry[..=clip_index]
                .iter()
                .rev()
                .map(|node| node.node_data().meta.label.clone())
                .collect();
            referer.time = clip
                .timing_id()
                .and_then(|id| view.nodes.get(id)?.as_any().downcast_ref::<BlockNode>())
                .map(|node| {
                    let block = node.block();
                    TimeRange {
                        start_ns: block.start.to_string(),
                        length_ns: block.length.to_string(),
                    }
                });
        }
        Some(referer)
    }
}

fn track_owner<'a>(view: &AppEngine, ancestry: &[&'a super::AppNode]) -> Option<(usize, &'a ClipNode, NodeId)> {
    let (clip_index, clip) = ancestry
        .iter()
        .enumerate()
        .find_map(|(i, node)| Some((i, node.as_any().downcast_ref::<ClipNode>()?)))?;
    let sequence = ancestry
        .iter()
        .find_map(|node| node.as_any().downcast_ref::<SequenceNode>())?;
    let collection = sequence.timeline_binding()?.tracks(view, clip.id()).ok()?;
    let collection_index = ancestry.iter().position(|node| node.id() == collection)?;
    let track = ancestry[..collection_index].iter().rev().find(|node| {
        node.as_any()
            .downcast_ref::<Folder>()
            .is_some_and(Folder::is_authored_row)
    })?;
    Some((clip_index, clip, track.id()))
}

pub(super) fn diagnostic(view: &AppEngine, capture: &Capture, after: &Snapshot, link: &RemovalConflict) -> Diagnostic {
    let source = link.referer.and_then(|id| Referer::locate(view, after, id));
    let target_handle = capture.before_addresses.get(&link.target).and_then(handle);
    let target_label = target_handle
        .as_ref()
        .and_then(|handle| {
            capture.before["items"]
                .as_array()?
                .iter()
                .find(|item| item["handle"] == handle.as_str())
        })
        .and_then(|item| item["ownerLabel"].as_str().or_else(|| item["label"].as_str()))
        .unwrap_or("a removed item");
    let track = source.as_ref().and_then(|referer| referer.track.as_deref());
    let (code, origin, actual, remedy) = if let Some(track) = track {
        (
            "track_target_removed",
            "mapgyver.timeline",
            format!("{track} references a removed target"),
            "Keep the target, retarget the track, or remove the track in the same proposal.",
        )
    } else {
        (
            "reference_target_removed",
            "mapgyver.proposal",
            format!("A surviving reference targets {target_label}"),
            "Keep the target or resolve the surviving reference before applying.",
        )
    };
    let mut subjects = source
        .iter()
        .filter_map(|referer| referer.handle.clone())
        .collect::<Vec<_>>();
    if let Some(handle) = target_handle.filter(|handle| !subjects.contains(handle)) {
        subjects.push(handle);
    }
    let mut subject_paths = source.iter().map(|referer| referer.path.clone()).collect::<Vec<_>>();
    subject_paths.push(vec![target_label.to_owned()]);
    Diagnostic {
        code: code.into(),
        severity: Severity::Error,
        constraint: false,
        source: origin.into(),
        subjects,
        subject_paths,
        time: source.and_then(|referer| referer.time),
        expected: "A target that remains in the project".into(),
        actual,
        remedy: Some(remedy.into()),
    }
}
