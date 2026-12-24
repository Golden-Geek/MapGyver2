use super::*;
use golden_core::extensions::structural::{Branch, Change, Path as Address};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub struct Policy {
    pub roots: Vec<String>,
    pub operations: Vec<String>,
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
    pub(in crate::media::extensions) fn validate(&self, timeline: bool) -> Result<(), String> {
        if self.roots.iter().collect::<BTreeSet<_>>().len() != self.roots.len()
            || self.operations.iter().collect::<BTreeSet<_>>().len() != self.operations.len()
        {
            return Err("Duplicate proposals root or operation".into());
        }
        if !timeline && self.roots.iter().any(|name| name != "settings") {
            return Err("Timeline proposal roots require a bound timeline".into());
        }
        Ok(())
    }

    /// The host supplies only handles from the captured media instance and
    /// maps them to root kinds. Golden performs final path, type, topology
    /// and permission checks on these decoded edits before any mutation.
    pub fn decode(&self, result: &Value, handles: &BTreeMap<LocalId, String>) -> Result<Vec<Change>, String> {
        schema::result()
            .compile()
            .and_then(|s| s.validate(result))
            .map_err(|e| e.to_string())?;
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
                "set" => {
                    let literal: Literal = serde_json::from_value(entry["value"].clone()).map_err(|e| e.to_string())?;
                    Change::Set(at()?, literal.into())
                }
                "reference" => Change::Reference(at()?, entry.get("target").map(address).transpose()?),
                "enable" => Change::Enable(at()?, entry["enabled"].as_bool().unwrap()),
                _ => return Err("Unknown change".into()),
            });
        }
        // References and parameter assignments may precede the target's creation.
        for change in &changes {
            let at = match change {
                Change::Reference(at, target) => {
                    if let Some(target) = target
                        && !scope.get(&target.handle).is_some_and(|root| self.roots.contains(root))
                    {
                        return Err("Unknown or out of scope reference target".into());
                    }
                    at
                }
                Change::Set(at, _) | Change::Enable(at, _) => at,
                _ => continue,
            };
            if !scope.get(&at.handle).is_some_and(|root| self.roots.contains(root)) {
                return Err(format!("Out of scope handle {}", at.handle));
            }
        }
        Ok(changes)
    }
}
