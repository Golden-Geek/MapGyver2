use golden_core::transport::oscquery::{Catalog, Message, Parameter};
use serde_json::json;
use std::io;

/// The automatic Matrix state for one receiving Column or Column Group.
#[derive(Clone, Copy, PartialEq)]
pub struct StateFields<'a> {
    /// The incoming Column name relative to the receiver.
    pub current: &'a str,
    /// Full path of the incoming Column from the Matrix root.
    pub full: &'a str,
    /// The immediately outgoing Column name relative to the receiver.
    pub previous: &'a str,
    /// Incoming transition weight.
    pub current_weight: f32,
    /// Outgoing transition weight.
    pub previous_weight: f32,
    /// Whether the transition is still in progress.
    pub loading: bool,
}

/// Compatible writable automatic state fields on an OSCQuery endpoint.
#[derive(Default)]
pub struct BuiltIns<'a> {
    status: Option<&'a Parameter>,
    current: Option<&'a Parameter>,
    full: Option<&'a Parameter>,
    previous: Option<&'a Parameter>,
    current_weight: Option<&'a Parameter>,
    previous_weight: Option<&'a Parameter>,
    reload: Option<&'a Parameter>,
}

impl<'a> BuiltIns<'a> {
    /// Detect each supported field advertised directly under the root AppControl container.
    pub fn detect(catalog: &'a Catalog) -> Self {
        let Some(root) = ["/AppControl", "/appControl"]
            .into_iter()
            .find(|root| catalog.has_container(root))
        else {
            return Self::default();
        };
        let field = |name| {
            catalog
                .parameter(&format!("{root}/{name}"))
                .filter(|parameter| parameter.supports_write())
        };
        let text = |name| {
            field(name).filter(|parameter| {
                parameter.type_tag.as_deref() == Some("s")
                    && parameter.ranges.iter().flatten().all(|range| range.values.is_empty())
            })
        };
        let weight = |name| {
            field(name).filter(|parameter| {
                matches!(parameter.type_tag.as_deref(), Some("f" | "d"))
                    && parameter.is_numeric()
                    && parameter.message(&[json!(0.0)]).is_ok()
                    && parameter.message(&[json!(1.0)]).is_ok()
            })
        };
        Self {
            status: field("status").filter(|parameter| {
                parameter.type_tag.as_deref() == Some("s")
                    && parameter.message(&[json!("idle")]).is_ok()
                    && parameter.message(&[json!("loading")]).is_ok()
            }),
            current: text("currentState"),
            full: text("fullState"),
            previous: text("previousState"),
            current_weight: weight("currentStateWeight"),
            previous_weight: weight("previousStateWeight"),
            reload: field("reloadState").filter(|parameter| parameter.is_trigger()),
        }
    }

    /// Check whether the automatic state stream owns this exact parameter.
    pub fn reserves(&self, path: &str) -> bool {
        [
            self.status,
            self.current,
            self.full,
            self.previous,
            self.current_weight,
            self.previous_weight,
            self.reload,
        ]
        .into_iter()
        .flatten()
        .any(|parameter| parameter.path() == path)
    }

    pub(super) fn has_state_fields(&self) -> bool {
        self.status.is_some()
            || self.current.is_some()
            || self.full.is_some()
            || self.previous.is_some()
            || self.current_weight.is_some()
            || self.previous_weight.is_some()
    }

    /// Encode the currently supported fields in the order a receiver should apply them.
    pub fn messages(&self, state: StateFields<'_>) -> impl Iterator<Item = io::Result<Message>> {
        self.changes(state, None)
    }

    pub(super) fn changes(
        &self,
        state: StateFields<'_>,
        previous: Option<StateFields<'_>>,
    ) -> impl Iterator<Item = io::Result<Message>> {
        [
            (
                self.full
                    .filter(|_| previous.is_none_or(|last| last.full != state.full)),
                json!(state.full),
            ),
            (
                self.current
                    .filter(|_| previous.is_none_or(|last| last.current != state.current)),
                json!(state.current),
            ),
            (
                self.previous
                    .filter(|_| previous.is_none_or(|last| last.previous != state.previous)),
                json!(state.previous),
            ),
            (
                self.current_weight
                    .filter(|_| previous.is_none_or(|last| last.current_weight != state.current_weight)),
                json!(state.current_weight.clamp(0.0, 1.0)),
            ),
            (
                self.previous_weight
                    .filter(|_| previous.is_none_or(|last| last.previous_weight != state.previous_weight)),
                json!(state.previous_weight.clamp(0.0, 1.0)),
            ),
            (
                self.status
                    .filter(|_| previous.is_none_or(|last| last.loading != state.loading)),
                json!(if state.loading { "loading" } else { "idle" }),
            ),
        ]
        .into_iter()
        .filter_map(|(parameter, value)| parameter.map(|parameter| parameter.message(&[value])))
    }

    /// Encode a reload pulse when the receiver advertises it.
    pub fn reload(&self) -> Option<io::Result<Message>> {
        self.reload.map(|parameter| parameter.message(&[]))
    }
}
