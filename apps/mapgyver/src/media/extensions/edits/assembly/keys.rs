use super::{AppEngine, Geometry, Node, NodeId, NodeUuid, ParamValue, identity, live_field};
use golden_core::extensions::LocalId;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

struct Binding<'a> {
    path: &'a [LocalId],
    track: Option<(NodeUuid, &'a str)>,
}

pub(super) fn identifier(text: &str) -> bool {
    text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

#[derive(Default)]
pub(super) struct Plan {
    pub writes: Vec<(NodeUuid, ParamValue)>,
    pub members: HashMap<NodeUuid, String>,
    namespaces: HashMap<String, String>,
}

impl Plan {
    pub(super) fn namespace(&mut self, group: &str) -> &str {
        self.namespaces
            .entry(group.to_owned())
            .or_insert_with(|| format!("copy_{}", Uuid::new_v4().simple()))
    }

    fn write(&mut self, row: NodeUuid, field: NodeUuid, key: String) {
        self.members.insert(row, key.clone());
        self.writes.push((field, ParamValue::Str(key)));
    }
}

fn parts(value: &str) -> (&str, Option<&str>) {
    if let Some((group, member)) = value.split_once('/') {
        return (
            if identifier(group) { group } else { "" },
            identifier(member).then_some(member),
        );
    }
    ("", identifier(value).then_some(value))
}

/// Assign keys only to the fields declared by this source. Tracks with the
/// same original key and channel target are physical segments of one member.
pub(super) fn plan<'a>(
    engine: &AppEngine,
    settings: NodeId,
    geometry: &'a Geometry,
    roots: &[NodeId],
    tracks: impl Iterator<Item = (NodeId, NodeUuid, &'a str)>,
) -> Result<Plan, String> {
    let mut bindings = HashMap::new();
    let keys = geometry.duplicate_keys.as_ref();
    let spatial = geometry.collection.iter().zip(keys.and_then(|k| k.row.as_ref()));
    let owned = geometry
        .duplicate_rows
        .iter()
        .filter_map(|rule| Some((&rule.collection, rule.key.as_ref()?)));
    for (collection, key) in spatial.chain(owned) {
        let parent = live_field(engine, settings, collection).ok_or("Missing copy key collection")?;
        for row in engine.authored_collection_rows(parent) {
            bindings.insert(row.id(), Binding { path: key, track: None });
        }
    }
    if let Some(path) = keys.and_then(|keys| keys.track.as_ref()) {
        for (row, target, property) in tracks {
            bindings.insert(
                row,
                Binding {
                    path,
                    track: Some((target, property)),
                },
            );
        }
    }
    let mut segments = HashMap::<(String, NodeUuid, &str), String>::new();
    let mut assigned = HashSet::new();
    let mut plan = Plan::default();
    for source in roots {
        let Some(binding) = bindings.get(source) else { continue };
        let field = live_field(engine, *source, binding.path).ok_or("Missing copy key field")?;
        let parameter = engine
            .nodes
            .get(field)
            .and_then(Node::engine_param_snapshot)
            .ok_or("Missing copy key parameter")?;
        let ParamValue::Str(old_key) = parameter.value else {
            return Err("Copy key must be a String".into());
        };
        if old_key.is_empty() {
            continue;
        }
        if parameter.read_only {
            return Err("Copy key must be writable".into());
        }
        let segment = binding
            .track
            .map(|(target, property)| (old_key.clone(), target, property));
        if let Some(existing) = segment.as_ref().and_then(|segment| segments.get(segment)) {
            plan.write(identity(engine, *source), identity(engine, field), existing.clone());
            continue;
        }
        let (group, member) = parts(&old_key);
        let namespace = plan.namespace(group);
        let key = member
            .map(|member| format!("{namespace}/{member}"))
            .filter(|key| !assigned.contains(key))
            .unwrap_or_else(|| format!("{namespace}/member_{}", Uuid::new_v4().simple()));
        assigned.insert(key.clone());
        if let Some(segment) = segment {
            segments.insert(segment, key.clone());
        }
        plan.write(identity(engine, *source), identity(engine, field), key);
    }
    Ok(plan)
}
