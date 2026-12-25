use super::{AppEngine, Geometry, Node, NodeId, NodeUuid, ParamValue, identity, keys, live_field};
use golden_core::extensions::{AuthoredFieldValue, AuthoredRowValues, LocalId};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Default)]
pub(super) struct Plan {
    pub roots: Vec<NodeId>,
    pub writes: Vec<(NodeUuid, ParamValue)>,
    pub links: Vec<(NodeUuid, Option<NodeUuid>)>,
    pub prune: Vec<NodeUuid>,
    pub append: Vec<(NodeUuid, AuthoredRowValues)>,
}

fn field(engine: &AppEngine, node: NodeId, path: &[LocalId]) -> Result<NodeId, String> {
    live_field(engine, node, path).ok_or_else(|| format!("Missing copy index path {path:?}"))
}

fn value(engine: &AppEngine, field: NodeId) -> Result<ParamValue, String> {
    engine
        .nodes
        .get(field)
        .and_then(Node::engine_param_snapshot)
        .map(|param| param.value)
        .ok_or_else(|| "Missing copy index parameter".into())
}

fn text(engine: &AppEngine, field: NodeId) -> Result<String, String> {
    match value(engine, field)? {
        ParamValue::Str(value) => Ok(value),
        _ => Err("Expected a String in the copy index".into()),
    }
}

fn reference(engine: &AppEngine, field: NodeId) -> Result<Option<NodeUuid>, String> {
    match value(engine, field)? {
        ParamValue::Reference(link) if link.projection.is_none() => Ok((!link.is_empty()).then_some(link.uuid())),
        _ => Err("Expected a direct Reference in the copy index".into()),
    }
}

fn suffix<'a>(key: &'a str, group: &str) -> Result<&'a str, String> {
    key.split_once('/')
        .filter(|(namespace, member)| *namespace == group && keys::identifier(member))
        .map(|(_, member)| member)
        .ok_or_else(|| format!("Key '{key}' does not belong to copy index '{group}'"))
}

fn initializer(path: &[LocalId], key: String) -> AuthoredRowValues {
    let (leaf, parents) = path.split_last().expect("validated exclusion key path");
    let mut fields = AuthoredRowValues::from([(leaf.clone(), AuthoredFieldValue::Parameter(ParamValue::Str(key)))]);
    for parent in parents.iter().rev() {
        fields = AuthoredRowValues::from([(parent.clone(), AuthoredFieldValue::Folder(fields))]);
    }
    fields
}

/// Copy the records that index selected members and their declared ancestors.
/// A copied membership entry uses the exact key already allocated for its row.
pub(super) fn plan(
    engine: &AppEngine,
    settings: NodeId,
    geometry: &Geometry,
    spatial: &[NodeId],
    roots: &[NodeId],
    keys: &mut keys::Plan,
) -> Result<Plan, String> {
    let Some(index) = &geometry.duplicate_index else {
        return Ok(Plan::default());
    };
    let collection = field(engine, settings, &index.collection)?;
    let records = engine
        .authored_collection_rows(collection)
        .map(Node::id)
        .collect::<Vec<_>>();
    let by_uuid = records
        .iter()
        .map(|&row| (identity(engine, row), row))
        .collect::<HashMap<_, _>>();
    let selected = roots.iter().map(|&row| identity(engine, row)).collect::<HashSet<_>>();
    let mut copy_records = HashSet::new();
    let mut members = HashMap::new();
    let mut entries = HashMap::new();
    for &record in &records {
        let list = field(engine, record, &index.entries)?;
        let mut rows = Vec::new();
        for item in engine.authored_collection_rows(list) {
            let id = item.id();
            let target = reference(engine, field(engine, id, &index.entry_target)?)?;
            if let Some(target) = target.filter(|target| selected.contains(target)) {
                if members.insert(target, identity(engine, record)).is_some() {
                    return Err("A copied row appears more than once in the copy index".into());
                }
                copy_records.insert(record);
            }
            rows.push((id, target));
        }
        entries.insert(record, rows);
    }
    if let Some(parent) = &index.parent {
        let mut complete = HashSet::new();
        for record in copy_records.clone() {
            let mut cursor = Some(record);
            let mut chain = HashSet::new();
            while let Some(node) = cursor {
                if complete.contains(&node) {
                    break;
                }
                if !chain.insert(node) {
                    return Err("Copy index parents form a cycle".into());
                }
                copy_records.insert(node);
                cursor = reference(engine, field(engine, node, parent)?)?
                    .map(|parent| {
                        by_uuid
                            .get(&parent)
                            .copied()
                            .ok_or("Copy index parent is outside the collection")
                    })
                    .transpose()?;
            }
            complete.extend(chain);
        }
    }

    let mut plan = Plan::default();
    let mut groups = HashSet::new();
    for record in records.into_iter().filter(|row| copy_records.contains(row)) {
        let record_key = field(engine, record, &index.key)?;
        let group = text(engine, record_key)?;
        if !keys::identifier(&group) || !groups.insert(group.clone()) {
            return Err("Copied index records need distinct local keys".into());
        }
        let namespace = keys.namespace(&group).to_owned();
        plan.roots.push(record);
        plan.writes
            .push((identity(engine, record_key), ParamValue::Str(namespace.clone())));
        let mut retained = BTreeSet::new();
        let mut omitted = BTreeSet::new();
        for (row, target) in entries.remove(&record).unwrap_or_default() {
            let parameter = field(engine, row, &index.entry_key)?;
            let old = text(engine, parameter)?;
            let member = suffix(&old, &group)?;
            if let Some(target) = target.filter(|id| selected.contains(id)) {
                let new = keys
                    .members
                    .get(&target)
                    .ok_or("Indexed copy member needs a declared key")?;
                suffix(new, &namespace)?;
                retained.insert(member.to_owned());
                plan.writes
                    .push((identity(engine, parameter), ParamValue::Str(new.clone())));
            } else {
                plan.prune.push(identity(engine, row));
                omitted.insert(member.to_owned());
            }
        }
        if let Some(exclusions) = &index.exclusions {
            let list = field(engine, record, &exclusions.collection)?;
            let mut existing = BTreeSet::new();
            for row in engine.authored_collection_rows(list) {
                let parameter = field(engine, row.id(), &exclusions.key)?;
                let old = text(engine, parameter)?;
                let member = suffix(&old, &group)?;
                if retained.contains(member) || !existing.insert(member.to_owned()) {
                    plan.prune.push(identity(engine, row.id()));
                } else {
                    plan.writes.push((
                        identity(engine, parameter),
                        ParamValue::Str(format!("{namespace}/{member}")),
                    ));
                }
            }
            for member in omitted
                .difference(&retained)
                .filter(|member| !existing.contains(*member))
            {
                plan.append.push((
                    identity(engine, list),
                    initializer(&exclusions.key, format!("{namespace}/{member}")),
                ));
            }
        }
    }
    if let Some(path) = &index.row_link {
        for &row in spatial {
            let backlink = field(engine, row, path)?;
            plan.links
                .push((identity(engine, backlink), members.get(&identity(engine, row)).copied()));
        }
    }
    Ok(plan)
}
