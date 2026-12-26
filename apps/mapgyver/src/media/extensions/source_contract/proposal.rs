use super::*;
use golden_core::extensions::{
    ExtensionCatalogContext, ExtensionViewSurface, PermissionKind, ReviewedServiceMethods,
    structural::{Branch, Change, Path as Address},
};
use serde::Serialize;
use std::collections::BTreeMap;

#[cfg(test)]
#[path = "tests/reviewed_service.rs"]
mod tests;

#[derive(Debug, Deserialize)]
pub struct Policy {
    pub roots: Vec<String>,
    pub operations: Vec<String>,
    #[serde(default, rename = "reviewMetadata")]
    pub review_metadata: bool,
    #[serde(default, rename = "timelineAppend")]
    pub timeline_append: bool,
    #[serde(default)]
    pub tools: Vec<Tool>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Tool {
    pub view: LocalId,
    pub id: LocalId,
    pub label: String,
    #[serde(default, rename = "poseSamples", skip_serializing_if = "Option::is_none")]
    pub pose_samples: Option<PoseSampling>,
    #[serde(default, rename = "trackInputs", skip_serializing_if = "Option::is_none")]
    pub track_inputs: Option<Vec<Path>>,
    #[serde(default, rename = "reviewedService", skip_serializing_if = "Option::is_none")]
    pub(in crate::media::extensions) reviewed_service: Option<ReviewedToolService>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoseSampling {
    pub count: u32,
    pub span_seconds: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct ReviewedToolService {
    pub key: ContractKey,
    pub action: LocalId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu: Option<LocalId>,
    pub inspection: Option<ToolInspection>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::media::extensions) struct ToolInspection {
    pub method: LocalId,
    pub pose_samples: Option<PoseSampling>,
}

impl ReviewedToolService {
    pub fn methods(&self) -> ReviewedServiceMethods {
        ReviewedServiceMethods {
            action: self.action.clone(),
            inspection: self.inspection.as_ref().map(|inspection| inspection.method.clone()),
        }
    }
}

fn id(value: &Value) -> Result<LocalId, String> {
    value
        .as_str()
        .ok_or("Missing handle")?
        .parse()
        .map_err(|_| "Invalid local handle".into())
}

fn address(value: &Value) -> Result<Address, String> {
    let handle = id(&value["handle"])?;
    let fields = serde_json::from_value(value["fields"].clone()).map_err(|e| e.to_string())?;
    Ok(Address { handle, fields })
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
enum Literal {
    Bool(bool),
    Int(i32),
    Float(f64),
    Str(String),
    Enum(String),
    Vec2([f64; 2]),
    Vec3([f64; 3]),
    Color([f64; 4]),
}

impl From<Literal> for ParamValue {
    fn from(value: Literal) -> Self {
        match value {
            Literal::Bool(v) => Self::Bool(v),
            Literal::Int(v) => Self::Int(v),
            Literal::Float(v) => Self::Float(v),
            Literal::Str(v) => Self::Str(v),
            Literal::Enum(v) => Self::Enum(v),
            Literal::Vec2([x, y]) => Self::Vec2(x, y),
            Literal::Vec3([x, y, z]) => Self::Vec3(x, y, z),
            Literal::Color([r, g, b, a]) => Self::Color(r, g, b, a),
        }
    }
}

impl Policy {
    pub(super) fn bindings(&self) -> bool {
        self.operations.iter().any(|op| op == "bind")
    }

    pub fn result_schema(&self) -> SchemaDocument {
        schema::proposal_result(
            self.operations.iter().any(|op| op == "rename"),
            self.bindings(),
            self.review_metadata,
            true,
            self.timeline_append,
        )
    }

    pub(super) fn accepts_result_schema(&self, output: &SchemaDocument) -> bool {
        let rename = self.operations.iter().any(|op| op == "rename");
        let bind = self.bindings();
        *output == self.result_schema()
            || *output == schema::result()
            || *output == schema::proposal_result(rename, bind, self.review_metadata, true, false)
            || *output == schema::proposal_result(rename, bind, false, false, false)
            || (self.review_metadata && *output == schema::proposal_result(rename, bind, true, false, false))
    }

    pub(in crate::media::extensions) fn validate(&self, timeline: bool, spatial: bool) -> Result<(), String> {
        if self.roots.iter().collect::<BTreeSet<_>>().len() != self.roots.len()
            || self.operations.iter().collect::<BTreeSet<_>>().len() != self.operations.len()
        {
            return Err("Duplicate proposals root or operation".into());
        }
        if !timeline && self.roots.iter().any(|name| name != "settings") {
            return Err("Timeline proposal roots require a bound timeline".into());
        }
        if self.timeline_append
            && ["layer", "clip"]
                .iter()
                .any(|kind| !self.roots.iter().any(|r| r == kind))
        {
            return Err("Timeline append requires layer and clip proposal roots".into());
        }
        if self.tools.len() > schema::MAX_PROPOSAL_TOOLS as usize {
            return Err("Too many proposal tools".into());
        }
        let mut tools = BTreeSet::new();
        for tool in &self.tools {
            if tool.label.trim().is_empty() || !tools.insert((&tool.view, &tool.id)) {
                return Err("Each proposal tool requires a label and a unique ID in its view".into());
            }
            for sampling in tool.pose_samples.into_iter().chain(
                tool.reviewed_service
                    .as_ref()
                    .and_then(|service| service.inspection.as_ref())
                    .and_then(|inspection| inspection.pose_samples),
            ) {
                if !spatial || !self.roots.iter().any(|root| root == "settings") {
                    return Err("poseSamples requires spatial geometry and the settings proposal root".into());
                }
                if (sampling.count == 1) != (sampling.span_seconds == 0) || (sampling.count > 1 && !timeline) {
                    return Err("poseSamples needs one current frame or a positive span on a bound timeline".into());
                }
            }
            if let Some(paths) = &tool.track_inputs
                && (!timeline
                    || !self.roots.iter().any(|root| root == "clip")
                    || paths.iter().collect::<BTreeSet<_>>().len() != paths.len())
            {
                return Err("trackInputs requires a bound timeline, the clip proposal root and distinct paths".into());
            }
        }
        Ok(())
    }

    pub(in crate::media::extensions) fn validate_reviewed_services(
        &self,
        owner: &PackageId,
        services: &[ServiceDescriptor],
    ) -> Result<(), String> {
        for tool in &self.tools {
            if let Some(binding) = &tool.reviewed_service {
                let service = services
                    .iter()
                    .find(|service| {
                        service.key == binding.key
                            && &service.owner == owner
                            && service.execution == ServiceExecution::QuickJs
                            && service.effect == ServiceEffect::ReadOnly
                    })
                    .ok_or("reviewedService needs a package-owned read-only QuickJS service")?;
                let method = |name: &str| {
                    service
                        .methods
                        .iter()
                        .find(|method| method.id.as_str() == name)
                        .ok_or_else(|| format!("reviewedService missing {name}"))
                };
                let preflight = method("preflight")?;
                let action = method(binding.action.as_str())?;
                if preflight.id == action.id || preflight.scope != action.scope {
                    return Err(
                        "reviewedService needs distinct action and preflight methods with the same scope".into(),
                    );
                }
                if action.output != self.result_schema() && !self.accepts_result_schema(&action.output) {
                    return Err("reviewedService action must return a typed proposal".into());
                }
                if let Some(menu) = &binding.menu {
                    let menu = method(menu.as_str())?;
                    if menu.id == preflight.id || menu.id == action.id || menu.scope != action.scope {
                        return Err("reviewedService menu must be distinct and share the action scope".into());
                    }
                    if menu.output != schema::reviewed_menu() {
                        return Err("reviewedService menu must return typed choices".into());
                    }
                }
                if let Some(inspection) = &binding.inspection {
                    let inspection = method(inspection.method.as_str())?;
                    if inspection.id == preflight.id
                        || inspection.id == action.id
                        || binding.menu.as_ref() == Some(&inspection.id)
                        || inspection.scope != action.scope
                    {
                        return Err("reviewedService inspection must be distinct and share the action scope".into());
                    }
                    if inspection.output != schema::inspection_result() {
                        return Err("reviewedService inspection must return advisory diagnostics".into());
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::media::extensions) fn validate_views(
        &self,
        context: &ExtensionCatalogContext<'_>,
        settings: &QualifiedId,
    ) -> Result<(), String> {
        let manifest = context.artifact().manifest();
        for tool in &self.tools {
            let id = QualifiedId::new(settings.owner().clone(), tool.view.clone());
            if !context
                .view(&id)
                .is_some_and(|view| view.target == *settings && view.surface == ExtensionViewSurface::Text)
            {
                return Err(format!(
                    "Proposal tool {} must use a text view of the media settings",
                    tool.id
                ));
            }
            for kind in [
                PermissionKind::ProjectRead,
                PermissionKind::Command,
                PermissionKind::ProjectWrite,
            ] {
                if !manifest
                    .permissions
                    .iter()
                    .any(|need| need.scope == tool.view && need.kind == kind)
                {
                    return Err(format!(
                        "Proposal tool {} is missing a {:?} permission for {id}",
                        tool.id, kind
                    ));
                }
            }
        }
        Ok(())
    }

    pub(in crate::media::extensions) fn check_result(&self, result: &Value) -> Result<(), String> {
        self.result_schema()
            .compile()
            .and_then(|s| s.validate(result))
            .map_err(|e| e.to_string())
    }

    /// Decode edits against captured handles mapped to their root kinds.
    /// Golden checks paths, types, topology and permissions before mutation.
    pub fn decode(&self, result: &Value, handles: &BTreeMap<LocalId, String>) -> Result<Vec<Change>, String> {
        self.check_result(result)?;
        if result.get("timelineAppend").is_some() {
            return Err("Timeline append requires a prepared review".into());
        }
        self.decode_checked(result, handles)
    }

    pub(in crate::media::extensions) fn decode_checked(
        &self,
        result: &Value,
        handles: &BTreeMap<LocalId, String>,
    ) -> Result<Vec<Change>, String> {
        let mut scope = handles.clone();
        let mut changes = Vec::new();
        for entry in result["changes"].as_array().ok_or("Missing changes")? {
            let kind = entry["kind"].as_str().ok_or("Missing operation")?;
            if !self.operations.iter().any(|op| op == kind) {
                return Err(format!("Undeclared operation {kind}"));
            }
            let handle = || id(&entry["handle"]);
            let at = || address(&entry["at"]);
            let parent = || address(&entry["parent"]);
            let allowed = |id: &LocalId| {
                scope
                    .get(id)
                    .filter(|root| self.roots.contains(root))
                    .ok_or_else(|| format!("Out of scope handle {id}"))
            };
            changes.push(match kind {
                "create" => {
                    let handle = handle()?;
                    let parent = parent()?;
                    let root = allowed(&parent.handle)?.clone();
                    if scope.insert(handle.clone(), root).is_some() {
                        return Err(format!("Duplicate handle {handle}"));
                    }
                    let kind = if entry["branch"] == "row" {
                        Branch::Row
                    } else {
                        Branch::Folder
                    };
                    let label = entry["label"].as_str().unwrap().trim().to_owned();
                    if label.is_empty() {
                        return Err("Missing item label".into());
                    }
                    Change::Create {
                        handle,
                        parent,
                        kind,
                        label,
                    }
                }
                "move" => {
                    let handle = handle()?;
                    let parent = parent()?;
                    let after = entry.get("after").map(id).transpose()?;
                    let root = allowed(&handle)?;
                    if root != allowed(&parent.handle)? || after.as_ref().is_some_and(|id| scope.get(id) != Some(root))
                    {
                        return Err("Move outside root".into());
                    }
                    Change::Move { handle, parent, after }
                }
                "delete" => {
                    let handle = handle()?;
                    allowed(&handle)?;
                    Change::Delete(handle)
                }
                "rename" => {
                    let handle = handle()?;
                    allowed(&handle)?;
                    Change::Rename(handle, entry["label"].as_str().unwrap().trim().to_owned())
                }
                "set" => {
                    let literal: Literal = serde_json::from_value(entry["value"].clone()).map_err(|e| e.to_string())?;
                    Change::Set(at()?, literal.into())
                }
                "reference" => Change::Reference(at()?, entry.get("target").map(address).transpose()?),
                "bind" => Change::Bind {
                    anchor: address(&entry["anchor"])?,
                    member: address(&entry["member"])?,
                },
                "enable" => Change::Enable(at()?, entry["enabled"].as_bool().unwrap()),
                _ => return Err("Unknown change".into()),
            });
        }
        // References and parameter assignments may precede the target's creation.
        let allowed = |path: &Address| scope.get(&path.handle).is_some_and(|root| self.roots.contains(root));
        for change in &changes {
            let at = match change {
                Change::Reference(at, target) => {
                    if let Some(target) = target
                        && !allowed(target)
                    {
                        return Err("Unknown or out of scope reference target".into());
                    }
                    at
                }
                Change::Bind { anchor, member } => {
                    if !allowed(member) {
                        return Err("Unknown or out of scope binding member".into());
                    }
                    anchor
                }
                Change::Set(at, _) | Change::Enable(at, _) => at,
                _ => continue,
            };
            if !allowed(at) {
                return Err(format!("Out of scope handle {}", at.handle));
            }
        }
        Ok(changes)
    }
}
