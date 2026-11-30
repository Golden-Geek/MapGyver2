use super::{
    BuiltIns,
    discovery::{Discovered, Observation},
};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node::{Node, NodeUuid},
    transport::oscquery::Parameter,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

pub(crate) const NAMESPACE: &str = "mapgyver.oscquery";
const PAGE: usize = 128;

#[derive(Deserialize)]
struct Inspect {
    control: NodeUuid,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    start: usize,
}

#[derive(Serialize)]
struct ServiceRow<'a> {
    id: &'a str,
    label: &'a str,
    name: Option<&'a str>,
    local: bool,
}

#[derive(Serialize)]
struct RangeRow<'a> {
    min: Option<&'a Value>,
    max: Option<&'a Value>,
    values: &'a [Value],
}

#[derive(Serialize)]
struct ParameterRow<'a> {
    path: &'a str,
    description: Option<&'a str>,
    type_tag: Option<&'a str>,
    readable: bool,
    writable: bool,
    supported: bool,
    trigger: bool,
    numeric: bool,
    automatic: bool,
    value: Option<&'a [Value]>,
    ranges: Vec<Option<RangeRow<'a>>>,
}

impl<'a> From<&'a Parameter> for ParameterRow<'a> {
    fn from(parameter: &'a Parameter) -> Self {
        Self {
            path: parameter.path(),
            description: parameter.description.as_deref(),
            type_tag: parameter.type_tag.as_deref(),
            readable: parameter.readable,
            writable: parameter.writable,
            supported: parameter.supports_write(),
            trigger: parameter.is_trigger(),
            numeric: parameter.is_numeric(),
            automatic: false,
            value: parameter.value.as_deref(),
            ranges: parameter
                .ranges
                .iter()
                .map(|range| {
                    range.as_ref().map(|range| RangeRow {
                        min: range.min.as_ref(),
                        max: range.max.as_ref(),
                        values: &range.values,
                    })
                })
                .collect(),
        }
    }
}

pub(crate) fn inspect(engine: &AppEngine, operation: &str, payload: &Value) -> Option<Result<Value, String>> {
    (operation == "inspect").then(|| {
        let request = Inspect::deserialize(payload).map_err(|error| error.to_string())?;
        let Some(AppNode::Application(control)) = engine
            .node_id_by_uuid(request.control)
            .and_then(|id| engine.nodes.get(id))
        else {
            return Err("App Control is missing".into());
        };
        let manager = crate::media::authoring::manager(engine)?;
        let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
            return Err("Media manager is missing".into());
        };
        let connection = control.oscquery_connection();
        let (services, observation) = manager
            .oscquery
            .observe(connection.as_ref().ok().and_then(Option::as_ref), request.refresh);
        let column_scope = control
            .node_data()
            .parent
            .and_then(|id| engine.nodes.get(id))
            .is_some_and(|node| matches!(node, AppNode::MatrixColumn(_) | AppNode::MatrixColumnGroup(_)));
        snapshot(
            connection.map(|connection| connection.is_some()),
            services,
            observation,
            request.start,
            column_scope,
        )
    })
}

fn snapshot(
    configured: Result<bool, String>,
    services: Arc<[Discovered]>,
    observation: Observation,
    start: usize,
    column_scope: bool,
) -> Result<Value, String> {
    let services = services
        .iter()
        .map(|entry| ServiceRow {
            id: &entry.service.id,
            label: &entry.service.label,
            name: entry.name.as_deref(),
            local: entry.service.local,
        })
        .collect::<Vec<_>>();
    let (status, detail) = match (&configured, &observation) {
        (Ok(false), _) => ("Unconfigured", None),
        (Err(message), _) => ("Unconfigured", Some(message.as_str())),
        (_, Observation::Waiting) => ("Waiting", None),
        (_, Observation::Ambiguous) => (
            "Ambiguous",
            Some("Several OSCQuery servers match this app. Select a server to choose one."),
        ),
        (_, Observation::Error(message)) => ("Offline", Some(message.as_str())),
        (_, Observation::Ready(endpoint)) => ("Connected", endpoint.host.name.as_deref()),
    };
    let mut parameters = Vec::new();
    let mut next = None;
    if let Observation::Ready(endpoint) = &observation {
        let mut page = endpoint.catalog.parameters().skip(start).take(PAGE + 1);
        let builtins = column_scope.then(|| BuiltIns::detect(&endpoint.catalog));
        parameters.extend(page.by_ref().take(PAGE).map(|parameter| {
            let mut row = ParameterRow::from(parameter);
            row.automatic = builtins.as_ref().is_some_and(|builtins| builtins.reserves(row.path));
            row
        }));
        next = page.next().map(|_| start + PAGE);
    }
    Ok(serde_json::json!({
        "status": status, "detail": detail, "services": services,
        "parameters": parameters, "next": next,
    }))
}
