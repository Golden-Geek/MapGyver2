//! Coarse native catalog observation, only on desktop/headless host workers.
use crate::app::AppNode;
use golden_core::application::ProductionRuntime;
use golden_video::native::{AdapterInfo, AdapterPreference, PhysicalAdapterId, select_adapter};
use std::time::{Duration, Instant};

pub(crate) fn select(value: &str) -> Result<AdapterInfo, String> {
    let preference = if value == super::AUTOMATIC {
        AdapterPreference::Automatic
    } else {
        AdapterPreference::Explicit(PhysicalAdapterId::from_key(value).ok_or("invalid selected GPU identity")?)
    };
    select_adapter(preference).map_err(|error| error.to_string())
}

pub(crate) struct Catalog {
    due: Instant,
    pub value: Option<String>,
    pub error: Option<String>,
    pub adapters: Vec<AdapterInfo>,
    identity_warnings: Vec<String>,
}
impl Default for Catalog {
    fn default() -> Self {
        Self {
            due: Instant::now(),
            value: None,
            error: None,
            adapters: Vec::new(),
            identity_warnings: Vec::new(),
        }
    }
}
impl Catalog {
    pub fn service(&mut self, runtime: &ProductionRuntime<AppNode>) -> bool {
        if Instant::now() < self.due {
            return false;
        }
        self.due = Instant::now() + Duration::from_secs(1);
        let result = (|| {
            let source = runtime
                .capture_app(super::Source::capture)
                .map_err(|error| error.to_string())??;
            self.value = Some(source.value.clone());
            self.adapters = golden_video::native::adapters().map_err(|error| error.to_string())?;
            let (available, warnings) = observed_choices(&self.adapters);
            if warnings != self.identity_warnings {
                for warning in &warnings {
                    eprintln!("[mapgyver-gpu] {warning}");
                }
                self.identity_warnings = warnings;
            }
            source.publish(&available)
        })();
        let error = result.err();
        if error != self.error
            && let Some(error) = &error
        {
            eprintln!("[mapgyver-gpu] {error}");
        }
        self.error = error;
        true
    }
}

fn observed_choices(adapters: &[AdapterInfo]) -> (Vec<(String, String)>, Vec<String>) {
    let mut available = Vec::new();
    let mut warnings = Vec::new();
    for adapter in adapters.iter().filter(|adapter| !adapter.software) {
        match &adapter.physical_id {
            Ok(key) => available.push((key.key(), adapter.description.clone())),
            // This adapter can still be selected automatically by its live LUID. The authored
            // preference only lists physical keys, and one failed lookup must not hide the rest.
            Err(error) => warnings.push(format!(
                "{} ({}) has no persistent GPU identity (HRESULT {error:#x})",
                adapter.description,
                adapter.id.key(),
            )),
        }
    }
    (available, warnings)
}

#[cfg(test)]
mod tests;
