//! An opt-in desktop action for package-owned media. The package declares
//! exactly which typed fields may be included in the generation request.
use super::{
    AppEngine, ContractKey, ContractResult, DiagnosticPhase, ExtensionCatalogContext, LocalId, ParamValue, Schema,
    field, input, invalid, string,
};
use golden_core::{
    app::{PREFERENCES_AI_DECL_ID, preferences_root_from_snapshot},
    extensions::{AuthoredDefinition, AuthoredField, ServiceEffect, ServiceExecution},
};
use golden_timeline::extensions::TimelineBinding;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Binding {
    pub(super) service: ContractKey,
    #[serde(default)]
    pub(super) frame_size: bool,
    #[serde(default)]
    pub(super) cue_titles: bool,
    #[serde(default)]
    reference_images: bool,
    #[serde(default)]
    pub(super) frame_guides: bool,
    pub(super) focus: Option<super::edits::focus::Binding>,
    pub(super) settings: Vec<Vec<LocalId>>,
    pub(super) cue_fields: Vec<Vec<LocalId>>,
}

pub(super) fn schema() -> Schema {
    let paths = || Schema::List {
        min_items: 0,
        max_items: 64,
        item: Box::new(Schema::List {
            min_items: 1,
            max_items: 16,
            item: Box::new(string(64)),
        }),
    };
    Schema::Record {
        fields: vec![
            field("service", string(192)),
            super::Field {
                required: false,
                ..field("cueTitles", Schema::Boolean)
            },
            super::Field {
                required: false,
                ..field("frameGuides", Schema::Boolean)
            },
            super::Field {
                required: false,
                ..field("referenceImages", Schema::Boolean)
            },
            super::Field {
                required: false,
                ..field("focus", super::edits::focus::schema())
            },
            super::Field {
                required: false,
                ..field("frameSize", Schema::Boolean)
            },
            field("settings", paths()),
            field("cueFields", paths()),
        ],
    }
}

fn check_paths(fields: &[AuthoredField], paths: &[Vec<LocalId>], reserved: &[&str]) -> ContractResult<()> {
    let mut keys = std::collections::BTreeSet::new();
    for path in paths {
        let key = path
            .last()
            .ok_or_else(|| invalid(DiagnosticPhase::Prepare, "Missing generation field"))?
            .as_str();
        if reserved.contains(&key)
            || !keys.insert(key)
            || !matches!(
                input::declared_field(fields, path),
                Some(AuthoredDefinition::Parameter {
                    default: ParamValue::Int(_)
                        | ParamValue::Float(_)
                        | ParamValue::Bool(_)
                        | ParamValue::Str(_)
                        | ParamValue::Enum(_)
                        | ParamValue::Vec2(..)
                        | ParamValue::Vec3(..)
                        | ParamValue::Color(..),
                    ..
                })
            )
        {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Generation paths must name distinct required scalar, vector or color parameters",
            ));
        }
    }
    Ok(())
}

impl Binding {
    pub(super) fn validate(
        &self,
        context: &ExtensionCatalogContext<'_>,
        fields: &[AuthoredField],
        timeline: Option<&TimelineBinding>,
    ) -> ContractResult<()> {
        let service = context
            .artifact()
            .manifest()
            .publishes_services
            .iter()
            .find(|service| {
                service.key == self.service
                    && service.execution == ServiceExecution::QuickJs
                    && service.effect == ServiceEffect::ReadOnly
            })
            .ok_or_else(|| {
                invalid(
                    DiagnosticPhase::Prepare,
                    "Generation requires a read-only service published by this package",
                )
            })?;
        let mut methods = vec!["prepare", "finish", "compose-generation"];
        if self.frame_guides {
            if !self.reference_images || timeline.is_none() {
                return Err(invalid(
                    DiagnosticPhase::Prepare,
                    "Frame guides need references and a timeline",
                ));
            }
            methods.push("frame-guides");
        }
        if service.methods.iter().any(|m| m.id.as_str() == "sample-generation") {
            methods.push("sample-generation");
        }
        let scope = service
            .methods
            .iter()
            .find(|m| m.id.as_str() == "prepare")
            .map(|m| &m.scope);
        if !methods.iter().all(|id| {
            service
                .methods
                .iter()
                .any(|m| m.id.as_str() == *id && Some(&m.scope) == scope)
        }) {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Generation methods must share one permission scope",
            ));
        }
        if let Some(focus) = &self.focus {
            focus
                .validate(context, fields, timeline)
                .map_err(|why| invalid(DiagnosticPhase::Prepare, why))?;
        }
        if self.reference_images
            && self
                .settings
                .iter()
                .any(|path| path.last().is_some_and(|id| id.as_str() == "references"))
        {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Reference metadata must come from the user",
            ));
        }
        check_paths(
            fields,
            &self.settings,
            &[
                "duration",
                "fps",
                "cues",
                "previous",
                "currentScene",
                "openingFrame",
                "reviewFrames",
                "frameSize",
            ],
        )?;
        if !self.cue_fields.is_empty() {
            let cue = timeline
                .and_then(|t| t.identity_for("golden.timeline.cue"))
                .and_then(|id| context.authored_type(&id.id))
                .ok_or_else(|| {
                    invalid(
                        DiagnosticPhase::Prepare,
                        "Generation cue inputs require a bound timeline",
                    )
                })?;
            check_paths(&cue.declaration().fields, &self.cue_fields, &["at"])?;
        }
        Ok(())
    }

    pub(super) fn request(&self, engine: &AppEngine, snapshot: Value) -> Result<Value, String> {
        let mut input = json!({});
        copy_fields(&mut input, &self.settings, &snapshot["settings"])?;
        let timeline = &snapshot["timeline"];
        if !timeline.is_null() {
            input["duration"] = timeline["duration"].clone();
            input["fps"] = timeline["fps"].clone();
            let mut cues = Vec::new();
            for cue in timeline["cues"].as_array().ok_or("Missing timeline cues")? {
                let mut entry = json!({"at":cue["seconds"]});
                copy_fields(&mut entry, &self.cue_fields, &cue["values"])?;
                cues.push(entry);
            }
            input["cues"] = Value::Array(cues);
        }
        let [provider, model] = destination(engine)?;
        let mut request =
            json!({"guard":snapshot["guard"],"service":self.service,"input":input,"provider":provider,"model":model});
        if self.frame_guides {
            request["frameGuides"] = json!(true);
        }
        if self.reference_images {
            request["referenceImages"] = json!(true);
        }
        Ok(request)
    }
}

pub(super) fn destination(engine: &AppEngine) -> Result<[String; 2], String> {
    let tree = engine.process_tree_snapshot();
    let ai = preferences_root_from_snapshot(&tree)
        .and_then(|id| tree.find_child_by_decl_id(id, PREFERENCES_AI_DECL_ID))
        .ok_or("Missing AI Preferences")?;
    let value = |parent, id: &str| tree.node(tree.find_child_by_decl_id(parent, id)?)?.param_value.as_ref();
    let Some(ParamValue::Enum(provider)) = value(ai, "provider") else {
        return Err("Select an AI provider in Preferences".into());
    };
    let Some(ParamValue::Str(model)) = tree
        .find_child_by_decl_id(ai, provider)
        .and_then(|id| value(id, "model"))
    else {
        return Err("Select a model in AI Providers".into());
    };
    Ok([provider.clone(), model.trim().to_owned()])
}

fn copy_fields(target: &mut Value, paths: &[Vec<LocalId>], values: &Value) -> Result<(), String> {
    for (index, path) in paths.iter().enumerate() {
        let key = path.last().ok_or("Missing generation path")?.as_str();
        let value = values[index]
            .as_object()
            .and_then(|o| o.values().next())
            .ok_or("Missing generation parameter")?;
        target[key] = value.clone();
    }
    Ok(())
}
